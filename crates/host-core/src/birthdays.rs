//! Birthday calendars — the pure synthesis (DESIGN.md §10.3).
//!
//! One synthesised, read-only calendar per contact list, populated from the
//! contacts' `birthday` field, surfaced through the same `list_calendars` /
//! `get_events` paths real calendars use. This module holds the Tauri-free,
//! cache-free pieces so BOTH the desktop commands and the mobile cal-ffi Host
//! synthesise identical birthday calendars + events:
//!
//!   - the id helpers (`birthday_calendar_id` / `underlying_contact_list_id` /
//!     `is_birthday_calendar_id`),
//!   - `synthesise_calendar` (the read-only `Calendar` for a contact list),
//!   - `events_for_contacts` (one all-day event per contact×occurrence-year in
//!     range — yearly expansion in-place, no RRULE master).
//!
//! The ORCHESTRATION (walking local + external contact books, reading the
//! snapshot cache) lives here too — `list_birthday_calendars` /
//! `synthesise_birthday_events` — and the read path both hosts share
//! ([`crate::reads`]) shows birthday layers for local AND external contacts
//! (external read from the snapshot cache).

use std::sync::Arc;

use cal_core::{Calendar, ColorSource, Contact, ContactsFeature, ContainerColor, DateRange, Event};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use serde::Serialize;

use crate::cache::CacheStore;
use crate::reads::rows_or_logged_empty;
use crate::registry::{AdapterRegistry, LOCAL_ID};

/// Prefix every synthesised birthday calendar id carries. The `aperio-` prefix
/// makes these unambiguously synthesised (every real adapter mints opaque ids
/// that never start that way).
pub const BIRTHDAY_CALENDAR_PREFIX: &str = "aperio-birthdays:";

/// Prefix every synthesised birthday EVENT id carries:
/// `aperio-birthday:<contact id>:<year>`. Singular, against the plural of
/// [`BIRTHDAY_CALENDAR_PREFIX`], so a calendar id never reads as an event id.
/// Both frontends recognise a birthday event by it where only an id is at
/// hand (the event editors open a read-only summary; the mobile reminder
/// overview reopens one by title), pinned against them by
/// `shared/contracts/birthdayIds.json`.
pub const BIRTHDAY_EVENT_PREFIX: &str = "aperio-birthday:";

/// A warm pink, consistent across every synthesised layer (DESIGN.md §10.3) —
/// distinct from the default-blue palette but muted enough not to dominate.
const BIRTHDAY_LAYER_COLOR_HEX: &str = "#e91e63";

/// Build the calendar id for a contact list. Stable across runs (the underlying
/// contact list id never changes) so the user's per-calendar visibility sticks.
pub fn birthday_calendar_id(contact_list_id: &str) -> String {
    format!("{BIRTHDAY_CALENDAR_PREFIX}{contact_list_id}")
}

/// Inverse: extract the contact list id from a synthesised calendar id, or
/// `None` for non-birthday ids.
pub fn underlying_contact_list_id(calendar_id: &str) -> Option<&str> {
    calendar_id.strip_prefix(BIRTHDAY_CALENDAR_PREFIX)
}

pub fn is_birthday_calendar_id(calendar_id: &str) -> bool {
    calendar_id.starts_with(BIRTHDAY_CALENDAR_PREFIX)
}

/// The read-only synthetic `Calendar` for a contact list.
pub fn synthesise_calendar(contact_list_id: &str, list_name: &str) -> Calendar {
    Calendar {
        color_label: None,
        supports_scheduling: false,
        // Synthetic, read-only birthday layer — no per-event color to store.
        supports_event_color: false,
        always_notifies_attendees: false,
        invitations_reply_only: false,
        stores_occurrence_exceptions: false,
        notifier_name: None,
        invites_by_file: false,
        id: birthday_calendar_id(contact_list_id),
        // The list's own name, nothing else. What a frontend shows —
        // "Geburtstage – Familie" — it builds on its side from the row's
        // `birthdays` layer and its own catalog (DESIGN §10.3, §4.5 a). The core
        // used to stamp English "Birthdays – " here for both frontends to cut
        // off again. No rename override ever reaches a birthday row either —
        // both hosts append them after the overrides are stamped — so there is
        // no user-chosen name here to protect.
        name: list_name.to_string(),
        color: Some(ContainerColor {
            hex: BIRTHDAY_LAYER_COLOR_HEX.to_string(),
            source: ColorSource::Native,
        }),
        read_only: true,
        default_sound: None,
        invitation_import: Default::default(),
        keeps_uid: false,
        // Synthesised and read-only: the defaults (T8).
        time_zones: cal_core::CalendarZones::Every,
        end_zone: true,
        occurrence_zone: false,
        clears_zone: true,
    }
}

