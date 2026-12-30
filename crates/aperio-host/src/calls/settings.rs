//! Settings, the sounds you imported, the log, and feedback.

use std::path::PathBuf;

use cal_core::container::ask_signature_deletion;
use cal_core::message::{key, Message};
use cal_core::outcome::Outcome;
use cal_core::question::{Halt, Question, Said, Step};
use cal_core::reminder_rows::ask_defaults;
use cal_core::settings::{writes, SettingChange, Settings, Stored};
use cal_core::{CalendarFeature, PlacedReminder, SoundConfig};
use host_core::accounts::AccountsRepo;
use host_core::calendar_settings::{
    calendar_write, default_reminders_write, signatures, signatures_write, with_signature,
    CalendarSetting, CalendarSettings, Signature,
};
use host_core::container_actions::named;
use host_core::feedback::{
    self, FeedbackDraft, FeedbackFailure, FeedbackInfo, FeedbackOutcome, HostDetails,
};
use host_core::logging::{self, DEFAULT_LEVEL, PREF_LOG_LEVEL};
use host_core::sound::SoundOf;
use host_core::sound_assets::{import_sound, list_local_sounds, local_sound_path};
use host_core::sync_target::selected_account_id;
use host_core::user_prefs::UserPrefsRepo;
use plugin_core::FALLBACK_LANG;
use serde::Serialize;
use sync_core::{SettingsPayload, SyncEvent};

use crate::call::host_calls;
use crate::rounds;
use crate::{Host, HostError, HostResult};

/// How much of the log a bundle to share holds at most: its newest part.
const SHARED_LOG_BYTES: usize = 2 * 1024 * 1024;

