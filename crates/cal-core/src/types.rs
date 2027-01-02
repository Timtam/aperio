//! Data types for calendars, events, tasks, task lists, and contacts.

use base64::Engine;
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::color::{ColorLabelId, ContainerColor};
use crate::contact_limits::ContactLimits;
use crate::reminder::{Reminder, SoundConfig};
use crate::CalendarZones;

/// Time interval (half-open: `[start, end)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateRange {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl DateRange {
    pub fn new(start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        Self { start, end }
    }
}

// ────────────────────────────────────────────────────────────────────────────
// Calendars & events
// ────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// TS only so `host_core::wire::CalendarRow` can flatten it; no `ts(export)`:
// no TypeScript reads the bare type (cleanup round, December 2026).
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct Calendar {
    pub id: String,
    pub name: String,
    pub color: Option<ContainerColor>,
    /// Optional binding to a global color label. When set, the rendered
    /// color resolves to the label's *current* hex (so recoloring the
    /// label recolors the container), taking priority over `color`. The
    /// id refers to a `ColorLabel`. `#[serde(default)]` keeps older wire
    /// payloads (no binding) deserialising.
    #[serde(default)]
    pub color_label: Option<ColorLabelId>,
    /// Read-only calendars (e.g. birthdays, public holidays, subscribed iCal
    /// feeds) cannot be modified by the caller.
    pub read_only: bool,
    /// Default sound for reminders of all events in this calendar.
    pub default_sound: Option<SoundConfig>,
    /// True when the backing provider can email attendees about
    /// invitations / updates / cancellations via *server-side* scheduling
    /// (no client SMTP): EWS, Google and Microsoft Graph always; CalDAV
    /// only when the server advertises RFC 6638 auto-scheduling; local /
    /// iCal never. Gates the "notify attendees" toggle in the UI.
    /// `#[serde(default)]` keeps older wire payloads + stores (which never
    /// set it) deserialising as `false`.
    #[serde(default)]
    pub supports_scheduling: bool,
    /// True when the backing provider can store a per-event color
    /// *natively* (RFC 7986 `COLOR`) so the color syncs to other clients
    /// and round-trips: **local** always; **CalDAV** when the server is
    /// color-capable (set to `!iCloud` by the CalDAV adapter); **Google /
    /// Microsoft Graph / EWS / iCal** never. When `false`, the host keeps a
    /// per-event color as a host-local override instead (the Stage 1
    /// `event_color_overrides` table). Gates how the frontend routes a
    /// recolor — through `update_event` (native) vs `set_event_color`
    /// (override). `#[serde(default)]` keeps older wire payloads + stores
    /// (which never set it) deserialising as `false`.
    #[serde(default)]
    pub supports_event_color: bool,
    /// True when the provider itself mails the invitees about every saved
    /// change to a meeting the account organizes, and about its deletion, so
    /// neither can be silent (decisions 76a, 80a). The editors then say so
    /// instead of offering "Notify attendees" or "Remove without notifying".
    /// CalDAV sets it on an RFC 6638 server (implicit scheduling: the
    /// organizer's copy is the invitation); Microsoft Graph on its calendars
    /// (decision 82b). `#[serde(default)]` keeps older payloads and stores
    /// deserialising as `false`.
    #[serde(default)]
    pub always_notifies_attendees: bool,
    /// True when, on a meeting someone else organizes, the provider accepts
    /// only the attendee's own changes (RFC 6638 §3.2.2.1, implicit
    /// scheduling): the reply, the attendee's own alarms, skipping an
    /// occurrence, removing the copy. Everything else it refuses with a 403
    /// `allowed-attendee-scheduling-object-change`. The editors then show
    /// such a meeting read-only apart from those (decision 77a) and a delete
    /// says the organizer gets a decline (83b). CalDAV sets it on a
    /// scheduling server; every other adapter leaves it false — Microsoft
    /// Graph mails the guests by itself (82b) but takes an invitee's edits,
    /// so [`Calendar::always_notifies_attendees`] cannot double as this flag.
    /// `#[serde(default)]` keeps older payloads and stored listings
    /// deserialising as `false`.
    #[serde(default)]
    pub invitations_reply_only: bool,
    /// The provider can keep ONE changed occurrence inside its series — an
    /// exception the adapter addresses by `{series}::rid::{slot}`
    /// ([`crate::split_override_id`]) — so "only this occurrence" writes that
    /// exception and the series stays one appointment. Where it is false the
    /// occurrence is CARVED OUT instead: the series skips the slot and a
    /// standalone event takes its place, which is what every calendar did
    /// before this flag (decision 79b).
    ///
    /// CalDAV sets it (RFC 5545 §3.8.4.4 `RECURRENCE-ID` in the series' own
    /// resource, with and without RFC 6638 scheduling), as do Google
    /// (`events/{master}/instances`), Exchange (the occurrence's own item) and the
    /// calendars of a phone. Microsoft Graph could hold one but Aperio has no id for it,
    /// the local store has no exception row at all (decision 91), and an iCal
    /// feed and a synthesised calendar have nothing to write to.
    /// `#[serde(default)]` keeps older payloads and stored listings
    /// deserialising as `false`, which is the carve-out — the direction of
    /// failure is yesterday's behaviour, never a write the adapter cannot
    /// address.
    #[serde(default)]
    pub stores_occurrence_exceptions: bool,
    /// What creating a meeting someone else organizes does in this calendar —
    /// an invitation imported from a file (DESIGN-file-import.md, I6): kept
    /// with its organizer and invitees and nobody told; kept so, with the
    /// account's answer reading "tentative" afterwards (Exchange's way in is a
    /// tentative reply, saved and not sent); or not kept, where the provider
    /// has no quiet way, and then it is created as the account's own
    /// appointment without invitees. The adapter says it; the host and the
    /// editors act on it. `#[serde(default)]` reads older payloads and stored
    /// listings as not kept, the direction in which nobody is told anything.
    #[serde(default)]
    pub invitation_import: InvitationImport,
    /// Whether a create keeps the UID it asks for (`NewEvent::uid_to_keep`),
    /// so a file imported here again is found by it (DESIGN-file-import.md,
    /// I4). Where not — Google's ordinary create, Microsoft Graph, a device
    /// calendar — an import's held check is not asked, as no answer could
    /// find anything, and the surfaces say so. `#[serde(default)]` reads
    /// older payloads as not keeping it: nothing claimed that is not known.
    #[serde(default)]
    pub keeps_uid: bool,
    /// The service the editors name when they say so ("iCloud informs the
    /// attendees …"), as the adapter knows it; `None` reads as "the calendar
    /// server". A display string only: no rule looks at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub notifier_name: Option<String>,
    /// Whether a meeting here can be one whose invitations the user sends as
    /// a file ([`Event::invites_by_file`], DESIGN-invitation-file.md, E10):
    /// the calendar keeps attendees without its provider mailing them. The
    /// editors offer the choice only here. `#[serde(default)]` reads older
    /// payloads as not offering it.
    #[serde(default)]
    pub invites_by_file: bool,
    /// Which time zones an event with a time of day keeps here, a single as
    /// well as a series (DESIGN-event-time-zone.md, T8; decision 97a): every
    /// zone, none, or only the listed ones. The adapter says it for each
    /// calendar it lists, and the editors read only this, never the
    /// adapter's name (140a). `#[serde(default)]` reads older payloads and
    /// stored listings as every zone, as the manifest's default was.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(type = "\"all\" | \"none\" | Array<string>"))]
    pub time_zones: CalendarZones,
    /// Whether an event here keeps a zone of its own at its end (a flight
    /// from Berlin to New York), apart from the start's (T8). EventKit keeps
    /// one zone per event and says no. `#[serde(default)]` reads older
    /// payloads as yes: nothing refused an end zone before the calendars
    /// said so.
    #[serde(default = "end_zone_kept")]
    pub end_zone: bool,
    /// Whether a changed occurrence of a series keeps zones of its own here,
    /// apart from the series' (T8, T9, decision E11): CalDAV and iCloud since
    /// step 4c, Google since step 4d. Exchange says no: there a changed
    /// occurrence's row reads its series' zones (step 4e, P3). Where not,
    /// nothing writes an occurrence's own zones; a calendar that is only read
    /// (an iCal feed) still shows the zones its reader reads.
    /// `#[serde(default)]` reads older payloads as no, the direction of F1:
    /// nothing written that the reader would not keep.
    #[serde(default)]
    pub occurrence_zone: bool,
    /// Whether a save here can take an event's zone away, leaving it without
    /// a zone of its own ("Keine eigene Zeitzone", E10; T8, decision H3 of
    /// DESIGN-event-time-zone.md). The device calendars say no: their rows
    /// carry no version tag, so nothing proves a zone removed, and an update
    /// leaves the platform's zone where Aperio sends none (A1). Where not, the
    /// editors keep that row in the zone list, marked, and do not let it be
    /// chosen, as the core's event zone form judges it. `#[serde(default)]`
    /// reads older payloads as yes: nothing refused it before the calendars
    /// said so.
    #[serde(default = "zone_clearable")]
    pub clears_zone: bool,
    /// Whether the account's own address organizes what is made here. Whoever enters it as a
    /// guest then names somebody who is part of it anyway. Google says so of its primary
    /// calendar alone: any other one is an organizer of its own, and the account can well be a
    /// guest there. `#[serde(default)]` reads older payloads as no, where every address can be
    /// a guest.
    #[serde(default)]
    pub organized_by_account: bool,
}

/// [`Calendar::end_zone`]'s default for a payload that does not say it.
pub(crate) fn end_zone_kept() -> bool {
    true
}

/// [`Calendar::clears_zone`]'s default for a payload that does not say it.
pub(crate) fn zone_clearable() -> bool {
    true
}

/// What creating a meeting someone else organizes does in a calendar — see
/// [`Calendar::invitation_import`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum InvitationImport {
    /// Not kept: the provider has no quiet way, so the create is the
    /// account's own appointment, without the organizer and the invitees.
    #[default]
    NotKept,
    /// Kept with its organizer and invitees; nobody is told.
    Kept,
    /// Kept, nobody told, and the account's answer reads "tentative"
    /// afterwards.
    KeptTentative,
}

/// The original of something moved: still where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OriginalLeft {
    /// The calendar or list it stands in.
    pub container: String,
    pub deletion: OriginalDeletion,
}

/// What becomes of the original of something moved ([`OriginalLeft`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum OriginalDeletion {
    /// Aperio deletes it as soon as it can. Until then that is one of the changes that
    /// wait.
    Waits,
    /// Its provider turned the deletion down. It stays among the changes that wait, where
    /// you can try it again.
    Refused,
    /// Its provider was busy, and nobody tries again.
    Busy,
    /// It could not be deleted, or no answer says that it was, and nobody tries again.
    Failed,
    /// Aperio leaves it there, as a subtask below it did not go along.
    Kept,
}

