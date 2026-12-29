//! The changes that wait for their provider, need you or are over: in words, and what
//! can be done with them.

use std::time::Duration;

use cal_core::device_zone;
use cal_core::message::Message;
use cal_core::operation::Subject;
use cal_core::task_priority::PriorityScale;
use cal_core::task_settings::{self, TaskSettingsStored};
use chrono::Utc;
use host_core::accounts::AccountsRepo;
use host_core::db::DbResult;
use host_core::operations::{PendingChange, PendingChanges};
use host_core::pending_words::{
    account_removal_question, find, Names, NamesWanted, PendingLeft, PendingList, PendingWords,
    RequestedItem, RetriedChange, ToldNews,
};
use host_core::user_prefs::UserPrefsRepo;
use host_core::waiting_words::SavedItem;
use plugin_core::FALLBACK_LANG;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { PendingCalls, host;
    /// The changes that wait for their provider: what goes by itself, what needs you, and
    /// what is over of late. `device` is the zone of the device, by whose clock they are
    /// told; `lang` names the calendars and contact books that have no name of their own.
    Read pending_changes(device: Option<String>, lang: Option<String>) -> PendingList =
        host.pending_list(device.as_deref(), lang.as_deref()).await;
    /// What is said beside a save where some of `saved` wait: that they are kept,
    /// and until when. Nothing where every one arrived. `many`: the action was on
    /// several.
    Read waiting_words(saved: Vec<SavedItem>, many: bool) -> Message =
        Ok::<_, HostError>(host.waiting().of_saved(&saved, many));
    /// What a deletion says where its item stands still, as `shown`.
    Read waiting_deletion_words(shown: SavedItem) -> Message =
        Ok::<_, HostError>(host.waiting().of_deletion(&shown));
    /// What is left of them now.
    Read pending_left() -> PendingLeft = host.pending_left().map(PendingLeft::from);
    /// Send what waits, for at most `within_ms`, and say what is left: for an app
    /// that was just left, or woken for a moment.
    Send send_pending_within(within_ms: u32) -> PendingLeft =
        host.send_pending_within(Duration::from_millis(within_ms.into())).await
            .map(PendingLeft::from);
    /// What is over, or needs you, since this was last asked: each change once. Of what was
    /// `requested` where nobody was told what becomes of it, it is told apart.
    Short pending_news(device: Option<String>, requested: Vec<RequestedItem>) -> ToldNews =
        host.pending_news(device.as_deref(), &requested);
    /// Send a change now, whatever holds it, and say where it stands then.
    Send retry_pending_change(id: String, device: Option<String>) -> RetriedChange =
        host.operations.retry(&id).await.map_err(HostError::internal)
            .map(|after| host.pending_words(device.as_deref()).retried(after.as_ref()));
    /// Drop a change, or take one that is over out of the list, and say what became of it.
    /// One that is on its way stays.
    Short discard_pending_change(id: String, device: Option<String>) -> Message =
        host.discard_pending(&id, device.as_deref());
    /// Decide about a change that needs you, for yours or for what the provider has, and say
    /// what becomes of it. One that is no question any more stands as it is.
    Short decide_pending_change(id: String, keep_mine: bool, device: Option<String>) -> Message =
        host.decide_pending(&id, keep_mine, device.as_deref());
    /// Stop sending the changes of an account, or go on.
    Short pause_pending_changes(account_id: String, paused: bool) -> () =
        host.operations.pause(&account_id, paused).map_err(HostError::internal);
    /// The question before an account is removed: also what has not arrived there yet and is
    /// given up with it.
    Read account_removal_question(account_id: String) -> Message =
        host.account_removal_question(&account_id);
}

impl Host {
    fn pending_words(&self, device: Option<&str>) -> PendingWords {
        let stored = UserPrefsRepo::new(&self.db.shared()).get("tasks.twoLevelPriority");
        let settings = task_settings::read(&TaskSettingsStored {
            two_level_priority: stored.ok().flatten(),
            ..TaskSettingsStored::default()
        });
        PendingWords {
            device: device_zone(device),
            now: Utc::now(),
            scale: match settings.two_level_priority {
                true => PriorityScale::Two,
                false => PriorityScale::Three,
            },
            names: Names::default(),
        }
    }