/// What a synthesised birthday calendar is a layer OF, carried on its
/// [`crate::wire::CalendarRow`] so a frontend names it in its own language
/// ("Geburtstage – Familie") instead of the core stamping English text into the
/// name for the frontend to cut off again (DESIGN §4.5 a).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct BirthdayLayer {
    /// The contact list whose birthdays the calendar shows.
    pub contact_list_id: String,
    /// That list's name, as its source calls it.
    pub list_name: String,
}

/// The birthday layer a calendar is, or `None` for every other calendar. Read
/// off the calendar itself: its id says which contact list, and
/// [`synthesise_calendar`] names it after that list.
pub fn birthday_layer(calendar: &Calendar) -> Option<BirthdayLayer> {
    underlying_contact_list_id(&calendar.id).map(|list_id| BirthdayLayer {
        contact_list_id: list_id.to_string(),
        list_name: calendar.name.clone(),
    })
}

/// The UTC instant for an all-day birthday on `date`: LOCAL midnight converted
/// to UTC. This is the convention EVERY other all-day event uses — the CalDAV
/// and local-editor paths store all-day starts as local-midnight-as-UTC — so a
/// birthday renders on, and fires reminders for, the correct local day in every
/// timezone. Storing literal UTC-midnight instead placed the birthday a day
/// early for every viewer west of UTC (the whole of the Americas), both in the
/// calendar grid and in the all-day reminder anchor. A local midnight that
/// doesn't exist (a DST spring-forward gap — e.g. the historical midnight
/// transitions some zones used) falls back to UTC-midnight so the occurrence is
/// never dropped. Generic over the zone purely so tests can pin a fixed offset;
/// production always passes `chrono::Local`.
fn birthday_start_instant<Tz: TimeZone>(date: NaiveDate, tz: &Tz) -> Option<DateTime<Utc>> {
    let midnight = date.and_hms_opt(0, 0, 0)?;
    Some(
        tz.from_local_datetime(&midnight)
            .earliest()
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|| Utc.from_utc_datetime(&midnight)),
    )
}

/// The id of the event made for the birthday of the contact `contact_id` in `year`.
fn event_id(contact_id: &str, year: i32) -> String {
    format!("{BIRTHDAY_EVENT_PREFIX}{contact_id}:{year}")
}

