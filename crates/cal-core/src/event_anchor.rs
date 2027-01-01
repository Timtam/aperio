//! How a row that names a foreign event finds it again.
//!
//! Aperio keeps several things ABOUT events that live on a provider: which
//! events mean one appointment (`event_groups`, migration 0035), the reminders
//! it keeps to itself (`event_local_reminders`, 0043), the colour a calendar
//! cannot store (`event_color_overrides`, 0026 + 0044), and which meeting it
//! minted for an event (`event_meetings`, 0034 + 0045). Each names its event by
//! the provider's id — and those ids change underneath us. A re-bootstrap
//! remints them, moving an event between calendars remints it, Exchange bakes a
//! change token into its ids and remints them unprompted.
//!
//! A row that stored the id alone would then point at nothing, in silence. So
//! each stores a SIGNATURE beside it — the title and start the appointment had,
//! and the calendar it lives in — and is repaired where the events that prove
//! it are already in hand.
//!
//! The tables differ; the DECISION does not, and it is the subtle part. This
//! module holds it once: what to refresh, what to repoint, and — mostly — what
//! to leave alone. Each caller applies the answer to its own table.

use std::borrow::Cow;
use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::operation::is_own_name;
#[cfg(feature = "zones")]
use crate::series_times::{EventTimes, SeriesClock};
use crate::Event;
#[cfg(feature = "zones")]
use crate::Zone;

/// The marker between a series id and the slot in an override id:
/// `{series}::rid::{slot}`.
///
/// The CalDAV, Google and Exchange adapters mint such an id for a provider-sent
/// override, the one changed occurrence a provider keeps apart from its series.
/// `shared/recurrence.ts` splits it the same way on the frontend.
pub const OVERRIDE_ID_MARKER: &str = "::rid::";

/// The id of the SERIES this event belongs to.
///
/// A provider-sent override for one modified occurrence carries the master's
/// id in front of the marker; what is keyed per event — private reminders,
/// group membership — is keyed by the master, because a recurring appointment
/// is one appointment. Only a changed occurrence's colour is its own. See
/// [`OVERRIDE_ID_MARKER`].
///
/// # It is NOT the whole of the frontend's `seriesIdOf`
///
/// `shared/recurrence.ts` answers the same question for TWO kinds of row, and
/// only one of them exists here. An EXPANDED OCCURRENCE — a synthetic row the
/// frontend mints for each turn of a recurrence — carries a `series_id` field,
/// and `seriesIdOf` reads it. [`crate::Event`] has no such field, because the
/// core and the host never expand: their batches hold masters and
/// provider-sent overrides, nothing else.
///
/// So this is the override half alone, and the difference is load-bearing
/// rather than cosmetic. A stored signature that describes one OCCURRENCE of a
/// series is findable in a frontend's expanded batch and is not findable in an
/// unexpanded one — which is why anchoring a table of such signatures has to
/// happen where the expansion is.
pub fn series_master_id(event_id: &str) -> &str {
    match event_id.find(OVERRIDE_ID_MARKER) {
        Some(idx) => &event_id[..idx],
        None => event_id,
    }
}

/// The series id and the slot an override id names, or `None` for any other
/// id.
///
/// The slot is the instant the series rule gives the occurrence, RFC 3339 after
/// the marker. It stays put when somebody moves the occurrence, so it is what an
/// adapter looks the occurrence up by.
///
/// Every adapter that writes through such an id follows one contract, see
/// [`crate::CalendarFeature::update_event`]: the write reaches this one
/// occurrence or fails. An id that carries the marker but no readable slot is an
/// error rather than `None` for that reason. Read as a plain id, it would name
/// the series in front of the marker, and the write would reach every
/// occurrence.
pub fn split_override_id(event_id: &str) -> crate::Result<Option<(&str, DateTime<Utc>)>> {
    let Some(idx) = event_id.find(OVERRIDE_ID_MARKER) else {
        return Ok(None);
    };
    let slot = &event_id[idx + OVERRIDE_ID_MARKER.len()..];
    let slot = DateTime::parse_from_rfc3339(slot).map_err(|err| {
        crate::Error::invalid_input(format!(
            "the occurrence id '{event_id}' names no readable slot: {err}"
        ))
    })?;
    Ok(Some((&event_id[..idx], slot.with_timezone(&Utc))))
}

/// The id of the occurrence `slot` of the series `series_id`, as most readers mint
/// it. Exchange's spells the slot in other letters ([`slot_spelled`]).
pub fn override_id(series_id: &str, slot: DateTime<Utc>) -> String {
    let slot = slot.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    format!("{series_id}{OVERRIDE_ID_MARKER}{slot}")
}

/// `event_id` with the slot of an occurrence spelled as [`override_id`] does, whoever
/// minted it; any other id as it is.
pub fn slot_spelled(event_id: &str) -> Cow<'_, str> {
    match split_override_id(event_id) {
        Ok(Some((series, slot))) => Cow::Owned(override_id(series, slot)),
        _ => Cow::Borrowed(event_id),
    }
}

/// When the occurrence of `series` at `slot` takes place: as long as its first one, by the
/// clock it repeats on.
#[cfg(feature = "zones")]
pub(crate) fn times_of_date(series: &Event, slot: DateTime<Utc>, device: Zone) -> EventTimes {
    let clock = SeriesClock {
        all_day: series.all_day,
        tzid: series.tzid.as_deref(),
        device,
    };
    let first = EventTimes {
        start: series.start,
        end: series.end.max(series.start),
    };
    clock.times_at(first, slot)
}

