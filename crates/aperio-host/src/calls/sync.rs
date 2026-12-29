//! The sync between your devices: where it goes, its rounds, its encryption,
//! the devices that take part, and what two of them changed at once.

use cal_core::message::{key, Message};
use host_core::account_form::FormValues;
use host_core::cache::SyncScope;
use host_core::conflicts::{ConflictKind, ConflictsRepo, ResolutionChoice};
use host_core::db::SharedConn;
use host_core::device_names::{local_device_name, set_local_device_name};
use host_core::event_log::{DeviceSummary, OnboardingReport, SyncPreview};
use host_core::pending_words::ConflictCard;
use host_core::sync_log::{SyncLogEntry, SyncLogRepo, SyncTrigger, MAX_LOG_ROWS};
use host_core::sync_standing::SyncStanding;
use host_core::sync_target::{
    self, Described, HostKeyPinInfo, HostKeyPreview, Rewritten, SyncTargetSummary,
};
use host_core::user_prefs::UserPrefsRepo;
use sync_engine::whitelist::is_synced_key;
use sync_engine::{CompactionReport, SyncRoundReport};

use crate::call::host_calls;
use crate::{Host, HostError, HostEvent, HostResult};

/// The port of SSH, where a server names no other.
const SSH_PORT: u16 = 22;

host_calls! { SyncCalls, host;
    /// How the sync stands and how its last rounds ended. Starts none.
    Read get_sync_status() -> SyncStanding = Ok::<_, HostError>(host.sync_standing());
    /// What this device syncs through; `null` where it does not.
    Read get_sync_adapter_summary() -> Option<SyncTargetSummary> =
        Ok::<_, HostError>(host.sync_summary());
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
    Slow compact_now() -> CompactionReport = host.compact().await;
    /// The last rounds, the newest first.
    Read list_sync_log_entries(limit: Option<u32>) -> Vec<SyncLogEntry> =
        SyncLogRepo::new(&host.db.shared())
            .list(limit.unwrap_or(MAX_LOG_ROWS).min(MAX_LOG_ROWS))
            .map_err(HostError::internal);
    Short clear_sync_log() -> () =
        SyncLogRepo::new(&host.db.shared()).clear().map_err(HostError::internal);

    /// What is at a place described by its form, before it is chosen. Refused
    /// with `host_key_not_trusted` for a server not confirmed on this device.
    Slow preview_sync_target_values(kind: String, values: FormValues) -> SyncPreview =
        host.sync_target(&host.db.shared())
            .preview_described(Described { kind: &kind, values: &values.0 })
            .await;
    /// Join the dataset at that place, with its passphrase where it has one.
    Slow accept_remote_dataset_values(
        kind: String,
        values: FormValues,
        device_name: Option<String>,
        passphrase: Option<String>,
    ) -> OnboardingReport =
        host.join(&kind, &values, device_name.as_deref(), passphrase.as_deref()).await;
    /// Start a dataset at that place with what is on this device, encrypted
    /// where a passphrase is given.
    Slow adopt_local_dataset_values(
        kind: String,
        values: FormValues,
        device_name: Option<String>,
        passphrase: Option<String>,
    ) -> OnboardingReport =
        host.start_dataset(&kind, &values, device_name.as_deref(), passphrase.as_deref()).await;
    /// What is at the place an account you have reaches. Writes nothing.
    Slow preview_sync_account(account_id: String) -> SyncPreview =
        host.sync_target(&host.db.shared()).preview(&account_id).await;
    /// Sync through an account you have. `passphrase` answers
    /// `encryption_key_mismatch`.
    Slow select_sync_account(account_id: String, passphrase: Option<String>) -> () =
        host.select_target(&account_id, passphrase.as_deref()).await;
    /// Stop syncing on this device. An account that was only for that goes.
    Short disconnect_sync() -> () = host.disconnect();
    /// Bring a device up to date that was away for too long.
    Slow resume_stale_device() -> OnboardingReport = host.resume().await;

    /// Encrypt the dataset. The other devices ask for the passphrase at their
    /// next round.
    Slow enable_sync_encryption(new_passphrase: String) -> Rewritten =
        host.sync_target(&host.db.shared()).enable_encryption(&new_passphrase).await;
    /// Take the encryption away. The other devices have to join anew.
    Slow disable_sync_encryption(current_passphrase: String) -> Rewritten =
        host.sync_target(&host.db.shared()).disable_encryption(&current_passphrase).await;
    Slow change_sync_passphrase(old_passphrase: String, new_passphrase: String) -> () =
        host.sync_target(&host.db.shared())
            .change_passphrase(&old_passphrase, &new_passphrase)
            .await;
    /// Go along with an encryption another device switched on. A round follows by itself.
    Slow adopt_remote_encryption(passphrase: String) -> () =
        host.go_along(&passphrase).await;

    /// The fingerprint a server shows, beside the one confirmed here. Confirms
    /// nothing.
    Slow preview_sftp_host_key(host_name: String, port: Option<u16>) -> HostKeyPreview =
        host.sync_target(&host.db.shared())
            .host_key(&host_name, port.unwrap_or(SSH_PORT))
            .await;
    /// The same for the server of an account.
    Slow preview_sync_account_host_key(account_id: String) -> HostKeyPreview =
        host.sync_target(&host.db.shared()).host_key_of(&account_id).await;
    /// What was confirmed for the server of an account. `null` for one that is
    /// gone or has no such server; a `host_port` of `null` where its settings do
    /// not say which.
    Short sync_account_host_key_pin(account_id: String) -> Option<HostKeyPinInfo> =
        host.sync_target(&host.db.shared()).host_key_pin_of(&account_id);
    /// Confirm the fingerprint of a server. Only ever because somebody said so.
    Short trust_sftp_host_key(host_port: String, fingerprint: String) -> () =
        host.sync_target(&host.db.shared()).trust_host_key(&host_port, &fingerprint);
    Short forget_sftp_host_key(host_port: String) -> () =
        host.sync_target(&host.db.shared()).forget_host_key(&host_port);

    /// What this device is called on the others; `null` where it has no name.
    Short sync_device_name() -> Option<String> =
        Ok::<_, HostError>(local_device_name(&UserPrefsRepo::new(&host.db.shared())));
    /// Call this device something else, or nothing. The others hear of it with
    /// the next round.
    Short set_sync_device_name(name: String) -> () =
        set_local_device_name(&UserPrefsRepo::new(&host.db.shared()), &name)
            .map_err(HostError::internal);
    /// The devices that take part, as the dataset has them now.
    Lookup list_sync_devices() -> Vec<DeviceSummary> =
        host.sync_target(&host.db.shared()).devices().await;
    /// Take a device off that list. It locks nobody out: one that still runs is
    /// back with its next round.
    Slow forget_sync_device(device_id: String) -> () =
        host.sync_target(&host.db.shared()).forget_device(&device_id).await;

    /// What two devices changed at once and is to be decided, by item. `device` is the
    /// zone of the device, by whose clock its days are named.
    Read sync_conflicts(device: Option<String>) -> Vec<ConflictCard> =
        host.conflict_cards(device.as_deref());
    /// Decide conflicts, all of them the same way, and say so.
    Write resolve_sync_conflicts(ids: Vec<i64>, choice: ResolutionChoice) -> Message =
        host.resolve_conflicts(&ids, choice);
}

