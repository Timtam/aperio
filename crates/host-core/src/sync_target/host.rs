//! What the user does with this device's sync target: look at one, choose it, join a
//! dataset or start one, switch its encryption, resume, let go.
//!
//! The surfaces say how they ask and what they refresh afterwards; everything that touches
//! the target, the keychain or the pointer is here, so the order of the steps is one order.

use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use plugin_core::manager::ProbeHostKeyError;
use plugin_core::PluginManager;
use serde_json::{Map, Value};
use sync_core::{
    derive_key, fresh_data_key, resolve_data_key, wrap_key, Compatibility, DeviceCursor,
    EncryptingAdapter, EncryptionParams, MetaJson, SyncAdapter, SyncError, SyncResult, KEY_LEN,
};
use sync_engine::{
    CompactionReport, EventLogWriter, RoundHold, SecretSlot, SecretStore, SyncOrchestrator,
};

use super::build::e2e_key;
use super::connect::described_server;
use super::{
    account_host_key_pin, build_selected, connect, disconnect, from_account, preview_adapter,
    select_account, selected_account_id, HostKeyPinInfo, LoadedPlugins, Refusal, SyncPlugins,
    SECRET_ACCOUNT_E2E,
};
use crate::account_local;
use crate::account_setup::place_digest;
use crate::accounts::{Account, AccountsRepo};
use crate::credential_sync::{
    downgrade_log_to_plaintext, e2e_enabled, emit_local_credentials, repeat_credentials_of,
    strip_credential_events, strip_credentials_from_snapshot, PREF_E2E_ENABLED,
};
use crate::db::SharedConn;
use crate::event_log::before_join::{KeptSecrets, OwnSecrets};
use crate::event_log::{DeviceSummary, OnboardingReport, OnboardingService, SyncPreview};
use crate::sftp_host_keys::UserPrefsHostKeyVerifier;
use crate::sound_assets;
use crate::sync_log::SyncLogRepo;
use crate::user_prefs::UserPrefsRepo;

type Done<T> = Result<T, Refusal>;
type Key = [u8; KEY_LEN];

/// The place this device last synced with, of which its cursor tells. For this device alone.
pub(crate) const PREF_PLACE: &str = "sync.place";

/// The host's parts the sync target is made of.
pub struct SyncHost<'a> {
    pub db: &'a SharedConn,
    pub secrets: &'a dyn SecretStore,
    pub plugins: &'a PluginManager,
    pub orchestrator: &'a SyncOrchestrator,
    pub onboarding: &'a OnboardingService,
    pub event_log: &'a EventLogWriter,
}

/// A target as the connect form describes it: an account kind and the values of its schema.
#[derive(Clone, Copy)]
pub struct Described<'a> {
    pub kind: &'a str,
    pub values: &'a Map<String, Value>,
}

/// What a switch of the encryption wrote anew at the target.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Rewritten {
    pub logs_rewritten: usize,
    pub snapshot_rewritten: bool,
}

/// The host key a server presents, beside what this device has confirmed (§19.5).
#[derive(Debug, PartialEq, Eq)]
pub struct HostKeyPreview {
    pub host_port: String,
    pub fingerprint: String,
    pub status: HostKeyPreviewStatus,
}

/// What the presented fingerprint means here.
#[derive(Debug, PartialEq, Eq)]
pub enum HostKeyPreviewStatus {
    New,
    Unchanged,
    Changed { stored: String },
}

/// Whether a key opens a dataset.
#[derive(Debug, PartialEq, Eq)]
enum Fits {
    Yes,
    No,
    /// The dataset holds nothing to try it on yet.
    Unknown,
}