/// An occurrence of a series that was changed on its own, and where it stands once the
/// series moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MovedOccurrence {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts-export",
    derive(ts_rs::TS),
    ts(export, rename = "CalendarEvent")
)]
pub struct Event {
    pub id: String,
    pub calendar_id: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    pub recurrence: Option<EventRecurrence>,
    /// The zone of the start: the clock the event is meant on, entered on and
    /// labelled with at its provider (DESIGN-event-time-zone.md, E5, T1). For
    /// a series, the clock it repeats on, so each occurrence keeps its wall
    /// time across a change of daylight saving time. The start itself stays
    /// an instant: for a single event the zone changes neither when it takes
    /// place nor when its reminder rings.
    ///
    /// `None` is no zone: a series repeats in UTC, and a single event stands
    /// on the device's clock in the editor (T2). Some stored names mean none
    /// too: a UTC name, or one tzdata does not know (see
    /// [`crate::series_clock_zone`]). An all-day event has none (46a).
    ///
    /// Always written, `null` included: a sync merge keeps the old value of a
    /// key that is missing, so a removed zone would never reach the other
    /// devices.
    #[serde(default)]
    pub tzid: Option<String>,
    /// The zone of the end, the clock the end is meant on: a flight leaves
    /// Berlin and lands in New York (E7). Stored even where it is the start's
    /// zone; whether the two are linked is a state of the editor, not of the
    /// event (E9). `None` and always written as for [`tzid`](Self::tzid).
    #[serde(default)]
    pub end_tzid: Option<String>,
    /// The reader holds this row as one occurrence of a series whose rule it
    /// does not read, so the row's zones ([`tzid`](Self::tzid),
    /// [`end_tzid`](Self::end_tzid)) are not its own to change, whether it
    /// carries any or not (DESIGN-event-time-zone.md, H4): the editors show
    /// them read-only, as the core's event zone form reads it. An occurrence
    /// whose series the reader holds is not marked; there the calendar's
    /// [`occurrence_zone`](Calendar::occurrence_zone) decides.
    ///
    /// Read-only, set by the adapter on read; kept only in the cache of
    /// external events, never synced. `false` on a single event, on a series
    /// and on every row of a local calendar. Not part of [`NewEvent`]: a copy
    /// or a move into another calendar is a single event there, with zones of
    /// its own.
    #[serde(default, skip_serializing_if = "is_false")]
    pub zones_read_only: bool,
    pub color_label: Option<ColorLabelId>,
    /// Transport-only native per-event color as `#RRGGBB`, used only with
    /// providers that store a color on the event itself (RFC 7986 `COLOR`,
    /// i.e. color-capable CalDAV). On a *write* the host resolves
    /// [`color_label`](Self::color_label) → this hex before handing the
    /// event to a color-capable adapter, which emits `COLOR`; without a label
    /// the hex goes as the event was read, and neither of the two means no
    /// color. On a *read* the adapter fills it from the provider's `COLOR` and
    /// the host maps it back to a `color_label`. `None` for local events and for
    /// non-capable providers (their color lives on `color_label`, kept
    /// either on the synced row or in a host-local override).
    /// `#[serde(default, skip…)]` keeps it `None` and off the wire / out of
    /// stores everywhere it isn't set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_hex: Option<String>,
    pub reminders: Vec<Reminder>,
    /// Sound override at the event level (section 14.4).
    pub sound: Option<SoundConfig>,
    /// The invitees. Never the organizer (decision 67a): the adapters drop the
    /// organizer's row on read (`attendee::people_from_read`), and the host
    /// keeps it out of every write.
    pub attendees: Vec<String>,
    /// Transient organizer-side send intent for the pending write: when
    /// `true`, the adapter asks the provider to email attendees about this
    /// create/update through server-side scheduling. NOT persisted by any
    /// store and meaningless on a read — `#[serde(default, skip…)]` keeps it
    /// `false` and off the wire everywhere except an outbound update, where
    /// it rides the `Event` JSON across the plugin FFI.
    #[serde(default, skip_serializing_if = "is_false")]
    pub send_invitations: bool,
    /// Transient write-only signal for a cut — "this and all following" in
    /// the editors and the carry dialogs, and a delete from one occurrence
    /// on: `true` on an update of a recurring MASTER whose rule now carries an
    /// earlier `UNTIL`, one second before the occurrence it is cut at.
    /// Providers that store overrides as SEPARATE entities (CalDAV/iCloud
    /// single-resource overrides, Google instance events) drop any
    /// RECURRENCE-ID override instance after that `UNTIL` (the deleted /
    /// edited-away tail), so a provider-modified occurrence there doesn't
    /// survive as a ghost. EWS keeps modified occurrences inline, but ends a
    /// series on a date it counts as a whole day on the series' clock, so a
    /// cut of a timed series ends there on the day before the cut's day
    /// (decision 254), where an end the user typed keeps its date. Local
    /// expansion ignores it. NOT persisted and meaningless on a read —
    /// `#[serde(default, skip…)]` keeps it `false` and off the wire except on
    /// the cut's update.
    #[serde(default, skip_serializing_if = "is_false")]
    pub truncate_tail_overrides: bool,
    /// Transient write-only consent: the user was told that this update makes
    /// the provider drop the series' changed occurrences, and deleted ones the
    /// adapter cannot delete again afterwards, and agreed (decisions 243, 246,
    /// 252, 253). An adapter whose provider drops them when a series' start,
    /// end, zone or pattern is written again refuses such an update without it
    /// ([`crate::WriteRefusal::ExceptionsWouldBeLost`], nothing sent), and the
    /// surfaces ask and send it again with this set — on that one write only.
    /// NOT persisted and meaningless on a read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub accepts_exception_loss: bool,
    /// Transient write-only signal on an update of a series that moves: where its
    /// occurrences that were changed on their own stand in it then
    /// (`occurrence_moves`, behind `zones`). An adapter whose provider keeps such an
    /// occurrence under the slot it stands in for (CalDAV's `RECURRENCE-ID`) writes that
    /// slot anew, or it is shown twice. Others ignore it. Those that stay, and those the
    /// series has no longer, are not in it. NOT persisted and meaningless on a read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved_occurrences: Vec<MovedOccurrence>,
    /// Transient read-only result of an update: occurrences of the series the
    /// user had deleted, which the provider brought back when the update wrote
    /// the series again, and which the adapter could not delete again (decision
    /// 253), each where it now stands. Set only on the event an adapter's update
    /// returns, so the surfaces name them; empty everywhere else. The host takes
    /// them out of the repeat's exceptions. NOT persisted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deletions_not_restored: Vec<DateTime<Utc>>,
    /// Transient read-only result of an update: more of those the provider brought back,
    /// which the adapter did not get to delete again. The provider was busy or out of
    /// reach, or it took too long. The host deletes them by itself, once it can, and takes
    /// them out of the repeat's exceptions until then. Set only on the event an adapter's
    /// update returns; empty everywhere else. NOT persisted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deletions_left: Vec<DateTime<Utc>>,
    /// Transient read-only result of a move to another calendar: its original is
    /// still in the one it came from, or its slot in its series. The move stands. Set
    /// only on the row a move returns; `None` everywhere else. NOT persisted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_left_in: Option<OriginalLeft>,
    /// Transient read-only result of a create: the new series stands, its
    /// deleted occurrences were proven and its invitees invited, but the last
    /// look at it brought no answer, and this is why (Toni, 2026-12-22). Taken
    /// back for that, it would mail everyone a cancellation; the surfaces say
    /// to check it instead. A wait the provider named with it holds the account
    /// like any other. Set only on the event an adapter's create returns;
    /// `None` everywhere else. NOT persisted. Any value but `null` reads as an
    /// error, so the hint is never lost.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::write_error::any_error"
    )]
    pub last_look_error: Option<crate::WriteError>,
    /// Transient write-only signal: the edit did not change who is invited, so
    /// the adapter leaves the provider's attendee list exactly as it is
    /// (decision 71a). The host sets it (`attendee::guard_update`) by comparing
    /// with the event as last read; a title or time change then never rewrites
    /// the list, and the organizer's own row, which Aperio does not show, stays
    /// on the server. NOT persisted and meaningless on a read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep_attendees: bool,
    /// Transient write-only signal: the fields the edit left exactly as the
    /// copy the editor opened has them (decision 106), so an adapter that
    /// writes field by field leaves them as the provider has them — even where
    /// that differs from this device's copy, because then it is somebody
    /// else's change. The host sets it (`event_diff::kept_fields`) from the
    /// event as last read, and only when that copy is provably the one the
    /// editor opened. Empty means nothing is known and every field may be
    /// written. Never names the invitees (`keep_attendees` has its own rule)
    /// or the colour. NOT persisted and meaningless on a read; decoded
    /// leniently, so a token this build does not know is dropped and that
    /// field is written.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "crate::event_diff::keep_fields_wire"
    )]
    #[cfg_attr(feature = "ts-export", ts(as = "Vec<String>"))]
    pub keep_fields: Vec<crate::event_diff::EventField>,
    /// Transient write-only signal: the edit removed every invitee the event
    /// had when it was last read, so the adapter writes the provider's list
    /// empty. An empty [`attendees`](Self::attendees) alone never clears a
    /// list, so an edit of an event read without its invitees cannot
    /// uninvite anyone by accident. The host sets it
    /// (`attendee::guard_update`); the removed guests may still be notified
    /// (decision 74a). NOT persisted and meaningless on a read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clear_attendees: bool,
    /// Transient write-only signal: the edit took the repeat away from a
    /// series, and the copy it was made from is the one the host last read
    /// (`event_diff::clears_recurrence`, decision 280). An adapter that leaves
    /// out a field it was given no value for (Google, Microsoft 365) writes
    /// its delete value only with this, so a series whose rule Aperio could
    /// not read, and so holds as no repeat, never loses it to an unrelated
    /// save. Never on an occurrence. NOT persisted and meaningless on a read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clear_recurrence: bool,
    /// Transient write-only signal: the edit took the zone away from the
    /// start of an event with times, and the copy it was made from is the one
    /// the host last read (`event_diff::clears_zones`; DESIGN-event-time-zone.md,
    /// 3d, D1). An adapter whose provider keeps a zone it is not given
    /// (Exchange, whose update writes only the fields it names) writes the
    /// removal only with this, so a save from a copy read without the zone
    /// never takes the provider's away. Never on an occurrence or an all-day
    /// event. NOT persisted and meaningless on a read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clear_zone: bool,
    /// The same as [`clear_zone`](Self::clear_zone), for the end's zone
    /// ([`end_tzid`](Self::end_tzid)).
    #[serde(default, skip_serializing_if = "is_false")]
    pub clear_end_zone: bool,
    /// Transient write-only signal: the edit names another zone at its start
    /// than the copy the host last read, compared as text
    /// (`event_diff::changed_zones`; DESIGN-event-time-zone.md, 2f). A writer
    /// that spells a zone in its platform's own names (the device calendar,
    /// P2) respells only such an edge: one left as read goes back as read
    /// (3a), as a read name the platform lists under another
    /// (`Asia/Calcutta` where it lists `Asia/Kolkata`) would otherwise come
    /// back renamed. Needs no version tag, as a respelling takes nothing
    /// away. Never on an all-day event. NOT persisted and meaningless on a
    /// read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub zone_changed: bool,
    /// The same as [`zone_changed`](Self::zone_changed), for the end's zone
    /// ([`end_tzid`](Self::end_tzid)).
    #[serde(default, skip_serializing_if = "is_false")]
    pub end_zone_changed: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Provider ETag / sync tag, used for optimistic-concurrency on push.
    pub etag: Option<String>,
    /// The appointment's iCalendar UID (RFC 5545 `UID`), where the provider
    /// keeps one: CalDAV's `UID`, Exchange's `calendar:UID`, Google's
    /// `iCalUID`, Graph's `uid` (its `iCalUId` only for a single appointment),
    /// the local store's column. A calendar file
    /// carries it along, so an import finds by it what the target calendar
    /// already holds (DESIGN-file-import.md, I4). An occurrence and a changed
    /// occurrence carry their series' UID. Never written on an update; a
    /// create asks for one through [`NewEvent::uid_to_keep`]. `None` where the
    /// provider has none to give (a device calendar, a synthesised one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ical_uid: Option<String>,
    /// The organizer's address (RFC 5545 `ORGANIZER`, `mailto:` stripped),
    /// when the provider exposes it on read. Lets the host decide "is the
    /// connected account an *attendee* of this meeting rather than its
    /// organizer?" — the gate for showing RSVP buttons. Never a provider write
    /// field; on an update the host uses it to keep the organizer out of
    /// [`attendees`](Self::attendees) (`attendee::guard_update`).
    /// `#[serde(default, skip…)]` keeps it `None` and off the wire on providers
    /// / stores that don't surface it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organizer: Option<String>,
    /// Someone other than the connected account organizes this event, or an
    /// organizer is named and the provider does not say it is the account
    /// (decision 70a). Only the organizer sends invitations and updates, so
    /// the editors offer no "notify attendees" and the host clears any send
    /// intent. Read-only, set by the adapter through
    /// `attendee::people_from_read` (the rule is
    /// `attendee::organized_elsewhere`); `false` for an event with no
    /// organizer that the provider does not call someone else's.
    #[serde(default, skip_serializing_if = "is_false")]
    pub organized_elsewhere: bool,
    /// Per-attendee RSVP state, populated on read where the provider
    /// exposes it (CalDAV `ATTENDEE;PARTSTAT`, EWS `ResponseType`,
    /// Google/Graph `responseStatus`). Distinct from the flat, editable
    /// [`attendees`](Self::attendees) list. Never holds the organizer's row
    /// (decision 67a). Empty on write and on providers that don't report
    /// response status.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attendee_responses: Vec<AttendeeResponse>,
    /// The meeting is CANCELLED (RFC 5545 `STATUS:CANCELLED`, EWS
    /// `calendar:IsCancelled`, Graph `isCancelled`, Google `status:
    /// "cancelled"`). Read-only, provider-populated. A cancelled event NEVER
    /// schedules reminders (the host's reminder scan skips it unconditionally),
    /// and the calendar surfaces hide it when the user turns off
    /// `view.showCancelledEvents`. `false` for local events and any provider
    /// that doesn't report cancellation. `#[serde(default, skip…)]` keeps it off
    /// the wire / out of stores when `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cancelled: bool,
    /// The resource itself says the SERVER must not send this event's
    /// scheduling messages (RFC 6638 §7.1 `SCHEDULE-AGENT=CLIENT` or `NONE`,
    /// on the `ORGANIZER` line or on the account's own `ATTENDEE` row).
    ///
    /// `false` is the normal case and the RFC's default (`SERVER`): the
    /// calendar server mails the invitation, the update and the reply. An
    /// event that says otherwise is one some client took responsibility for —
    /// an invitation imported from a `.ics` file carries it, and then nothing
    /// leaves the server at all. Measured in live round 6: with
    /// `SCHEDULE-AGENT=CLIENT` on the organizer and `NONE` on the account's
    /// own row, iCloud sent neither the reply to an answer nor the
    /// cancellation on a delete.
    ///
    /// The surfaces read it so they promise a message only where one is sent:
    /// `always_notifies_attendees` is a fact about the CALENDAR, and this is
    /// the one fact about the EVENT that can contradict it. Read-only,
    /// provider-populated; `false` on providers that have no such marker.
    #[serde(default, skip_serializing_if = "is_false")]
    pub scheduling_silenced: bool,
    /// The user sends this meeting's invitations as a file from their own
    /// mail program (DESIGN-invitation-file.md): the provider keeps the
    /// attendees, and must never mail them itself — not on a create, a change
    /// or a delete.
    ///
    /// On a read, the provider's copy says so: on CalDAV, attendee rows and no
    /// ORGANIZER (iCloud schedules an own meeting whatever `SCHEDULE-AGENT`
    /// says, and stays silent only without an organizer: M1, 2026-11-28).
    /// On a write, the adapter stores the attendees that way. `false`
    /// everywhere else, and on calendars that do not offer it
    /// ([`Calendar::invites_by_file`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub invites_by_file: bool,
    /// Transient read-only: a change of this event has not reached its provider, as
    /// [`Task::pending`]. On a series it goes for every occurrence shown of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<crate::operation::PendingMark>,
    /// Transient read-only: the name Aperio gave the event, as [`Task::was`]. A changed
    /// occurrence of a series goes by the series' name, with its own slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