impl Host {
    fn sync_summary(&self) -> Option<SyncTargetSummary> {
        let shared = self.db.shared();
        sync_target::summary(
            &UserPrefsRepo::new(&shared),
            &host_core::accounts::AccountsRepo::new(&shared),
        )
    }

    async fn compact(&self) -> HostResult<CompactionReport> {
        let result = self.sync_target(&self.db.shared()).compact().await;
        // Also one that failed stands in the log.
        self.teller.tell(HostEvent::SyncLog);
        Ok(result?)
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

    async fn join(
        &self,
        kind: &str,
        values: &FormValues,
        device_name: Option<&str>,
        passphrase: Option<&str>,
    ) -> HostResult<OnboardingReport> {
        let shared = self.db.shared();
        let target = Described {
            kind,
            values: &values.0,
        };
        let joined = self
            .sync_target(&shared)
            .accept(target, device_name, passphrase)
            .await?;
        self.rounds.another_target();
        self.dataset_came();
        Ok(joined)
    }

    async fn start_dataset(
        &self,
        kind: &str,
        values: &FormValues,
        device_name: Option<&str>,
        passphrase: Option<&str>,
    ) -> HostResult<OnboardingReport> {
        let shared = self.db.shared();
        let target = Described {
            kind,
            values: &values.0,
        };
        let started = self
            .sync_target(&shared)
            .adopt(target, device_name, passphrase)
            .await?;
        self.rounds.another_target();
        Ok(started)
    }

    async fn select_target(&self, account_id: &str, passphrase: Option<&str>) -> HostResult<()> {
        let shared = self.db.shared();
        self.sync_target(&shared)
            .select(account_id, passphrase)
            .await?;
        self.rounds.another_target();
        Ok(())
    }

    async fn go_along(&self, passphrase: &str) -> HostResult<()> {
        let shared = self.db.shared();
        self.sync_target(&shared)
            .adopt_encryption(passphrase)
            .await?;
        self.rounds.another_target();
        self.tell_sync();
        Ok(())
    }

    fn disconnect(&self) -> HostResult<()> {
        self.sync_target(&self.db.shared()).disconnect()?;
        self.tell_sync();
        Ok(())
    }

    async fn resume(&self) -> HostResult<OnboardingReport> {
        let shared = self.db.shared();
        let resumed = self.sync_target(&shared).resume().await?;
        self.tell_sync();
        self.dataset_came();
        Ok(resumed)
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