impl SyncHost<'_> {
    fn prefs(&self) -> UserPrefsRepo<'_> {
        UserPrefsRepo::new(self.db)
    }

    fn pins(&self) -> UserPrefsHostKeyVerifier {
        UserPrefsHostKeyVerifier::new(self.db.clone())
    }

    fn loaded(&self) -> LoadedPlugins<'_> {
        LoadedPlugins(self.plugins)
    }

    /// The keychain, for what a join that fails is to take back.
    fn kept(&self) -> KeptSecrets<'_> {
        KeptSecrets {
            db: self.db,
            secrets: self.secrets,
        }
    }

    fn configured(&self) -> Done<Arc<dyn SyncAdapter>> {
        self.orchestrator
            .adapter_handle()
            .ok_or_else(|| Refusal::new("not_configured", "no sync adapter is configured"))
    }

    fn account(&self, id: &str) -> Done<Account> {
        let id = named(id, "account id")?;
        AccountsRepo::new(self.db)
            .get(id)
            .map_err(Refusal::internal)?
            .ok_or_else(|| Refusal::new("not_found", format!("no account {id}")))
    }

    /// The adapter of an account the device has. Whether a plugin serves it is asked first
    /// and answered with a code of its own: "install the plugin" is the wrong thing to say
    /// where an installed one dislikes the config.
    fn opened(&self, account: &Account) -> Done<Arc<dyn SyncAdapter>> {
        let kind = account.adapter_kind.as_str();
        if self.loaded().resolve(kind).is_none() {
            let message = format!("no loaded plugin serves `{kind}`");
            return Err(Refusal::new("plugin_missing", message));
        }
        let adapter = from_account(
            account,
            &self.prefs(),
            self.secrets,
            &self.pins(),
            &self.loaded(),
        )?;
        Ok(adapter)
    }

    /// The adapter of the target this device syncs through, without its encryption.
    fn selected_plain(&self) -> Done<Arc<dyn SyncAdapter>> {
        let id = selected_account_id(&self.prefs())
            .ok_or_else(|| Refusal::new("not_configured", "no sync adapter is configured"))?;
        self.opened(&self.account(&id)?)
    }

    fn described(&self, target: Described<'_>) -> Done<Arc<dyn SyncAdapter>> {
        let adapter = preview_adapter(&self.loaded(), &self.pins(), target.kind, target.values)?;
        Ok(adapter)
    }

    // ── choosing a target ──────────────────────────────────────────────────

    /// What is on the target an account reaches, before the user chooses it: nothing, or a
    /// dataset with its snapshot time, its devices and whether this version can read it, so
    /// the choice can ask before merging with it (Toni, 2026-11-30). Writes nothing, and
    /// refuses as [`Self::select`] would, also for want of what opens the dataset.
    pub async fn preview(&self, account_id: &str, passphrase: Option<&str>) -> Done<SyncPreview> {
        let plain = self.opened(&self.account(account_id)?)?;
        let seen = self.onboarding.preview(plain.as_ref()).await?;
        if let Some(meta) = locked(&plain, &seen).await? {
            self.key_for(&plain, &meta, filled(passphrase)).await?;
        }
        Ok(seen)
    }

    /// As [`Self::preview`], for a target nothing is written down of yet, and as
    /// [`Self::accept`] would refuse it.
    pub async fn preview_described(
        &self,
        target: Described<'_>,
        passphrase: Option<&str>,
    ) -> Done<SyncPreview> {
        let plain = self.described(target)?;
        let seen = self.onboarding.preview(plain.as_ref()).await?;
        if let Some(meta) = locked(&plain, &seen).await? {
            opened_by(filled(passphrase), &meta)?;
        }
        Ok(seen)
    }

    /// Sync through an account the device has. It takes no form, no host and no password:
    /// the row holds them, and it stays as it is.
    ///
    /// The refusals the user can do something about carry a code each:
    /// `host_key_not_trusted` (confirm the fingerprint, [`Self::host_key_of`]),
    /// `plugin_missing`, and `auth` (the credential is not in this device's keychain).
    /// `encryption_required` names an encrypted dataset this device never joined, and
    /// `encryption_key_mismatch` one that a key left over here does not open; `passphrase`
    /// answers both, and `decryption_failed` is a wrong one.
    ///
    /// Where no dataset is, one begins with what this device holds, encrypted where a
    /// `passphrase` is given; not where `joins` says that one was there and agreed to. One this
    /// device does not sync with so far is taken over as [`Self::accept`] does, and then what
    /// came is the answer: the rounds read its changes alone, and older ones are only in its
    /// snapshot. That goes for one it left and comes back to as well.
    ///
    /// Nothing is written down before the target answered and the version and the encryption
    /// fit, so a refusal leaves the device syncing where it did.
    pub async fn select(
        &self,
        account_id: &str,
        passphrase: Option<&str>,
        joins: bool,
    ) -> Done<Option<OnboardingReport>> {
        self.take_back().await?;
        let account = self.account(account_id)?;
        // Another target knows other sounds.
        sound_assets::reset_missing_cache();
        let plain = self.opened(&account)?;
        plain.test_connection().await?;
        let _hold = self.orchestrator.hold_rounds().await?;
        let meta = match joins {
            true => Some(sync_core::dataset_meta(plain.as_ref()).await?),
            false => plain.fetch_meta().await?,
        };
        // Before anything is written: a dataset of a newer Aperio is not for this one.
        if let Some(meta) = &meta {
            sync_core::ensure_compatible(meta, self.onboarding.app_version())?;
        }
        let place = self.place_of(&account);
        let synced = self.prefs().get(PREF_PLACE).map_err(Refusal::internal)?;
        let stays = synced.as_ref() == Some(&place);
        let (adapter, key, report) = match &meta {
            None => {
                let (adapter, key, report) = self.begun(plain, None, passphrase).await?;
                (adapter, key, Some(report))
            }
            Some(meta) => {
                let key = match meta.e2e_enabled {
                    true => Some(self.key_for(&plain, meta, filled(passphrase)).await?),
                    false => None,
                };
                let adapter = wrapped(plain, key);
                let report = match stays && self.onboarding.takes_part(meta) {
                    true => None,
                    false => Some(self.taken_in(adapter.as_ref(), None).await?),
                };
                (adapter, key, report)
            }
        };
        let named = || select_account(&self.prefs(), Some(&account.id)).map_err(Refusal::internal);
        self.goes_on(adapter, key, report.as_ref(), named).await?;
        let came = report.filter(|_| meta.is_some());
        if key.is_some() {
            match &came {
                Some(came) => self.tell_credentials_of(came),
                None if meta.is_none() => self.tell_credentials(),
                None => {}
            }
        }
        Ok(came)
    }

    /// The key of an encrypted dataset: the one this device holds, if it opens it, or that of
    /// `passphrase`.
    ///
    /// The keychain outlives the data folder: it belongs to the operating system. So a
    /// device whose data was wiped, or that synced somewhere else before, still holds a key,
    /// and nothing in `meta.json` says whose it is (its salt changes with every new
    /// passphrase). So it is tried here rather than at the next round, whose message about
    /// an unreadable record nobody would connect with it.
    ///
    /// The way out is the passphrase of THIS dataset.
    async fn key_for(
        &self,
        plain: &Arc<dyn SyncAdapter>,
        meta: &MetaJson,
        passphrase: Option<&str>,
    ) -> Done<Key> {
        if let Some(held) = e2e_key(self.secrets) {
            if fits(plain, held).await? != Fits::No {
                return Ok(held);
            }
            if passphrase.is_none() {
                let message = "this device holds an encryption key from an earlier setup, and \
                               it does not open this dataset";
                return Err(Refusal::new("encryption_key_mismatch", message));
            }
        }
        let key = opened_by(passphrase, meta)?;
        if fits(plain, key).await? == Fits::No {
            let message = "that passphrase does not open this dataset";
            return Err(Refusal::new("decryption_failed", message));
        }
        Ok(key)
    }

    /// Which dataset the chosen account names, in no words: its settings but how it signs
    /// in. `None` where nothing is chosen, or the account is gone.
    pub fn place(&self) -> Option<String> {
        let account = self.account(&selected_account_id(&self.prefs())?).ok()?;
        Some(self.place_of(&account))
    }

    fn place_of(&self, account: &Account) -> String {
        let served = self.loaded().resolve(account.adapter_kind.as_str());
        let schema = served.map(|(_, schema)| schema);
        let fields = schema.iter().flat_map(|schema| &schema.fields);
        let here = fields.filter(|field| field.device_local && !field.is_secret());
        let here: Vec<_> = here.map(|field| field.key.clone()).collect();
        let settings = serde_json::from_str(&account.config_json).ok();
        let mut settings: Map<String, Value> = settings.unwrap_or_default();
        settings.extend(account_local::load(&self.prefs(), &account.id, &here));
        let settings = Value::Object(settings).to_string();
        let digest = place_digest(schema.as_ref(), &settings);
        format!("{} {digest}", account.id)
    }

    /// What this device has read so far it read at the place it syncs with now.
    fn keep_place(&self) -> Done<()> {
        let Some(place) = self.place() else {
            return Ok(());
        };
        let kept = self.prefs().set(PREF_PLACE, &place);
        kept.map_err(Refusal::internal)
    }

    /// Open what this device syncs through again, for the credentials its account has now:
    /// the adapter goes on with those it was opened with. Refused while a round runs, which
    /// would go on with the old one, or while the encryption is switched. Where it does not
    /// open, what was open stays.
    pub fn open_anew(&self) -> Done<()> {
        let _hold = self.orchestrator.hold_rounds_now()?;
        let accounts = AccountsRepo::new(self.db);
        let (prefs, pins, loaded) = (self.prefs(), self.pins(), self.loaded());
        let adapter = build_selected(&prefs, &accounts, self.secrets, &pins, &loaded)?;
        self.go_on_with(adapter);
        Ok(())
    }

    /// Stop syncing here and let go of the target. A sync-only account goes with its
    /// credentials; the built-in store (with its folder) and an account that also holds
    /// calendars stay ([`disconnect`]). The dataset's key stays: it is not the target's.
    /// Refused while a join runs, whose end says where this device syncs.
    pub fn disconnect(&self) -> Done<()> {
        let joins = !self.onboarding.stands();
        let hold = joins.then(|| self.orchestrator.hold_rounds_now());
        let _hold = hold.transpose()?;
        sound_assets::reset_missing_cache();
        // The pointer first: what still runs looks at it ([`Self::go_on_with`]).
        let accounts = AccountsRepo::new(self.db);
        let secrets = OwnSecrets(self.secrets);
        let let_go = disconnect(&self.prefs(), &accounts, &secrets, &self.loaded());
        self.orchestrator.deconfigure();
        Ok(let_go?)
    }

    // ── joining and starting a dataset (§19.11) ────────────────────────────

    /// Take over the dataset on a target: pull it, apply it, register this device in it, and
    /// only then write down the account row and the pointer at it, so a join that fails
    /// leaves the device as it was, and one that worked looks like a target set up in the
    /// settings.
    pub async fn accept(
        &self,
        target: Described<'_>,
        device_name: Option<&str>,
        passphrase: Option<&str>,
    ) -> Done<OnboardingReport> {
        self.take_back().await?;
        let plain = self.described(target)?;
        plain.test_connection().await?;
        let _hold = self.orchestrator.hold_rounds().await?;
        // The key first: the applier needs what it reads decrypted.
        let key = match plain.fetch_meta().await? {
            Some(meta) if meta.e2e_enabled => Some(opened_by(filled(passphrase), &meta)?),
            _ => None,
        };
        let adapter = wrapped(plain, key);
        let report = self.taken_in(adapter.as_ref(), filled(device_name)).await?;
        let named = || self.connected(target);
        self.goes_on(adapter, key, Some(&report), named).await?;
        if key.is_some() {
            self.tell_credentials_of(&report);
        }
        Ok(report)
    }

    /// Takes in the dataset `adapter` reaches.
    async fn taken_in(
        &self,
        adapter: &dyn SyncAdapter,
        device_name: Option<&str>,
    ) -> Done<OnboardingReport> {
        let came = self.onboarding.accept_remote(adapter, device_name).await;
        self.or_with_nobody(came)
    }

    /// Where what failed cannot be taken back either, this device syncs with nobody until it can,
    /// at its next start or join.
    fn or_with_nobody(&self, done: SyncResult<OnboardingReport>) -> Done<OnboardingReport> {
        if done.is_err() && !self.onboarding.stands() {
            self.orchestrator.deconfigure();
        }
        Ok(done?)
    }

    /// Syncs with the dataset `adapter` reaches from now on: `named` writes down which account
    /// that is, and the rest of it is written down here. Where that fails, a dataset that came or
    /// began, of which `report` is, is taken back here, and this device goes on as before.
    async fn goes_on(
        &self,
        adapter: Arc<dyn SyncAdapter>,
        key: Option<Key>,
        report: Option<&OnboardingReport>,
        named: impl FnOnce() -> Done<()>,
    ) -> Done<()> {
        let done = async {
            // The flag is never up beside a plain adapter: it is what lets credentials into
            // the log (`credential_sync`).
            if key.is_none() {
                let prefs = self.prefs();
                prefs.delete(PREF_E2E_ENABLED).map_err(Refusal::internal)?;
            }
            self.orchestrator.configure(adapter);
            if let Some(key) = &key {
                self.keep_key(key)?;
            }
            named()?;
            self.keep_place()?;
            if key.is_some() {
                self.flag_encrypted()?;
            }
            match report {
                Some(report) => Ok(self.onboarding.joined(report).await?),
                None => Ok(()),
            }
        };
        let done: Done<()> = done.await;
        if done.is_err() && report.is_some() {
            self.orchestrator.deconfigure();
            self.as_before().await?;
        }
        done
    }

    /// Where a join failed earlier and could not be taken back, it is now, or nothing new
    /// begins: its account and its secrets may still be here.
    async fn take_back(&self) -> Done<()> {
        if self.onboarding.stands() {
            return Ok(());
        }
        let _hold = self.orchestrator.hold_rounds().await?;
        self.as_before().await
    }

    /// Takes back what a join left. This device then syncs where it did before.
    async fn as_before(&self) -> Done<()> {
        if !self.onboarding.give_up().await? {
            return Ok(());
        }
        let accounts = AccountsRepo::new(self.db);
        let (prefs, pins, loaded) = (self.prefs(), self.pins(), self.loaded());
        if let Ok(before) = build_selected(&prefs, &accounts, self.secrets, &pins, &loaded) {
            self.orchestrator.configure(before);
        }
        Ok(())
    }

    /// Start a dataset on a target with what this device holds, encrypted where a passphrase
    /// is given. For an empty target: one that holds a dataset loses it
    /// ([`OnboardingService::adopt_local`]).
    pub async fn adopt(
        &self,
        target: Described<'_>,
        device_name: Option<&str>,
        passphrase: Option<&str>,
    ) -> Done<OnboardingReport> {
        self.take_back().await?;
        let plain = self.described(target)?;
        let _hold = self.orchestrator.hold_rounds().await?;
        let (adapter, key, report) = self.begun(plain, device_name, passphrase).await?;
        let named = || self.connected(target);
        self.goes_on(adapter, key, Some(&report), named).await?;
        if key.is_some() {
            self.tell_credentials();
        }
        Ok(report)
    }

    /// A dataset with what this device holds, and how to reach it from now on.
    async fn begun(
        &self,
        plain: Arc<dyn SyncAdapter>,
        device_name: Option<&str>,
        passphrase: Option<&str>,
    ) -> Done<(Arc<dyn SyncAdapter>, Option<Key>, OnboardingReport)> {
        let (key, params) = filled(passphrase).map(minted).transpose()?.unzip();
        let adapter = wrapped(plain, key);
        let begun = self
            .onboarding
            .adopt_local(adapter.as_ref(), filled(device_name), params);
        let report = self.or_with_nobody(begun.await)?;
        Ok((adapter, key, report))
    }

    /// The account row, its credentials and the pointer at it.
    fn connected(&self, target: Described<'_>) -> Done<()> {
        let accounts = AccountsRepo::new(self.db);
        let (prefs, loaded) = (self.prefs(), self.loaded());
        let Described { kind, values } = target;
        connect(&prefs, &accounts, &self.kept(), &loaded, kind, values)?;
        Ok(())
    }

    // ── encryption (§19.7) ─────────────────────────────────────────────────

    /// Give the dataset another passphrase. Its data key stays and is only wrapped anew, so
    /// nothing is encrypted again and the devices that hold it go on; a dataset from before
    /// the wrapped key gets one. Writing `meta.json` is the one committing step.
    pub async fn change_passphrase(&self, old: &str, new: &str) -> Done<()> {
        let new = named(new, "new passphrase")?;
        let old = named(old, "current passphrase")?;
        // A round writes the whole `meta.json` back that it read, the old wrap with it.
        let _hold = self.orchestrator.hold_rounds().await?;
        let adapter = self.configured()?;
        let mut meta = encrypted_meta(&adapter, "nothing to rotate").await?;
        let mut params = params_of(&meta)?.clone();
        let key = resolve_data_key(old, &params)?;
        // It is here already, unless the keychain was damaged.
        self.keep_key(&key)?;
        params.rotate_salt();
        params.wrapped_data_key = None;
        let wrap = wrap_key(&derive_key(new, &params)?, &key)?;
        params.wrapped_data_key = Some(wrap);
        meta.e2e_params = Some(params);
        adapter.push_meta(&meta).await?;
        Ok(())
    }

    /// Encrypt the dataset this device syncs through.
    ///
    /// Every log and the snapshot are written over with their encrypted form, and
    /// `meta.json` last: until then the dataset is a plain one. An end before that leaves it
    /// half encrypted and still called plain, which the next round here repairs. The other
    /// devices join with the passphrase afterwards ([`Self::adopt_encryption`]).
    pub async fn enable_encryption(&self, passphrase: &str) -> Done<Rewritten> {
        let passphrase = named(passphrase, "passphrase")?;
        // No round beside this. One that began with the plain adapter would write the
        // secrets the flag lets into the log readable, leave a plain log behind, or put its
        // plain `meta.json` back.
        let _hold = self.orchestrator.hold_rounds().await?;
        let plain = self.configured()?;
        let taken = || Refusal::new("conflict", "dataset is already encrypted");
        if e2e_enabled(self.db) {
            return Err(taken());
        }
        let mut meta = sync_core::dataset_meta(plain.as_ref()).await?;
        // Another device was first: its passphrase counts, not a new key.
        if meta.e2e_enabled {
            return Err(taken());
        }
        let (key, params) = minted(passphrase)?;
        let encrypting = wrapped(Arc::clone(&plain), Some(key));
        let mut done = Rewritten::default();
        for log in plain.fetch_new_logs(&DeviceCursor::epoch()).await? {
            encrypting.push_log(&log).await?;
            done.logs_rewritten += 1;
        }
        if let Some(snapshot) = plain.fetch_snapshot().await? {
            encrypting.push_snapshot(&snapshot).await?;
            done.snapshot_rewritten = true;
        }
        // The flag and the adapter BEFORE `meta.json`: where Aperio ends in between, this
        // device goes on encrypting what it has encrypted, instead of asking for a passphrase
        // the user has just set.
        self.keep_key(&key)?;
        self.flag_encrypted()?;
        self.go_on_with(encrypting);
        meta.e2e_enabled = true;
        meta.e2e_params = Some(params);
        if let Err(err) = plain.push_meta(&meta).await {
            // Or this device would encrypt into a dataset that stayed plain.
            let _ = self.prefs().delete(PREF_E2E_ENABLED);
            self.go_on_with(plain);
            return Err(err.into());
        }
        self.tell_credentials();
        Ok(done)
    }

    /// Take the encryption off the dataset this device syncs through: every log and the
    /// snapshot are written over in plain text, and `meta.json` last. The other devices have
    /// to join anew; they would go on decrypting.
    ///
    /// The accounts' secrets do not go into the plain dataset: their events and the
    /// snapshot's block are taken out, and they stay in this device's keychain. Sounds that
    /// are only at the target stay encrypted there.
    ///
    /// Until everything is written over, this device encrypts: where that fails it can be
    /// done again. Where only `meta.json` did not go through, it no longer does, and a second
    /// try that fails leaves it at that: the flag is never up beside a plain adapter.
    pub async fn disable_encryption(&self, passphrase: &str) -> Done<Rewritten> {
        let passphrase = named(passphrase, "current passphrase")?;
        let hold = self.orchestrator.hold_rounds().await?;
        let encrypting = self.configured()?;
        let mut meta = encrypted_meta(&encrypting, "nothing to disable").await?;
        let key = resolve_data_key(passphrase, params_of(&meta)?)?;
        let encrypted = e2e_enabled(self.db);
        // The flag first. No credential is written into the log any more, and the adapter
        // opened below comes unwrapped.
        let _ = self.prefs().delete(PREF_E2E_ENABLED);
        let rewritten = self.decrypt_dataset(&hold, &encrypting, &key).await;
        let (plain, done) = rewritten.or_else(|err| match encrypted {
            true => self.flag_encrypted().and(Err(err)),
            false => Err(err),
        })?;
        // Nothing encrypts here any more, whether or not `meta.json` still says so: where it
        // does, the next round asks for the passphrase again.
        self.go_on_with(Arc::clone(&plain));
        meta.e2e_enabled = false;
        meta.e2e_params = None;
        plain.push_meta(&meta).await?;
        self.forget_key();
        Ok(done)
    }

    /// Write every log and the snapshot over in plain text, for [`Self::disable_encryption`].
    async fn decrypt_dataset(
        &self,
        hold: &RoundHold<'_>,
        encrypting: &Arc<dyn SyncAdapter>,
        key: &Key,
    ) -> Done<(Arc<dyn SyncAdapter>, Rewritten)> {
        // What still waits here goes out through the encrypting adapter, and is then
        // stripped with the rest, instead of going out plain after the swap.
        self.orchestrator.flush_before_e2e_downgrade(hold).await?;
        let plain = self.selected_plain()?;
        let mut done = Rewritten::default();
        // Read raw and decrypted here, tolerating a plain one: a run that broke off half-way
        // can be done again, which a strict read would refuse at the first log it finished.
        for raw in plain.fetch_new_logs(&DeviceCursor::epoch()).await? {
            let log = strip_credential_events(&downgrade_log_to_plaintext(key, raw))?;
            plain.push_log(&log).await?;
            done.logs_rewritten += 1;
        }
        if let Some(mut snapshot) = encrypting.fetch_snapshot().await? {
            strip_credentials_from_snapshot(&mut snapshot);
            plain.push_snapshot(&snapshot).await?;
            done.snapshot_rewritten = true;
        }
        Ok((plain, done))
    }

    /// Go along with an encryption another device switched on: the passphrase gives the key,
    /// and this device encrypts from now on. Nothing at the target changes.
    pub async fn adopt_encryption(&self, passphrase: &str) -> Done<()> {
        let passphrase = named(passphrase, "passphrase")?;
        let _hold = self.orchestrator.hold_rounds().await?;
        // Opened anew: the configured one may encrypt already, and twice reads nobody.
        let plain = self.selected_plain()?;
        let meta = encrypted_meta(&plain, "nothing to adopt").await?;
        let key = resolve_data_key(passphrase, params_of(&meta)?)?;
        self.keep_key(&key)?;
        self.flag_encrypted()?;
        self.go_on_with(wrapped(plain, Some(key)));
        self.tell_credentials();
        Ok(())
    }

    /// The chosen target, opened or wrapped another way from now on. One the user let go of
    /// meanwhile stays gone; what is being written there is still finished. With part of another
    /// dataset over its own rows, this device syncs with nobody.
    fn go_on_with(&self, adapter: Arc<dyn SyncAdapter>) {
        if selected_account_id(&self.prefs()).is_some() && self.onboarding.stands() {
            self.orchestrator.configure(adapter);
        }
    }

    fn keep_key(&self, key: &Key) -> Done<()> {
        self.kept()
            .store(
                SECRET_ACCOUNT_E2E,
                SecretSlot::SyncEncryptionKey,
                &BASE64.encode(key),
            )
            .map_err(|err| Refusal::internal(format!("store the sync key: {err}")))
    }

    fn forget_key(&self) {
        let slot = SecretSlot::SyncEncryptionKey;
        let _ = OwnSecrets(self.secrets).delete(SECRET_ACCOUNT_E2E, slot);
    }

    fn flag_encrypted(&self) -> Done<()> {
        self.prefs()
            .set(PREF_E2E_ENABLED, "true")
            .map_err(Refusal::internal)
    }

    /// The secrets from before the encryption never went into the log; they do now, so the
    /// other devices need not ask for them.
    fn tell_credentials(&self) {
        emit_local_credentials(self.event_log, self.db, self.plugins, self.secrets);
    }

    /// The credentials of the accounts a dataset got with this device. It has those of the
    /// others.
    fn tell_credentials_of(&self, came: &OnboardingReport) {
        let (log, told) = (self.event_log, &came.accounts_told);
        repeat_credentials_of(told, log, self.db, self.plugins, self.secrets);
    }

    // ── the dataset ────────────────────────────────────────────────────────

    /// Bring a device that was away too long up to date again (§19.10): the snapshot, then
    /// what came after it. The rounds go on normally afterwards.
    pub async fn resume(&self) -> Done<OnboardingReport> {
        let hold = self.orchestrator.hold_rounds().await?;
        let adapter = self.configured()?;
        let report = self.onboarding.resume_from_stale(adapter.as_ref()).await?;
        drop(hold);
        self.orchestrator.clear_stale_device();
        Ok(report)
    }

    /// Compact the dataset now (§19.10), as a round does at its thresholds. How it ended is
    /// a line of the log either way.
    pub async fn compact(&self) -> Done<CompactionReport> {
        // The adapter there is once the wait is over: one from before an encryption that was
        // switched on meanwhile would write the snapshot, with every secret, readable.
        let _hold = self.orchestrator.hold_rounds().await?;
        let adapter = self.configured()?;
        let started = std::time::Instant::now();
        let compactor = self.orchestrator.compactor();
        let result = compactor.compact_now(adapter.as_ref()).await;
        SyncLogRepo::new(self.db).compaction(&result, started.elapsed());
        Ok(result?)
    }

    /// The devices registered on the dataset, read from it now.
    pub async fn devices(&self) -> Done<Vec<DeviceSummary>> {
        let adapter = self.configured()?;
        Ok(self.onboarding.list_devices(adapter.as_ref()).await?)
    }

    /// Drop a device's entry. No revocation: it only says that the device no longer takes
    /// part, so the compactor need not wait for it. A device that still runs registers
    /// itself again at its next round, and this one would at once, so it is refused.
    pub async fn forget_device(&self, device_id: &str) -> Done<()> {
        let device_id = named(device_id, "device id")?;
        // It writes the whole `meta.json` over: beside a change of the encryption one of the
        // two would be lost, and with it the key of the dataset.
        let _hold = self.orchestrator.hold_rounds().await?;
        let adapter = self.configured()?;
        let forgotten = self.onboarding.forget_device(adapter.as_ref(), device_id);
        Ok(forgotten.await?)
    }

    // ── host keys (§19.5) ──────────────────────────────────────────────────

    /// The host key the server of an account presents, asked before it is trusted.
    /// [`Self::select`] refuses one that was never confirmed, the ordinary state of an SFTP
    /// account: adding it does not ask.
    pub async fn host_key_of(&self, account_id: &str) -> Done<HostKeyPreview> {
        let account = self.account(account_id)?;
        let server = self.pin_of(&account).map(|info| (info.host, info.port));
        self.presented(account.adapter_kind.as_str(), server).await
    }

    /// As [`Self::host_key_of`], for a target nothing is written down of yet.
    pub async fn host_key_described(&self, target: Described<'_>) -> Done<HostKeyPreview> {
        let server = described_server(&self.loaded(), target.kind, target.values)?;
        self.presented(target.kind, server).await
    }

    /// What this device has confirmed about an account's server, without asking it: that is
    /// when revoking matters most. `None` for an account that is gone or whose protocol pins
    /// nothing.
    pub fn host_key_pin_of(&self, account_id: &str) -> Done<Option<HostKeyPinInfo>> {
        let account = AccountsRepo::new(self.db)
            .get(account_id.trim())
            .map_err(Refusal::internal)?;
        Ok(account.and_then(|account| self.pin_of(&account)))
    }

    fn pin_of(&self, account: &Account) -> Option<HostKeyPinInfo> {
        account_host_key_pin(account, &self.prefs(), &self.pins(), &self.loaded())
    }

    /// Trust a fingerprint the user confirmed, the first one or a changed one.
    pub fn trust_host_key(&self, host_port: &str, fingerprint: &str) -> Done<()> {
        let host_port = named(host_port, "server")?;
        let fingerprint = named(fingerprint, "fingerprint")?;
        self.pins().record(host_port, fingerprint);
        Ok(())
    }

    /// Trust a server's key no longer; the next connect asks as for a new one.
    pub fn forget_host_key(&self, host_port: &str) -> Done<()> {
        self.pins().forget(named(host_port, "server")?);
        Ok(())
    }

    /// Ask `server`, its host and its port, for its key. Which fields hold them says the
    /// schema of the adapter behind `kind`; none where its protocol pins no key.
    async fn presented(
        &self,
        kind: &str,
        server: Option<(String, String)>,
    ) -> Done<HostKeyPreview> {
        #[derive(serde::Deserialize)]
        struct Presented {
            fingerprint: String,
        }
        let (plugin_id, schema) = self.loaded().resolve(kind).ok_or_else(|| {
            let message = format!("no loaded plugin serves `{kind}`");
            Refusal::new("plugin_missing", message)
        })?;
        let (Some(pin), Some((host, port))) = (schema.host_key_pin, server) else {
            return Err(Refusal::invalid("this protocol does not pin host keys"));
        };
        let number = port.parse::<u16>().ok().filter(|port| *port != 0);
        let (false, Some(number)) = (host.is_empty(), number) else {
            return Err(Refusal::invalid("nothing says which server to ask"));
        };
        let host_port = format!("{host}:{port}");
        let args = Map::from_iter([
            (pin.host_field, Value::from(host)),
            (pin.port_field, Value::from(number)),
        ]);
        let args = Value::Object(args).to_string();
        let asked = self.plugins.probe_host_key(&plugin_id, &args);
        let answer = asked.await.map_err(|err| match err {
            ProbeHostKeyError::PluginMissing(id) => {
                Refusal::new("plugin_missing", format!("plugin {id} is not loaded"))
            }
            ProbeHostKeyError::Unsupported(id) => {
                let message = format!("plugin {id} doesn't support host-key probing");
                Refusal::new("unsupported", message)
            }
            // Mostly a server that does not answer; the plugin's words say which.
            ProbeHostKeyError::Plugin(message) => Refusal::new("network", message),
        })?;
        let Presented { fingerprint } = serde_json::from_slice(&answer).map_err(|err| {
            let message = format!("plugin {plugin_id} answered the host-key probe with: {err}");
            Refusal::new("protocol", message)
        })?;
        self.compared(host_port, fingerprint)
    }

    /// `try_peek`, not `peek`: a pin that cannot be read must not pass for none. The user
    /// would get the harmless first-use question for a key that CHANGED, and confirming it
    /// would write over the pin.
    fn compared(&self, host_port: String, fingerprint: String) -> Done<HostKeyPreview> {
        let stored = self.pins().try_peek(&host_port).map_err(|err| {
            Refusal::internal(format!("read the pinned host key for {host_port}: {err}"))
        })?;
        let status = match stored {
            None => HostKeyPreviewStatus::New,
            Some(stored) if stored == fingerprint => HostKeyPreviewStatus::Unchanged,
            Some(stored) => HostKeyPreviewStatus::Changed { stored },
        };
        Ok(HostKeyPreview {
            host_port,
            fingerprint,
            status,
        })
    }
}

