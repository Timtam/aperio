//! The rows of ONE series, read by its id, and how far they can be trusted.
//!
//! Splitting a series ("this and all following") has to know every occurrence
//! the provider keeps as a row of its own, `{series}::rid::{slot}`: a changed
//! one stands in for its slot, and a cancelled one is an occurrence the user
//! deleted, which the new series must not bring back (decision 134). A date
//! range cannot find them all. A row counts by the slot it names, its own
//! times may lie anywhere, and the series may run for years. So the read goes
//! by id, on the table's primary key, and never warms, heals or filters
//! (decision 135): it is a look at what the cache holds, nothing more.
//!
//! What the cache holds is not always the whole calendar. Exchange and CalDAV
//! keep every row; Google keeps the rows of a window around today. So the read
//! says how far its rows reach (decision 139), and the frontend can ask before
//! it trusts rows that may be missing. What a window vouches for is where a row
//! stands NOW, not the slot it names: see [`SeriesReach::Window`].

use cal_core::operation::{changed, is_own_name};
use cal_core::{
    occurrences_between, override_id, same_slot, series_end_on_clock, split_override_id, DateRange,
    Event, EventRecurrence, Series, OVERRIDE_ID_MARKER,
};
use chrono::{DateTime, Utc};

use super::event_rows::event_row;
use super::{unbounded_window, CacheStore, SyncScope};
use crate::birthdays::is_birthday_calendar_id;
use crate::operations::links::event_by_now;
use crate::registry::{AdapterRegistry, LOCAL_ID};
use crate::reminders::{date_of, device_clock, occurrence_at};
use crate::series_read::of_series_named;

/// How far a calendar's cached rows reach: where a series' rows can be missing
/// because the cache never held them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeriesReach {
    /// Every row the calendar has is here: the provider hands over the whole
    /// calendar (Exchange, CalDAV), or the calendar keeps no such rows at all
    /// (local and birthday calendars).
    Complete,
    /// Only the rows whose event now lies inside this stretch are sure to be
    /// here. A provider that fills its cache for a window (Google) filters
    /// its rows by the time they are shown, not by the slot they name, on the
    /// full read and on every delta. So a cancelled row, which stands at its
    /// slot, is missing only when that slot lies outside; a changed one moved
    /// out of the stretch is missing whatever its slot.
    Window {
        start: chrono::DateTime<chrono::Utc>,
        end: chrono::DateTime<chrono::Utc>,
    },
    /// Nothing is sure: the calendar was never read, or was written to since
    /// it was last read in full. Every write clears the window until the next
    /// refresh, because the write may have changed rows the cache still shows
    /// as they were.
    Unknown,
}

impl SeriesReach {
    /// Whether a row that is shown at `at` would be here.
    pub(crate) fn holds(&self, at: chrono::DateTime<chrono::Utc>) -> bool {
        match self {
            Self::Complete => true,
            Self::Window { start, end } => (*start..*end).contains(&at),
            Self::Unknown => false,
        }
    }
}

/// The rows of one series besides its master, and how far they reach.
#[derive(Debug, Clone, PartialEq)]
pub struct SeriesRows {
    /// Changed and cancelled occurrences alike, by the time they are shown.
    pub rows: Vec<Event>,
    pub reach: SeriesReach,
}

impl SeriesRows {
    /// A calendar that keeps no occurrence rows: nothing, and nothing missing.
    fn none() -> Self {
        Self {
            rows: Vec::new(),
            reach: SeriesReach::Complete,
        }
    }
}

/// The reach a recorded window stands for. The folder-complete window is the
/// cache's own sentinel, so it is recognised by value.
pub(super) fn reach_of(
    window: Option<(chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)>,
) -> SeriesReach {
    match window {
        None => SeriesReach::Unknown,
        Some((start, end)) => {
            let unbounded = unbounded_window();
            if start <= unbounded.start && end >= unbounded.end {
                SeriesReach::Complete
            } else {
                SeriesReach::Window { start, end }
            }
        }
    }
}

/// The first id past every id that starts with `prefix`, in the database's
/// binary order: the prefix with its last character raised by one. Rows whose
/// id starts with the prefix are exactly those in `[prefix, prefix_end)`.
pub(crate) fn prefix_end(prefix: &str) -> String {
    let mut end = prefix.to_string();
    let last = end.pop().expect("the override marker is never empty");
    // The marker ends the prefix, and it is ASCII, so the next character is too.
    end.push(char::from_u32(u32::from(last) + 1).expect("an ASCII character has a successor"));
    end
}

