//! The sync between your devices: where it goes, its rounds, its encryption,
//! the devices that take part, and what two of them changed at once.

use cal_core::message::{key, Message};
use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Said, Step};
use host_core::cache::SyncScope;
use host_core::conflicts::{ConflictKind, ConflictsRepo, ResolutionChoice};
use host_core::db::SharedConn;
use host_core::device_names::local_device_name;
use host_core::pending_words::ConflictCard;
use host_core::sync_actions::{
    new_sync_places, NewSyncPlaces, SyncActions, SyncDeviceNamed, SyncDevices, SyncLogLine,
    SyncPage, SyncPlace, SyncPlaceChosen,
};
use host_core::sync_log::SyncTrigger;
use host_core::sync_standing::{SyncStanding, SyncWaitsFor};
use host_core::user_prefs::UserPrefsRepo;
use plugin_core::FALLBACK_LANG;
use sync_engine::whitelist::is_synced_key;
use sync_engine::SyncRoundReport;

use crate::call::host_calls;
use crate::{Host, HostError, HostEvent, HostResult};

host_calls! { SyncCalls, host;
    /// How the sync stands and how its last rounds ended. Starts none.
    Read get_sync_status() -> SyncStanding = Ok::<_, HostError>(host.sync_standing());
    /// Where this device syncs, and the accounts it could sync through.
    Read sync_page(lang: Option<String>) -> SyncPage = host.sync_page(lang.as_deref());
    /// One round: send what is new here, and take over what is new elsewhere.
    /// `trigger` is why, for the log.
    Slow sync_now(trigger: SyncTrigger) -> SyncRoundReport = host.round(trigger).await;
    /// Whether somebody has the app in front, from a phone, whose app comes and goes.
    /// Each stay begins with a round and a pass over the accounts, and more follow on the
    /// refresh interval until it ends.
    Short app_in_front(yes: bool) -> () = Ok::<_, HostError>(host.front.set(yes));
    /// Send what is new here before the app leaves the front: the system may stop it at
    /// any time from then on.
    Send send_before_leaving() -> () = Ok::<_, HostError>(host.send_before_leaving().await);
    /// Write the whole dataset anew and delete what it makes needless, as a
    /// round does by itself once there is enough of that.
    Slow compact_now() -> Outcome = Ok::<_, HostError>(host.compact().await);
    /// The last rounds, the newest first.
    Read sync_log() -> Vec<SyncLogLine> =
        host.sync_actions(&host.db.shared()).log().map_err(HostError::internal);
    Short clear_sync_log(said: Said) -> Step<Outcome> =
        Ok::<_, HostError>(host.sync_actions(&host.db.shared()).clear_log(&said));

    /// Sync through this place from now on: an account you have, or, on a device that starts,
    /// one described by its form. It asks about a server nobody confirmed here, and before
    /// this device goes on with a dataset it is not on. `passphrase` opens that dataset, or
    /// encrypts the one that begins there; the answer says where one is needed.
    Send choose_sync_place(
        place: SyncPlace,
        passphrase: Option<String>,
        said: Said,
        lang: Option<String>,
    ) -> Step<SyncPlaceChosen> =
        Ok::<_, HostError>(
            host.choose_place(&place, passphrase.as_deref(), &said, lang.as_deref()).await,
        );
    /// Where a device that starts can put the dataset, for the form of [`SyncPlace::New`].
    Read new_sync_places(lang: Option<String>) -> NewSyncPlaces =
        Ok::<_, HostError>(new_sync_places(
            &host.plugin_manager,
            lang.as_deref().unwrap_or(FALLBACK_LANG),
        ));
    /// Stop syncing on this device. An account that was only for that goes.
    Short disconnect_sync(said: Said) -> Step<Outcome> =
        Ok::<_, HostError>(host.disconnect(&said));
    /// Trust the server of an account no longer.
    Short forget_sync_server(account_id: String, said: Said) -> Step<Outcome> =
        Ok::<_, HostError>(
            host.sync_actions(&host.db.shared()).forget_server(&account_id, &said),
        );
    /// Say yes to what the sync waits for ([`SyncStanding::question`]), with the `passphrase`
    /// where it asks for one. Another dataset is looked at first, and then asked about as by
    /// `choose_sync_place`. A round follows by itself.
    Slow answer_sync_question(
        about: SyncWaitsFor,
        passphrase: Option<String>,
        said: Said,
        lang: Option<String>,
    ) -> Step<SyncPlaceChosen> =
        Ok::<_, HostError>(
            host.answer(about, passphrase.as_deref(), &said, lang.as_deref()).await,
        );

    /// Encrypt the dataset. The other devices ask for the passphrase at their
    /// next round.
    Send enable_sync_encryption(passphrase: String, said: Said) -> Step<Outcome> =
        Ok::<_, HostError>({
            let shared = host.db.shared();
            let step = host.sync_actions(&shared).encrypt(&passphrase, &said).await;
            host.tell_once_done(step)
        });
    /// Take the encryption away. The other devices ask whether they go along.
    Send disable_sync_encryption(passphrase: String, said: Said) -> Step<Outcome> =
        Ok::<_, HostError>({
            let shared = host.db.shared();
            let step = host.sync_actions(&shared).decrypt(&passphrase, &said).await;
            if matches!(&step, Step::Done(done) if done.stands != Stands::Nothing) {
                // It was opened once more for that.
                host.place_opened();
            }
            host.tell_once_done(step)
        });
    Send change_sync_passphrase(old: String, new: String) -> Outcome =
        Ok::<_, HostError>(
            host.sync_actions(&host.db.shared()).change_passphrase(&old, &new).await,
        );

    /// What this device is called on the others; `null` where it has no name.
    Short sync_device_name() -> Option<String> =
        Ok::<_, HostError>(local_device_name(&UserPrefsRepo::new(&host.db.shared())));
    /// Call this device something else, or nothing. The others hear of it with
    /// the next round.
    Short set_sync_device_name(name: String) -> Outcome =
        Ok::<_, HostError>(host.sync_actions(&host.db.shared()).name_device(&name));
    /// The devices that take part, as the dataset has them now.
    Lookup sync_devices() -> SyncDevices =
        Ok::<_, HostError>(host.sync_actions(&host.db.shared()).devices().await);
    /// Take a device off that list. It locks nobody out: one that still runs is
    /// back with its next round.
    Send forget_sync_device(device: SyncDeviceNamed, said: Said) -> Step<Outcome> =
        Ok::<_, HostError>(
            host.sync_actions(&host.db.shared()).forget_device(&device, &said).await,
        );

    /// What two devices changed at once and is to be decided, by item. `device` is the
    /// zone of the device, by whose clock its days are named.
    Read sync_conflicts(device: Option<String>) -> Vec<ConflictCard> =
        host.conflict_cards(device.as_deref());
    /// Decide conflicts, all of them the same way, and say so.
    Write resolve_sync_conflicts(ids: Vec<i64>, choice: ResolutionChoice) -> Message =
        host.resolve_conflicts(&ids, choice);
}