/// An attendee's RSVP status — RFC 5545 `PARTSTAT`, normalised across
/// providers. `NeedsAction` is the default for an invitee who hasn't
/// replied yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "kebab-case")]
pub enum AttendeeStatus {
    #[default]
    NeedsAction,
    Accepted,
    Declined,
    Tentative,
}

/// One attendee's RSVP state on an event read from a provider. Populated
/// on read only; the editable invitee set stays the flat
/// [`Event::attendees`] list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AttendeeResponse {
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub status: AttendeeStatus,
}

/// Payload for creating a new event (without server-assigned IDs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NewEvent {
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    pub recurrence: Option<EventRecurrence>,
    /// The zone of the start — see [`Event::tzid`].
    #[serde(default)]
    pub tzid: Option<String>,
    /// The zone of the end — see [`Event::end_tzid`].
    #[serde(default)]
    pub end_tzid: Option<String>,
    pub color_label: Option<ColorLabelId>,
    /// Native per-event color as `#RRGGBB` for this create — see
    /// [`Event::color_hex`]. The host fills it from `color_label` for a
    /// color-capable target, keeps the source's where no label is named, and
    /// drops it for any other target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_hex: Option<String>,
    pub reminders: Vec<Reminder>,
    pub sound: Option<SoundConfig>,
    pub attendees: Vec<String>,
    /// Organizer-side send intent for this create — see [`Event::send_invitations`].
    #[serde(default, skip_serializing_if = "is_false")]
    pub send_invitations: bool,
    /// For a create derived from an existing event (an occurrence carved out, a
    /// copy, a carried or detached one): that event's organizer, so the host
    /// keeps it out of [`attendees`](Self::attendees) (decision 72a). Never
    /// sent to a provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organizer: Option<String>,
    /// For a derived create: the source event was organized elsewhere — see
    /// [`Event::organized_elsewhere`]. The host then clears the send intent.
    #[serde(default, skip_serializing_if = "is_false")]
    pub organized_elsewhere: bool,
    /// The iCalendar UID this create asks the provider to keep — see
    /// [`Event::ical_uid`]. An appointment imported from a file keeps the
    /// file's, so importing it again finds it. `None` lets the provider mint
    /// one, as for an appointment made in Aperio, a copy and a move. Kept
    /// where the provider takes a UID on create (CalDAV, Exchange, the local
    /// store, and Google for an invitation it imports through
    /// `events.import`); otherwise Google and Microsoft Graph mint their own.
    ///
    /// Named apart from [`Event::ical_uid`] on purpose: the surfaces build
    /// many creates by spreading a read event (a copy, the tail of a split, a
    /// carved-out occurrence), and that must never hand the new appointment
    /// the source's UID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid_to_keep: Option<String>,
    /// Transient write-only signal: this create is a meeting someone else
    /// organizes, imported from a file (DESIGN-file-import.md, I6) — written
    /// with its [`organizer`](Self::organizer) and invitees as they are, and
    /// nobody told. The host keeps it only where the calendar keeps
    /// invitations ([`Calendar::invitation_import`]) and elsewhere drops it,
    /// and the organizer and the invitees with it
    /// (`attendee::guard_invitation_import`). NOT persisted.
    #[serde(default, skip_serializing_if = "is_false")]
    pub keeps_invitation: bool,
    /// The user sends this meeting's invitations as a file: see
    /// [`Event::invites_by_file`].
    #[serde(default, skip_serializing_if = "is_false")]
    pub invites_by_file: bool,
    /// The occurrences of this new series that differ from it: those changed
    /// on their own in the series it is written from. Each is a row under
    /// `{series}::rid::{slot}` ([`split_override_id`](crate::split_override_id)),
    /// whose slot names the occurrence it stands in for; the series in front
    /// of it is the one it came from. A deleted occurrence is an exception of
    /// [`recurrence`](Self::recurrence), never a row here.
    ///
    /// Only for a calendar that takes them with the series
    /// (`recurrence.takes_changed_occurrences` in the adapter's manifest): the
    /// host refuses the create elsewhere, so none is dropped in silence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_occurrences: Vec<Event>,
    /// The name of this creation: a UUID the host draws once and hands in again with
    /// every further try to send it, never one a surface gives. The adapter writes it
    /// with the event, in the word its provider has for one (Google the event's id,
    /// Microsoft Graph its `transactionId`, CalDAV the UID, Exchange a property of its
    /// own), so a try whose answer was lost makes no second event and
    /// [`CalendarFeature::created_event_id`](crate::CalendarFeature::created_event_id)
    /// can say whether it stands. `None` where nobody asks later: the adapter draws one
    /// for itself where it needs one.
    ///
    /// A key also says that an adapter which writes the event in steps may stop halfway:
    /// it leaves what stands, answers
    /// [`Error::created_may_stand`](crate::Error::created_may_stand), and the host comes back
    /// with [`resumes`](Self::resumes). Without one it takes the event back, as nobody would
    /// finish it. Once it was taken back
    /// ([`Error::deletions_not_kept`](crate::Error::deletions_not_kept)) the key is used up:
    /// a provider may know the deleted event by it, so another try needs a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The provider's id of the event an earlier try under the same key made and did not
    /// finish ([`CalendarFeature::created_event_id`](crate::CalendarFeature::created_event_id)
    /// tells it where the answer was lost). The adapter then creates nothing: it reads that
    /// event, makes what is still missing of the deleted and changed occurrences, and invites
    /// whom it has not invited. What is already done is no error and is not undone, and the
    /// event is never deleted. Stopped once more, it answers as the first try did, or
    /// [`Error::left_unfinished`](crate::Error::left_unfinished) where the provider turned a
    /// step down for good. `NotFound` where it no longer stands. `None` for a first try.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumes: Option<String>,
}

impl NewEvent {
    /// The zone a series repeats on — see [`Event::series_zone`].
    pub fn series_zone(&self) -> Option<&str> {
        self.recurrence.as_ref().and(self.tzid.as_deref())
    }

    /// The key an earlier create of this event is found by
    /// ([`CalendarFeature::created_event_id`](crate::CalendarFeature::created_event_id)).
    /// `Unsupported` where there is nothing to look by: nobody drew one, or the event
    /// comes with a UID to keep and stands under that name instead.
    pub fn key_to_look_by(&self) -> crate::Result<&str> {
        self.key
            .as_deref()
            .filter(|_| self.uid_to_keep.is_none() && !self.keeps_invitation)
            .ok_or_else(|| {
                crate::Error::Unsupported("a new event without a key is not looked for".into())
            })
    }