/// The occurrence `slot` of `series`, an event read as one, as the series has it:
/// what stands there while nobody has changed that occurrence on its own. Whether
/// the series takes place there at all is the caller's question.
///
/// It names no version. The series' is not the occurrence's own: Google and
/// Exchange count the two apart. `device` is the clock a series of days repeats on.
#[cfg(feature = "zones")]
pub fn occurrence_of(series: &Event, slot: DateTime<Utc>, device: Zone) -> Event {
    let EventTimes { start, end } = times_of_date(series, slot, device);
    Event {
        id: override_id(&series.id, slot),
        was: series.was.as_deref().map(|was| override_id(was, slot)),
        start,
        end,
        recurrence: None,
        etag: None,
        ..series.as_read()
    }
}

/// One stored row, reduced to what deciding needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchored {
    /// The event id the row is stored under — its key, whatever the table
    /// calls it.
    pub event_id: String,
    /// The calendar the row believes its event lives in. Empty means the row
    /// predates its table's signature and has never been seen since.
    pub calendar_id: String,
    /// The title the appointment had. Half of the signature.
    pub title: String,
    /// The start it had, RFC 3339. The other half.
    pub starts_at: String,
}

/// What to do about one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repair {
    /// The row's event is here. Write down what it looks like NOW, so a later
    /// rename or move cannot make it unfindable.
    Refresh {
        event_id: String,
        calendar_id: String,
        title: String,
        starts_at: String,
    },
    /// The row's id answers to nothing, and exactly one appointment matches
    /// what it remembers. Point it there.
    Repoint { event_id: String, to: String },
}

/// Decide what to repair for one calendar's rows, given the events just
/// fetched for `range`.
///
/// Nothing is decided lightly, because every repair is silent: a row moved onto
/// the wrong appointment says nothing, and neither does one that quietly stops
/// matching. A repair is only proposed when it cannot be anything else:
///
///   * **Only this calendar's rows may be called vanished.** The same
///     appointment routinely exists in several calendars — once where
///     colleagues see it, once copied where it is read aloud. Without this,
///     rendering one calendar would find the copy in the other and take the
///     row with it, and alternating renders would pass it back and forth
///     forever.
///   * **Ambiguity repairs nothing.** Two appointments of the same name at the
///     same time leave the row where it is. A row that cannot be resolved is
///     visible and fixable; one silently attached to the wrong appointment is
///     neither.
///   * **A row is only judged against a batch that could contain it.** The
///     window is `range` widened by the events actually in hand — a recurring
///     master's start can be months before the week being rendered, and those
///     are exactly the rows these tables are keyed for. Outside it, "not here"
///     means nothing.
///
/// A row counts as present under EITHER id its event answers to: the series
/// master, which is what the write paths bind to, and the row's own id, since
/// a provider-sent override of one occurrence carries the master's in front of
/// the marker. Recognising both keeps such a row where it is instead of
/// quietly reclassifying it as a whole-series binding. How either of the two
/// spells the slot does not matter ([`slot_spelled`]).
///
/// An ALL-DAY candidate answers on the day, a timed one on the instant — see
/// `starts_the_same`.
pub fn plan_repairs(
    rows: &[Anchored],
    calendar_id: &str,
    events: &[Event],
    range: (DateTime<Utc>, DateTime<Utc>),
) -> Vec<Repair> {
    plan_repairs_with(rows, calendar_id, events, range, &|id: &str| id.to_string())
}