/// The occurrences of `series_id` in `calendar_id` that are apart from it, as they are
/// shown: with the changes that wait, one you deleted as a cancelled one. And how far
/// they reach.
pub fn series_rows(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar_id: &str,
    series_id: &str,
) -> cal_core::Result<SeriesRows> {
    if is_own_name(series_id) && !series_id.contains(OVERRIDE_ID_MARKER) {
        return new_series_rows(registry, cache, calendar_id, series_id);
    }
    let SeriesRows { mut rows, reach } = kept_series_rows(registry, cache, calendar_id, series_id)?;
    if let Some(account) = registry.account_for_calendar(calendar_id) {
        rows = cache
            .shown_occurrences(&account, calendar_id, series_id, rows)
            .map_err(|err| cal_core::Error::internal(err.to_string()))?;
    }
    Ok(SeriesRows { rows, reach })
}

/// [`series_rows`] of a series that Aperio named itself. One that stands by now is read as
/// what it became; before that, what it is to be created with is all there is.
fn new_series_rows(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar_id: &str,
    series_id: &str,
) -> cal_core::Result<SeriesRows> {
    let unread = |err: crate::db::DbError| cal_core::Error::internal(err.to_string());
    let by_now = cache.db.with_read_conn(|c| event_by_now(c, series_id));
    if let Some((calendar, id)) = by_now {
        let SeriesRows { rows, reach } = series_rows(registry, cache, &calendar, &id)?;
        let rows = of_series_named(rows, series_id);
        return Ok(SeriesRows { rows, reach });
    }
    let Some(account) = registry.account_for_calendar(calendar_id) else {
        return Ok(SeriesRows::none());
    };
    let rows = cache
        .created_with(&account, calendar_id, series_id)
        .map_err(unread)?;
    let reach = SeriesReach::Complete;
    Ok(SeriesRows { rows, reach })
}

/// The rows of `series_id` in `calendar_id` as its provider has them, and how far they
/// reach.
///
/// A local calendar keeps no occurrence rows, nor does a birthday calendar, so
/// both answer with none and nothing missing. An external calendar without an
/// adapter is an error, as it is for `get_events`: the frontend must not plan a
/// split on rows it could not read.
pub(crate) fn kept_series_rows(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar_id: &str,
    series_id: &str,
) -> cal_core::Result<SeriesRows> {
    if series_id.is_empty() {
        return Err(cal_core::Error::invalid_input(
            "a series read needs a series id",
        ));
    }
    // An occurrence's id would read as a series whose id holds the marker, and
    // find nothing: a split planned on that would miss every row.
    if series_id.contains(OVERRIDE_ID_MARKER) {
        return Err(cal_core::Error::invalid_input(format!(
            "'{series_id}' names an occurrence, not a series"
        )));
    }
    if is_birthday_calendar_id(calendar_id) {
        return Ok(SeriesRows::none());
    }
    let account = registry
        .account_for_calendar(calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(SeriesRows::none());
    }
    if registry.calendar_adapter(&account).is_none() {
        return Err(crate::registry::calendar_not_routable(calendar_id));
    }
    cache
        .read_series_rows(&account, calendar_id, series_id)
        .map_err(|err| cal_core::Error::internal(err.to_string()))
}

/// The series `head`, whose dates are rows all of them, laid out by its rule.
fn by_its_rule(head: &Event) -> Event {
    let repeat = head.recurrence.clone();
    Event {
        recurrence: repeat.map(|it| EventRecurrence::new(it.rrule, it.exceptions)),
        ..head.clone()
    }
}

/// Of `rows`, the dates of the series `head` that are rows all of them, those that were changed
/// on their own, and with them those the rule makes in the `window` that was read and that are
/// not there: they were deleted.
fn different_dates(head: &Event, mut rows: Vec<Event>, window: Option<DateRange>) -> Vec<Event> {
    let by_rule = by_its_rule(head);
    let slot = |row: &Event| {
        split_override_id(&row.id)
            .ok()
            .flatten()
            .map(|(_, slot)| slot)
    };
    let made = window.zip(Series::of(&by_rule)).and_then(|(read, series)| {
        let all = occurrences_between(&series, device_clock(), read.start, read.end)?;
        Some(
            all.into_iter()
                .filter(move |at| (read.start..read.end).contains(at)),
        )
    });
    let there: Vec<_> = rows.iter().filter_map(slot).collect();
    let is_there =
        |at: &DateTime<Utc>| there.iter().any(|slot| same_slot(*slot, *at, head.all_day));
    let gone = made.into_iter().flatten().filter(|at| !is_there(at));
    let gone: Vec<_> = gone
        .map(|at| Event {
            cancelled: true,
            ..date_of(&by_rule, at)
        })
        .collect();
    rows.retain(|row| {
        let as_by_rule = slot(row).and_then(|slot| occurrence_at(&by_rule, slot));
        as_by_rule.is_none_or(|as_by_rule| !changed(row, &as_by_rule).is_empty())
    });
    rows.extend(gone);
    rows
}