    /// The event this will be in the calendar `calendar_id`, before its provider gave it an
    /// id. `now` is when that was decided. The changed occurrences of a series and a UID to
    /// keep are nothing an event says itself.
    pub fn not_yet_created(self, calendar_id: &str, now: DateTime<Utc>) -> Event {
        Event {
            id: String::new(),
            calendar_id: calendar_id.to_owned(),
            title: self.title,
            description: self.description,
            location: self.location,
            start: self.start,
            end: self.end,
            all_day: self.all_day,
            recurrence: self.recurrence,
            tzid: self.tzid,
            end_tzid: self.end_tzid,
            zones_read_only: false,
            color_label: self.color_label,
            color_hex: self.color_hex,
            reminders: self.reminders,
            sound: self.sound,
            attendees: self.attendees,
            send_invitations: self.send_invitations,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            moved_occurrences: Vec::new(),
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            original_left_in: None,
            last_look_error: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            created_at: now,
            updated_at: now,
            etag: None,
            ical_uid: None,
            organizer: self.organizer,
            organized_elsewhere: self.organized_elsewhere,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: self.invites_by_file,
            pending: None,
            was: None,
        }
    }

    /// Whether it can wait to be created: it brings no name it has to keep, and Aperio
    /// offers no invitation as a file after it. That it stands is all its key tells later
    /// ([`CalendarFeature::created_event_id`](crate::CalendarFeature::created_event_id));
    /// the occurrences that are still to be deleted or changed then, its provider finds by
    /// itself ([`Self::resumes`]).
    pub fn can_wait_to_be_made(&self) -> bool {
        self.uid_to_keep.is_none() && !self.keeps_invitation && !self.invites_by_file
    }
}

/// serde `skip_serializing_if` predicate: keep a `false` flag off the wire.
pub(crate) fn is_false(b: &bool) -> bool {
    !*b
}

impl Event {
    /// The zone a series repeats on: [`tzid`](Self::tzid) where the event
    /// repeats, `None` for a single one.
    ///
    /// This is the clock the rule is read on (its occurrences, its end, its
    /// reminders), never the zone an edge is written in: a single event's
    /// zone labels its start and changes none of that. The writers hand each
    /// edge its own zone ([`tzid`](Self::tzid), [`end_tzid`](Self::end_tzid))
    /// through `cal_core::written_zone`, one provider at a time
    /// (DESIGN-event-time-zone.md, "PR 3 in fünf Schritten"); until a
    /// provider's step, it still writes this one.
    pub fn series_zone(&self) -> Option<&str> {
        self.recurrence.as_ref().and(self.tzid.as_deref())
    }

    /// [`EventRecurrence::dates_are_rows`].
    pub fn dates_are_rows(&self) -> bool {
        let repeat = self.recurrence.as_ref();
        repeat.is_some_and(|repeat| repeat.dates_are_rows)
    }

    /// The event as a read carries it: every transient signal of a write
    /// (`send_invitations`, `keep_fields`, …) and every result of one
    /// (`deletions_not_restored`, `deletions_left`, `original_left_in`,
    /// `last_look_error`) back at its empty value, and what a host says of a change
    /// that waits.
    ///
    /// What an adapter's update returns is the event as SENT with the
    /// provider's new id and tag, not a read. A store that keeps such a row
    /// keeps it as this, or a later write built from the row would carry the
    /// signals on: a drag would mail every attendee because the save before
    /// it did (review of the group fix, 2026-11-28).
    #[must_use]
    pub fn as_read(&self) -> Event {
        Event {
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            moved_occurrences: Vec::new(),
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            pending: None,
            was: None,
            ..self.clone()
        }
    }
}

/// Recurrence rule per RFC 5545 (RRULE).
///
/// Stored as a string so adapters can pass it through verbatim; evaluation
/// happens centrally in the backend with a dedicated crate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventRecurrence {
    pub rrule: String,
    /// Exception dates that should be skipped.
    pub exceptions: Vec<DateTime<Utc>>,
    /// Its dates are rows of their own, `{series}::rid::{slot}`, each of them and not only the
    /// changed ones: a calendar of the device lays its series out itself. The rule is there to
    /// be told and changed, and nothing is shown by it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub dates_are_rows: bool,
}

impl EventRecurrence {
    pub fn new(rrule: String, exceptions: Vec<DateTime<Utc>>) -> Self {
        Self {
            rrule,
            exceptions,
            dates_are_rows: false,
        }
    }
}

/// When somebody is busy, as their provider says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeBusy {
    pub email: String,
    /// The times they are busy, none of them where they are free. `None` where the provider
    /// does not say: it does not know the address, or may not tell.
    pub slots: Option<Vec<FreeBusySlot>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeBusySlot {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

// ────────────────────────────────────────────────────────────────────────────
// Tasks & task lists
// ────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// TS only so `host_core::wire::TaskListRow` can flatten it; no `ts(export)`:
// no TypeScript reads the bare type (cleanup round, December 2026).
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct TaskList {
    pub id: String,
    pub name: String,
    pub color: Option<ContainerColor>,
    /// Optional binding to a global color label — see `Calendar.color_label`.
    #[serde(default)]
    pub color_label: Option<ColorLabelId>,
    pub default_sound: Option<SoundConfig>,
    /// For task-capable calendars (CalDAV/VTODO, local): the calendar ID.
    /// For standalone task lists: `None`.
    pub embedded_in_calendar: Option<String>,
    /// Parent project id for backends with nested projects (Vikunja,
    /// Todoist). `None` ⇒ a top-level list, or a flat backend with no
    /// nesting at all (Google Tasks, CalDAV-per-calendar, …). The id
    /// refers to another `TaskList.id` from the same adapter.
    ///
    /// `#[serde(default)]` so wire payloads written before nested
    /// projects existed deserialise into a flat (parentless) list.
    #[serde(default)]
    pub parent_id: Option<String>,
    pub read_only: bool,
}

/// A sub-grouping of tasks *within* a single task list — a Vikunja
/// bucket or a Todoist section. Distinct from a nested project
/// (`TaskList.parent_id`): sections never contain other sections and
/// never contain sub-lists, they only group the tasks of one list.
///
/// Backends without the concept (Google Tasks, CalDAV VTODO, EWS,
/// local) simply return no sections from `TasksFeature::list_sections`
/// and leave every task's `section_id` at `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Section {
    pub id: String,
    /// The `TaskList.id` this section belongs to.
    pub list_id: String,
    pub name: String,
    /// Optional binding to a global color label — see `Calendar.color_label`.
    /// Cascades to the section's tasks that carry no color of their own
    /// (resolution chain: task → section → list). A label *reference*
    /// (not a frozen hex) so recoloring the label recolors every bound
    /// section live. A purely local, Aperio-synced concept like the
    /// section itself — no provider round-trip.
    #[serde(default)]
    pub color_label: Option<ColorLabelId>,
    /// Display order within the list; lower sorts first. Mirrors the
    /// `position` Vikunja attaches to buckets and the order Todoist
    /// gives its sections.
    pub order: u32,
}

/// How many people a task adapter can hold on one task (DESIGN §9.7).
///
/// Declared because the limit is otherwise invisible until it has already
/// cost something. Todoist stores a single `assignee_id`; its adapter takes
/// `assignees[0]` and warns about the rest, so a second person picked in the
/// editor is dropped on write — the save reports success and the name is gone
/// at the next refresh. The picker has to know the limit BEFORE the user
/// spends a choice on it.
///
/// `None` is the default: an adapter that says nothing is taken at its word
/// rather than credited with an ability it would silently fail to keep — the
/// same rule `task_span` follows next door.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum TaskAssignment {
    /// The source has no notion of assigning a task to a person, or the
    /// adapter does not implement it. The picker is not offered at all.
    #[default]
    None,
    /// Exactly one person per task (Todoist's `assignee_id`).
    Single,
    /// Any number of people per task (Vikunja's assignee list, and what
    /// Microsoft Planner would offer).
    Multiple,
}

/// A user in the task domain — used as a task assignee, as a member of a
/// task list's collaborator pool, and as the connected account's own
/// identity ("me"). `id` is the provider-native user id (Vikunja numeric
/// id stringified, Todoist user id, …); `name` is a display label;
/// `email` is best-effort (some providers omit it from the user listing).
/// See DESIGN §9.7 "Aufgaben-Zuweisung an andere Nutzer".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskUser {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
}

/// Permission level on a task-list share (Vikunja `0/1/2`). Adapters
/// without per-share roles (Todoist) report `None` on the share.
/// See DESIGN §9.7 "Mitglieder-/Freigabe-Verwaltung".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum MemberRight {
    Read,
    Write,
    Admin,
}

/// One membership/share row of a task list: who has access, at what
/// right (if the backend models roles), and whether the invitation is
/// still pending acceptance (Todoist email invites are `pending` until
/// accepted). Distinct from `TaskUser` in the assignee pool — this is
/// the *editable* share list, not the effective members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskListShare {
    pub user: TaskUser,
    #[serde(default)]
    pub right: Option<MemberRight>,
    #[serde(default)]
    pub pending: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Task {
    pub id: String,
    pub list_id: String,
    pub title: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    /// Aperio-only "effort" estimate (small/medium/large), modelled exactly
    /// like `priority`. No external provider has a native effort field, so on
    /// an external list it rides the AperioExtras bag (`extras.rs`); on a local
    /// list it's an ordinary column. `#[serde(default)]` so task JSON synced
    /// before this field existed still deserializes (→ `Medium`).
    #[serde(default)]
    pub effort: TaskEffort,

    // Scheduling
    //
    // The previous `deadline_type` enum is gone — what used to be
    // `type='on'` is now expressed by setting `scheduled_date` (and
    // optionally `scheduled_time`); what used to be `type='by'` is
    // the only deadline semantic left, expressed via `deadline_date`
    // (+ optional `deadline_time`).
    //
    // A task may have either, both, or neither set. Both means
    // "I plan to do it on `scheduled_date`, and it must be done by
    // `deadline_date`" — the deadline is the backstop, the schedule
    // is the working day.
    //
    // `*_time` fields require their matching `*_date` to be set;
    // the DB enforces this via CHECK constraints (migration 0006).
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_time: Option<NaiveTime>,
    /// When the planned block ENDS, on the scheduled day.
    ///
    /// `scheduled_time` says when the user means to start; this says when they
    /// mean to stop, so a planned task can occupy a span in the calendar the
    /// way an event does rather than sitting at a single point. Requires
    /// `scheduled_time` — an end without a start is not a block — and must be
    /// later than it; writers drop it otherwise instead of storing a span that
    /// runs backwards.
    ///
    /// An END and not a duration, because that is the shape the sources with a
    /// real span keep (CalDAV's `DTSTART`..`DUE` / `DURATION` pair, Vikunja's
    /// `end_date`) and the shape a calendar grid draws. Todoist is the one that
    /// stores an amount plus a unit, and its adapter derives that from the two
    /// ends rather than the core carrying both shapes.
    ///
    /// Not every source can hold one; those that cannot declare
    /// `task_span: false` and the UI does not offer it.
    /// `#[serde(default)]` so task JSON synced before this field existed still
    /// deserializes (→ `None`).
    #[serde(default)]
    pub scheduled_end_time: Option<NaiveTime>,
    pub deadline_date: Option<NaiveDate>,
    pub deadline_time: Option<NaiveTime>,
    /// Aperio-only per-task override for the day-start deadline countdown:
    /// "remind me this many days before *this* task's `deadline_date`",
    /// overriding the global `tasks.deadlineCountdownDays` for this task.
    /// `None` ⇒ use the global default. No external provider has a native
    /// home for it, so on an external list it rides the AperioExtras bag
    /// (`extras.rs`); on a local list it's an ordinary column.
    /// `#[serde(default)]` so task JSON synced before this field existed
    /// still deserializes (→ `None`).
    #[serde(default)]
    pub deadline_reminder_days: Option<i64>,

    pub recurrence: Option<TaskRecurrence>,
    /// Read-only: it repeats, in a way Aperio cannot read. Then `recurrence` is none, and a
    /// save leaves the repeat with the provider as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub unread_repeat: Option<UnreadRepeat>,
    /// DESIGN §9.12: a backlog task surfaces in the active backlog only
    /// on/after this date (the recurrence "resurface" trigger). `None` ⇒
    /// visible now. Until then it lives in the "Zukünftig" group.
    #[serde(default)]
    pub resurface_date: Option<NaiveDate>,
    /// Where a repeating task was moved from ([`crate::spawn::note_moves`]).
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<MovedFrom>", optional))]
    pub moved_from: MovedFrom,
    /// DESIGN §9.12: stable id of the recurring series this instance
    /// belongs to, so two Aperio clients on a shared list don't each spawn
    /// the next instance. `None` ⇒ not part of a managed series.
    #[serde(default)]
    pub series_id: Option<String>,
    pub parent_id: Option<String>,
    /// Section (Vikunja bucket / Todoist section) this task is filed
    /// under within its list. `None` ⇒ ungrouped, or a backend with no
    /// sections. Refers to a `Section.id` whose `list_id == self.list_id`.
    #[serde(default)]
    pub section_id: Option<String>,
    pub color_label: Option<ColorLabelId>,
    pub reminders: Vec<Reminder>,
    pub sound: Option<SoundConfig>,
    /// Users this task is assigned to. Empty ⇒ unassigned. Multi-valued;
    /// single-assignee backends (Todoist) take the first and warn on the
    /// rest. Read/written through the adapter's normal task get/create/
    /// update — rides serde, no separate FFI surface. See DESIGN §9.7.
    #[serde(default)]
    pub assignees: Vec<TaskUser>,

    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub etag: Option<String>,
    /// As [`Event::original_left_in`], of a move to another list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_left_in: Option<OriginalLeft>,
    /// Transient read-only result of a create asked to keep what landed
    /// ([`NewTask::keep_what_landed`], a move's copy): the parts a later
    /// request of the create could not write after the task itself stood.
    /// The move still finishes; the surfaces say what to set again (Toni,
    /// 2026-12-16). Empty everywhere else. NOT persisted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
    /// Transient read-only: a change of this task has not reached its provider
    /// ([`crate::operation`]). Set only on the rows a host shows; no provider
    /// and no store ever holds it, and a save ignores what it is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<crate::operation::PendingMark>,
    /// Transient read-only: the name Aperio gave this task until its provider has it
    /// ([`crate::operation::own_name`]), and for some weeks after. What a surface shows or
    /// holds under that name is this one. The same as `id` while it is still to be
    /// created. Set where `pending` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

/// A part of a task a provider writes in a request of its own after the task
/// itself is created, and so can miss while the task stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum TaskPart {
    /// The people it is assigned to (Vikunja).
    Assignees,
    /// The section it is filed under (Vikunja's bucket).
    Section,
    /// The task it is a subtask of (Vikunja's relation).
    Parent,
    /// Its status, written by a close of its own (Todoist).
    Status,
}