/// [`plan_repairs`], told which ids name the same item.
///
/// `item_of` maps an event id to the provider item it names, as the host
/// knows its providers' ids. Exchange folds a version (its ChangeKey) and a
/// kind into every id it hands out, so one appointment answers to a new id
/// after every change: a save here, a save on another device, an answer to
/// its invitation, one occurrence deleted, an edit in Outlook. When such a
/// change also renamed or moved the appointment, its signature found nothing
/// any more, and the row stayed on an id that no longer exists (TODO A9,
/// 2026-11-28).
///
/// So a row whose id is gone and whose item answers to exactly ONE event of
/// the batch under another id is repointed there, before the signature is
/// asked: the item is the stronger evidence, and it needs no window, since
/// the event is in hand. Anything else goes on to the signature as before: an
/// item two events claim, a row whose `item_of` is its own id (a provider
/// whose ids carry no version), another calendar's row. A row without a
/// signature repairs nothing by its item either: a key retired on purpose
/// carries none.
pub fn plan_repairs_with(
    rows: &[Anchored],
    calendar_id: &str,
    events: &[Event],
    range: (DateTime<Utc>, DateTime<Utc>),
    item_of: &dyn Fn(&str) -> String,
) -> Vec<Repair> {
    if rows.is_empty() || events.is_empty() {
        return Vec::new();
    }
    // One rule, next door in `event_group`. This was a local closure that only
    // trimmed the ends, while the frontends' copy also collapsed inner
    // whitespace — so a title whose spacing changed after joining stopped
    // being re-findable here while still reading as "the same" there. See
    // [`crate::normalized_title`].
    let normalize = crate::normalized_title;
    let mut present: HashMap<Cow<'_, str>, &Event> = HashMap::new();
    for ev in events {
        present.insert(slot_spelled(&ev.id), ev);
        let master = Cow::Borrowed(series_master_id(&ev.id));
        present.entry(master).or_insert(ev);
    }
    // What this batch can speak for.
    let (mut lower, mut upper) = range;
    for ev in events {
        lower = lower.min(ev.start);
        upper = upper.max(ev.start);
    }

    let mut out = Vec::new();
    for row in rows {
        let named = slot_spelled(&row.event_id);
        if let Some(ev) = present.get(&named) {
            let starts_at = ev.start.to_rfc3339();
            // Compared as an INSTANT, never as text. One moment has three
            // spellings in this codebase — chrono's `to_rfc3339` writes
            // `…09:00:00+00:00`, serde's `DateTime` writes `…09:00:00Z`, and a
            // frontend's `toISOString` writes `…09:00:00.000Z` — and a
            // signature is written by whichever side last touched the row.
            // Comparing the text therefore called every frontend-written row
            // stale on sight and rewrote it, once per row, for no change at
            // all.
            //
            // A signature that will not parse is not a signature: writing a
            // readable one over it is the repair, so it counts as differing.
            let start_matches = row
                .starts_at
                .parse::<DateTime<Utc>>()
                .is_ok_and(|stored| stored == ev.start);
            if ev.title != row.title || !start_matches || row.calendar_id != calendar_id {
                out.push(Repair::Refresh {
                    event_id: row.event_id.clone(),
                    calendar_id: calendar_id.to_string(),
                    title: ev.title.clone(),
                    starts_at,
                });
            }
            continue;
        }
        // Another calendar's row is not missing — it was never in this batch.
        if row.calendar_id != calendar_id {
            continue;
        }
        // Nor is one under a name of Aperio's own: its item is not created yet, and
        // the one with the same title and start is another.
        if is_own_name(&row.event_id) {
            continue;
        }
        let wanted_title = normalize(&row.title);
        if wanted_title.is_empty() {
            // No signature at all (a row from before its table had one, or an
            // appointment with no title): nothing to match on. A key retired
            // on purpose carries none either (`EventRemindersRepo::retire`),
            // and must never be taken for its item's: it would empty the
            // reminders the event took over under its new id.
            continue;
        }
        // The same item under a new id (see `plan_repairs_with`). An override
        // keeps its slot in the item, so a row bound to one occurrence only
        // ever finds that occurrence again.
        let item = item_of(&named);
        if item != named {
            let mut same: Vec<&str> = events
                .iter()
                .map(|ev| ev.id.as_str())
                .filter(|id| item_of(&slot_spelled(id)) == item)
                .collect();
            same.sort_unstable();
            same.dedup();
            if let [found] = same.as_slice() {
                out.push(Repair::Repoint {
                    event_id: row.event_id.clone(),
                    to: (*found).to_string(),
                });
                continue;
            }
        }
        let Ok(wanted_start) = row.starts_at.parse::<DateTime<Utc>>() else {
            continue;
        };
        if wanted_start < lower || wanted_start > upper {
            continue;
        }
        // A row bound to ONE occurrence follows that occurrence, never the
        // series (decision 216): its override was minted again under another
        // id — a slot read in another zone, a series whose own id moved on —
        // and the series is a different appointment, which taking the row
        // would recolour whole. So only another override can be its
        // occurrence now, by its own id. Any other row collapses to the series
        // before asking whether the answer is unique: a master and a
        // provider-sent override of one of its occurrences are two rows for
        // ONE appointment.
        let occurrence_bound = row.event_id.contains(OVERRIDE_ID_MARKER);
        let mut candidates: Vec<&str> = events
            .iter()
            .filter(|ev| normalize(&ev.title) == wanted_title && starts_the_same(ev, wanted_start))
            .filter_map(|ev| {
                if !occurrence_bound {
                    Some(series_master_id(&ev.id))
                } else if ev.id.contains(OVERRIDE_ID_MARKER) {
                    Some(ev.id.as_str())
                } else {
                    None
                }
            })
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        let [found] = candidates.as_slice() else {
            continue;
        };
        out.push(Repair::Repoint {
            event_id: row.event_id.clone(),
            to: (*found).to_string(),
        });
    }
    out
}

/// Whether this event starts when a stored signature says its appointment did.
///
/// An all-day event agrees on the DAY, a timed one on the instant. Without
/// this, an all-day row stops being findable the moment anything shifts its
/// stored instant — and something does: an all-day start is LOCAL midnight
/// expressed as a UTC instant (`adapter-caldav`'s mapping says so at the top),
/// so the same birthday is a different instant either side of a DST boundary
/// or after the user moves country.
///
/// # Two things that look like bugs and are not
///
/// **The CANDIDATE's flag decides for both sides.** A signature is a title and
/// a start; it cannot say whether the appointment it describes was all-day,
/// because `starts_at` is an instant either way. So a timed row can in
/// principle match an all-day event on the same day. The uniqueness rule
/// contains it — that only bites when the day holds exactly one event of that
/// name and it is all-day — and closing it properly means widening every
/// signature, which is a migration for a case nobody has hit. The frontend
/// half this was ported from carries the same limit, written down the same
/// way.
///
/// **The day is read 13:45 into the stored instant, without a zone**
/// ([`all_day_slot_day`]). Deriving the calendar day the user sees exactly
/// would need the device's timezone, which the core may never read.
fn starts_the_same(ev: &Event, wanted: DateTime<Utc>) -> bool {
    if ev.all_day {
        all_day_slot_day(ev.start) == all_day_slot_day(wanted)
    } else {
        ev.start == wanted
    }
}

