//! What you do with the sync, on the desktop and on the phone: what is refused and asked
//! before, and what is said after (DESIGN-core-frontends.md §3.39).
//!
//! What is written is in [`crate::sync_target`]. What the page of the sync shows is in
//! [`page`].

use cal_core::failure_words::{write_failed_said, Failure};
use cal_core::message::{key, words, Message, Sentence, Slot};
use cal_core::outcome::Outcome;
use cal_core::question::{Agree, Ahead, Halt, Question, Said, Step};
use cal_core::sync_failure::known_sync_failure;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sync_core::Compatibility;

use crate::account_actions::{AccountActions, AccountToSave};
use crate::account_form::{AccountFormOn, FormValues};
use crate::account_host::AccountRow;
use crate::accounts::AccountsRepo;
use crate::credential_sync::e2e_enabled;
use crate::device_names::set_local_device_name;
use crate::event_log::{DeviceSummary, SyncPreview};
use crate::sync_log::SyncLogRepo;
use crate::sync_target::{
    self, Agreed, Described, HostKeyPreview, HostKeyPreviewStatus, LoadedPlugins, Refusal,
    SyncHost, SyncTargetSummary,
};
use crate::user_prefs::UserPrefsRepo;

mod page;

pub use page::{
    new_sync_places, NewSyncPlace, NewSyncPlaces, SyncDeviceRow, SyncDevices, SyncLogLine,
    SyncPage, SyncPlaceButton, SyncPlaceGroup, SyncPlaceRow,
};

/// Where the dataset is kept.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "at", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SyncPlace {
    /// At an account this device has. What is on this device is merged with what is there.
    Account { account_id: String },
    /// At a place described by its form, for a device that starts: it takes over the dataset
    /// that is there, or begins one with what it holds.
    New {
        adapter_kind: String,
        values: FormValues,
        /// What the others call this device; it has none where this is blank.
        device_name: String,
    },
}

/// What became of choosing a place.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncPlaceChosen {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The dataset there is encrypted, and what opens it is missing or wrong: ask for its
    /// passphrase, and choose the place again with it.
    pub asks_passphrase: bool,
    /// This device took over the dataset that was there.
    pub joined: bool,
    /// The accounts that came with it and cannot be opened before somebody signs in.
    pub signed_out: Vec<AccountRow>,
}

/// Something was done that chose no place.
impl From<Outcome> for SyncPlaceChosen {
    fn from(outcome: Outcome) -> Self {
        Self {
            outcome,
            asks_passphrase: false,
            joined: false,
            signed_out: Vec::new(),
        }
    }
}

impl SyncPlaceChosen {
    fn whole(said: Sentence) -> Self {
        Outcome::whole(said).into()
    }

    fn refused(refusal: &Refusal) -> Self {
        let asks_passphrase = matches!(
            refusal.code,
            "encryption_required" | "encryption_key_mismatch" | "decryption_failed"
        );
        let why = match refusal.code {
            "encryption_required" => said("e2eRemoteRequiresPassphrase").into(),
            _ => refusal_said(refusal),
        };
        Self {
            outcome: Outcome::refused(why),
            asks_passphrase,
            joined: false,
            signed_out: Vec::new(),
        }
    }
}

/// A device on the list of those that take part, as you see it there.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncDeviceNamed {
    pub id: String,
    pub name: String,
}

/// What you do with the sync.
pub struct SyncActions<'a> {
    pub sync: SyncHost<'a>,
}

/// The question whether the server is the right one.
const SERVER: &str = "server";
/// The question before this device goes on with a dataset that is already there.
const JOIN: &str = "join";
/// The same where that one is readable, though this device encrypts so far.
const JOIN_READABLE: &str = "joinReadable";
/// The one before this device goes on readable with its own dataset, which was opened up
/// elsewhere. No yes to another one: by then another may be there.
const OPEN_UP: &str = "openUp";
/// The question before a dataset begins where one was.
const BEGIN: &str = "begin";

fn said(word: &str) -> Sentence {
    key(format!("dialogs.settings.sync.{word}"))
}

/// Why something with the sync did not work.
fn refusal_said(refusal: &Refusal) -> Message {
    known_sync_failure(refusal.code).unwrap_or_else(|| {
        write_failed_said(&Failure {
            code: Some(refusal.code.to_owned()),
            message: refusal.message.clone(),
            ..Failure::default()
        })
    })
}