/// A part a created task stands without, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LeftOut {
    pub part: TaskPart,
    /// The error the part's request met, as its object (stage 2-3d) —
    /// never wrapped as a later step, since the part already names the step.
    /// `None` when the provider took the request but filed the part
    /// elsewhere, or the people of the list it left are not the new
    /// list's, so there is no error to say. Read as every error object
    /// is read ([`crate::WriteError::parts_of`]): a cause this reader cannot
    /// read is none, never a failed answer for a task that stands.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "left_out_cause"
    )]
    pub cause: Option<crate::WriteError>,
}

/// A left-out part's cause as [`LeftOut::new`] writes it: read through
/// `From`, so its facts hold together, and without a wait.
fn cause_of(err: crate::WriteError) -> crate::WriteError {
    crate::Error::from(crate::WriteError {
        wait_ms: None,
        ..err
    })
    .to_write_error()
}

/// [`LeftOut::cause`] as every error object is read: a value that is no
/// error object reads as no cause.
fn left_out_cause<'de, D>(deserializer: D) -> Result<Option<crate::WriteError>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .as_ref()
        .and_then(crate::WriteError::parts_of)
        .map(|(_, err)| cause_of(err)))
}

impl LeftOut {
    /// `part`, left out because its request met `err` after the task stood:
    /// its object, as a shell reads it ([`crate::Error::to_write_error`]).
    /// A busy refusal comes without the wait it named (§9.4.5a): the task
    /// stands, so nothing waits for it, as for every busy answer swallowed
    /// where the result stands.
    pub fn new(part: TaskPart, err: &crate::Error) -> Self {
        Self {
            part,
            cause: Some(cause_of(err.to_write_error())),
        }
    }

    /// `part`, which it is without though no request failed ([`Self::cause`]).
    pub fn unexplained(part: TaskPart) -> Self {
        Self { part, cause: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct NewTask {
    pub title: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    /// See `Task::effort`. `#[serde(default)]` → `Medium` when absent.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<TaskEffort>", optional))]
    pub effort: TaskEffort,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_time: Option<NaiveTime>,
    /// End of the planned block — see [`Task::scheduled_end_time`].
    #[serde(default)]
    pub scheduled_end_time: Option<NaiveTime>,
    pub deadline_date: Option<NaiveDate>,
    pub deadline_time: Option<NaiveTime>,
    /// See `Task::deadline_reminder_days`. `#[serde(default)]` → `None` when
    /// absent.
    #[serde(default)]
    pub deadline_reminder_days: Option<i64>,
    pub recurrence: Option<TaskRecurrence>,
    /// See `Task::resurface_date` (DESIGN §9.12).
    #[serde(default)]
    pub resurface_date: Option<NaiveDate>,
    /// See `Task::moved_from`.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<MovedFrom>", optional))]
    pub moved_from: MovedFrom,
    /// See `Task::series_id` (DESIGN §9.12).
    #[serde(default)]
    pub series_id: Option<String>,
    pub parent_id: Option<String>,
    /// Section to file the new task under; see `Task::section_id`.
    #[serde(default)]
    pub section_id: Option<String>,
    pub color_label: Option<ColorLabelId>,
    pub reminders: Vec<Reminder>,
    pub sound: Option<SoundConfig>,
    /// Assignees to set on the new task (see `Task::assignees`). Empty ⇒
    /// unassigned. Adapters clamp to their capability.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Vec<TaskUser>>", optional))]
    pub assignees: Vec<TaskUser>,
    /// Hand the task back once it stands, even when a later request of the
    /// create fails: the row names what it is without ([`Task::left_out`])
    /// instead of the create answering an error. A move asks for it — its
    /// copy stands, so the move finishes and the original goes (Toni,
    /// 2026-12-16). Every other create leaves it off and keeps the error
    /// (decision 277). Not stored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub keep_what_landed: bool,
    /// Names this one creation, a UUID, with dashes or without. The host draws it once
    /// and hands in the same one with every further try. An adapter gives it to its provider
    /// where that can keep it, so a try whose answer was lost makes no second task and
    /// [`TasksFeature::created_task_id`](crate::TasksFeature::created_task_id) can say whether
    /// it stands. `None` where nobody asks later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl NewTask {
    /// All that `task` says, as a task to create: its section and the people it
    /// names included, so for a move `task` is the row as the new list is to have
    /// it. It asks for the task back once it stands ([`Self::keep_what_landed`]).
    pub fn copy_of(task: &Task) -> Self {
        Self {
            keep_what_landed: true,
            key: None,
            assignees: task.assignees.clone(),
            title: task.title.clone(),
            description: task.description.clone(),
            status: task.status,
            priority: task.priority,
            effort: task.effort,
            scheduled_date: task.scheduled_date,
            scheduled_time: task.scheduled_time,
            scheduled_end_time: task.scheduled_end_time,
            deadline_date: task.deadline_date,
            deadline_time: task.deadline_time,
            deadline_reminder_days: task.deadline_reminder_days,
            recurrence: task.recurrence.clone(),
            resurface_date: task.resurface_date,
            moved_from: task.moved_from,
            series_id: task.series_id.clone(),
            parent_id: task.parent_id.clone(),
            section_id: task.section_id.clone(),
            color_label: task.color_label.clone(),
            reminders: task.reminders.clone(),
            sound: task.sound.clone(),
        }
    }

    /// The task this will be in the list `list_id`, before its provider gave it an
    /// id. `now` is when that was decided.
    pub fn not_yet_created(self, list_id: &str, now: DateTime<Utc>) -> Task {
        Task {
            id: String::new(),
            list_id: list_id.to_owned(),
            completed_at: (self.status == TaskStatus::Completed).then_some(now),
            title: self.title,
            description: self.description,
            status: self.status,
            priority: self.priority,
            effort: self.effort,
            scheduled_date: self.scheduled_date,
            scheduled_time: self.scheduled_time,
            scheduled_end_time: self.scheduled_end_time,
            deadline_date: self.deadline_date,
            deadline_time: self.deadline_time,
            deadline_reminder_days: self.deadline_reminder_days,
            recurrence: self.recurrence,
            unread_repeat: None,
            resurface_date: self.resurface_date,
            moved_from: self.moved_from,
            series_id: self.series_id,
            parent_id: self.parent_id,
            section_id: self.section_id,
            color_label: self.color_label,
            reminders: self.reminders,
            sound: self.sound,
            assignees: self.assignees,
            created_at: now,
            updated_at: now,
            etag: None,
            original_left_in: None,
            left_out: Vec::new(),
            pending: None,
            was: None,
        }
    }
}

impl Task {
    /// Whether it repeats, by a rule Aperio reads or by one it does not.
    pub fn repeats(&self) -> bool {
        self.recurrence.is_some() || self.unread_repeat.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum TaskStatus {
    Open,
    InProgress,
    Completed,
    Cancelled,
}

impl TaskStatus {
    /// Whether nothing is left to do: done, or called off.
    #[must_use]
    pub const fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum TaskPriority {
    Low,
    Medium,
    High,
}

/// Aperio-only effort estimate, modelled exactly like `TaskPriority` (three
/// levels). `Default` is `Medium` — the neutral middle — so `#[serde(default)]`
/// fields and task JSON synced before this field existed resolve to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum TaskEffort {
    Small,
    #[default]
    Medium,
    Large,
}

/// Which days the turn of a repeating task had before it was carried over, dragged or put off.
/// Its repeat goes on from those ([`crate::spawn::note_moves`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MovedFrom {
    #[serde(default)]
    pub scheduled: Option<MovedDay>,
    #[serde(default)]
    pub deadline: Option<MovedDay>,
}

/// A day of a task that was moved. That says nothing any more once the task has another one
/// than `to`: whoever moved it there knew nothing of this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MovedDay {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    /// The deadline its turn has, for one that was taken off its planned day: nothing else
    /// tells then that somebody moved it on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub due: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskRecurrence {
    pub frequency: RecurrenceFrequency,
    pub interval: u32,
    pub day_of_week: Option<Vec<Weekday>>,
    pub day_of_month: Option<u8>,
    pub end: Option<RecurrenceEnd>,
    /// DESIGN §9.12: from when the next instance is computed. Defaults to
    /// `FromDate` so existing rules behave as before.
    #[serde(default)]
    pub anchor: RecurrenceAnchor,
    /// DESIGN §9.12: where the next instance lands. Defaults to `Schedule`.
    #[serde(default)]
    pub placement: RecurrencePlacement,
    /// DESIGN §9.12: explicit (month, day) triggers, e.g. April 1 + Oct 1.
    /// When `Some`, these drive the schedule instead of frequency/interval.
    #[serde(default)]
    pub fixed_dates: Option<Vec<MonthDay>>,
}

/// What a provider says of a repeat that Aperio cannot read as a [`TaskRecurrence`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "as", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum UnreadRepeat {
    /// The text of an RFC 5545 rule.
    Rule { rrule: String },
    /// The words of whoever set it.
    Said { text: String },
    /// Only that it repeats.
    Unsaid,
}

/// DESIGN §9.12: anchor for a recurring task's next occurrence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum RecurrenceAnchor {
    /// Advance from the task's own date (today's behavior).
    #[default]
    FromDate,
    /// Advance from when the task was completed (org-mode `.+`).
    FromCompletion,
}

/// DESIGN §9.12: where a recurring task's next instance is placed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum RecurrencePlacement {
    /// The next instance gets the computed date (today's behavior).
    #[default]
    Schedule,
    /// The next instance is undated and surfaces in the backlog (gated by
    /// the task's `resurface_date`).
    Backlog,
}

