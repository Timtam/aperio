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

/// What a calendar keeps of the reminders of its events, or a task list of those of its tasks.
///
/// Said by the adapter in its manifest. An editor offers a reminder "on the appointment" only
/// where it arrives, and one that is written anyway is asked about before, as the adapter
/// leaves it out rather than fail the write. What a list does not keep of a task's reminders
/// Aperio keeps itself ([`apart`]).
///
/// A key it does not know refuses the manifest: a reminder that is said to arrive under an
/// old name would be lost without a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(default, deny_unknown_fields)]
pub struct ReminderCapabilities {
    /// "15 minutes before the start", and a day before an event without a time. Every
    /// calendar provider does, so it is said where one does not.
    pub before_start: bool,
    /// At the start, or on the day itself. As [`Self::before_start`].
    pub at_start: bool,
    /// "10 minutes after the start" (RFC 5545, a positive `TRIGGER`), and with it one at a
    /// clock time on the day of an event without a time. CalDAV does, and Aperio's own store.
    /// Google, Exchange and Outlook count only the minutes before the start.
    pub after_start: bool,
    /// Counted from the end (RFC 5545 `TRIGGER;RELATED=END`), before or after it.
    pub before_end: bool,
    /// At a day and a time of its own (RFC 5545 `TRIGGER;VALUE=DATE-TIME`).
    pub fixed_time: bool,
    /// Sent by the provider as a mail. Aperio sends none itself.
    pub email: bool,
    /// As Aperio starts: only what lies in its own store rings then.
    pub app_start: bool,
    /// The sound one is to ring with. Said for the lists of tasks; an event's reminder goes to
    /// its calendar without one.
    pub sounds: bool,
    /// Of all these only one: Exchange and Outlook store a single reminder, and their
    /// adapters write the first they are handed.
    pub only_one: bool,
}

impl Default for ReminderCapabilities {
    /// What is taken of a calendar whose adapter says nothing: a provider that refuses a
    /// reminder fails the whole write.
    fn default() -> Self {
        Self {
            before_start: true,
            at_start: true,
            ..Self::none()
        }
    }
}

impl ReminderCapabilities {
    /// A place that keeps no reminders.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            before_start: false,
            at_start: false,
            after_start: false,
            before_end: false,
            fixed_time: false,
            email: false,
            app_start: false,
            sounds: false,
            only_one: false,
        }
    }

    /// Whether it keeps none at all.
    #[must_use]
    pub fn keeps_none(&self) -> bool {
        Self {
            sounds: false,
            only_one: false,
            ..*self
        } == Self::none()
    }

    /// Whether one of this kind is kept, where it is the only one.
    #[must_use]
    pub fn keeps(&self, kind: &ReminderKind) -> bool {
        match *kind {
            ReminderKind::Relative { minutes_before } => match minutes_before {
                0 => self.at_start,
                ..0 => self.after_start,
                _ => self.before_start,
            },
            ReminderKind::RelativeToEnd { .. } => self.before_end,
            ReminderKind::Absolute { .. } => self.fixed_time,
            ReminderKind::AppStart => self.app_start,
            ReminderKind::Email { .. } => self.email,
        }
    }
}

/// The reminders of a task that go to a list which keeps `kept`, and those Aperio keeps
/// itself, as the list would lose them. What the list has already (`held`) stays there,
/// whoever put it there.
#[must_use]
pub fn apart(
    reminders: &[Reminder],
    held: &[Reminder],
    kept: ReminderCapabilities,
) -> (Vec<Reminder>, Vec<Reminder>) {
    let mut is_full = kept.only_one && reminders.iter().any(|one| held.contains(one));
    reminders.iter().cloned().partition(|reminder| {
        let has_sound = reminder.sound.is_some() && !kept.sounds;
        let goes = kept.keeps(&reminder.kind) && !has_sound && !is_full;
        is_full |= goes && kept.only_one;
        goes || held.contains(reminder)
    })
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
    /// ([`ReminderCapabilities::before_end`]); a task has no end, and the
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
