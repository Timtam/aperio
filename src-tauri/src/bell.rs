//! How a reminder is heard and seen on this desktop (DESIGN.md §14): a notification whose
//! click opens what it was for, and the sound. When it rings is the host's to say
//! (`aperio_host`, its clock of the reminders).

use std::path::PathBuf;
use std::sync::Arc;

use aperio_host::{Bell, UpcomingReminder};
use cal_core::SoundSource;
use tauri::{AppHandle, Emitter, Manager};
use tracing::warn;

use crate::audio::AudioPlayer;
use crate::notification_shortcut::{NotificationShortcutState, HINT_EVENT};
use crate::os_notification::reminder_sound_name;
use crate::toast::{show_toast, ToastRequest};
use crate::words::Words;

pub struct DesktopBell {
    pub app: AppHandle,
    /// Where the sounds you imported are kept.
    pub sounds_dir: PathBuf,
    pub audio: AudioPlayer,
}

impl DesktopBell {
    /// Play a sound you imported: a notification of the system cannot. Whether its file is
    /// there.
    fn plays(&self, sound: &SoundSource) -> bool {
        let SoundSource::Custom { sha256 } = sound else {
            return false;
        };
        let file = host_core::sound_assets::local_sound_path(&self.sounds_dir, sha256);
        let Some(file) = file else {
            warn!(hash = %sha256, "the file of a sound is missing; the system's sound rings");
            return false;
        };
        self.audio.play_file(file);
        true
    }
}

impl Bell for DesktopBell {
    fn ring(&self, reminder: &UpcomingReminder) {
        let sound = &reminder.sound.source;
        // Where Aperio plays the sound itself the notification asks for none, so that
        // nothing plays twice.
        let sound = reminder_sound_name(sound, self.plays(sound));
        show_toast(
            &self.app,
            ToastRequest {
                title: reminder.title.clone(),
                body: self.app.state::<Words>().say(&reminder.body),
                sound,
                tap: Some(reminder.tap.clone()),
            },
        );
        // Windows stores this notification and shows nothing while Aperio has no Start menu
        // shortcut: the first one of a start asks the page to offer one.
        let shortcut = self.app.try_state::<Arc<NotificationShortcutState>>();
        if shortcut.is_some_and(|shortcut| shortcut.note_reminder_fired()) {
            let _ = self.app.emit(HINT_EVENT, ());
        }
    }
}