host_calls! { SettingCalls, host;
    /// What you set.
    Short settings() -> Settings = host.stored().map(|stored| Settings::read(&stored));
    /// Set one of the settings anew.
    Short set_setting(change: SettingChange) -> SettingSet = host.set_setting(&change);
    /// What is set for one calendar.
    Short calendar_settings(calendar_id: String) -> CalendarSettings =
        host.stored().map(|stored| CalendarSettings::read(&stored, &calendar_id));
    /// Set one thing of a calendar anew.
    Short set_calendar_setting(
        calendar_id: String,
        change: CalendarSetting,
    ) -> CalendarSettings =
        host.set_calendar_setting(&calendar_id, &change);
    /// Set what a calendar reminds you of. Asks where some of that would not arrive in its
    /// events.
    Write set_default_reminders(
        calendar_id: String,
        to: Vec<PlacedReminder>,
        said: Said,
    ) -> Step<CalendarSettings> =
        host.set_default_reminders(&calendar_id, &to, &said).await;
    /// The sound set for something; `null` where it takes the one of what it belongs to.
    Short sound_of(sound_of: SoundOf) -> Option<SoundConfig> =
        host.stored().map(|stored| sound_of.read(&stored));
    Short set_sound(sound_of: SoundOf, sound: Option<SoundConfig>) -> Option<SoundConfig> =
        host.set_sound(&sound_of, sound);

    /// The blocks of text you made for descriptions.
    Short list_signatures() -> Vec<Signature> =
        host.stored().map(|stored| signatures(&stored));
    Short add_signature(name: String, body: String) -> Outcome =
        host.keep_signature(Signature::new(name, body), "added");
    /// Keep one as it is now.
    Short change_signature(signature: Signature) -> Outcome =
        host.keep_signature(signature, "updated");
    /// Delete one. A calendar that had it starts with none.
    Short remove_signature(signature: Signature, said: Said) -> Step<Outcome> =
        host.remove_signature(&signature, &said);

    /// What a frontend keeps under a key of its own, as it was stored, or `null`.
    Short get_user_pref(key: String) -> Option<String> =
        UserPrefsRepo::new(&host.db.shared()).get(&key).map_err(HostError::internal);
    /// Keep something under a key. One that is the same on all your devices goes along with
    /// the next sync round.
    Short set_user_pref(key: String, value: String) -> () = host.set_pref(key, Some(value));

    /// Copy an audio file in, for reminders to play.
    Short import_sound(path: String) -> CustomSound = host.import_sound(&path);
    Read list_custom_sounds() -> Vec<CustomSound> = host.sounds();
    /// The file of an imported sound; `null` where it is not on this device yet,
    /// or not any more.
    Short custom_sound_path(sha256: String) -> Option<String> =
        Ok::<_, HostError>(host.sound_file(&sha256).map(|p| p.to_string_lossy().into_owned()));
    /// Delete an imported sound. What still asks for it plays the system's.
    Short delete_custom_sound(sha256: String) -> () = host.delete_sound(&sha256);

    /// How much is written to the log on this device.
    Short get_log_level() -> String = host.log_level();
    Short set_log_level(level: String) -> () = host.set_log_level(&level);
    /// Write a line to the log: what a frontend does where nobody sees it.
    Short log_line(level: String, message: String) -> () =
        Ok::<_, HostError>(host.log_line(&level, &message));
    /// The end of the log, 500 lines where `lines` is left out.
    Short get_recent_logs(lines: Option<u32>) -> String =
        host.log_dir().map(|dir| logging::recent_lines(&dir, lines.unwrap_or(500) as usize));
    /// The log to share, without what is private unless `redact` is off.
    Short collect_logs(redact: Option<bool>) -> String =
        host.log_dir()
            .map(|dir| logging::collect(&dir, redact.unwrap_or(true), Some(SHARED_LOG_BYTES)));
    /// Delete the log but for the file that is written to.
    Short clear_logs() -> () = host.log_dir().map(|dir| logging::clear(&dir));

    /// Whether this build can send feedback, and the line about the system the
    /// form shows. `details` is what only the frontend knows of its device, where
    /// it knows anything.
    Short feedback_info(details: Option<HostDetails>) -> FeedbackInfo =
        Ok::<_, HostError>(feedback::info(&details.unwrap_or_default()));
    /// The log a message would take along, without what is private.
    Lookup feedback_logs() -> String = host.log_dir().map(|dir| feedback::logs(&dir));
    /// What a send would refuse at once; `null` where the draft can go.
    Short feedback_check(draft: FeedbackDraft) -> Option<FeedbackFailure> =
        Ok::<_, HostError>(feedback::check(&draft));
    /// Send a message. However that ends, the outcome says so.
    Lookup send_feedback(draft: FeedbackDraft, details: Option<HostDetails>) -> FeedbackOutcome =
        Ok::<_, HostError>(feedback::send(&draft, &details.unwrap_or_default()).await);

    /// Whether nothing was set up on this device yet: no account but its own, no
    /// sync, no list and no calendar. Then the first-launch wizard is offered.
    Read is_fresh_instance() -> bool = host.is_fresh().await;
    /// The version of the time zone data the host reckons with.
    Short tzdata_version() -> String = Ok::<_, HostError>(cal_core::tzdata_version().to_string());
}

/// What is set after a change.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SettingSet {
    pub settings: Settings,
    /// What is to be said about it beside the change itself: what else moved. Mostly nothing.
    pub besides: Message,
}

/// A sound you imported.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CustomSound {
    /// What is in it, which is what a setting names it by.
    pub sha256: String,
    pub ext: String,
    /// Its file on this device.
    pub path: String,
}

impl Host {
    pub(super) fn set_calendar_setting(
        &self,
        calendar_id: &str,
        change: &CalendarSetting,
    ) -> HostResult<CalendarSettings> {
        if let Some((key, text)) = calendar_write(&self.stored()?, calendar_id, change) {
            self.set_pref(key, Some(text))?;
        }
        Ok(CalendarSettings::read(&self.stored()?, calendar_id))
    }

    async fn set_default_reminders(
        &self,
        calendar_id: &str,
        to: &[PlacedReminder],
        said: &Said,
    ) -> HostResult<Step<CalendarSettings>> {
        let stored = self.stored()?;
        let write = default_reminders_write(&stored, calendar_id, to);
        if write.is_some() {
            let now = CalendarSettings::read(&stored, calendar_id).default_reminders;
            let question = self.loses_defaults(calendar_id, &now, to).await?;
            if let Some(question) = question.filter(|question| !question.is_agreed(&said.answers)) {
                return Ok(Halt::Ask(question).into());
            }
        }
        if let Err(halt) = said.goes() {
            return Ok(halt.into());
        }
        if let Some((key, text)) = write {
            self.set_pref(key, Some(text))?;
            self.notice.reminders_changed();
        }
        Ok(Step::Done(CalendarSettings::read(
            &self.stored()?,
            calendar_id,
        )))
    }