/// A yearless calendar anchor — e.g. `{ month: 4, day: 1 }` for "April 1".
/// See DESIGN §9.12 (seasonal tasks with fixed dates).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MonthDay {
    pub month: u8,
    pub day: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum RecurrenceFrequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    /// Its two letters in an RRULE.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Monday => "MO",
            Self::Tuesday => "TU",
            Self::Wednesday => "WE",
            Self::Thursday => "TH",
            Self::Friday => "FR",
            Self::Saturday => "SA",
            Self::Sunday => "SU",
        }
    }
}

impl Weekday {
    /// The word it crosses as, and its name stands under in the locale files.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Monday => "monday",
            Self::Tuesday => "tuesday",
            Self::Wednesday => "wednesday",
            Self::Thursday => "thursday",
            Self::Friday => "friday",
            Self::Saturday => "saturday",
            Self::Sunday => "sunday",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum RecurrenceEnd {
    Never,
    After { occurrences: u32 },
    OnDate { date: NaiveDate },
}

// ────────────────────────────────────────────────────────────────────────────
// Contacts (DESIGN.md §10)
// ────────────────────────────────────────────────────────────────────────────

/// An address book — the contacts equivalent of `Calendar` and `TaskList`.
/// Every `Contact` belongs to exactly one list.
///
/// Sticking the contacts under their own container surface (rather than
/// flattening them under the account) keeps the model coherent with the
/// rest of the app: the sidebar tree still has one section per provider
/// → one node per container → leaf items, and per-list overrides work
/// (e.g. "include in autocomplete" can flip on a list at a time).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactList {
    pub id: String,
    pub name: String,
    /// Key into the texts of the adapter's manifest, for a list the provider has no name
    /// for. [`Self::name`] is what it is called without them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(skip))]
    pub name_key: Option<String>,
    pub color: Option<ContainerColor>,
    /// Optional binding to a global color label — see `Calendar.color_label`.
    #[serde(default)]
    pub color_label: Option<ColorLabelId>,
    /// Read-only address books (provider-curated lists like "Other
    /// contacts" on Google) can't be modified. Defaults to `false`
    /// for user-owned lists.
    pub read_only: bool,
    /// What it cannot keep of a contact.
    #[serde(default, skip_serializing_if = "ContactLimits::is_none")]
    pub limits: ContactLimits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Contact {
    pub id: String,
    /// Container reference — the address book this contact lives in.
    pub list_id: String,
    /// Display name as the user wants to see it ("Max Mustermann").
    /// Required: a contact with no display name is a row we wouldn't
    /// know how to render in the picker.
    pub display_name: String,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    /// Honorific name PREFIX — titles spoken before the name ("Prof. Dr.").
    /// vCard `N` component 4, Google People `names[].honorificPrefix`, Graph
    /// `title`. EWS only surfaces it inside the read-only `CompleteName`
    /// wrapper, so the EWS adapter neither reads nor writes it.
    #[serde(default)]
    pub name_prefix: Option<String>,
    /// Honorific name SUFFIX — generational or credential tails ("jun.",
    /// "M.D."). vCard `N` component 5, Google People
    /// `names[].honorificSuffix`, Graph `generation`. Same EWS caveat as the
    /// prefix.
    #[serde(default)]
    pub name_suffix: Option<String>,
    /// Organisation / company name. Free-form, multi-valued in
    /// providers like Google but Aperio keeps it scalar for now —
    /// the autocomplete picker only needs the primary value.
    pub organization: Option<String>,
    pub emails: Vec<ContactValue>,
    pub phone_numbers: Vec<ContactValue>,
    /// Websites. Same labelled shape as the other channels; maps to vCard
    /// `URL`, Google People `urls[]`, EWS `BusinessHomePage` (one slot) and
    /// Graph `businessHomePage` / `personalWebsite`.
    #[serde(default)]
    pub urls: Vec<ContactValue>,
    pub birthday: Option<NaiveDate>,
    /// Wedding / partnership anniversary. vCard `ANNIVERSARY` (4.0) or
    /// `X-ANNIVERSARY` (3.0), EWS `WeddingAnniversary`, Graph
    /// `weddingAnniversary`, Google People `events[]` with type
    /// `"anniversary"`.
    #[serde(default)]
    pub anniversary: Option<NaiveDate>,
    /// Job title. vCard `TITLE`, EWS `JobTitle`, Graph `jobTitle`, Google
    /// People `organizations[].title`.
    #[serde(default)]
    pub job_title: Option<String>,
    /// Department within the organisation. vCard folds it into `ORG`'s second
    /// component; EWS, Graph and Google all have a field of their own.
    #[serde(default)]
    pub department: Option<String>,
    /// Free-form notes the user (or the provider's UI) attached to
    /// the contact. Surfaced verbatim in the contact dialog; not
    /// indexed for autocomplete.
    pub notes: Option<String>,
    /// Group membership marker (DESIGN.md §10 distribution lists).
    /// `None` ⇒ this is a regular person-contact.
    /// `Some(members)` ⇒ this is a distribution list / address-book
    /// group, with the listed members in declared order. An empty
    /// `Vec` is still a group (a freshly created empty group),
    /// distinguishable from a person via the `Some` wrapper.
    ///
    /// On the wire each provider has its own group convention:
    ///   - EWS uses a separate `<t:DistributionList>` item type
    ///     alongside `<t:Contact>` in the same folder
    ///   - vCard 4.0 uses `KIND:group` + `MEMBER:mailto:…`
    ///   - vCard 3.0 (Apple / older servers) uses
    ///     `X-ADDRESSBOOKSERVER-KIND:group` +
    ///     `X-ADDRESSBOOKSERVER-MEMBER`
    ///
    /// All three funnel into this one field so the rest of the
    /// stack stays group-agnostic.
    ///
    /// **Serialization note:** we deliberately keep this field on
    /// the wire even when `None` (no `skip_serializing_if`). The
    /// frontend's group / person discriminator is a `!== null`
    /// check; if serde omitted the field instead, the value
    /// would arrive as `undefined`, satisfy `!== null`, and then
    /// crash on `.members.length`. Keep it explicit.
    #[serde(default)]
    pub members: Option<Vec<GroupMember>>,
    /// Photo presence flag. `true` ⇒ the contact has an avatar
    /// stored on the source (CardDAV PHOTO body, EWS
    /// ContactPicture attachment, local SQLite BLOB). The bytes
    /// themselves are pulled lazily via
    /// `ContactsFeature::get_contact_photo` so listings and the
    /// attendees picker stay cheap — a 1000-contact pull doesn't
    /// haul a megabyte of JPEGs across the wire.
    #[serde(default)]
    pub has_photo: bool,
    /// Postal addresses (DESIGN.md §10, vCard ADR).
    /// Maps to vCard `ADR`, EWS `PhysicalAddresses/Entry`, Google
    /// People `addresses[]`, and MS Graph
    /// `homeAddress` / `businessAddress` / `otherAddress`. Empty
    /// `Vec` ⇒ the contact has no postal addresses on record;
    /// `default` on serde means older wire payloads (pre-Phase
    /// 10l) deserialise into an empty list without complaining.
    #[serde(default)]
    pub addresses: Vec<ContactAddress>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub etag: Option<String>,
    /// Transient read-only: a change of this contact has not reached its provider,
    /// as [`Task::pending`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<crate::operation::PendingMark>,
    /// Transient read-only: the name Aperio gave the contact, as [`Task::was`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    /// As [`Event::original_left_in`], of a move to another address book.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_left_in: Option<OriginalLeft>,
}

/// One labelled value on a contact — an email address, a phone number, a
/// website.
///
/// The label is free-form for the same reason `ContactAddress::label` is:
/// vCard lets a TYPE parameter say anything, and a fixed enum would throw away
/// whatever the user actually wrote in another client. The common slots
/// (`"home"`, `"work"`, `"mobile"`, `"fax"`, `"other"`) round-trip everywhere;
/// each adapter normalises its own vocabulary into them.
///
/// What each wire format calls the same thing:
///   - **vCard** puts it in a `TYPE` parameter (`TEL;TYPE=HOME,VOICE:…`), and
///     Apple adds an `X-ABLabel` group for anything outside the standard set.
///   - **Google People** has a `type` string per entry, plus `formattedType`.
///   - **EWS** has no label field: it has KEYED SLOTS (`MobilePhone`,
///     `HomePhone`, `BusinessPhone`, `OtherTelephone`; `EmailAddress1..3`).
///     The key IS the label, which is why labelling the model fits Exchange
///     rather than fighting it — the adapter used to read those keys and throw
///     them away, filling the slots positionally on write.
///   - **MS Graph** is the same idea with named collections
///     (`businessPhones[]`, `homePhones[]`, `mobilePhone`).
///
/// A label the target cannot express falls into its "other" slot, and where
/// there is no such slot the value still travels — the label is the part that
/// is lost, never the address or the number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[cfg_attr(
    feature = "ts-export",
    derive(ts_rs::TS),
    // What it reads, too: a contact stored before labels existed has bare strings.
    ts(
        export,
        rename = "WireContactValue",
        type = "string | { value: string; label?: string | null }"
    )
)]
pub struct ContactValue {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ContactValue {
    /// A value with no label — what a plain string used to mean.
    pub fn bare(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: None,
        }
    }
}

impl PartialEq<str> for ContactValue {
    /// Compares the VALUE. A label is how the user filed the number, not what
    /// the number is, so "does this contact have this address" is a question
    /// about the value alone.
    fn eq(&self, other: &str) -> bool {
        self.value == other
    }
}

impl PartialEq<&str> for ContactValue {
    fn eq(&self, other: &&str) -> bool {
        self.value == *other
    }
}

impl PartialEq<String> for ContactValue {
    fn eq(&self, other: &String) -> bool {
        &self.value == other
    }
}

impl From<String> for ContactValue {
    /// A bare value carries no label — the same meaning the wire's bare-string
    /// form has, and what most fixtures and quick constructions mean.
    fn from(value: String) -> Self {
        Self { value, label: None }
    }
}

impl From<&str> for ContactValue {
    fn from(value: &str) -> Self {
        Self::bare(value)
    }
}