/// The day an all-day instant names, whichever zone's midnight spells it: the
/// UTC date 13:45 into it.
///
/// An all-day start is a local midnight, and a device in another zone writes
/// the same day as another instant: Berlin's 2 June is 22:00 UTC on 1 June,
/// New York's 04:00 UTC on 2 June, a provider's UTC midnight 00:00 on 2 June.
/// All name their day 13:45 into it, as does a midnight of any zone in
/// (−10:15, +13:45] (decision 217) — New Zealand's and the Chatham Islands'
/// both offsets, Hawaii and Adak, London's both, so no zone that keeps summer
/// time sees its last winter day and first summer day under one key. Read by
/// its UTC date, Berlin's named 1 June, and a row signed in Berlin missed its
/// day in New York or found the day before; read 12 hours in, New Zealand's
/// summer named the day before. Outside the window (Niue, Pago Pago,
/// Kiritimati, none with summer time) a device's own instants still agree with
/// each other, one day off on both sides.
pub fn all_day_slot_day(at: DateTime<Utc>) -> chrono::NaiveDate {
    (at + chrono::Duration::minutes(13 * 60 + 45)).date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    /// An occurrence as its series has it: its own id and time, no rule, and no
    /// version, which would be the series'.
    #[test]
    fn an_occurrence_is_read_off_its_series() {
        let start = Utc.with_ymd_and_hms(2026, 8, 3, 8, 0, 0).unwrap();
        let slot = start + Duration::days(7);
        let series = Event {
            recurrence: Some(crate::EventRecurrence::new(
                "FREQ=WEEKLY".into(),
                Vec::new(),
            )),
            etag: Some("7".into()),
            ..event("ev-1", "cal", "Standup", start)
        };
        let occurrence = occurrence_of(&series, slot, Zone::UTC);
        assert_eq!(occurrence.id, "ev-1::rid::2026-08-10T08:00:00Z");
        let named = split_override_id(&occurrence.id).unwrap();
        assert_eq!(named, Some(("ev-1", slot)));
        let (from, to) = (occurrence.start, occurrence.end);
        assert_eq!((from, to), (slot, slot + Duration::hours(1)));
        assert!(occurrence.recurrence.is_none() && occurrence.etag.is_none());
        assert_eq!(occurrence.title, "Standup");
    }

    fn event(id: &str, calendar_id: &str, title: &str, start: DateTime<Utc>) -> Event {
        Event {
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
            zones_read_only: false,
            organized_elsewhere: false,
            id: id.into(),
            calendar_id: calendar_id.into(),
            title: title.into(),
            description: None,
            location: None,
            start,
            end: start + Duration::hours(1),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: start,
            updated_at: start,
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    fn row(event_id: &str, calendar_id: &str, title: &str, start: DateTime<Utc>) -> Anchored {
        Anchored {
            event_id: event_id.into(),
            calendar_id: calendar_id.into(),
            title: title.into(),
            starts_at: start.to_rfc3339(),
        }
    }

    fn at(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, day, 9, 0, 0).unwrap()
    }

    fn week_of(day: u32) -> (DateTime<Utc>, DateTime<Utc>) {
        (at(day) - Duration::days(1), at(day) + Duration::days(1))
    }

    /// The item an id names, Exchange-style: the version after `|` comes
    /// off, the kind stays, an override keeps its slot.
    fn item_of(id: &str) -> String {
        let (head, slot) = match id.find(OVERRIDE_ID_MARKER) {
            Some(at) => id.split_at(at),
            None => (id, ""),
        };
        let head = head.split_once('|').map_or(head, |(item, _)| item);
        format!("{head}{slot}")
    }

    /// A row whose id a change re-minted, and whose appointment was renamed
    /// and moved by the same change, follows its item: the signature alone
    /// could not find it (TODO A9, 2026-11-28).
    #[test]
    fn a_row_follows_its_item_to_a_new_id_whatever_its_signature_says() {
        let rows = [row("M:A|ck1", "cal", "Old name", at(10))];
        let events = [event("M:A|ck2", "cal", "New name", at(12))];
        assert_eq!(
            plan_repairs_with(&rows, "cal", &events, week_of(12), &item_of),
            vec![Repair::Repoint {
                event_id: "M:A|ck1".into(),
                to: "M:A|ck2".into(),
            }]
        );
        // A single that became a series changed its kind, which the item
        // keeps (as the host's lookups do): only its signature can find it.
        let events = [event("S:A|ck2", "cal", "New name", at(12))];
        assert!(plan_repairs_with(&rows, "cal", &events, week_of(12), &item_of).is_empty());
        // Without the host's knowledge, the signature decides, and finds
        // nothing.
        let events = [event("M:A|ck2", "cal", "New name", at(12))];
        assert!(plan_repairs(&rows, "cal", &events, week_of(12)).is_empty());
    }

    /// Two events claiming the item, another calendar's row, and an override
    /// of another slot repair nothing by the item.
    #[test]
    fn the_item_repairs_only_what_it_proves() {
        let rows = [row("M:A|ck1", "cal", "Old name", at(10))];
        let two = [
            event("M:A|ck2", "cal", "New name", at(12)),
            event("M:A|ck3", "cal", "New name", at(12)),
        ];
        assert!(plan_repairs_with(&rows, "cal", &two, week_of(12), &item_of).is_empty());

        // A key retired on purpose carries no signature, and stays retired.
        let retired = [Anchored {
            event_id: "M:A|ck1".into(),
            calendar_id: "cal".into(),
            title: String::new(),
            starts_at: String::new(),
        }];
        let events = [event("M:A|ck2", "cal", "New name", at(12))];
        assert!(plan_repairs_with(&retired, "cal", &events, week_of(12), &item_of).is_empty());

        let elsewhere = [row("M:A|ck1", "other", "Old name", at(10))];
        let events = [event("M:A|ck2", "cal", "New name", at(12))];
        assert!(plan_repairs_with(&elsewhere, "cal", &events, week_of(12), &item_of).is_empty());

        let marker = OVERRIDE_ID_MARKER;
        let bound = [row(
            &format!("M:A|ck1{marker}2026-06-10T09:00:00+00:00"),
            "cal",
            "Old name",
            at(10),
        )];
        let other_slot = [event(
            &format!("M:A|ck2{marker}2026-06-17T09:00:00+00:00"),
            "cal",
            "New name",
            at(17),
        )];
        assert!(plan_repairs_with(&bound, "cal", &other_slot, week_of(17), &item_of).is_empty());
        let same_slot = [event(
            &format!("M:A|ck2{marker}2026-06-10T09:00:00+00:00"),
            "cal",
            "New name",
            at(11),
        )];
        assert_eq!(
            plan_repairs_with(&bound, "cal", &same_slot, week_of(11), &item_of).len(),
            1
        );
    }

    /// The slot of an occurrence is one instant, in whichever letters a reader spells
    /// it. Ids that name no slot stay as they are.
    #[test]
    fn a_slot_is_spelled_one_way() {
        let spelled = "ev-1::rid::2026-08-10T08:00:00Z";
        for id in [
            spelled,
            "ev-1::rid::2026-08-10T08:00:00+00:00",
            "ev-1::rid::2026-08-10T10:00:00+02:00",
        ] {
            assert_eq!(slot_spelled(id), spelled);
        }
        for id in ["ev-1", "ev-1::rid::A", ""] {
            assert_eq!(slot_spelled(id), id);
        }
    }

    /// A row written under one spelling is the row of an event read in the other: it
    /// learns the event's words, and follows its item to a new version.
    #[test]
    fn a_row_finds_its_occurrence_in_either_spelling() {
        let marker = OVERRIDE_ID_MARKER;
        let kept = format!("M:A|ck1{marker}2026-06-10T09:00:00Z");
        let read = |version: &str| {
            let id = format!("M:A|{version}{marker}2026-06-10T09:00:00+00:00");
            [event(&id, "cal", "New name", at(11))]
        };
        let rows = [row(&kept, "cal", "Old name", at(10))];
        let plan =
            |version: &str| plan_repairs_with(&rows, "cal", &read(version), week_of(11), &item_of);
        assert!(
            matches!(&plan("ck1")[..], [Repair::Refresh { event_id, title, .. }]
                if *event_id == kept && title == "New name")
        );
        assert!(
            matches!(&plan("ck2")[..], [Repair::Repoint { event_id, .. }] if *event_id == kept)
        );
    }

    /// Everything keyed per event is keyed by the SERIES: a provider-sent
    /// override for one occurrence is the same appointment.
    #[test]
    fn the_series_master_id_drops_an_occurrence_suffix() {
        assert_eq!(series_master_id("abc"), "abc");
        assert_eq!(
            series_master_id("https://dav/e.ics|uid-1::rid::2026-06-15T09:00:00+00:00"),
            "https://dav/e.ics|uid-1"
        );
    }

    /// An override id splits into its series and its slot, whichever of the
    /// two RFC 3339 spellings of UTC the adapter wrote.
    #[test]
    fn an_override_id_splits_into_series_and_slot() {
        let slot = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        assert_eq!(
            split_override_id("/cal/e.ics|uid-1::rid::2026-06-15T09:00:00Z").unwrap(),
            Some(("/cal/e.ics|uid-1", slot))
        );
        assert_eq!(
            split_override_id("master::rid::2026-06-15T11:00:00+02:00").unwrap(),
            Some(("master", slot))
        );
    }

    /// Any other id is no override, the expanded occurrence included.
    #[test]
    fn a_plain_id_is_no_override() {
        assert_eq!(split_override_id("/cal/e.ics|uid-1").unwrap(), None);
        assert_eq!(
            split_override_id("/cal/e.ics|uid-1@2026-06-15T09:00:00.000Z").unwrap(),
            None
        );
    }

    /// The marker without a readable slot is an error. As `None` it would read
    /// as the series in front of the marker, and a write through it would reach
    /// every occurrence.
    #[test]
    fn an_override_id_without_a_readable_slot_is_an_error() {
        assert!(split_override_id("/cal/e.ics|uid-1::rid::").is_err());
        assert!(split_override_id("/cal/e.ics|uid-1::rid::monday").is_err());
    }

    /// The half this function does NOT do, written down so the gap is a
    /// decision rather than an oversight.
    ///
    /// The frontend's `seriesIdOf` answers for two kinds of row. The second is
    /// an EXPANDED OCCURRENCE, which the frontend mints per turn of a
    /// recurrence with an id of the form `master@<instant>` and a `series_id`
    /// field. This function would hand such an id straight back — there is no
    /// `::rid::` in it and no field to read — and that is correct here,
    /// because no batch the core is ever handed contains one: the core and the
    /// host do not expand.
    ///
    /// It is pinned because the consequence is silent. Feed an expanded batch
    /// to [`plan_repairs`] and every occurrence reads as its own series, so a
    /// recurring appointment's rows look like ambiguity and nothing is
    /// repaired at all.
    #[test]
    fn an_expanded_occurrence_id_is_not_its_series() {
        assert_eq!(
            series_master_id("https://dav/e.ics|uid-1@2026-06-15T09:00:00.000Z"),
            "https://dav/e.ics|uid-1@2026-06-15T09:00:00.000Z"
        );
    }

    #[test]
    fn a_present_row_is_refreshed_only_when_something_differs() {
        let start = at(1);
        let events = [event("ev", "cal", "Zahnarzt", start)];
        // Signature already correct: nothing to do.
        assert!(plan_repairs(
            &[row("ev", "cal", "Zahnarzt", start)],
            "cal",
            &events,
            week_of(1)
        )
        .is_empty());
        // Renamed since: the row learns the new name where it stands.
        assert_eq!(
            plan_repairs(
                &[row("ev", "cal", "Alt", start)],
                "cal",
                &events,
                week_of(1)
            ),
            vec![Repair::Refresh {
                event_id: "ev".into(),
                calendar_id: "cal".into(),
                title: "Zahnarzt".into(),
                starts_at: start.to_rfc3339(),
            }],
        );
    }

    /// The same moment, spelled the three ways this codebase spells it, is one
    /// moment.
    ///
    /// A signature is written by whichever side last touched the row, and the
    /// sides do not agree on the text: chrono's `to_rfc3339` writes `+00:00`,
    /// serde's `DateTime` writes `Z`, and a frontend's `toISOString` writes
    /// `.000Z`. Comparing the text called every frontend-written row stale the
    /// first time it was looked at and rewrote it — a write nobody asked for,
    /// on every table anchored this way.
    #[test]
    fn one_instant_spelled_three_ways_is_not_a_change() {
        let start = at(1);
        let events = [event("ev", "cal", "Zahnarzt", start)];
        for spelling in [
            "2026-06-01T09:00:00+00:00",
            "2026-06-01T09:00:00Z",
            "2026-06-01T09:00:00.000Z",
            // Same moment, said in another zone. Still the same moment.
            "2026-06-01T11:00:00+02:00",
        ] {
            let row = Anchored {
                event_id: "ev".into(),
                calendar_id: "cal".into(),
                title: "Zahnarzt".into(),
                starts_at: spelling.into(),
            };
            assert!(
                plan_repairs(&[row], "cal", &events, week_of(1)).is_empty(),
                "{spelling} is the event's own start and must not read as a change",
            );
        }
    }

    /// A signature that will not parse is not a signature. Writing a readable
    /// one over it is the repair, not something to leave alone.
    #[test]
    fn an_unreadable_start_is_rewritten() {
        let start = at(1);
        let events = [event("ev", "cal", "Zahnarzt", start)];
        let row = Anchored {
            event_id: "ev".into(),
            calendar_id: "cal".into(),
            title: "Zahnarzt".into(),
            starts_at: "irgendwann".into(),
        };
        assert_eq!(
            plan_repairs(&[row], "cal", &events, week_of(1)),
            vec![Repair::Refresh {
                event_id: "ev".into(),
                calendar_id: "cal".into(),
                title: "Zahnarzt".into(),
                starts_at: start.to_rfc3339(),
            }],
        );
    }

    /// A row that has never been seen (no calendar, no signature) is anchored
    /// the first time its event turns up.
    #[test]
    fn an_unanchored_row_is_adopted_when_its_event_appears() {
        let start = at(1);
        assert_eq!(
            plan_repairs(
                &[row("ev", "", "", start)],
                "cal",
                &[event("ev", "cal", "Zahnarzt", start)],
                week_of(1),
            ),
            vec![Repair::Refresh {
                event_id: "ev".into(),
                calendar_id: "cal".into(),
                title: "Zahnarzt".into(),
                starts_at: start.to_rfc3339(),
            }],
        );
    }

    #[test]
    fn a_reminted_id_is_found_again() {
        let start = at(1);
        assert_eq!(
            plan_repairs(
                &[row("old", "cal", "Zahnarzt", start)],
                "cal",
                &[event("new", "cal", " zahnarzt ", start)],
                week_of(1),
            ),
            vec![Repair::Repoint {
                event_id: "old".into(),
                to: "new".into(),
            }],
        );
    }

    /// One under a name of Aperio's own is not created yet: the event with its title and
    /// its start is another. Nor does it take what is tied to that away.
    #[test]
    fn what_is_tied_to_a_new_event_is_never_taken_for_anothers() {
        let start = at(1);
        let new = crate::operation::own_name("one");
        let rows = [row(&new, "cal", "Zahnarzt", start)];
        let twin = [event("there", "cal", "Zahnarzt", start)];
        assert_eq!(plan_repairs(&rows, "cal", &twin, week_of(1)), vec![]);
        let of_a_series = [row(
            &crate::override_id(&new, start),
            "cal",
            "Zahnarzt",
            start,
        )];
        assert_eq!(plan_repairs(&of_a_series, "cal", &twin, week_of(1)), vec![]);
    }

    fn all_day_event(id: &str, calendar_id: &str, title: &str, start: DateTime<Utc>) -> Event {
        let mut ev = event(id, calendar_id, title, start);
        ev.all_day = true;
        ev
    }

    /// An all-day appointment agrees on the DAY, because its instant moves
    /// without the appointment moving.
    ///
    /// An all-day start is local midnight expressed as a UTC instant, so the
    /// same birthday is a different instant either side of a DST boundary or
    /// after the user moves country. Compared as instants, such a row simply
    /// stops being findable the next time its id is reminted — silently, which
    /// is the failure the signature exists to prevent.
    #[test]
    fn an_all_day_row_is_found_on_its_day() {
        // Stored at 00:00, the event now says 01:00 — the same day, a
        // different instant.
        let stored = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let now_at = Utc.with_ymd_and_hms(2026, 6, 1, 1, 0, 0).unwrap();
        assert_eq!(
            plan_repairs(
                &[row("old", "cal", "Geburtstag Anna", stored)],
                "cal",
                &[all_day_event("new", "cal", "Geburtstag Anna", now_at)],
                week_of(1),
            ),
            vec![Repair::Repoint {
                event_id: "old".into(),
                to: "new".into(),
            }],
            "an all-day copy on the same day is the same appointment",
        );
    }

    /// The day rule is for all-day events ONLY. A timed appointment an hour
    /// later is a different appointment, and reading the two as one would
    /// attach a row to something nobody pointed it at.
    #[test]
    fn a_timed_row_still_answers_only_to_its_instant() {
        let stored = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let now_at = Utc.with_ymd_and_hms(2026, 6, 1, 1, 0, 0).unwrap();
        assert!(
            plan_repairs(
                &[row("old", "cal", "Zahnarzt", stored)],
                "cal",
                &[event("new", "cal", "Zahnarzt", now_at)],
                week_of(1),
            )
            .is_empty(),
            "same day, different hour, not all-day: not the same appointment",
        );
    }

    /// Widening to the day widens what can be ambiguous, and ambiguity still
    /// repairs nothing. Two all-day events of one name on one day leave the
    /// row where it is.
    #[test]
    fn two_all_day_copies_on_one_day_are_still_ambiguous() {
        let stored = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        assert!(plan_repairs(
            &[row("old", "cal", "Betriebsausflug", stored)],
            "cal",
            &[
                all_day_event("a", "cal", "Betriebsausflug", stored),
                all_day_event(
                    "b",
                    "cal",
                    "Betriebsausflug",
                    Utc.with_ymd_and_hms(2026, 6, 1, 2, 0, 0).unwrap()
                ),
            ],
            week_of(1),
        )
        .is_empty());
    }

    /// The copy of one appointment in another calendar is a different event.
    #[test]
    fn another_calendars_row_is_never_touched() {
        let start = at(1);
        assert!(plan_repairs(
            &[row("work:evt", "work", "Jour fixe", start)],
            "private",
            &[event("private:evt", "private", "Jour fixe", start)],
            week_of(1),
        )
        .is_empty());
    }

    #[test]
    fn ambiguity_repairs_nothing() {
        let start = at(1);
        assert!(plan_repairs(
            &[row("old", "cal", "Standup", start)],
            "cal",
            &[
                event("a", "cal", "Standup", start),
                event("b", "cal", "Standup", start),
            ],
            week_of(1),
        )
        .is_empty());
    }

    /// A master and a provider-sent override of one of its occurrences are ONE
    /// appointment, so they do not read as an ambiguous answer.
    #[test]
    fn a_master_and_its_own_override_are_one_answer() {
        let start = at(1);
        assert_eq!(
            plan_repairs(
                &[row("old", "cal", "Standup", start)],
                "cal",
                &[
                    event("master", "cal", "Standup", start),
                    event(
                        "master::rid::2026-06-01T09:00:00+00:00",
                        "cal",
                        "Standup",
                        start
                    ),
                ],
                week_of(1),
            ),
            vec![Repair::Repoint {
                event_id: "old".into(),
                to: "master".into(),
            }],
        );
    }

    /// A row bound to a single occurrence stays where it is rather than being
    /// quietly promoted to the whole series.
    #[test]
    fn a_row_bound_to_an_occurrence_is_left_on_it() {
        let start = at(1);
        let occurrence = "master::rid::2026-06-01T09:00:00+00:00";
        assert!(plan_repairs(
            &[row(occurrence, "cal", "Standup", start)],
            "cal",
            &[event(occurrence, "cal", "Standup", start)],
            week_of(1),
        )
        .is_empty());
    }

    /// Decision 216: an occurrence's override minted again under another id —
    /// its slot read in another zone, or its series' own id moved on — takes
    /// the row along to the new override. It is never promoted to the series,
    /// which would colour every other occurrence; and where no override is the
    /// occurrence now, the row stays where it is.
    #[test]
    fn a_row_bound_to_an_occurrence_follows_its_reminted_override() {
        let start = at(2);
        let old = "M:ID|CK1::rid::2026-06-01T22:00:00+00:00";
        let reminted = "M:ID|CK1::rid::2026-06-01T23:00:00+00:00";
        let series = event("M:ID|CK1", "cal", "Standup", start);
        assert_eq!(
            plan_repairs(
                &[row(old, "cal", "Standup", start)],
                "cal",
                &[series.clone(), event(reminted, "cal", "Standup", start)],
                week_of(1),
            ),
            vec![Repair::Repoint {
                event_id: old.into(),
                to: reminted.into(),
            }],
        );
        // Only the series answers: the row is left alone, not promoted.
        assert!(plan_repairs(
            &[row(old, "cal", "Standup", start)],
            "cal",
            &[series],
            week_of(1),
        )
        .is_empty());
    }

    /// An all-day single change read in another zone: the row was signed in
    /// Berlin (2 June is 22:00 UTC on 1 June), the device is in New York now
    /// (2 June is 04:00 UTC on 2 June), and the day before is a single change
    /// of the same title too. The row follows its own day.
    #[test]
    fn an_all_day_row_finds_its_day_in_another_zone() {
        let berlin: DateTime<Utc> = "2026-06-01T22:00:00Z".parse().unwrap();
        let new_york: DateTime<Utc> = "2026-06-02T04:00:00Z".parse().unwrap();
        let day_before: DateTime<Utc> = "2026-06-01T04:00:00Z".parse().unwrap();
        let old = "M:ID|CK::rid::2026-06-01T22:00:00+00:00";
        let ours = "M:ID|CK::rid::2026-06-02T04:00:00+00:00";
        let mut events = vec![
            event(
                "M:ID|CK::rid::2026-06-01T04:00:00+00:00",
                "cal",
                "Homeoffice",
                day_before,
            ),
            event(ours, "cal", "Homeoffice", new_york),
        ];
        for ev in &mut events {
            ev.all_day = true;
        }
        assert_eq!(
            plan_repairs(
                &[row(old, "cal", "Homeoffice", berlin)],
                "cal",
                &events,
                (day_before, new_york),
            ),
            vec![Repair::Repoint {
                event_id: old.into(),
                to: ours.into(),
            }],
        );
    }

    /// A row signed in New Zealand's summer (+13) and read in Berlin: 15
    /// January there is 11:00 UTC on the 14th, Berlin's 23:00 UTC on the 14th.
    /// Read 12 hours in, the row named the 14th and moved to the day before.
    #[test]
    fn an_all_day_row_signed_in_new_zealand_s_summer_finds_its_day() {
        let auckland: DateTime<Utc> = "2027-01-14T11:00:00Z".parse().unwrap();
        let berlin_14th: DateTime<Utc> = "2027-01-13T23:00:00Z".parse().unwrap();
        let berlin_15th: DateTime<Utc> = "2027-01-14T23:00:00Z".parse().unwrap();
        let mut events = vec![
            event("day-14", "cal", "Homeoffice", berlin_14th),
            event("day-15", "cal", "Homeoffice", berlin_15th),
        ];
        for ev in &mut events {
            ev.all_day = true;
        }
        assert_eq!(
            plan_repairs(
                &[row("old", "cal", "Homeoffice", auckland)],
                "cal",
                &events,
                (berlin_14th, berlin_15th),
            ),
            vec![Repair::Repoint {
                event_id: "old".into(),
                to: "day-15".into(),
            }],
        );
    }

    /// New Zealand's summer time begins on Sunday 27 September 2026: Sunday's
    /// midnight is 12:00 UTC on the 26th (+12), Monday's 11:00 UTC on the 27th
    /// (+13). Read 12 hours in, both were the 27th, and a row could not tell
    /// them apart; each keeps its own day.
    #[test]
    fn the_first_summer_day_is_not_the_last_winter_day() {
        let sunday: DateTime<Utc> = "2026-09-26T12:00:00Z".parse().unwrap();
        let monday: DateTime<Utc> = "2026-09-27T11:00:00Z".parse().unwrap();
        let mut both = vec![
            event("sunday", "cal", "Urlaub", sunday),
            event("monday", "cal", "Urlaub", monday),
        ];
        for ev in &mut both {
            ev.all_day = true;
        }
        assert_eq!(
            plan_repairs(
                &[row("old", "cal", "Urlaub", monday)],
                "cal",
                &both,
                (sunday, monday),
            ),
            vec![Repair::Repoint {
                event_id: "old".into(),
                to: "monday".into(),
            }],
        );
        // Sunday alone is not Monday's.
        assert!(plan_repairs(
            &[row("old", "cal", "Urlaub", monday)],
            "cal",
            &both[..1],
            (sunday, monday),
        )
        .is_empty());
    }

    #[test]
    fn a_row_outside_what_the_batch_covers_is_left_alone() {
        let start = at(1);
        // The rendered week is far away, and holds an unrelated appointment
        // that happens to share the name.
        assert!(plan_repairs(
            &[row("old", "cal", "Standup", start)],
            "cal",
            &[event("other", "cal", "Standup", at(20))],
            week_of(20),
        )
        .is_empty());
    }

    /// The window includes the events actually in hand, or a recurring
    /// master — whose start can be months before the week being rendered —
    /// could never be repaired at all.
    #[test]
    fn the_batchs_own_events_widen_the_window() {
        let dtstart = Utc.with_ymd_and_hms(2026, 1, 5, 9, 0, 0).unwrap();
        assert_eq!(
            plan_repairs(
                &[row("old", "cal", "Standup", dtstart)],
                "cal",
                &[event("new", "cal", "Standup", dtstart)],
                week_of(20),
            ),
            vec![Repair::Repoint {
                event_id: "old".into(),
                to: "new".into(),
            }],
        );
    }
}