fn failed(refusal: &Refusal) -> Outcome {
    Outcome::refused(refusal_said(refusal))
}

/// As [`failed`], where a passphrase was typed that has to be the one in use.
fn failed_with_current(refusal: &Refusal) -> Outcome {
    match refusal.code {
        "decryption_failed" => Outcome::refused(said("passphraseChangeErrorAuth")),
        _ => failed(refusal),
    }
}

fn done<T>(done: Result<T, Refusal>, words: impl FnOnce(T) -> Sentence) -> Outcome {
    match done {
        Ok(what) => Outcome::whole(words(what)),
        Err(refusal) => failed(&refusal),
    }
}

/// A question with one way on.
fn ask(id: &str, title: &str, text: impl Into<Message>, yes: Agree) -> Question {
    Question::to_agree(id, said(title), text.into(), yes, Ahead::default())
}

fn yes(label: &str) -> Agree {
    Agree {
        label: said(label),
        destructive: false,
    }
}

/// A way on that takes something away.
fn taking(label: &str) -> Agree {
    Agree {
        label: said(label),
        destructive: true,
    }
}

/// Goes ahead once you agreed to `question`.
fn agreed(question: Question, answers: &Said) -> Result<(), Halt> {
    match question.is_agreed(&answers.answers) {
        true => answers.goes(),
        false => Err(Halt::Ask(question)),
    }
}

/// A passphrase as it counts: without the blanks around it, and none where nothing is left.
fn typed(passphrase: &str) -> Option<&str> {
    Some(passphrase.trim()).filter(|it| !it.is_empty())
}