    /// What there is to ask before they are set `to`.
    async fn loses_defaults(
        &self,
        calendar_id: &str,
        now: &[PlacedReminder],
        to: &[PlacedReminder],
    ) -> HostResult<Option<Question>> {
        if !to.iter().any(|row| row.attach) {
            return Ok(None);
        }
        let reads = self.reads();
        let calendars = reads.calendars(&self.plugin_manager, FALLBACK_LANG).await?;
        let calendar = calendars.iter().find(|row| row.inner.id == calendar_id);
        // Nothing goes into the events of one that can only be read.
        let calendar = calendar.filter(|row| !row.inner.read_only);
        Ok(calendar
            .and_then(|row| ask_defaults(&row.inner.name, row.keeps_of_reminders(), now, to)))
    }

    fn set_sound(
        &self,
        of: &SoundOf,
        sound: Option<SoundConfig>,
    ) -> HostResult<Option<SoundConfig>> {
        if of.read(&self.stored()?) != sound {
            let text = sound.as_ref().map(serde_json::to_string).transpose();
            self.set_pref(of.key(), text.map_err(HostError::internal)?)?;
            self.notice.reminders_changed();
        }
        Ok(sound)
    }

    /// `done` is the word for what became of it.
    fn keep_signature(&self, signature: Signature, done: &str) -> HostResult<Outcome> {
        let name = match named(&signature.name) {
            Ok(name) => name.to_owned(),
            Err(missing) => return Ok(missing),
        };
        let said = key(format!("dialogs.settings.signatures.{done}")).with("name", &*name);
        let signature = Signature { name, ..signature };
        self.set_signatures(|listed| with_signature(listed, signature))?;
        Ok(Outcome::whole(said))
    }

    fn remove_signature(&self, gone: &Signature, said: &Said) -> HostResult<Step<Outcome>> {
        if let Err(halt) = said.before_deletion(|| ask_signature_deletion(&gone.name)) {
            return Ok(halt.into());
        }
        self.set_signatures(|mut listed| {
            listed.retain(|one| one.id != gone.id);
            listed
        })?;
        let said = key("dialogs.settings.signatures.deleted").with("name", &*gone.name);
        Ok(Step::Done(Outcome::whole(said)))
    }

    /// They are one stored text, so all of them are written: from what is stored now.
    /// Where that cannot be read nothing is.
    fn set_signatures(
        &self,
        change: impl FnOnce(Vec<Signature>) -> Vec<Signature>,
    ) -> HostResult<()> {
        let was = signatures(&self.stored()?);
        let then = change(was.clone());
        if then != was {
            let (key, text) = signatures_write(&then);
            self.set_pref(key, Some(text))?;
        }
        Ok(())
    }

    /// Read from what is there and not from a mark: a device that has data, an
    /// account or a sync is never offered the wizard again.
    async fn is_fresh(&self) -> HostResult<bool> {
        let shared = self.db.shared();
        let accounts = AccountsRepo::new(&shared).list()?;
        if accounts.iter().any(|a| !a.adapter_kind.is_local()) {
            return Ok(false);
        }
        // A folder to sync through is the local account itself.
        if selected_account_id(&UserPrefsRepo::new(&shared)).is_some() {
            return Ok(false);
        }
        Ok(self.adapter.list_task_lists_sync()?.is_empty()
            && self.adapter.list_calendars().await?.is_empty())
    }

    pub(super) fn stored(&self) -> HostResult<Stored> {
        let stored = UserPrefsRepo::new(&self.db.shared()).all();
        stored.map_err(HostError::internal)
    }