/// Where the dates of the series `was` stand once it is saved as `now`, both with dates that
/// are rows all of them.
pub(crate) fn carried(rows: Vec<Event>, was: &Event, now: &Event) -> Vec<Event> {
    let repeats = |event: &Event| event.recurrence.as_ref().map(|it| it.rrule.clone());
    let stays_put = (was.start, was.all_day, &was.tzid, repeats(was))
        == (now.start, now.all_day, &now.tzid, repeats(now));
    let by_rule = by_its_rule(now);
    let clock_of = |event| Series::of(event).map(|series| series.clock(device_clock()));
    let clocks = clock_of(was).zip(clock_of(now));
    // The phone may have dates before the first it names, each changed on its own.
    let ends_before = |at: DateTime<Utc>| {
        let rrule = repeats(now)?;
        let (device, tzid) = (device_clock(), now.tzid.as_deref());
        let end = series_end_on_clock(&rrule, now.start, now.all_day, tzid, Some(device.name()))?;
        Some(end.end_day < clock_of(now)?.day(at).to_string())
    };
    let ends_before = |at| ends_before(at).unwrap_or(false);
    let (mut own, mut dates) = (Vec::new(), Vec::new());
    for row in rows {
        let Some((_, slot)) = split_override_id(&row.id).ok().flatten() else {
            continue;
        };
        let was_changed = !changed(&row, &date_of(was, slot)).is_empty();
        let is_earlier = slot < was.start && !ends_before(slot);
        // Of another the rule does not make the platform alone knows why it is there.
        if was_changed && (stays_put || is_earlier || occurrence_at(&by_rule, slot).is_some()) {
            let id = override_id(&now.id, slot);
            own.push(Event { id, ..row });
        }
        // The one the rule has there goes on with it, whether it was changed or not.
        if stays_put || (slot == was.start && !ends_before(now.start)) {
            let there = if stays_put { slot } else { now.start };
            dates.push(date_of(now, there));
        } else if let Some((from, to)) = &clocks {
            let there = from.following(was.start, slot, to, now.start);
            dates.extend(occurrence_at(&by_rule, there));
        }
    }
    // One that was changed takes the place of the one the rule has there.
    dates.extend(own);
    dates
}

/// Whether the dates of the series `series_id` are rows of their own, all of them
/// ([`EventRecurrence::dates_are_rows`]).
pub(crate) fn dates_are_rows(
    c: &rusqlite::Connection,
    calendar: &str,
    series_id: &str,
) -> crate::db::DbResult<bool> {
    let sql = r#"SELECT EXISTS(SELECT 1 FROM cache_events
                  WHERE calendar_id = ?1 AND id = ?2
                    AND payload LIKE '%"dates_are_rows":true%')"#;
    Ok(c.query_row(sql, [calendar, series_id], |r| r.get(0))?)
}

impl CacheStore {
    /// The cached rows of one series besides its master, whatever their dates
    /// and cancelled ones included, with the reach of the calendar's cache.
    /// Of a series whose dates are rows all of them, those alone that were changed or
    /// deleted.
    /// Both are read in one transaction: a refresh that lands between them
    /// would pair its rows with the window before it, or the other way round.
    pub(crate) fn read_series_rows(
        &self,
        account: &str,
        calendar: &str,
        series_id: &str,
    ) -> crate::db::DbResult<SeriesRows> {
        let from = format!("{series_id}{OVERRIDE_ID_MARKER}");
        let until = prefix_end(&from);
        self.db.with_read_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let window = read_event_window(&tx, account, calendar)?;
            let rows = {
                let mut stmt = tx.prepare(
                    "SELECT payload FROM cache_events
                     WHERE account_id = ?1 AND calendar_id = ?2
                       AND id >= ?3 AND id < ?4
                     ORDER BY start_utc",
                )?;
                let rows = stmt
                    .query_map(rusqlite::params![account, calendar, from, until], |r| {
                        r.get::<_, String>(0)
                    })?;
                super::rows_to_structs(rows, "cache_events")?
            };
            let head = event_row(&tx, account, calendar, series_id, Ok)?;
            let rows = match head.filter(Event::dates_are_rows) {
                Some(head) => {
                    let read = window.map(|(start, end)| DateRange { start, end });
                    different_dates(&head, rows, read)
                }
                None => rows,
            };
            Ok(SeriesRows {
                rows,
                reach: reach_of(window),
            })
        })
    }
}