/// `text` without the blanks around it, refused where nothing is left.
fn named<'t>(text: &'t str, what: &str) -> Done<&'t str> {
    filled(Some(text)).ok_or_else(|| Refusal::invalid(format!("{what} must not be empty")))
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

fn wrapped(plain: Arc<dyn SyncAdapter>, key: Option<Key>) -> Arc<dyn SyncAdapter> {
    match key {
        Some(key) => Arc::new(EncryptingAdapter::new(plain, key)),
        None => plain,
    }
}

/// A new data key, and what `meta.json` says of it: wrapped with the passphrase's.
fn minted(passphrase: &str) -> Done<(Key, EncryptionParams)> {
    let mut params = EncryptionParams::fresh();
    let key = fresh_data_key();
    let wrap = wrap_key(&derive_key(passphrase, &params)?, &key)?;
    params.wrapped_data_key = Some(wrap);
    Ok((key, params))
}

fn params_of(meta: &MetaJson) -> Done<&EncryptionParams> {
    meta.e2e_params
        .as_ref()
        .ok_or_else(|| Refusal::new("protocol", "meta.json says e2e but carries no params"))
}

/// The `meta.json` of a dataset that was `seen` and is encrypted, unless it is not for this
/// version anyway.
async fn locked(plain: &Arc<dyn SyncAdapter>, seen: &SyncPreview) -> Done<Option<MetaJson>> {
    let SyncPreview::Existing {
        e2e_enabled: true,
        compatibility,
        ..
    } = seen
    else {
        return Ok(None);
    };
    if matches!(compatibility, Compatibility::AppTooOld { .. }) {
        return Ok(None);
    }
    Ok(plain.fetch_meta().await?.filter(|meta| meta.e2e_enabled))
}