    /// Writes only what the change makes another: one device's old choice must not go out as
    /// if it was made just now. Nothing is written where what is stored cannot be read.
    fn set_setting(&self, change: &SettingChange) -> HostResult<SettingSet> {
        let stored = self.stored()?;
        let was = Settings::read(&stored);
        for (key, text) in writes(&stored, change) {
            self.set_pref(key.to_string(), Some(text))?;
        }
        let settings = Settings::read(&self.stored()?);
        if settings.day_start_trigger != was.day_start_trigger {
            // All-day events ring as the day starts.
            self.notice.reminders_changed();
        }
        Ok(SettingSet {
            besides: was.besides(change),
            settings,
        })
    }

    /// The one place a setting is written, for the sync to hear of it. A
    /// deleted one travels as `null`.
    pub(super) fn set_pref(&self, key: String, value: Option<String>) -> HostResult<()> {
        let shared = self.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        match &value {
            Some(value) => prefs.set(&key, value),
            None => prefs.delete(&key),
        }
        .map_err(HostError::internal)?;
        if rounds::paces(&key) {
            self.interval_changed();
        }
        if sync_engine::whitelist::is_synced_key(&key) {
            // Stored as text: what is JSON travels as such, and the rest as a
            // JSON string.
            let value = value.map_or(serde_json::Value::Null, |text| {
                serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))
            });
            self.writer
                .append(SyncEvent::SettingsUpdated(SettingsPayload { key, value }));
        }
        Ok(())
    }

    fn sound(&self, sha256: String, ext: String) -> CustomSound {
        let file = self.sounds_dir.join(format!("{sha256}.{ext}"));
        CustomSound {
            path: file.to_string_lossy().into_owned(),
            sha256,
            ext,
        }
    }

    fn import_sound(&self, path: &str) -> HostResult<CustomSound> {
        let imported = import_sound(&self.sounds_dir, std::path::Path::new(path))?;
        self.notice.changed();
        Ok(self.sound(imported.sha256, imported.ext))
    }

    /// Whoever handed the reminders to the system named their sounds with them.
    fn delete_sound(&self, sha256: &str) -> HostResult<()> {
        if let Some(file) = self.sound_file(sha256) {
            std::fs::remove_file(&file).map_err(HostError::internal)?;
            self.notice.changed();
        }
        Ok(())
    }

    fn sounds(&self) -> HostResult<Vec<CustomSound>> {
        let sounds = list_local_sounds(&self.sounds_dir).map_err(HostError::internal)?;
        let sounds = sounds.into_iter();
        Ok(sounds
            .map(|(sha256, ext)| self.sound(sha256, ext))
            .collect())
    }

    fn sound_file(&self, sha256: &str) -> Option<PathBuf> {
        local_sound_path(&self.sounds_dir, sha256)
    }

    /// Write a line of the frontend's to the log. A level nobody knows counts as
    /// `info`: better there than lost.
    pub fn log_line(&self, level: &str, message: &str) {
        match level {
            "error" => tracing::error!(target: "aperio::app", "{message}"),
            "warn" => tracing::warn!(target: "aperio::app", "{message}"),
            "debug" => tracing::debug!(target: "aperio::app", "{message}"),
            "trace" => tracing::trace!(target: "aperio::app", "{message}"),
            _ => tracing::info!(target: "aperio::app", "{message}"),
        }
    }

    fn log_dir(&self) -> HostResult<PathBuf> {
        let dir = self.logs.dir();
        dir.ok_or_else(|| HostError::internal("logging not initialised"))
    }

    fn log_level(&self) -> HostResult<String> {
        let level = UserPrefsRepo::new(&self.db.shared()).get(PREF_LOG_LEVEL);
        let level = level.map_err(HostError::internal)?;
        Ok(level.unwrap_or_else(|| DEFAULT_LEVEL.to_string()))
    }

    fn set_log_level(&self, level: &str) -> HostResult<()> {
        // One that is no level would silence the log.
        if !matches!(level, "error" | "warn" | "info" | "debug" | "trace") {
            return Err(HostError::invalid(format!("unknown log level {level:?}")));
        }
        self.logs.set_level(level);
        UserPrefsRepo::new(&self.db.shared())
            .set(PREF_LOG_LEVEL, level)
            .map_err(HostError::internal)
    }
}