impl SyncActions<'_> {
    fn prefs(&self) -> UserPrefsRepo<'_> {
        UserPrefsRepo::new(self.sync.db)
    }

    /// What this device syncs through.
    fn current(&self) -> Option<SyncTargetSummary> {
        let accounts = AccountsRepo::new(self.sync.db);
        sync_target::summary(&self.prefs(), &accounts, &LoadedPlugins(self.sync.plugins))
    }

    // ── where the dataset is kept ──────────────────────────────────────────

    /// Sync through `place` from now on. `passphrase` is that of the dataset there, or of the
    /// one that begins there. A server nobody confirmed here is asked about, and so is a
    /// dataset this device is not on yet.
    pub async fn choose(
        &self,
        accounts: &AccountActions<'_>,
        place: &SyncPlace,
        passphrase: Option<&str>,
        answers: &Said,
    ) -> Step<SyncPlaceChosen> {
        let passphrase = passphrase.and_then(typed);
        let chosen = Box::pin(self.chosen(accounts, place, passphrase, answers));
        chosen.await.into()
    }

    async fn chosen(
        &self,
        accounts: &AccountActions<'_>,
        place: &SyncPlace,
        passphrase: Option<&str>,
        answers: &Said,
    ) -> Result<SyncPlaceChosen, Halt> {
        // The account, by its name; a new place has none yet.
        let name = named(accounts, place)?;
        let said_yes = |id| answers.answers.contains_key(id);
        let opens_up = said_yes(OPEN_UP) || said_yes(JOIN_READABLE);
        let joins = said_yes(JOIN) || said_yes(JOIN_READABLE) || {
            let seen = match self.look(place, passphrase, answers).await? {
                Ok(seen) => seen,
                Err(refusal) => return Ok(SyncPlaceChosen::refused(&refusal)),
            };
            let question = match &seen {
                SyncPreview::Empty { leftovers } => {
                    let is_account = matches!(place, SyncPlace::Account { .. });
                    // What this device syncs stays encrypted, and an account has no form that
                    // would offer it.
                    let current = self.current();
                    let stays_encrypted = current.is_some() && e2e_enabled(self.sync.db);
                    if is_account && passphrase.is_none() && stays_encrypted {
                        return Ok(SyncPlaceChosen {
                            outcome: Outcome::refused(said("e2eNewNeedsPassphrase")),
                            asks_passphrase: true,
                            joined: false,
                            signed_out: Vec::new(),
                        });
                    }
                    let gone = current.filter(|it| is_account_of(place, &it.account_id));
                    ask_begin(*leftovers, gone.map(|it| it.display_name))
                }
                SyncPreview::Existing {
                    e2e_enabled: there, ..
                } => {
                    let opens_up = !there && e2e_enabled(self.sync.db);
                    ask_join(&seen, name.as_deref(), opens_up)
                }
            };
            if let Some(question) = question.filter(|it| !it.is_agreed(&answers.answers)) {
                return Err(Halt::Ask(question));
            }
            matches!(seen, SyncPreview::Existing { .. })
        };
        answers.goes()?;
        let agreed = Agreed { joins, opens_up };
        // Whether a dataset came, and what to say of it.
        let taken = match place {
            SyncPlace::Account { account_id } => {
                let selected = self.sync.select(account_id, passphrase, agreed).await;
                let words = said("targetSelected").with("name", name.unwrap_or_default());
                selected.map(|came| (came.is_some(), words))
            }
            SyncPlace::New {
                adapter_kind,
                values,
                device_name,
            } => {
                let target = form_of(adapter_kind, values);
                let device_name = Some(device_name.as_str());
                match joins {
                    true => {
                        let joined = self.sync.accept(target, device_name, passphrase, agreed);
                        joined.await.map(|_| (true, said("onboardRestoreOk")))
                    }
                    false => {
                        let begun = self.sync.adopt(target, device_name, passphrase).await;
                        begun.map(|_| (false, said("onboardCreateOk")))
                    }
                }
            }
        };
        let (came, taken) = match taken {
            Ok((came, words)) => (came, SyncPlaceChosen::whole(words)),
            Err(refusal) => return Ok(SyncPlaceChosen::refused(&refusal)),
        };
        if !came {
            return Ok(taken);
        }
        let signed_out = accounts.host.rows_without_credentials(Some(accounts.lang));
        Ok(SyncPlaceChosen {
            joined: true,
            signed_out: signed_out.unwrap_or_else(|err| {
                tracing::warn!(%err, "which accounts need a sign-in is unknown");
                Vec::new()
            }),
            ..taken
        })
    }

    /// What is at `place`, once its server is the one you confirmed.
    async fn look(
        &self,
        place: &SyncPlace,
        passphrase: Option<&str>,
        answers: &Said,
    ) -> Result<Result<SyncPreview, Refusal>, Halt> {
        let seen = match self.seen(place, passphrase).await {
            Err(refusal) if asks_for_server(&refusal) => {
                match self.server_of(place).await {
                    Ok(key) if key.status == HostKeyPreviewStatus::Unchanged => {}
                    Ok(key) => {
                        let question = ask_server(&key);
                        if !question.is_agreed(&answers.answers) {
                            return Err(Halt::Ask(question));
                        }
                        let trusted = self.sync.trust_host_key(&key.host_port, &key.fingerprint);
                        if let Err(refusal) = trusted {
                            return Ok(Err(refusal));
                        }
                    }
                    Err(refusal) => return Ok(Err(refusal)),
                }
                self.seen(place, passphrase).await
            }
            seen => seen,
        };
        Ok(match seen {
            // Not for this one, whatever its passphrase is.
            Ok(SyncPreview::Existing {
                compatibility: Compatibility::AppTooOld { .. },
                ..
            }) => Err(Refusal::too_old()),
            seen => seen,
        })
    }

    async fn seen(
        &self,
        place: &SyncPlace,
        passphrase: Option<&str>,
    ) -> Result<SyncPreview, Refusal> {
        match place {
            SyncPlace::Account { account_id } => self.sync.preview(account_id, passphrase).await,
            SyncPlace::New {
                adapter_kind,
                values,
                ..
            } => {
                let target = form_of(adapter_kind, values);
                self.sync.preview_described(target, passphrase).await
            }
        }
    }

    async fn server_of(&self, place: &SyncPlace) -> Result<HostKeyPreview, Refusal> {
        match place {
            SyncPlace::Account { account_id } => self.sync.host_key_of(account_id).await,
            SyncPlace::New {
                adapter_kind,
                values,
                ..
            } => {
                let target = form_of(adapter_kind, values);
                self.sync.host_key_described(target).await
            }
        }
    }

    /// Stop syncing on this device.
    pub fn disconnect(&self, answers: &Said) -> Step<Outcome> {
        // Unknown counts as gone: the stricter words mislead nobody.
        let stays = self.current().is_some_and(|it| !it.removes_account);
        let text = said(match stays {
            true => "adapterDisconnectConfirmKeep",
            false => "adapterDisconnectConfirm",
        });
        let title = "adapterDisconnect";
        if let Err(halt) = agreed(ask("disconnect", title, text, taking(title)), answers) {
            return halt.into();
        }
        Step::Done(done(self.sync.disconnect(), |()| {
            said("adapterDisconnected")
        }))
    }

    /// Trust the server of an account no longer.
    pub fn forget_server(&self, account_id: &str, answers: &Said) -> Step<Outcome> {
        let pin = match self.sync.host_key_pin_of(account_id) {
            Ok(pin) => pin,
            Err(refusal) => return Step::Done(failed(&refusal)),
        };
        let confirmed = pin.filter(|pin| pin.fingerprint.is_some());
        let Some(server) = confirmed.and_then(|pin| pin.host_port) else {
            return Step::Done(Outcome::whole(said("sftpForgetPinDone")));
        };
        let text = said("sftpForgetPinConfirm").with("hostPort", &*server);
        let title = "sftpForgetPin";
        if let Err(halt) = agreed(ask("forget", title, text, taking(title)), answers) {
            return halt.into();
        }
        Step::Done(done(self.sync.forget_host_key(&server), |()| {
            said("sftpForgetPinDone")
        }))
    }

    // ── its encryption ─────────────────────────────────────────────────────

    /// Encrypt the dataset. The other devices ask for the passphrase at their next round.
    pub async fn encrypt(&self, passphrase: &str, answers: &Said) -> Step<Outcome> {
        let Some(passphrase) = typed(passphrase) else {
            return Step::Done(Outcome::refused(said("enableE2eErrorNeedsPassphrase")));
        };
        let (title, text) = ("enableE2eTitle", said("enableE2eConfirm"));
        if let Err(halt) = agreed(ask("encrypt", title, text, yes("enableE2eAction")), answers) {
            return halt.into();
        }
        Step::Done(match self.sync.enable_encryption(passphrase).await {
            Err(refusal) if refusal.code == "conflict" => {
                Outcome::refused(said("enableE2eErrorConflict"))
            }
            encrypted => done(encrypted, |it| {
                said("enableE2eOkAnnouncement").with("logs", it.logs_rewritten.to_string())
            }),
        })
    }

    /// Take the encryption away. The other devices have to join anew.
    pub async fn decrypt(&self, passphrase: &str, answers: &Said) -> Step<Outcome> {
        let Some(passphrase) = typed(passphrase) else {
            return Step::Done(Outcome::refused(said("disableE2eErrorNeedsPassphrase")));
        };
        let (title, text) = ("disableE2eAction", said("disableE2eConfirm"));
        if let Err(halt) = agreed(ask("decrypt", title, text, taking(title)), answers) {
            return halt.into();
        }
        Step::Done(match self.sync.disable_encryption(passphrase).await {
            Ok(it) => Outcome::whole(
                said("disableE2eOkAnnouncement").with("logs", it.logs_rewritten.to_string()),
            ),
            Err(refusal) => failed_with_current(&refusal),
        })
    }

    pub async fn change_passphrase(&self, old: &str, new: &str) -> Outcome {
        let (Some(old), Some(new)) = (typed(old), typed(new)) else {
            return Outcome::refused(said("passphraseChangeErrorEmpty"));
        };
        if old == new {
            return Outcome::refused(said("passphraseChangeErrorSame"));
        }
        match self.sync.change_passphrase(old, new).await {
            Ok(()) => Outcome::whole(said("passphraseChangeOk")),
            Err(refusal) => failed_with_current(&refusal),
        }
    }

    /// Go along with an encryption another device switched off.
    pub async fn go_along_readable(&self) -> Outcome {
        done(self.sync.adopt_plain().await, |()| {
            key("syncQuestion.plainText.done")
        })
    }

    /// Go along with an encryption another device switched on.
    pub async fn go_along(&self, passphrase: &str) -> Outcome {
        let Some(passphrase) = typed(passphrase) else {
            return Outcome::refused(said("e2ePassphraseRequired"));
        };
        done(self.sync.adopt_encryption(passphrase).await, |()| {
            said("adoptRemoteE2eOk")
        })
    }

    // ── the dataset ────────────────────────────────────────────────────────

    /// Write the whole dataset anew, and delete what it makes needless.
    pub async fn compact(&self) -> Outcome {
        done(self.sync.compact().await, |report| {
            let waits_for = report.gc_waiting_for;
            match waits_for.is_empty() {
                true => said("compactDone").with("deleted", report.deleted_logs.to_string()),
                false => {
                    let devices: Vec<Slot> = waits_for.into_iter().map(Slot::from).collect();
                    said("compactWaiting").with("devices", devices)
                }
            }
        })
    }

    /// Bring a device up to date that was away for too long.
    pub async fn resume(&self) -> Outcome {
        done(self.sync.resume().await, |report| {
            key("syncQuestion.snapshot.done").with("applied", report.applied.to_string())
        })
    }

    /// The account this device syncs through.
    pub fn current_place(&self) -> Option<SyncPlace> {
        let account_id = self.current()?.account_id;
        Some(SyncPlace::Account { account_id })
    }

    /// Call this device something else, or nothing.
    pub fn name_device(&self, name: &str) -> Outcome {
        let name = name.trim();
        let named = set_local_device_name(&self.prefs(), name);
        done(named.map_err(Refusal::internal), |()| match name {
            "" => said("deviceNameCleared"),
            name => said("deviceNameSaved").with("name", name),
        })
    }

    /// Take a device off the list of those that take part.
    pub async fn forget_device(&self, device: &SyncDeviceNamed, answers: &Said) -> Step<Outcome> {
        let name = device.name.as_str();
        let text = said("deviceForgetConfirm").with("name", name);
        let title = "deviceForgetTitle";
        let question = ask("forget", title, text, taking("deviceForgetConfirmLabel"));
        if let Err(halt) = agreed(question, answers) {
            return halt.into();
        }
        Step::Done(done(self.sync.forget_device(&device.id).await, |()| {
            said("deviceForgotten").with("name", name)
        }))
    }

    /// Empty the log of the rounds.
    pub fn clear_log(&self, answers: &Said) -> Step<Outcome> {
        let (title, text) = ("protocolClear", said("protocolClearConfirm"));
        if let Err(halt) = agreed(ask("clear", title, text, taking(title)), answers) {
            return halt.into();
        }
        let cleared = SyncLogRepo::new(self.sync.db).clear();
        Step::Done(done(cleared.map_err(Refusal::internal), |()| {
            said("protocolCleared")
        }))
    }
}