/// The data key `passphrase` opens.
fn opened_by(passphrase: Option<&str>, meta: &MetaJson) -> Done<Key> {
    let passphrase = passphrase.ok_or_else(|| {
        let message = "this dataset is encrypted; a passphrase is required";
        Refusal::new("encryption_required", message)
    })?;
    Ok(resolve_data_key(passphrase, params_of(meta)?)?)
}

/// The `meta.json` of an encrypted dataset; for a plain one there is `nothing` to do.
async fn encrypted_meta(adapter: &Arc<dyn SyncAdapter>, nothing: &str) -> Done<MetaJson> {
    let meta = sync_core::dataset_meta(adapter.as_ref()).await?;
    if !meta.e2e_enabled {
        let message = format!("dataset is not encrypted; {nothing}");
        return Err(Refusal::new("not_configured", message));
    }
    Ok(meta)
}

/// Tries `key` on what the dataset holds. A wrong one does not yield rubbish, it fails to
/// open the object; a young dataset has no snapshot, but its logs are encrypted too.
async fn fits(plain: &Arc<dyn SyncAdapter>, key: Key) -> Done<Fits> {
    let probe = EncryptingAdapter::new(Arc::clone(plain), key);
    let read = async {
        if probe.fetch_snapshot().await?.is_some() {
            return Ok(Fits::Yes);
        }
        let logs = probe.fetch_new_logs(&DeviceCursor::epoch()).await?;
        Ok(if logs.is_empty() {
            Fits::Unknown
        } else {
            Fits::Yes
        })
    };
    match read.await {
        Err(SyncError::DecryptionFailed(_)) => Ok(Fits::No),
        read => Ok(read?),
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