/// Materialise one all-day event per (contact, occurrence-year) overlapping
/// `range`. Yearly expansion in-place (rather than an RRULE master) so the rest
/// of the codebase — chip rendering, ARIA labels, navigation — doesn't have to
/// know "this is a virtual recurrence".
pub fn events_for_contacts(
    contacts: Vec<Contact>,
    calendar_id: &str,
    range: DateRange,
) -> Vec<Event> {
    let mut out = Vec::new();
    let start_year = range.start.naive_utc().year();
    let end_year = range.end.naive_utc().year();
    // Cap the year span defensively (an agenda view should never ask for a
    // century of birthdays, but guard against it ballooning the result set).
    let safe_end_year = end_year.min(start_year + 100);

    for contact in contacts {
        let Some(bday) = contact.birthday else {
            continue;
        };
        for year in start_year..=safe_end_year {
            // Feb 29 on a non-leap year falls off the calendar — we don't shift
            // it (same tradeoff iOS Contacts makes); render it on years that
            // have it.
            let Some(date) = NaiveDate::from_ymd_opt(year, bday.month(), bday.day()) else {
                continue;
            };
            let Some(start) = birthday_start_instant(date, &chrono::Local) else {
                continue;
            };
            // All-day events span midnight-to-midnight (the existing convention);
            // the end is start + 1 day.
            let end = start + chrono::Duration::days(1);
            // Skip occurrences that don't overlap the requested range (inclusive
            // bounds — Year view spans Dec 31 23:59:59 to Jan 1 of the next).
            if end <= range.start || start >= range.end {
                continue;
            }
            let age = birthday_age(year, &bday);
            out.push(Event {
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
                was: contact.was.as_deref().map(|was| event_id(was, year)),
                zones_read_only: false,
                organized_elsewhere: false,
                send_invitations: false,
                truncate_tail_overrides: false,
                accepts_exception_loss: false,
                occurrence_shift_minutes: None,
                deletions_not_restored: Vec::new(),
                deletions_left: Vec::new(),
                last_look_error: None,
                id: event_id(&contact.id, year),
                calendar_id: calendar_id.to_string(),
                // The age rides IN the title when the birth year is known —
                // "Max (41)" — because the title is what every surface shows:
                // the calendar chips, the search hits, and above all the
                // reminder notification (whose text is exactly this title).
                // Parentheses keep it language-neutral, so the synthesis stays
                // locale-free like the rest of the core.
                title: match age {
                    Some(age) => format!("{} ({age})", contact.display_name),
                    None => contact.display_name.clone(),
                },
                description: age.map(|age| age.to_string()),
                location: None,
                start,
                end,
                all_day: true,
                recurrence: None,
                tzid: None,
                end_tzid: None,
                color_label: None,
                color_hex: None,
                reminders: Vec::new(),
                sound: None,
                attendees: Vec::new(),
                created_at: contact.created_at,
                updated_at: contact.updated_at,
                etag: None,
                organizer: None,
                attendee_responses: Vec::new(),
                cancelled: false,
                scheduling_silenced: false,
                invites_by_file: false,
                ical_uid: None,
            });
        }
    }
    out
}

/// The age the contact reaches on this occurrence. Feeds both the title suffix
/// ("Max (41)") and the description (the bare number the editors render as the
/// localized "turns N" line). `None` when the birth year is missing / a bogus
/// placeholder (RFC 6350 leaves pre-1900 underdefined) or the age isn't
/// positive — the title (the name) then stands alone.
fn birthday_age(occurrence_year: i32, birthday: &NaiveDate) -> Option<i32> {
    let birth_year = birthday.year();
    let today_year = Utc::now().naive_utc().year();
    if birth_year < 1900 || birth_year > today_year + 1 {
        return None;
    }
    let age = occurrence_year - birth_year;
    if age <= 0 {
        return None;
    }
    Some(age)
}

// ── Orchestration (local address book + the external snapshot cache) ─────────
//
// Walking the contact books + reading the cache is shared by both hosts
// (`crate::reads`). External contacts are read from the host SNAPSHOT CACHE,
// never the adapter — a birthday layer must never trigger a network fetch from
// inside the calendar listing (the EWS GAL alone would block for tens of
// seconds); it reflects whatever is cached and updates on the next listing
// once a contacts background refresh repopulates.
// `local` is a `&dyn ContactsFeature` so this stays adapter-agnostic.

/// Walk every contact list (local + registered external adapters) and emit a
/// synthetic birthday calendar for each one that has at least one contact with
/// a birthday set. Returns `(calendar, account_id)` pairs so the caller can
/// stamp the registry's account-routing alongside the listing.
pub async fn list_birthday_calendars(
    local: &dyn ContactsFeature,
    registry: &Arc<AdapterRegistry>,
    cache: &Arc<CacheStore>,
) -> Vec<(Calendar, String)> {
    let mut out = Vec::new();

    // Local adapter — in-process SQLite, cheap to read directly.
    if let Ok(lists) = local.list_contact_lists().await {
        for list in lists {
            if list_has_birthdays(local, &list.id).await {
                out.push((
                    synthesise_calendar(&list.id, &list.name),
                    LOCAL_ID.to_string(),
                ));
            }
        }
    }

    // External contact accounts — read the cached lists + contacts only.
    for (account_id, _adapter) in registry.snapshot_contact_adapters() {
        let lists = cache.read_contact_lists(&account_id);
        for list in rows_or_logged_empty(lists, "contact lists", &account_id) {
            let contacts = cache.shown_contacts(&account_id, &list.id);
            let contacts = rows_or_logged_empty(contacts, "contacts", &list.id);
            if contacts.iter().any(|c| c.birthday.is_some()) {
                out.push((
                    synthesise_calendar(&list.id, &list.name),
                    account_id.clone(),
                ));
            }
        }
    }
    out
}