fn form_of<'a>(kind: &'a str, values: &'a FormValues) -> Described<'a> {
    Described {
        kind,
        values: &values.0,
    }
}

/// The name of the account at `place`. Refused where there is no such account, or where the
/// form of a new place cannot be taken as it is.
fn named(accounts: &AccountActions<'_>, place: &SyncPlace) -> Result<Option<String>, Halt> {
    match place {
        SyncPlace::Account { account_id } => {
            let form = AccountFormOn::Account {
                account_id: account_id.clone(),
            };
            let account = accounts.host.account(account_id);
            let account = account.map_err(|err| Halt::Refused(accounts.why(&form, err)))?;
            Ok(Some(account.display_name))
        }
        SyncPlace::New {
            adapter_kind,
            values,
            ..
        } => {
            let form = AccountToSave {
                form: AccountFormOn::New {
                    adapter_kind: adapter_kind.clone(),
                },
                name: None,
                values: values.clone(),
            };
            match accounts.refused(&form) {
                Some(why) => Err(Halt::Refused(why)),
                None => Ok(None),
            }
        }
    }
}

/// Whether a refusal is answered with the question about the server: this device has
/// confirmed no key of it yet, or another one than it shows now.
fn asks_for_server(refusal: &Refusal) -> bool {
    matches!(refusal.code, "host_key_not_trusted" | "host_key_changed")
}

