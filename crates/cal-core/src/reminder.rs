//! Reminders and sound configuration (`DESIGN.md` section 14).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A single reminder attached to an event or task.
///
/// An item may carry multiple reminders. Each reminder can override the
/// item-level sound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Reminder {
    pub kind: ReminderKind,
    /// When set, this reminder's sound overrides the item-level default
    /// (see `resolve_sound` in section 14.4).
    pub sound: Option<SoundConfig>,
}

/// A reminder with where it is kept: with the event, so that everybody who reads its calendar
/// is reminded, or in Aperio alone.
///
/// Among what a calendar reminds you of by itself, those that are attached go into its new
/// events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PlacedReminder {
    #[serde(flatten)]
    pub reminder: Reminder,
    /// Older lists of a calendar have none of these.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub attach: bool,
}

/// Which reminders arrive beside those before the start.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct KeepsReminders {
    pub after_start: bool,
    pub before_end: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ReminderKind {
    /// Relative to the event start or task deadline.
    /// `minutes_before` may be negative to fire after the reference time.
    Relative { minutes_before: i64 },
    /// Relative to the END of an event ("5 minutes before the end"; RFC 5545
    /// `TRIGGER;RELATED=END`). `minutes_before` may be negative to fire after
    /// the end. Only CalDAV and Aperio's own store keep it
    /// (`ReminderCapabilities::before_end`); a task has no end, and the
    /// planner does not ring it on one.
    RelativeToEnd { minutes_before: i64 },
    /// Fixed point in time, independent of the event.
    Absolute { at: DateTime<Utc> },
    /// Fires on the next app start after the due time.
    AppStart,
    /// E-mail reminder (delivered by the adapter where supported).
    Email { minutes_before: i64 },
}

/// Sound configuration for notifications.
///
/// Used both at the container level (calendar / task list) and the item
/// level (event / task); `resolve_sound` (section 14.4) implements the
/// inheritance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SoundConfig {
    pub source: SoundSource,
    /// Volume 0–100, independent of the system volume.
    pub volume: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SoundSource {
    /// Platform default notification sound.
    System,
    /// Silent notification (visual only).
    Silent,
    /// User-supplied audio file, referenced by its content hash
    /// (section 19.2.2). The file itself lives in the sync asset store.
    Custom { sha256: String },
}

impl Default for SoundConfig {
    fn default() -> Self {
        Self {
            source: SoundSource::System,
            volume: 80,
        }
    }
}