impl<'de> Deserialize<'de> for ContactValue {
    /// Accepts BOTH shapes: the object this type serialises to, and the bare
    /// string every contact was stored and synced as before labels existed.
    ///
    /// Not a nicety — sync payloads and the local store are full of the old
    /// shape, and a device still running the older build keeps sending it. A
    /// strict decoder would drop those contacts' emails and phone numbers on
    /// the floor and call it a schema change.
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Bare(String),
            Labelled {
                value: String,
                #[serde(default)]
                label: Option<String>,
            },
        }
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Bare(value) => ContactValue { value, label: None },
            Wire::Labelled { value, label } => ContactValue {
                value,
                // An empty label is no label; it would otherwise render as a
                // nameless chip and travel to providers as an empty TYPE.
                label: label.filter(|l| !l.trim().is_empty()),
            },
        })
    }
}

/// One postal address attached to a contact. The shape is the
/// least-common-denominator across the four wire formats we
/// translate to:
///
///   - **vCard ADR** (RFC 6350 §6.3.1) has seven semicolon-
///     separated components: po-box; extended-address; street;
///     locality; region; postal-code; country-name. We fold
///     po-box + extended into `street` because Aperio's input
///     surface is a single multi-line text field — the
///     distinction matters to formal mailing software, not to
///     a calendar app's contact picker.
///   - **Google People API** has the same five-field flat shape
///     (`streetAddress` / `city` / `region` / `postalCode` /
///     `country`) plus a `type` string ("home" / "work" /
///     "other") that we round-trip in `label`.
///   - **MS Graph** flattens into three named slots (homeAddress,
///     businessAddress, otherAddress), each holding the five
///     fields. We map our `label` onto that slot name on the
///     write side.
///   - **EWS** uses `PhysicalAddresses/Entry[Key]` with
///     Street/City/State/PostalCode/CountryOrRegion children;
///     same structure.
///
/// `label` is a free-form string but the four convention slots
/// (`"home"`, `"work"`, `"other"`, `"work"` ↔ `"business"`) round-
/// trip on every adapter that distinguishes them. Unknown labels
/// fall through as the third "other" slot where the wire format
/// requires a choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactAddress {
    /// Category tag — `"home"` / `"work"` / `"other"`. Free-form
    /// because vCard 4 allows arbitrary TYPE parameter values; the
    /// adapter mappers normalise the common slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Street + house number, optionally including apt / extended
    /// line. Kept as one field rather than split because the UI
    /// only renders a single multi-line input — splitting would
    /// force a confusing per-line decision on the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub street: Option<String>,
    /// Locality / city / town.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    /// Region / state / province / county. Province-shaped data
    /// in EU contexts is fine here too — adapters that don't
    /// model the field (e.g. CardDAV servers that only carry
    /// locality) emit a placeholder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// Postal code / ZIP / Postleitzahl.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub postal_code: Option<String>,
    /// Country name as a string. We deliberately avoid an
    /// enum-of-ISO-codes — vCard transports country names
    /// verbatim and forcing a code dictionary would lose data on
    /// the read side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
}

/// One member of a group: whom its provider names, or an address somebody typed. Whoever it is
/// may stand in another book, at another server, or nowhere as a contact.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GroupMember {
    /// The name shown, where one is known.
    pub name: Option<String>,
    /// The mail address. Empty where the provider knows the member without one.
    pub email: String,
    /// What the provider calls the member, where that is more than an address. Only the provider
    /// can read it, and only in the group it came with. Whoever was typed has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub reference: Option<String>,
}

/// The year of a birthday or an anniversary of which nobody said one. Apple and Outlook
/// write it like that. It is a leap year.
pub const YEAR_UNSAID: i32 = 1604;

/// Whether nobody said the year of `day`.
pub fn has_no_year(day: NaiveDate) -> bool {
    chrono::Datelike::year(&day) == YEAR_UNSAID
}

impl GroupMember {
    /// The name to say, or else the address.
    pub fn called(&self) -> String {
        let name = self.name.as_deref().map(str::trim);
        name.filter(|name| !name.is_empty())
            .unwrap_or(&self.email)
            .to_owned()
    }

    /// Whether both are the same member: to the provider, or else by the address, or by the name
    /// where neither has one.
    pub fn is_same_as(&self, other: &Self) -> bool {
        if let (Some(one), Some(other)) = (&self.reference, &other.reference) {
            return one == other;
        }
        let address = |member: &Self| member.email.trim().to_lowercase();
        let (mine, others) = (address(self), address(other));
        mine == others && (!mine.is_empty() || self.called() == other.called())
    }
}

/// Payload for creating a new contact. Mirrors `NewTask` / `NewEvent`:
/// no server-assigned ids, no timestamps — the adapter fills those
/// in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct NewContact {
    pub display_name: String,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    /// Honorific name prefix / suffix — see [`Contact::name_prefix`].
    #[serde(default)]
    pub name_prefix: Option<String>,
    #[serde(default)]
    pub name_suffix: Option<String>,
    pub organization: Option<String>,
    pub emails: Vec<ContactValue>,
    pub phone_numbers: Vec<ContactValue>,
    /// Websites. Same labelled shape as the other channels; maps to vCard
    /// `URL`, Google People `urls[]`, EWS `BusinessHomePage` (one slot) and
    /// Graph `businessHomePage` / `personalWebsite`.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Vec<ContactValue>>", optional))]
    pub urls: Vec<ContactValue>,
    pub birthday: Option<NaiveDate>,
    /// Wedding / partnership anniversary. vCard `ANNIVERSARY` (4.0) or
    /// `X-ANNIVERSARY` (3.0), EWS `WeddingAnniversary`, Graph
    /// `weddingAnniversary`, Google People `events[]` with type
    /// `"anniversary"`.
    #[serde(default)]
    pub anniversary: Option<NaiveDate>,
    /// Job title. vCard `TITLE`, EWS `JobTitle`, Graph `jobTitle`, Google
    /// People `organizations[].title`.
    #[serde(default)]
    pub job_title: Option<String>,
    /// Department within the organisation. vCard folds it into `ORG`'s second
    /// component; EWS, Graph and Google all have a field of their own.
    #[serde(default)]
    pub department: Option<String>,
    pub notes: Option<String>,
    /// Postal addresses, same shape as `Contact::addresses`.
    #[serde(default)]
    #[cfg_attr(
        feature = "ts-export",
        ts(as = "Option<Vec<ContactAddress>>", optional)
    )]
    pub addresses: Vec<ContactAddress>,
    /// See `Contact::members`. `Some(empty vec)` creates a new
    /// distribution list with no initial members; `None` creates a
    /// person-contact (the common case).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<GroupMember>>,
    /// Optional avatar to attach on create. `None` ⇒ no photo;
    /// `Some` ⇒ the adapter writes the bytes through the same
    /// path `set_contact_photo` would. Carrying the photo on
    /// create lets a "new contact with photo" gesture land as a
    /// single command rather than a create-then-upload pair the
    /// caller has to keep transactionally consistent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<ContactPhoto>,
    /// Names this one creation, as [`NewTask::key`] does.
    /// [`ContactsFeature::created_contact_id`](crate::ContactsFeature::created_contact_id)
    /// asks for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl Contact {
    /// Whether a search for `needle`, which is in lower case, finds it: by its name, its
    /// organization or an e-mail address. For where the provider cannot search itself.
    pub fn matches(&self, needle: &str) -> bool {
        let names = [
            Some(&self.display_name),
            self.given_name.as_ref(),
            self.family_name.as_ref(),
            self.organization.as_ref(),
        ];
        let emails = self.emails.iter().map(|email| &email.value);
        let mut texts = names.into_iter().flatten().chain(emails);
        texts.any(|text| text.to_lowercase().contains(needle))
    }
}

/// `members` without what the provider of their group calls them, which no other one knows.
fn names_alone(members: &[GroupMember]) -> Vec<GroupMember> {
    let alone = |member: &GroupMember| GroupMember {
        reference: None,
        ..member.clone()
    };
    members.iter().map(alone).collect()
}

impl NewContact {
    /// All that `contact` says, as a contact to create with the picture `photo`. A group
    /// has none.
    pub fn copy_of(contact: &Contact, photo: Option<ContactPhoto>) -> Self {
        Self {
            display_name: contact.display_name.clone(),
            given_name: contact.given_name.clone(),
            family_name: contact.family_name.clone(),
            name_prefix: contact.name_prefix.clone(),
            name_suffix: contact.name_suffix.clone(),
            organization: contact.organization.clone(),
            emails: contact.emails.clone(),
            phone_numbers: contact.phone_numbers.clone(),
            urls: contact.urls.clone(),
            birthday: contact.birthday,
            anniversary: contact.anniversary,
            job_title: contact.job_title.clone(),
            department: contact.department.clone(),
            notes: contact.notes.clone(),
            addresses: contact.addresses.clone(),
            members: contact.members.as_deref().map(names_alone),
            photo: photo.filter(|_| contact.members.is_none()),
            key: None,
        }
    }

    /// The contact this will be in the book `list_id`, before its provider gave it an
    /// id. `now` is when that was decided.
    pub fn not_yet_created(self, list_id: &str, now: DateTime<Utc>) -> Contact {
        Contact {
            id: String::new(),
            list_id: list_id.to_owned(),
            display_name: self.display_name,
            given_name: self.given_name,
            family_name: self.family_name,
            name_prefix: self.name_prefix,
            name_suffix: self.name_suffix,
            organization: self.organization,
            emails: self.emails,
            phone_numbers: self.phone_numbers,
            urls: self.urls,
            birthday: self.birthday,
            anniversary: self.anniversary,
            job_title: self.job_title,
            department: self.department,
            notes: self.notes,
            members: self.members,
            has_photo: self.photo.is_some(),
            addresses: self.addresses,
            created_at: now,
            updated_at: now,
            etag: None,
            pending: None,
            was: None,
            original_left_in: None,
        }
    }
}

/// Binary avatar attached to a contact. Carried inline in
/// `NewContact` on create and shuttled across
/// `ContactsFeature::get_contact_photo` / `set_contact_photo` on
/// read / update; pulled lazily so it doesn't bloat listings.
///
/// `content_type` is a MIME type — we expect `image/jpeg`,
/// `image/png`, or `image/gif` in practice (the three EWS's
/// `ContactPicture.jpg` attachment slot and vCard `PHOTO`
/// property formally permit, and the three the frontend's file
/// picker filters down to).
///
/// `data` is the raw bytes. JSON serialisation uses base64 so the
/// payload travels through the Tauri IPC without ballooning into
/// the giant integer-array shape `Vec<u8>` produces by default —
/// every adapter and the command layer agree on this single
/// encoding via the `serialize_with` / `deserialize_with`
/// helpers below.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactPhoto {
    pub content_type: String,
    #[serde(serialize_with = "serialize_b64", deserialize_with = "deserialize_b64")]
    #[cfg_attr(feature = "ts-export", ts(type = "string"))]
    pub data: Vec<u8>,
}

fn serialize_b64<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    s.serialize_str(&encoded)
}