    async fn pending_list(
        &self,
        device: Option<&str>,
        lang: Option<&str>,
    ) -> HostResult<PendingList> {
        let list = self.operations.list().map_err(HostError::internal)?;
        let accounts = AccountsRepo::new(&self.db.shared()).list()?;
        let accounts: Vec<_> = accounts
            .into_iter()
            .map(|account| (account.id, account.display_name))
            .collect();
        let words = PendingWords {
            names: self.names_of(&NamesWanted::of(&list), lang).await,
            ..self.pending_words(device)
        };
        Ok(words.list(&list, &accounts))
    }

    /// What the things are called that a change names. Where it cannot be read, the change
    /// is told without.
    async fn names_of(&self, wanted: &NamesWanted, lang: Option<&str>) -> Names {
        let lang = lang.unwrap_or(FALLBACK_LANG);
        let mut names = Names::default();
        let unread = |what: &str, err: cal_core::Error| {
            tracing::warn!(%err, "the names of the {what} could not be read");
        };
        for subject in &wanted.containers {
            let reads = self.reads();
            macro_rules! named {
                ($read:expr) => {
                    $read.await.map(|all| {
                        let named = all.into_iter().map(|row| (row.inner.id, row.inner.name));
                        named.collect::<Vec<_>>()
                    })
                };
            }
            let read = match subject {
                Subject::Task => named!(reads.task_lists(&self.plugin_manager)),
                Subject::Contact => named!(reads.contact_lists(&self.plugin_manager, lang)),
                Subject::Event | Subject::Meeting => {
                    named!(reads.calendars(&self.plugin_manager, lang))
                }
            };
            match read {
                Ok(named) => names
                    .containers
                    .extend(named.into_iter().map(|(id, name)| ((*subject, id), name))),
                Err(err) => unread("containers", err),
            }
        }
        for list in &wanted.sections_of {
            match self.reads().sections(list) {
                Ok(sections) => names.sections.extend(
                    sections
                        .into_iter()
                        .map(|section| (section.id, section.name)),
                ),
                Err(err) => unread("sections", err),
            }
        }
        if wanted.colours {
            match self.adapter.list_color_labels() {
                Ok(labels) => names
                    .colours
                    .extend(labels.into_iter().map(|label| (label.id.0, label.name))),
                Err(err) => unread("colour labels", err),
            }
        }
        names
    }

    fn pending_news(
        &self,
        device: Option<&str>,
        requested: &[RequestedItem],
    ) -> HostResult<ToldNews> {
        let news = self.operations.news().map_err(HostError::internal)?;
        Ok(self.pending_words(device).news(&news, requested))
    }

    fn discard_pending(&self, id: &str, device: Option<&str>) -> HostResult<Message> {
        let discard = || self.operations.discard(id);
        self.done_with(id, device, discard, PendingWords::dropped)
    }

    fn decide_pending(
        &self,
        id: &str,
        keep_mine: bool,
        device: Option<&str>,
    ) -> HostResult<Message> {
        let decide = || self.operations.decide(id, keep_mine);
        self.done_with(id, device, decide, |words, change, after| {
            words.decided(change, keep_mine, after)
        })
    }

    /// Do something with the change `id`, and say what became of it; where that could not be
    /// done, where the change stands by now.
    fn done_with(
        &self,
        id: &str,
        device: Option<&str>,
        run: impl FnOnce() -> DbResult<bool>,
        said: impl FnOnce(&PendingWords, &PendingChange, &PendingChanges) -> Message,
    ) -> HostResult<Message> {
        let list = || self.operations.list().map_err(HostError::internal);
        let before = list()?;
        let is_done = run().map_err(HostError::internal)?;
        let (after, words) = (list()?, self.pending_words(device));
        Ok(match find(id, &before) {
            Some(change) if is_done => said(&words, change, &after),
            _ => words.stands_now(id, &after),
        })
    }

    fn account_removal_question(&self, id: &str) -> HostResult<Message> {
        let list = self.operations.list();
        let list = list.inspect_err(|err| {
            tracing::warn!(%err, "the pending changes could not be read before an account goes");
        });
        let accounts = AccountsRepo::new(&self.db.shared()).list()?;
        let account = accounts.iter().find(|account| account.id == id);
        let name = account.map_or(id, |account| account.display_name.as_str());
        Ok(account_removal_question(id, name, list.ok().as_ref()))
    }
}