/// Compute the birthday events within `range` for the underlying contact list of
/// `synthesised_calendar_id`. `None` when the id isn't a birthday calendar (the
/// caller falls back to the regular adapter path); `Some(vec)` otherwise (an
/// empty vec = "the list exists but has no cached contacts").
pub async fn synthesise_birthday_events(
    local: &dyn ContactsFeature,
    registry: &Arc<AdapterRegistry>,
    cache: &Arc<CacheStore>,
    synthesised_calendar_id: &str,
    range: DateRange,
) -> Option<Vec<Event>> {
    let list_id = underlying_contact_list_id(synthesised_calendar_id)?;
    // Ids are unique across local + external adapters, so the list id alone says
    // where to look. Local adapter first (in-process), then the snapshot CACHE
    // for external books — never the adapter (no network fetch on render).
    if let Ok(contacts) = local.get_contacts(list_id).await {
        if !contacts.is_empty() {
            return Some(events_for_contacts(
                contacts,
                synthesised_calendar_id,
                range,
            ));
        }
    }
    let accounts: Vec<String> = registry
        .account_for_contact_list(list_id)
        .map(|a| vec![a])
        .unwrap_or_else(|| {
            registry
                .snapshot_contact_adapters()
                .into_iter()
                .map(|(account_id, _adapter)| account_id)
                .collect()
        });
    for account_id in accounts {
        let contacts = cache.shown_contacts(&account_id, list_id);
        let contacts = rows_or_logged_empty(contacts, "contacts", list_id);
        if !contacts.is_empty() {
            return Some(events_for_contacts(
                contacts,
                synthesised_calendar_id,
                range,
            ));
        }
    }
    Some(Vec::new())
}