/// Whether the server that shows this key is the right one. Another question may follow, but
/// not before the dataset behind it was looked at, which takes its time: this one is put away
/// before.
fn ask_server(server: &HostKeyPreview) -> Question {
    let line = |label: &str, value: &str| {
        said("sftpTrustLine")
            .with("label", said(label))
            .with("value", value)
    };
    let (title, body, accept, stored) = match &server.status {
        HostKeyPreviewStatus::Changed { stored } => (
            "sftpTrustChangedTitle",
            "sftpTrustChangedBody",
            "sftpTrustAcceptChanged",
            Some(stored),
        ),
        HostKeyPreviewStatus::New | HostKeyPreviewStatus::Unchanged => (
            "sftpTrustNewTitle",
            "sftpTrustNewBody",
            "sftpTrustAcceptNew",
            None,
        ),
    };
    let mut text = Message::from(said(body)).then(line("sftpTrustHostLabel", &server.host_port));
    if let Some(stored) = stored {
        text = text.then(line("sftpTrustStoredLabel", stored));
    }
    let text = text
        .then(line("sftpTrustPresentedLabel", &server.fingerprint))
        .then(said("sftpTrustVerifyHint"));
    // Marked as one that takes something away, so that nobody agrees by pressing Enter twice:
    // whoever trusts the wrong server hands it everything.
    Question {
        then: Some(Ahead { in_steps: false }),
        ..ask(SERVER, title, text, taking(accept))
    }
}