/// The event window recorded for `calendar`, read on the caller's connection
/// so it shares the caller's transaction.
fn read_event_window(
    c: &rusqlite::Connection,
    account: &str,
    calendar: &str,
) -> crate::db::DbResult<Option<(chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)>> {
    use rusqlite::OptionalExtension;
    let window = c
        .query_row(
            "SELECT window_start, window_end FROM cache_sync_state
              WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3",
            rusqlite::params![account, SyncScope::Events.as_str(), calendar],
            |r| {
                Ok((
                    super::opt_ts(r.get::<_, Option<String>>(0)?)?,
                    super::opt_ts(r.get::<_, Option<String>>(1)?)?,
                ))
            },
        )
        .optional()?;
    Ok(match window {
        Some((Some(start), Some(end))) => Some((start, end)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::{TimeZone, Utc};
    use rusqlite::params;

    use super::*;
    use crate::db::DbHandle;
    use cal_core::DateRange;

    const ACC: &str = "acc-1";
    const CAL: &str = "cal-1";

    fn setup() -> CacheStore {
        let db = DbHandle::open_in_memory().unwrap();
        let store = CacheStore::new(db);
        store
            .db
            .with_conn(|c| {
                c.execute(
                    "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                     VALUES (?1, 'suite', 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    params![ACC],
                )
            })
            .unwrap();
        store
    }

    fn row(id: &str, year: i32, cancelled: bool) -> Event {
        let start = Utc.with_ymd_and_hms(year, 6, 1, 9, 0, 0).unwrap();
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
            calendar_id: CAL.into(),
            title: id.into(),
            description: None,
            location: None,
            start,
            end: if cancelled {
                start
            } else {
                start + chrono::Duration::hours(1)
            },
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
            cancelled,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    fn window(from: i32, to: i32) -> DateRange {
        DateRange::new(
            Utc.with_ymd_and_hms(from, 1, 1, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(to, 1, 1, 0, 0, 0).unwrap(),
        )
    }

    fn ids(rows: &SeriesRows) -> Vec<&str> {
        rows.rows.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn every_row_of_the_series_whatever_its_date() {
        let store = setup();
        let cached = [
            row("ev-1", 2026, false),
            row("ev-1::rid::2026-06-01T09:00:00Z", 2026, false),
            // Deleted, and years past any window a range read would ask for.
            row("ev-1::rid::2031-06-01T09:00:00Z", 2031, true),
            // A row whose id only STARTS like the series': another series.
            row("ev-10::rid::2026-06-01T09:00:00Z", 2026, true),
            row("ev-1x", 2026, false),
            row("ev-2::rid::2026-06-01T09:00:00Z", 2026, true),
        ];
        store
            .replace_calendar_events(ACC, CAL, window(2026, 2027), &cached)
            .unwrap();

        let got = store.read_series_rows(ACC, CAL, "ev-1").unwrap();
        assert_eq!(
            ids(&got),
            vec![
                "ev-1::rid::2026-06-01T09:00:00Z",
                "ev-1::rid::2031-06-01T09:00:00Z",
            ],
            "the series' rows, in the order they are shown, and nothing else",
        );
        assert!(
            got.rows[1].cancelled,
            "a cancelled row is read like any other"
        );
    }

    #[test]
    fn another_calendar_keeps_its_rows() {
        let store = setup();
        store
            .replace_calendar_events(
                ACC,
                "cal-2",
                window(2026, 2027),
                &[row("ev-1::rid::2026-06-01T09:00:00Z", 2026, false)],
            )
            .unwrap();
        let got = store.read_series_rows(ACC, CAL, "ev-1").unwrap();
        assert!(got.rows.is_empty());
    }

    #[test]
    fn the_reach_is_the_window_the_cache_was_filled_for() {
        let store = setup();
        store
            .replace_calendar_events(ACC, CAL, window(2026, 2027), &[])
            .unwrap();
        assert_eq!(
            store.read_series_rows(ACC, CAL, "ev-1").unwrap().reach,
            SeriesReach::Window {
                start: window(2026, 2027).start,
                end: window(2026, 2027).end,
            },
        );
    }

    #[test]
    fn a_calendar_held_whole_reaches_everywhere() {
        let store = setup();
        store
            .replace_calendar_events(ACC, CAL, unbounded_window(), &[])
            .unwrap();
        assert_eq!(
            store.read_series_rows(ACC, CAL, "ev-1").unwrap().reach,
            SeriesReach::Complete,
        );
    }

    #[test]
    fn a_calendar_never_read_or_written_since_reaches_nowhere() {
        let store = setup();
        assert_eq!(
            store.read_series_rows(ACC, CAL, "ev-1").unwrap().reach,
            SeriesReach::Unknown,
            "never read",
        );
        store
            .replace_calendar_events(
                ACC,
                CAL,
                unbounded_window(),
                &[row("ev-1::rid::2026-06-01T09:00:00Z", 2026, true)],
            )
            .unwrap();
        store.invalidate(ACC, SyncScope::Events, CAL).unwrap();
        let got = store.read_series_rows(ACC, CAL, "ev-1").unwrap();
        assert_eq!(got.reach, SeriesReach::Unknown, "written to since");
        assert_eq!(
            got.rows.len(),
            1,
            "the rows it still holds are read all the same"
        );
    }

    #[test]
    fn the_prefix_ends_right_after_every_id_that_starts_with_it() {
        let from = format!("ev-1{OVERRIDE_ID_MARKER}");
        let until = prefix_end(&from);
        assert_eq!(until, "ev-1::rid:;");
        assert!(format!("{from}9999-12-31T23:59:59Z").as_str() < until.as_str());
        assert!(from.as_str() < until.as_str());
    }

    fn registry() -> AdapterRegistry {
        AdapterRegistry::new(
            Arc::new(plugin_core::PluginManager::new("0.1.0")),
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        )
    }

    #[test]
    fn a_local_or_birthday_calendar_keeps_no_rows_and_misses_none() {
        let registry = registry();
        let cache = setup();
        for calendar in ["local-cal", "aperio-birthdays:list-1"] {
            let got = series_rows(&registry, &cache, calendar, "ev-1").unwrap();
            assert_eq!(got, SeriesRows::none(), "{calendar}");
        }
    }

    /// An external calendar's adapter, which a series read must never call: it
    /// only looks at the cache.
    struct NeverAsked;

    #[async_trait::async_trait]
    impl cal_core::CalendarFeature for NeverAsked {
        async fn list_calendars(&self) -> cal_core::Result<Vec<cal_core::Calendar>> {
            unreachable!("a series read never asks the provider")
        }
        async fn get_events(
            &self,
            _calendar: &str,
            _range: DateRange,
        ) -> cal_core::Result<Vec<Event>> {
            unreachable!("a series read never asks the provider")
        }
        async fn create_event(
            &self,
            _calendar: &str,
            _event: cal_core::NewEvent,
        ) -> cal_core::Result<Event> {
            unreachable!("a series read never asks the provider")
        }
        async fn update_event(&self, _event: Event) -> cal_core::Result<Event> {
            unreachable!("a series read never asks the provider")
        }
        async fn delete_event(
            &self,
            _id: &cal_core::ItemRef,
            _notify: bool,
        ) -> cal_core::Result<()> {
            unreachable!("a series read never asks the provider")
        }
        async fn get_free_busy(
            &self,
            _emails: &[&str],
            _range: DateRange,
        ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
            unreachable!("a series read never asks the provider")
        }
    }

    #[test]
    fn an_external_calendar_is_read_from_its_accounts_cache() {
        let registry = registry();
        registry.register_host_adapter(ACC, Some(Arc::new(NeverAsked)), None);
        registry.note_calendar_route(CAL, ACC);
        let cache = setup();
        cache
            .replace_calendar_events(
                ACC,
                CAL,
                window(2026, 2027),
                &[
                    row("ev-1::rid::2031-06-01T09:00:00Z", 2031, true),
                    row("ev-2::rid::2026-06-01T09:00:00Z", 2026, false),
                ],
            )
            .unwrap();
        let got = series_rows(&registry, &cache, CAL, "ev-1").unwrap();
        assert_eq!(ids(&got), vec!["ev-1::rid::2031-06-01T09:00:00Z"]);
        assert_eq!(
            got.reach,
            SeriesReach::Window {
                start: window(2026, 2027).start,
                end: window(2026, 2027).end,
            },
        );
    }

    #[test]
    fn a_calendar_with_no_adapter_is_not_read_as_empty() {
        let registry = registry();
        registry.note_calendar_route(CAL, ACC);
        let err = series_rows(&registry, &setup(), CAL, "ev-1").unwrap_err();
        assert!(matches!(err, cal_core::Error::NotFound(_)), "{err:?}");
    }

    /// An invitation finds its series and the series' changed occurrences
    /// by the id the cache holds now, though the caller's is one Exchange has
    /// re-minted since (its ChangeKey): else every moved occurrence would go
    /// out as a deletion (review round 2, finding 7).
    #[tokio::test]
    async fn an_invitation_finds_its_series_under_a_stale_exchange_id() {
        let registry = registry();
        registry.register_host_adapter(ACC, Some(Arc::new(NeverAsked)), None);
        registry.note_calendar_route(CAL, ACC);
        let cache = setup();
        let series = |id: &str| Event {
            recurrence: Some(cal_core::EventRecurrence::new(
                "FREQ=WEEKLY".into(),
                Vec::new(),
            )),
            ..row(id, 2026, false)
        };
        cache
            .replace_calendar_events(
                ACC,
                CAL,
                unbounded_window(),
                &[
                    series("M:item-1|ck-2"),
                    row("M:item-1|ck-2::rid::2026-06-08T09:00:00Z", 2026, false),
                ],
            )
            .unwrap();
        // The cache holds the whole calendar: the provider is never asked.
        let (master, overrides) = crate::invitation_mail::series_for_invitation(
            &registry,
            &cache,
            series("M:item-1|ck-1"),
        )
        .await
        .unwrap();
        assert_eq!(master.id, "M:item-1|ck-2");
        assert_eq!(
            overrides.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["M:item-1|ck-2::rid::2026-06-08T09:00:00Z"]
        );
        // A single appointment carries none.
        let single = row("S:item-2|ck-1", 2026, false);
        let (_, overrides) =
            crate::invitation_mail::series_for_invitation(&registry, &cache, single)
                .await
                .unwrap();
        assert!(overrides.is_empty());
    }

    /// A provider that answers only the series read, as Google does for the
    /// rows its window misses; `None` fails it the way an offline read does.
    struct SeriesFromProvider(Option<Vec<Event>>);

    #[async_trait::async_trait]
    impl cal_core::CalendarFeature for SeriesFromProvider {
        async fn list_calendars(&self) -> cal_core::Result<Vec<cal_core::Calendar>> {
            unreachable!()
        }
        async fn get_events(
            &self,
            _calendar: &str,
            _range: DateRange,
        ) -> cal_core::Result<Vec<Event>> {
            unreachable!()
        }
        async fn create_event(
            &self,
            _calendar: &str,
            _event: cal_core::NewEvent,
        ) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _event: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(
            &self,
            _id: &cal_core::ItemRef,
            _notify: bool,
        ) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(
            &self,
            _emails: &[&str],
            _range: DateRange,
        ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
            unreachable!()
        }
        async fn get_series_rows(&self, master: &Event) -> cal_core::Result<Vec<Event>> {
            assert_eq!(master.id, "ev-1", "asked for the series the cache holds");
            self.0
                .clone()
                .ok_or_else(|| cal_core::Error::Network("offline".into()))
        }
    }

    fn weekly(id: &str) -> Event {
        Event {
            recurrence: Some(cal_core::EventRecurrence::new(
                "FREQ=WEEKLY".into(),
                Vec::new(),
            )),
            ..row(id, 2026, false)
        }
    }

    /// Where the cache holds only a window (Google), the invitation takes
    /// the series' rows from the provider: one changed years ahead would
    /// otherwise go out at its old time (review round 2, finding 9; Toni:
    /// load them before sending). A failed read stops the invitation.
    #[tokio::test]
    async fn an_invitation_loads_the_rows_a_window_may_miss() {
        let cache = setup();
        cache
            .replace_calendar_events(
                ACC,
                CAL,
                window(2026, 2027),
                &[
                    weekly("ev-1"),
                    row("ev-1::rid::2026-06-08T09:00:00Z", 2026, false),
                ],
            )
            .unwrap();
        let far = row("ev-1::rid::2031-06-02T09:00:00Z", 2031, false);
        let routed = |adapter: Arc<dyn cal_core::CalendarFeature>| {
            let reg = registry();
            reg.register_host_adapter(ACC, Some(adapter), None);
            reg.note_calendar_route(CAL, ACC);
            reg
        };

        // The provider's head is the one stored now, not the cache's copy
        // from before the last save (review round 3, finding 6).
        let stored = Event {
            title: "Planning, moved".into(),
            ..weekly("ev-1")
        };
        let reg = routed(Arc::new(SeriesFromProvider(Some(vec![
            stored,
            row("ev-1::rid::2026-06-08T09:00:00Z", 2026, false),
            far.clone(),
        ]))));
        let (head, overrides) =
            crate::invitation_mail::series_for_invitation(&reg, &cache, weekly("ev-1"))
                .await
                .unwrap();
        assert_eq!(head.title, "Planning, moved");
        assert_eq!(
            overrides.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["ev-1::rid::2026-06-08T09:00:00Z", far.id.as_str()]
        );

        let reg = routed(Arc::new(SeriesFromProvider(None)));
        let err = crate::invitation_mail::series_for_invitation(&reg, &cache, weekly("ev-1"))
            .await
            .unwrap_err();
        assert!(matches!(err, cal_core::Error::Network(_)), "{err:?}");

        // A provider without the read sends nothing rather than the cache's
        // rows (review round 3, finding 7).
        let reg = routed(Arc::new(NeverAsked));
        let err = crate::invitation_mail::series_for_invitation(&reg, &cache, weekly("ev-1"))
            .await
            .unwrap_err();
        assert!(matches!(err, cal_core::Error::Unsupported(_)), "{err:?}");
    }

    /// A delete may not let the provider tell the guests of a meeting
    /// invited by file — Aperio offers its own cancellation — whatever the
    /// surface asked; any other meeting keeps the surface's word (review
    /// round 6).
    #[test]
    fn a_delete_lets_no_provider_cancel_a_meeting_invited_by_file() {
        let cache = setup();
        let mut by_file = row("ev-file", 2026, false);
        by_file.invites_by_file = true;
        by_file.attendees = vec!["ana@example.org".into()];
        cache
            .replace_calendar_events(
                ACC,
                CAL,
                window(2026, 2027),
                &[by_file, row("ev-plain", 2026, false)],
            )
            .unwrap();
        let may = |id: &str, asked: bool| {
            crate::invitation_mail::provider_may_cancel(&cache, ACC, CAL, id, asked)
        };
        assert!(!may("ev-file", true));
        assert!(!may("ev-file::rid::2026-06-08T09:00:00Z", true));
        assert!(may("ev-plain", true));
        assert!(!may("ev-plain", false));
        assert!(may("ev-unknown", true), "a row the cache does not hold");
    }

    /// An occurrence is never sent as itself: its guests' calendars would
    /// make the whole series that one appointment (review round 6).
    #[tokio::test]
    async fn an_occurrence_is_not_sent_as_itself() {
        let cache = setup();
        let reg = registry();
        let err = crate::invitation_mail::rows_for_invitation(
            &reg,
            &cache,
            row("ev-1::rid::2026-06-08T09:00:00Z", 2026, false),
            false,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, cal_core::Error::InvalidInput(_)), "{err:?}");
    }

    /// A cancellation is made from the row read before the delete: the
    /// series is gone by then, and a cancellation carries no changed
    /// occurrence anyway (stage 7). An invitation still reads it.
    #[tokio::test]
    async fn a_cancellation_reads_no_series() {
        let cache = setup();
        let reg = registry();
        reg.register_host_adapter(ACC, Some(Arc::new(NeverAsked)), None);
        reg.note_calendar_route(CAL, ACC);
        let (head, overrides) =
            crate::invitation_mail::rows_for_invitation(&reg, &cache, weekly("ev-1"), true)
                .await
                .unwrap();
        assert_eq!(head.id, "ev-1");
        assert!(overrides.is_empty());
        let unread = Arc::new(SeriesFromProvider(None));
        let reg = registry();
        reg.register_host_adapter(ACC, Some(unread), None);
        reg.note_calendar_route(CAL, ACC);
        let err = crate::invitation_mail::rows_for_invitation(&reg, &cache, weekly("ev-1"), false)
            .await
            .unwrap_err();
        assert!(matches!(err, cal_core::Error::Network(_)), "{err:?}");
    }

    /// Right after a write the cache still shows the series as it was, even
    /// where it holds the whole calendar: the series comes from the provider
    /// (review round 3, findings 1, 6 and 7).
    #[tokio::test]
    async fn an_invitation_after_a_write_reads_the_provider() {
        let cache = setup();
        cache
            .replace_calendar_events(
                ACC,
                CAL,
                unbounded_window(),
                &[
                    weekly("ev-1"),
                    row("ev-1::rid::2026-06-08T09:00:00Z", 2026, false),
                ],
            )
            .unwrap();
        cache.invalidate(ACC, SyncScope::Events, CAL).unwrap();
        let reg = registry();
        let stored = Event {
            title: "Planning, moved".into(),
            ..weekly("ev-1")
        };
        reg.register_host_adapter(
            ACC,
            Some(Arc::new(SeriesFromProvider(Some(vec![stored])))),
            None,
        );
        reg.note_calendar_route(CAL, ACC);
        let (head, overrides) =
            crate::invitation_mail::series_for_invitation(&reg, &cache, weekly("ev-1"))
                .await
                .unwrap();
        assert_eq!(head.title, "Planning, moved");
        assert!(
            overrides.is_empty(),
            "the provider dropped the changed occurrence"
        );
    }

    /// A registry whose one calendar is served by `adapter`.
    fn served(adapter: Arc<dyn cal_core::CalendarFeature>) -> AdapterRegistry {
        let reg = registry();
        reg.register_host_adapter(ACC, Some(adapter), None);
        reg.note_calendar_route(CAL, ACC);
        reg
    }

    const SLOT: &str = "2026-06-08T09:00:00Z";

    /// A series to be written anew, read for a move although the cache holds
    /// all of it: the head as stored now, under the id the surface asked by,
    /// and its occurrences under that id too. Its colour label and its sound
    /// are Aperio's own.
    #[tokio::test]
    async fn a_series_to_move_is_read_from_the_provider_under_the_id_asked_by() {
        let cache = setup();
        let slot = |id: &str| format!("{id}::rid::{SLOT}");
        cache
            .replace_calendar_events(
                ACC,
                CAL,
                unbounded_window(),
                &[weekly("ev-1"), row(&slot("ev-1"), 2026, false)],
            )
            .unwrap();
        let mut stored = weekly("ev-1-saved-since");
        stored.title = "Planning, moved".into();
        let deleted = "2026-06-15T09:00:00Z".parse().unwrap();
        stored.recurrence.as_mut().unwrap().exceptions = vec![deleted];
        let mut held = weekly("ev-1");
        held.color_label = Some(cal_core::ColorLabelId("work".into()));
        held.sound = Some(cal_core::SoundConfig {
            source: cal_core::SoundSource::Silent,
            volume: 50,
        });
        let whole = |adapter, event: Event, live| {
            let (reg, cache) = (served(adapter), &cache);
            async move { crate::series_read::whole_series(&reg, cache, event, live, false).await }
        };

        let provider = Arc::new(SeriesFromProvider(Some(vec![
            stored,
            row(&slot("ev-1-saved-since"), 2026, false),
            row("ev-1-saved-since::rid::2026-06-22T09:00:00Z", 2026, true),
        ])));
        let read = whole(provider, held.clone(), true).await.unwrap();
        assert_eq!(read.series.id, "ev-1");
        assert_eq!(read.series.title, "Planning, moved");
        assert_eq!(
            read.series.recurrence.as_ref().unwrap().exceptions,
            [deleted]
        );
        assert_eq!(read.series.color_label, held.color_label);
        assert_eq!(read.series.sound, held.sound);
        assert_eq!(
            read.rows
                .iter()
                .map(|row| (row.id.as_str(), row.cancelled))
                .collect::<Vec<_>>(),
            [
                (slot("ev-1").as_str(), false),
                ("ev-1::rid::2026-06-22T09:00:00Z", true)
            ]
        );

        // Offline nothing is moved, whatever the cache holds; a copy takes
        // what the cache vouches for.
        let offline = || Arc::new(SeriesFromProvider(None));
        let err = whole(offline(), held.clone(), true).await.unwrap_err();
        assert!(matches!(err, cal_core::Error::Network(_)), "{err:?}");
        let read = whole(offline(), held.clone(), false).await.unwrap();
        assert_eq!(read.rows.len(), 1);
        cache.invalidate(ACC, SyncScope::Events, CAL).unwrap();
        let err = whole(offline(), held, false).await.unwrap_err();
        assert!(matches!(err, cal_core::Error::Network(_)), "{err:?}");
    }

    /// Exchange marks every changed occurrence of a cancelled series as
    /// cancelled. The new series stands, so they are its changed occurrences,
    /// not deletions.
    #[tokio::test]
    async fn a_cancelled_series_has_changed_occurrences_not_deleted_ones() {
        for whole_cancelled in [true, false] {
            let head = Event {
                cancelled: whole_cancelled,
                ..weekly("ev-1")
            };
            let changed = row(&format!("ev-1::rid::{SLOT}"), 2026, true);
            let reg = served(Arc::new(SeriesFromProvider(Some(vec![
                head.clone(),
                changed,
            ]))));
            let read = crate::series_read::whole_series(&reg, &setup(), head, false, false)
                .await
                .unwrap();
            assert_eq!(read.series.cancelled, whole_cancelled);
            assert_eq!(read.rows[0].cancelled, !whole_cancelled);
        }
    }

    /// An occurrence is refused, as "none changed" would be wrong; a series
    /// in Aperio's own store has no such rows, and no provider to ask.
    #[tokio::test]
    async fn an_occurrence_is_no_whole_series_and_a_local_one_has_no_rows() {
        let occurrence = row(&format!("ev-1::rid::{SLOT}"), 2026, false);
        let err = crate::series_read::whole_series(&registry(), &setup(), occurrence, false, false)
            .await
            .unwrap_err();
        assert!(matches!(err, cal_core::Error::InvalidInput(_)), "{err:?}");
        for routed in [false, true] {
            let reg = registry();
            if routed {
                reg.note_calendar_route(CAL, LOCAL_ID);
            }
            let read =
                crate::series_read::whole_series(&reg, &setup(), weekly("ev-1"), true, false)
                    .await
                    .unwrap();
            assert_eq!((read.series.id.as_str(), read.rows.len()), ("ev-1", 0));
        }
    }

    #[test]
    fn an_occurrence_is_not_a_series() {
        let registry = registry();
        let cache = setup();
        for id in ["", "ev-1::rid::2026-06-01T09:00:00Z"] {
            let err = series_rows(&registry, &cache, "local-cal", id).unwrap_err();
            assert!(
                matches!(err, cal_core::Error::InvalidInput(_)),
                "{id}: {err:?}"
            );
        }
    }
}