impl Host {
    fn sync_actions<'a>(&'a self, shared: &'a SharedConn) -> SyncActions<'a> {
        SyncActions {
            sync: self.sync_target(shared),
        }
    }

    fn sync_page(&self, lang: Option<&str>) -> HostResult<SyncPage> {
        let shared = self.db.shared();
        let accounts = self.account_actions(&shared, lang);
        let page = self.sync_actions(&shared);
        Ok(page.page(&accounts, &self.sync_standing())?)
    }

    async fn compact(&self) -> Outcome {
        let done = self.sync_actions(&self.db.shared()).compact().await;
        // Also one that failed stands in the log.
        self.teller.tell(HostEvent::SyncLog);
        done
    }

    fn conflict_cards(&self, device: Option<&str>) -> HostResult<Vec<ConflictCard>> {
        let conflicts = self.conflicts(|repo| repo.list_unresolved())?;
        let words = self.pending_words(device);
        Ok(words.conflicts(&conflicts, &self.adapter)?)
    }

    fn resolve_conflicts(&self, ids: &[i64], choice: ResolutionChoice) -> HostResult<Message> {
        let shared = self.db.shared();
        let repo = ConflictsRepo::new(&shared);
        let mut scopes = Vec::<SyncScope>::new();
        // One after the other: where one fails, those before it are decided and stay so.
        let decided = ids.iter().try_for_each(|id| {
            let kind = repo.resolve(*id, choice, &self.adapter, &self.writer)?;
            scopes.extend(match kind {
                ConflictKind::Event => &[SyncScope::Events][..],
                ConflictKind::Task => &[SyncScope::Tasks],
                ConflictKind::TaskList => &[SyncScope::TaskLists],
                ConflictKind::Calendar => &[SyncScope::Calendars],
                ConflictKind::ColorLabel => &[
                    SyncScope::Calendars,
                    SyncScope::Events,
                    SyncScope::TaskLists,
                    SyncScope::Tasks,
                ],
            });
            Ok::<_, HostError>(())
        });
        if choice == ResolutionChoice::TakeRemote && !scopes.is_empty() {
            scopes.sort_unstable_by_key(|scope| scope.as_str());
            scopes.dedup();
            self.teller.all_updated(&scopes);
            self.notice.changed();
        }
        self.teller.tell(HostEvent::SyncConflicts);
        self.tell_sync();
        decided?;
        let count = u32::try_from(ids.len()).unwrap_or(u32::MAX);
        Ok(key("dialogs.syncConflicts.resolved")
            .with("count", count)
            .into())
    }