fn deserialize_b64<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    let s = String::deserialize(d)?;
    base64::engine::general_purpose::STANDARD
        .decode(s.as_bytes())
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod calendar_zone_tests {
    use super::*;

    /// A listing or snapshot written before the calendars said anything about
    /// zones (T8) reads as every zone, an end zone, no occurrence zone and a
    /// zone a save can take away: what nothing refused before, and nothing
    /// written that a reader would not keep (F1).
    #[test]
    fn an_older_calendar_reads_the_zone_defaults() {
        let old: Calendar = serde_json::from_value(serde_json::json!({
            "id": "work", "name": "Work", "color": null, "read_only": false
        }))
        .unwrap();
        assert_eq!(old.time_zones, CalendarZones::Every);
        assert!(old.end_zone);
        assert!(!old.occurrence_zone);
        assert!(old.clears_zone);
    }

    /// What a calendar says goes out under the names the editors read
    /// (`calendarZonesOf`, `shared/seriesZoneForm.ts`) and comes back as said.
    #[test]
    fn a_calendar_says_its_zones_under_the_names_the_editors_read() {
        let said: Calendar = serde_json::from_value(serde_json::json!({
            "id": "work", "name": "Work", "color": null, "read_only": false,
            "time_zones": ["Europe/Berlin"], "end_zone": false, "occurrence_zone": true,
            "clears_zone": false
        }))
        .unwrap();
        assert_eq!(
            said.time_zones,
            CalendarZones::Only(vec!["Europe/Berlin".to_string()])
        );
        assert!(!said.end_zone);
        assert!(said.occurrence_zone);
        assert!(!said.clears_zone);
        let json = serde_json::to_value(&said).unwrap();
        assert_eq!(json["time_zones"], serde_json::json!(["Europe/Berlin"]));
        assert_eq!(json["end_zone"], serde_json::json!(false));
        assert_eq!(json["occurrence_zone"], serde_json::json!(true));
        assert_eq!(json["clears_zone"], serde_json::json!(false));
        let none = Calendar {
            time_zones: CalendarZones::NoZone,
            ..said
        };
        assert_eq!(serde_json::to_value(&none).unwrap()["time_zones"], "none");
    }
}

#[cfg(test)]
mod as_read_tests {
    use super::*;

    /// Every transient signal and result is gone, and only those.
    #[test]
    fn a_saved_event_as_read_carries_no_write_signal() {
        let sent: Event = serde_json::from_value(serde_json::json!({
            "id": "M:A|ck2", "calendar_id": "work", "title": "Weekly",
            "description": null, "location": null,
            "start": "2026-11-30T09:00:00Z", "end": "2026-11-30T10:00:00Z",
            "all_day": false, "recurrence": {"rrule": "FREQ=WEEKLY", "exceptions": []},
            "color_label": null, "reminders": [], "sound": null,
            "attendees": ["a@example.com"],
            "send_invitations": true, "truncate_tail_overrides": true,
            "accepts_exception_loss": true,
            "moved_occurrences": [
                {"from": "2026-12-21T09:00:00Z", "to": "2026-12-22T09:00:00Z"}
            ],
            "deletions_not_restored": ["2026-12-07T09:00:00Z"],
            "deletions_left": ["2026-12-14T09:00:00Z"],
            "original_left_in": {"container": "private", "deletion": "busy"},
            "keep_attendees": true,
            "last_look_error": {"code": "network", "message": "time"},
            "keep_fields": ["title"], "clear_attendees": true, "clear_recurrence": true,
            "clear_zone": true, "clear_end_zone": true, "zones_read_only": true,
            "zone_changed": true, "end_zone_changed": true,
            "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-11-28T00:00:00Z",
            "etag": "ck2"
        }))
        .unwrap();
        let read = sent.as_read();
        let json = serde_json::to_value(&read).unwrap();
        for signal in [
            "send_invitations",
            "truncate_tail_overrides",
            "accepts_exception_loss",
            "moved_occurrences",
            "deletions_not_restored",
            "deletions_left",
            "original_left_in",
            "last_look_error",
            "keep_attendees",
            "keep_fields",
            "clear_attendees",
            "clear_recurrence",
            "clear_zone",
            "clear_end_zone",
            "zone_changed",
            "end_zone_changed",
        ] {
            assert!(json.get(signal).is_none(), "{signal} stayed: {json}");
        }
        assert_eq!(read.id, sent.id);
        assert_eq!(read.attendees, sent.attendees);
        assert_eq!(read.recurrence, sent.recurrence);
        assert_eq!(read.etag, sent.etag);
        // What the reader said of the row is a read fact, no write signal.
        assert!(read.zones_read_only, "a read fact stays: {json}");
    }

    /// The series stands whatever the hint says: a value this reader does not
    /// know is still the hint, never a failed answer.
    #[test]
    fn a_last_look_error_is_read_whatever_it_holds() {
        let row = |error: serde_json::Value| {
            let mut row = serde_json::json!({
                "id": "e1", "calendar_id": "work", "title": "Call",
                "description": null, "location": null,
                "start": "2026-11-30T09:00:00Z", "end": "2026-11-30T10:00:00Z",
                "all_day": false, "recurrence": null, "color_label": null,
                "reminders": [], "sound": null, "attendees": [],
                "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-11-28T00:00:00Z",
                "etag": null
            });
            row["last_look_error"] = error;
            serde_json::from_value::<Event>(row)
                .unwrap()
                .last_look_error
        };
        let sent = crate::Error::last_look_missed("time", None, None).to_write_error();
        assert_eq!(row(serde_json::to_value(&sent).unwrap()), Some(sent));
        assert!(row(serde_json::json!("network: time")).is_some());
        assert_eq!(row(serde_json::Value::Null), None);
    }

    /// The reader's mark on a row whose zones are not its own (H4): off the
    /// wire where false, so every other row's JSON stays as it was, and false
    /// where a payload from before it does not say it.
    #[test]
    fn zones_read_only_is_off_the_wire_when_false_and_reads_false_when_missing() {
        let row = serde_json::json!({
            "id": "e1", "calendar_id": "work", "title": "Call",
            "description": null, "location": null,
            "start": "2026-11-30T09:00:00Z", "end": "2026-11-30T10:00:00Z",
            "all_day": false, "recurrence": null, "color_label": null,
            "reminders": [], "sound": null, "attendees": [],
            "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-11-28T00:00:00Z",
            "etag": null
        });
        let old: Event = serde_json::from_value(row.clone()).unwrap();
        assert!(!old.zones_read_only);
        let json = serde_json::to_value(&old).unwrap();
        assert!(json.get("zones_read_only").is_none(), "{json}");
        let marked = Event {
            zones_read_only: true,
            ..old
        };
        let json = serde_json::to_value(&marked).unwrap();
        assert_eq!(json["zones_read_only"], serde_json::json!(true));
        let back: Event = serde_json::from_value(json).unwrap();
        assert!(back.zones_read_only);
    }

    /// A copy or a move builds a new event from a read row, often by spreading
    /// it: the mark stays behind, as the copy is a single event in its new
    /// calendar, with zones of its own.
    #[test]
    fn a_create_spread_from_a_marked_row_carries_no_mark() {
        let spread = serde_json::json!({
            "id": "e1", "calendar_id": "work", "title": "Call",
            "description": null, "location": null,
            "start": "2026-11-30T09:00:00Z", "end": "2026-11-30T10:00:00Z",
            "all_day": false, "recurrence": null, "tzid": null, "end_tzid": null,
            "color_label": null, "reminders": [], "sound": null, "attendees": [],
            "zones_read_only": true,
            "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-11-28T00:00:00Z",
            "etag": null
        });
        let new: NewEvent = serde_json::from_value(spread).unwrap();
        let json = serde_json::to_value(&new).unwrap();
        assert!(json.get("zones_read_only").is_none(), "{json}");
    }
}

#[cfg(test)]
mod rsvp_tests {
    use super::*;

    #[test]
    fn attendee_status_serialises_kebab_case() {
        // The TS union type + the FFI wire depend on exactly these.
        assert_eq!(
            serde_json::to_string(&AttendeeStatus::NeedsAction).unwrap(),
            "\"needs-action\""
        );
        assert_eq!(
            serde_json::to_string(&AttendeeStatus::Accepted).unwrap(),
            "\"accepted\""
        );
        assert_eq!(
            serde_json::to_string(&AttendeeStatus::Declined).unwrap(),
            "\"declined\""
        );
        assert_eq!(
            serde_json::to_string(&AttendeeStatus::Tentative).unwrap(),
            "\"tentative\""
        );
        assert_eq!(AttendeeStatus::default(), AttendeeStatus::NeedsAction);
    }

    #[test]
    fn attendee_response_omits_absent_name() {
        let r = AttendeeResponse {
            email: "bob@example.com".into(),
            name: None,
            status: AttendeeStatus::Accepted,
        };
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains("\"status\":\"accepted\""));
        assert!(!json.contains("name"));
    }
}

#[cfg(test)]
mod left_out_tests {
    use super::*;

    /// A part left out by a busy provider says so, without the wait it named:
    /// the task stands, so nothing waits for it.
    #[test]
    fn a_busy_cause_comes_without_its_wait() {
        let busy = crate::Error::provider_busy_waiting(
            crate::BusyDetail::TooManyRequests,
            crate::BusyReach::Family,
            Some(std::time::Duration::from_secs(30)),
        );
        let left = LeftOut::new(TaskPart::Assignees, &busy);
        let cause = left.cause.expect("a cause");
        assert_eq!(cause.text(), "provider-busy: http-429");
        assert_eq!(cause.wait_ms, None);
        assert_eq!(cause.busy, busy.busy());
        assert_eq!(cause.class.code(), busy.code());
    }

    /// An OS refusal keeps its refusal, as every host hands it on.
    #[test]
    fn an_os_refusal_keeps_its_refusal() {
        let os = crate::Error::AccessNotGranted("calendar".into());
        let cause = LeftOut::new(TaskPart::Parent, &os).cause.expect("a cause");
        assert_eq!(cause, os.to_write_error());
        assert_eq!(cause.refusal, Some(crate::WriteRefusal::AccessNotGranted));
    }

    /// Any other cause reads as it came, a last word that only looks like a
    /// wait included.
    #[test]
    fn another_cause_reads_as_it_came() {
        let other = crate::Error::Protocol("Vikunja HTTP 500: wait=3".into());
        let left = LeftOut::new(TaskPart::Section, &other);
        assert_eq!(left.cause.expect("a cause"), other.to_write_error());
    }

    /// A cause reads as every error object does: its facts held together,
    /// its wait gone, a kind this reader does not know internal, and a value
    /// that is no error object no cause — never a failed answer for a task
    /// that stands.
    #[test]
    fn a_cause_reads_as_any_error_object() {
        let read = |value: serde_json::Value| -> LeftOut {
            serde_json::from_value(serde_json::json!({"part": "section", "cause": value}))
                .expect("a task that stands reads")
        };
        let busy = read(serde_json::json!({
            "class": "forbidden",
            "busy": {"detail": "http-429"},
            "wait_ms": 30000
        }))
        .cause
        .unwrap();
        assert_eq!(busy.refusal, Some(crate::WriteRefusal::ProviderBusy));
        assert_eq!(busy.wait_ms, None);
        let later = read(serde_json::json!({"class": "teleported", "detail": "x"}))
            .cause
            .unwrap();
        assert_eq!(later.class, crate::ErrorClass::Internal);
        for value in [
            serde_json::json!("forbidden: no"),
            serde_json::json!({"code": "forbidden", "message": "no"}),
            serde_json::Value::Null,
        ] {
            assert_eq!(read(value.clone()).cause, None, "{value}");
        }
        let none: LeftOut = serde_json::from_str(r#"{"part":"parent"}"#).unwrap();
        assert_eq!(none.cause, None);
        let round = LeftOut::new(
            TaskPart::Assignees,
            &crate::Error::Authentication("expired".into()),
        );
        let back: LeftOut = serde_json::from_str(&serde_json::to_string(&round).unwrap()).unwrap();
        assert_eq!(back, round);
    }
}