fn is_account_of(place: &SyncPlace, id: &str) -> bool {
    matches!(place, SyncPlace::Account { account_id } if account_id == id)
}

/// Before a dataset begins where one was: the one this device synced through (at the account
/// `gone`), or one only its log files are left of. Both may come back, a share that was not
/// mounted or a folder another program is still filling, and a new one would be in their way.
fn ask_begin(leftovers: bool, gone: Option<String>) -> Option<Question> {
    let text = match (leftovers, gone) {
        (true, _) => said("beginAsk.leftovers"),
        (false, Some(account)) => said("beginAsk.gone").with("account", account),
        (false, None) => return None,
    };
    Some(ask(BEGIN, "beginAsk.title", text, taking("beginAsk.yes")))
}

/// Before this device goes on with the dataset that was `seen`: as a new one (`account` is
/// none), or merged with what it holds. Nothing is asked where nothing is there, or where
/// it is the one this device syncs with. `opens_up` is where this device encrypts and the
/// dataset there is readable: what it syncs is readable too from then on, and that is asked
/// about in either case.
fn ask_join(seen: &SyncPreview, account: Option<&str>, opens_up: bool) -> Option<Question> {
    let SyncPreview::Existing {
        snapshot_timestamp,
        devices,
        is_own,
        ..
    } = seen
    else {
        return None;
    };
    if *is_own {
        let of = |word: &str| key(format!("syncQuestion.plainText.{word}"));
        let yes = Agree {
            label: of("yes"),
            destructive: false,
        };
        let question = || {
            let ahead = Ahead::default();
            Question::to_agree(OPEN_UP, of("title"), of("text").into(), yes, ahead)
        };
        return opens_up.then(question);
    }
    let of = |word: &str| said(&format!("joinAsk.{word}"));
    let snapshot = snapshot_timestamp.as_deref().map(moment);
    let snapshot = snapshot.map_or_else(
        || of("neverCompacted"),
        |at| of("snapshot").with("time", at),
    );
    let details = match u32::try_from(devices.len()).unwrap_or(u32::MAX) {
        0 => snapshot,
        count => {
            let names: Vec<Slot> = devices.iter().map(|it| short_name(it).into()).collect();
            let devices = of("devices").with("count", count).with("names", names);
            of("both")
                .with("snapshot", snapshot)
                .with("devices", devices)
        }
    };
    let (title, text, accept) = match account {
        None => ("joinAsk.title", of("message"), yes("joinAsk.yes")),
        Some(account) => (
            "joinAsk.mergeTitle",
            of("mergeMessage").with("account", account),
            yes("joinAsk.mergeYes"),
        ),
    };
    let mut text = Message::from(text.with("details", details));
    if opens_up {
        text = text.then(of("readable"));
    }
    let id = if opens_up { JOIN_READABLE } else { JOIN };
    Some(ask(id, title, text, accept))
}

/// Its name, or enough of its id to tell it from the others.
fn short_name(device: &DeviceSummary) -> String {
    let name = device.name.as_deref().map(str::trim);
    match name.filter(|name| !name.is_empty()) {
        Some(name) => name.to_owned(),
        None => short_id(&device.id).to_owned(),
    }
}

/// The first eight characters: enough to tell the devices of a dataset apart, and short
/// enough to hear.
fn short_id(id: &str) -> &str {
    id.char_indices().nth(8).map_or(id, |(end, _)| &id[..end])
}

/// A moment as a frontend writes it; as it came where it is none.
fn moment(at: &str) -> Slot {
    match DateTime::parse_from_rfc3339(at) {
        Ok(at) => at.with_timezone(&Utc).into(),
        Err(_) => Slot::Message(words(at).into()),
    }
}

#[cfg(test)]
#[path = "sync_actions_tests.rs"]
mod tests;