async fn list_has_birthdays(local: &dyn ContactsFeature, list_id: &str) -> bool {
    match local.get_contacts(list_id).await {
        Ok(contacts) => contacts.iter().any(|c| c.birthday.is_some()),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_contact(name: &str, bday: Option<NaiveDate>) -> Contact {
        Contact {
            urls: Vec::new(),
            anniversary: None,
            job_title: None,
            name_prefix: None,
            name_suffix: None,
            department: None,
            id: format!("c-{name}"),
            list_id: "list-x".into(),
            display_name: name.into(),
            given_name: None,
            family_name: None,
            organization: None,
            emails: Vec::new(),
            phone_numbers: Vec::new(),
            birthday: bday,
            notes: None,
            members: None,
            has_photo: false,
            addresses: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            etag: None,
            pending: None,
            was: None,
            original_left_in: None,
        }
    }

    #[test]
    fn calendar_id_round_trips_through_prefix_helpers() {
        let id = birthday_calendar_id("list-1234");
        assert_eq!(id, "aperio-birthdays:list-1234");
        assert!(is_birthday_calendar_id(&id));
        assert_eq!(underlying_contact_list_id(&id), Some("list-1234"));
        assert!(!is_birthday_calendar_id("calendar-x"));
        assert!(underlying_contact_list_id("calendar-x").is_none());
    }

    #[test]
    fn a_birthday_still_says_the_name_its_contact_had() {
        let contact = Contact {
            was: Some("aperio-new-1".into()),
            ..make_contact("Max", NaiveDate::from_ymd_opt(1985, 4, 17))
        };
        let start = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let range = DateRange::new(start, start + chrono::Duration::days(200));
        let events = events_for_contacts(vec![contact], "cal", range);
        let named = |ev: &Event| (ev.id.clone(), ev.was.clone().unwrap());
        assert_eq!(
            events.iter().map(named).collect::<Vec<_>>(),
            [(
                "aperio-birthday:c-Max:2024".to_string(),
                "aperio-birthday:aperio-new-1:2024".to_string()
            )]
        );
    }

    #[test]
    fn events_for_contacts_emits_one_per_year_in_range() {
        let contacts = vec![make_contact(
            "Max",
            Some(NaiveDate::from_ymd_opt(1985, 4, 17).unwrap()),
        )];
        let start = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 12, 31, 23, 59, 59).unwrap();
        let range = DateRange::new(start, end);
        let events = events_for_contacts(contacts, "cal", range);
        assert_eq!(events.len(), 3);
        for ev in &events {
            assert_eq!(ev.calendar_id, "cal");
            assert!(ev.all_day);
            let age: i32 = ev.description.as_deref().unwrap().parse().unwrap();
            assert!((39..=41).contains(&age));
            // The known birth year puts the age into the title itself — the
            // string every chip, search hit and reminder notification shows.
            assert_eq!(ev.title, format!("Max ({age})"));
        }
        let years: Vec<_> = events
            .iter()
            .map(|e| e.id.rsplit(':').next().unwrap().to_string())
            .collect();
        assert!(years.contains(&"2024".to_string()));
        assert!(years.contains(&"2026".to_string()));
    }

    #[test]
    fn birthday_start_instant_lands_on_the_local_day_west_of_utc() {
        // The regression guard for the "one day early west of UTC" bug: a
        // birthday must resolve to LOCAL midnight, so its LOCAL date is the
        // birthday's own date in EVERY zone — not UTC midnight, which reads back
        // as the previous day anywhere with a negative offset. FixedOffset makes
        // this deterministic regardless of the test machine's timezone (CI runs
        // UTC, where the bug is invisible).
        let west = chrono::FixedOffset::west_opt(5 * 3600).unwrap(); // e.g. New York (UTC−5)
        let date = NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        let start = birthday_start_instant(date, &west).unwrap();
        // Local-midnight-as-UTC in UTC−5 is 05:00Z; the key assertion is the
        // round-trip: converted back to that zone, it's the birthday's own day.
        assert_eq!(start.with_timezone(&west).date_naive(), date);
        assert_eq!(start, Utc.with_ymd_and_hms(2026, 5, 20, 5, 0, 0).unwrap());
    }

    #[test]
    fn events_for_contacts_skips_feb_29_on_non_leap_years() {
        let contacts = vec![make_contact(
            "Leapling",
            Some(NaiveDate::from_ymd_opt(2000, 2, 29).unwrap()),
        )];
        let start = Utc.with_ymd_and_hms(2023, 1, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2025, 12, 31, 23, 59, 59).unwrap();
        let events = events_for_contacts(contacts, "cal", DateRange::new(start, end));
        assert_eq!(events.len(), 1);
        assert!(events[0].id.ends_with(":2024"));
    }

    #[test]
    fn events_for_contacts_drops_contacts_without_birthday() {
        let contacts = vec![
            make_contact(
                "Has-Birthday",
                Some(NaiveDate::from_ymd_opt(1990, 6, 1).unwrap()),
            ),
            make_contact("No-Birthday", None),
        ];
        let start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 12, 31, 23, 59, 59).unwrap();
        let events = events_for_contacts(contacts, "cal", DateRange::new(start, end));
        assert_eq!(events.len(), 1);
        // 1990 → the 2026 occurrence turns 36, and the title says so.
        assert_eq!(events[0].title, "Has-Birthday (36)");
    }

    #[test]
    fn events_for_contacts_skips_dates_outside_range() {
        let contacts = vec![make_contact(
            "Out-Of-Range",
            Some(NaiveDate::from_ymd_opt(1995, 1, 5).unwrap()),
        )];
        let start = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 8, 31, 23, 59, 59).unwrap();
        let events = events_for_contacts(contacts, "cal", DateRange::new(start, end));
        assert!(events.is_empty());
    }

    #[test]
    fn synthesise_calendar_is_read_only_with_birthday_colour() {
        let cal = synthesise_calendar("list-id", "Family");
        assert!(cal.read_only);
        assert_eq!(cal.name, "Family");
        assert_eq!(cal.id, "aperio-birthdays:list-id");
        assert_eq!(cal.color.as_ref().unwrap().hex, BIRTHDAY_LAYER_COLOR_HEX);
    }

    #[test]
    fn a_birthday_calendar_names_its_layer_and_no_other_calendar_has_one() {
        let cal = synthesise_calendar("list-id", "Family");
        assert_eq!(
            birthday_layer(&cal),
            Some(BirthdayLayer {
                contact_list_id: "list-id".into(),
                list_name: "Family".into(),
            })
        );
        let mut plain = cal.clone();
        plain.id = "caldav-calendar-1".into();
        assert_eq!(birthday_layer(&plain), None);
    }

    /// The row is where the layer reaches a frontend: present on a birthday
    /// calendar, ABSENT (not null) on every other, stamped by `new` so no host
    /// can forget it.
    #[test]
    fn the_row_carries_the_layer_only_for_a_birthday_calendar() {
        let row = crate::wire::CalendarRow::new(
            synthesise_calendar("list-id", "Family"),
            LOCAL_ID.to_string(),
            Default::default(),
            Default::default(),
            false,
        );
        let json = serde_json::to_value(&row).expect("a row serializes");
        assert_eq!(json["name"], "Family");
        assert_eq!(json["birthdays"]["contact_list_id"], "list-id");
        assert_eq!(json["birthdays"]["list_name"], "Family");
        // Its reminders never leave Aperio, so it keeps every kind (TODO B7
        // 222), whatever its account would say.
        assert_eq!(json["reminder_capabilities"]["after_start"], true);
        let mut plain = synthesise_calendar("list-id", "Family");
        plain.id = "caldav-calendar-1".into();
        let json = serde_json::to_value(crate::wire::CalendarRow::new(
            plain,
            LOCAL_ID.to_string(),
            Default::default(),
            Default::default(),
            false,
        ))
        .expect("a row serializes");
        assert!(json.get("birthdays").is_none());
        assert_eq!(json["reminder_capabilities"]["after_start"], false);
    }

    #[test]
    fn birthday_age_emits_age_when_birth_year_is_sensible() {
        let age = birthday_age(2026, &NaiveDate::from_ymd_opt(1985, 4, 17).unwrap());
        assert_eq!(age, Some(41));
    }

    #[test]
    fn birthday_age_omits_age_for_placeholder_year() {
        let age = birthday_age(2026, &NaiveDate::from_ymd_opt(1604, 5, 1).unwrap());
        assert!(age.is_none());
    }

    #[test]
    fn placeholder_birth_year_keeps_the_bare_name_as_title() {
        // A pre-1900 year is a "year unknown" placeholder, not an age source —
        // the title must stay the plain name, with no description either.
        let contacts = vec![make_contact(
            "Ohne-Jahr",
            Some(NaiveDate::from_ymd_opt(1604, 5, 1).unwrap()),
        )];
        let start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 12, 31, 23, 59, 59).unwrap();
        let events = events_for_contacts(contacts, "cal", DateRange::new(start, end));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "Ohne-Jahr");
        assert!(events[0].description.is_none());
    }

    /// The Rust half of the birthday id contract. Its TypeScript twin is
    /// `src/state/birthdays.test.ts`, and both read the SAME file: both
    /// frontends recognise a synthesised calendar or event by these prefixes,
    /// and a misspelt one would let a contact-derived event open a form whose
    /// save can only fail.
    mod id_contract {
        use super::*;

        /// `include_str!` on purpose — `host-core` is the host and never leaves
        /// this repository (see the reach guard in `host-plugins`).
        const CONTRACT: &str = include_str!("../../../shared/contracts/birthdayIds.json");

        #[test]
        fn the_ids_are_spelled_as_the_frontends_read_them() {
            let c: serde_json::Value =
                serde_json::from_str(CONTRACT).expect("the contract fixture is valid JSON");
            assert_eq!(c["calendarPrefix"], BIRTHDAY_CALENDAR_PREFIX);
            assert_eq!(c["eventPrefix"], BIRTHDAY_EVENT_PREFIX);
            let ex = &c["examples"];
            let list = ex["contactListId"].as_str().expect("a list id");
            let calendar_id = ex["calendarId"].as_str().expect("a calendar id");
            assert_eq!(birthday_calendar_id(list), calendar_id);
            assert_eq!(underlying_contact_list_id(calendar_id), Some(list));
            // The event id the synthesis actually mints, not a format string.
            let mut contact =
                make_contact("x", Some(NaiveDate::from_ymd_opt(1990, 3, 10).unwrap()));
            contact.id = ex["contactId"].as_str().expect("a contact id").to_string();
            let year = i32::try_from(ex["year"].as_i64().expect("a year")).expect("a year fits");
            let start = Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).unwrap();
            let end = Utc.with_ymd_and_hms(year, 12, 31, 23, 59, 59).unwrap();
            let events =
                events_for_contacts(vec![contact], calendar_id, DateRange::new(start, end));
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].id, ex["eventId"].as_str().expect("an event id"));
        }
    }
}