    async fn choose_place(
        &self,
        place: &SyncPlace,
        passphrase: Option<&str>,
        said: &Said,
        lang: Option<&str>,
    ) -> Step<SyncPlaceChosen> {
        let shared = self.db.shared();
        let accounts = self.account_actions(&shared, lang);
        let sync = self.sync_actions(&shared);
        let step = sync.choose(&accounts, place, passphrase, said).await;
        if let Step::Done(chosen) = &step {
            if chosen.outcome.stands != Stands::Nothing {
                self.place_opened();
                self.rounds.another_target();
                self.tell_sync();
            }
            if chosen.joined {
                self.dataset_came();
            }
        }
        step
    }

    async fn answer(
        &self,
        about: SyncWaitsFor,
        passphrase: Option<&str>,
        said: &Said,
        lang: Option<&str>,
    ) -> Step<SyncPlaceChosen> {
        let shared = self.db.shared();
        let sync = self.sync_actions(&shared);
        let done = match about {
            SyncWaitsFor::Snapshot => sync.resume().await,
            SyncWaitsFor::Passphrase => sync.go_along(passphrase.unwrap_or_default()).await,
            SyncWaitsFor::PlainText => sync.go_along_readable().await,
            SyncWaitsFor::Joining => match sync.current_place() {
                Some(place) => return self.choose_place(&place, passphrase, said, lang).await,
                None => Outcome::refused(key("dialogs.settings.sync.targetStatusNone")),
            },
        };
        if done.stands != Stands::Nothing {
            if about == SyncWaitsFor::Snapshot {
                self.dataset_came();
            } else {
                // It was opened once more for that.
                self.place_opened();
            }
            self.rounds.another_target();
            self.tell_sync();
        }
        Step::Done(done.into())
    }

    fn disconnect(&self, said: &Said) -> Step<Outcome> {
        let step = self.sync_actions(&self.db.shared()).disconnect(said);
        self.tell_once_done(step)
    }

    /// How the sync stands is another once something was done, also where only a part of it
    /// was.
    fn tell_once_done(&self, step: Step<Outcome>) -> Step<Outcome> {
        if matches!(step, Step::Done(_)) {
            self.tell_sync();
        }
        step
    }

    /// A whole dataset was taken over, not told by its parts: accounts, settings with
    /// the refresh interval among them, day markers, everything a view shows, and
    /// whatever rings.
    pub(crate) fn dataset_came(&self) {
        self.register_synced_accounts();
        self.interval_changed();
        match UserPrefsRepo::new(&self.db.shared()).all() {
            Ok(stored) => {
                let synced = stored.into_keys().filter(|key| is_synced_key(key));
                self.teller.tell(HostEvent::Settings(synced.collect()));
            }
            Err(err) => tracing::error!(%err, "nobody hears which settings came"),
        }
        self.notice.reminders_changed();
        self.teller.tell(HostEvent::DayMarkers);
        self.teller.all_updated(&[
            SyncScope::Calendars,
            SyncScope::Events,
            SyncScope::TaskLists,
            SyncScope::Sections,
            SyncScope::Tasks,
            SyncScope::ContactLists,
            SyncScope::Contacts,
        ]);
    }

    /// Read the conflicts, without those that are none any more: one that an
    /// older build noted over two spellings of the same value.
    pub(crate) fn conflicts<T>(
        &self,
        read: impl FnOnce(&ConflictsRepo<'_>) -> Result<T, host_core::conflicts::ConflictsError>,
    ) -> HostResult<T> {
        let shared: SharedConn = self.db.shared();
        let repo = ConflictsRepo::new(&shared);
        repo.prune_stale()?;
        Ok(read(&repo)?)
    }
}
