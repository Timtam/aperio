//! One series as its calendar holds it now: its head and every occurrence
//! that was changed or cancelled on its own.
//!
//! [`crate::cache::series_rows`] answers from the cache and says how far that
//! reaches. This read is for whoever must know every row: an invitation, whose
//! file carries them, and a move, a copy or a duplicate, which writes the
//! series anew and says beforehand what that loses. It asks the provider
//! wherever the cache cannot vouch for the whole series, and fails rather than
//! guess. Only a move that can wait may start from what is kept here
//! ([`kept_series`]): it reads the series again before anything of it goes out.

use cal_core::event_change::EventPart;
use cal_core::operation::{can_wait, changed, OperationKind};
use cal_core::{same_slot, split_override_id, ErrorClass, Event, WriteRefusal, OVERRIDE_ID_MARKER};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::cache::{kept_series_rows, CacheStore, SeriesReach};
use crate::registry::{AdapterRegistry, LOCAL_ID};

/// How fresh the answer has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trust {
    /// The cache answers where it vouches for the whole calendar as read since
    /// its last write ([`SeriesReach::Complete`]).
    CompleteCache,
    /// The provider answers. For a move: its original is deleted afterwards,
    /// and a change made elsewhere since the last refresh would go with it.
    Provider,
}

/// A series to be written anew somewhere else.
#[derive(Debug, Clone, PartialEq)]
pub struct WholeSeries {
    /// The series' own row.
    pub series: Event,
    /// Its changed and cancelled occurrences.
    pub rows: Vec<Event>,
    /// This is what Aperio last read of it, as its provider could not be asked now. Only a
    /// move that waits may be made of it, and that brings this along.
    pub kept: Option<KeptSeries>,
}

/// A series and its changed and cancelled occurrences as their provider had them when Aperio
/// last read them, without what you changed since. What others change is measured by that.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeptSeries {
    pub series: Event,
    /// Marked as [`rows_under`] says.
    pub rows: Vec<Event>,
    /// What of it you saw otherwise ([`seen_otherwise`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yours: Vec<Event>,
}

/// Of the series `series` with its changed occurrences `rows`, which is `shown` with what you
/// changed and what waits: the ones you see otherwise than their provider has them. The
/// exceptions of the series are the slots you see deleted there.
pub(crate) fn seen_otherwise(
    (series, rows): (&Event, &[Event]),
    (shown, shown_rows): (&Event, &[Event]),
) -> Vec<Event> {
    let by_day = series.all_day;
    let gone = deleted(shown, shown_rows);
    let is_the_same = |row: &Event| {
        let Some(slot) = slot_of(row) else {
            let rule = |it: &Event| it.recurrence.as_ref().map(|it| it.rrule.clone());
            let known = deleted(series, rows);
            let is_known = |slot| known.iter().any(|at| same_slot(*at, slot, by_day));
            let mut parts = changed(row, series);
            parts.retain(|part| *part != EventPart::Repeat);
            return rule(row) == rule(series)
                && gone.iter().all(|slot| is_known(*slot))
                && parts.is_empty();
        };
        let mut rows = rows.iter().filter(|it| !it.cancelled);
        let there = rows.find(|it| slot_of(it).is_some_and(|at| same_slot(at, slot, by_day)));
        there.is_some_and(|there| changed(row, there).is_empty())
    };
    let all = std::iter::once(shown).chain(shown_rows);
    let yours = all.filter(|row| !row.cancelled && !is_the_same(row));
    let as_it_is = |row: &Event| {
        let mut row = Event {
            pending: None,
            was: None,
            ..row.clone()
        };
        let repeat = row.recurrence.as_mut().filter(|_| row.id == shown.id);
        if let Some(repeat) = repeat {
            repeat.exceptions.clone_from(&gone);
        }
        row
    };
    yours.map(as_it_is).collect()
}

/// The changed occurrences `rows` of `series`. Under a cancelled series none is marked
/// cancelled: Exchange marks each so once the series is, and a deleted one stays among the
/// exceptions of that.
pub(crate) fn rows_under(series: &Event, rows: impl IntoIterator<Item = Event>) -> Vec<Event> {
    rows_by_now(series, rows, &[])
}

/// [`rows_under`] of a series whose changed occurrences were `known` before: one that was called
/// off by itself then stays so.
pub(crate) fn rows_by_now(
    series: &Event,
    rows: impl IntoIterator<Item = Event>,
    known: &[Event],
) -> Vec<Event> {
    let was_off = |row: &Event| {
        let known = slot_of(row).and_then(|slot| at_slot(known, slot, series.all_day));
        known.is_some_and(|row| row.cancelled)
    };
    let rows = rows.into_iter().map(|row| Event {
        cancelled: row.cancelled && (!series.cancelled || was_off(&row)),
        ..row
    });
    rows.collect()
}

/// The row of `rows` that stands for the occurrence `slot`.
pub(crate) fn at_slot(rows: &[Event], slot: DateTime<Utc>, by_day: bool) -> Option<&Event> {
    let is_there = |row: &&Event| slot_of(row).is_some_and(|at| same_slot(at, slot, by_day));
    rows.iter().find(is_there)
}

/// The slots of `series` that are deleted. Some providers name a changed one among the
/// exceptions as well, and some keep a deleted one as a row that is cancelled.
pub(crate) fn deleted(series: &Event, rows: &[Event]) -> Vec<DateTime<Utc>> {
    let live = |slot| at_slot(rows, slot, series.all_day).is_some_and(|row| !row.cancelled);
    let named = series.recurrence.iter().flat_map(|it| &it.exceptions);
    let mut slots: Vec<_> = named.copied().filter(|slot| !live(*slot)).collect();
    let cancelled = rows.iter().filter(|row| row.cancelled);
    for slot in cancelled.filter_map(slot_of) {
        if !slots.iter().any(|at| same_slot(*at, slot, series.all_day)) {
            slots.push(slot);
        }
    }
    slots
}

/// The occurrence `row` stands for. `None` for the series itself.
pub(crate) fn slot_of(row: &Event) -> Option<DateTime<Utc>> {
    split_override_id(&row.id).ok()?.map(|(_, slot)| slot)
}

impl KeptSeries {
    /// The same series under `id`, its occurrences too.
    pub(crate) fn under(self, id: &str) -> Self {
        let named = |mut row: Event| {
            if slot_of(&row).is_none() {
                id.clone_into(&mut row.id);
            }
            row
        };
        Self {
            series: named(self.series),
            rows: of_series_named(self.rows, id),
            yours: of_series_named(self.yours, id)
                .into_iter()
                .map(named)
                .collect(),
        }
    }
}

impl WholeSeries {
    /// The same series under `id`, its occurrences too.
    pub(crate) fn under(mut self, id: &str) -> Self {
        self.rows = of_series_named(self.rows, id);
        self.series.id = id.to_owned();
        self
    }
}

/// The occurrences `rows` of one series, named as those of the series `id`.
pub(crate) fn of_series_named(mut rows: Vec<Event>, id: &str) -> Vec<Event> {
    for row in &mut rows {
        if let Some((_, slot)) = row.id.split_once(OVERRIDE_ID_MARKER) {
            row.id = format!("{id}{OVERRIDE_ID_MARKER}{slot}");
        }
    }
    rows
}

/// The series `event` as stored: its head and its changed and cancelled
/// occurrences, under the ids they have now. Anything but a series, and a
/// calendar no account serves (a local one, whose changed occurrence is an
/// appointment of its own), comes back as it is, with none.
///
/// Where the cache answers, its row also names the series by the id it has
/// now (Exchange re-mints it on every save). Anywhere else — a cache that
/// holds a window (Google), any cache right after a write, which still shows
/// the rows as they were before it, and where `trust` asks for it — the series
/// is read whole from the provider ([`cal_core::CalendarFeature::get_series_rows`]).
/// Its head is then the one stored, not the copy the cache or the caller held.
///
/// An event whose repeat still waits for its provider is a series as well: its head
/// comes as it stands there, without one.
///
/// A read that fails, and a provider that cannot read a series, is an error,
/// never the cache's rows: [`kept_series`] gives those to the one who asks for them.
pub(crate) async fn stored_series(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    event: Event,
    trust: Trust,
) -> cal_core::Result<(Event, Vec<Event>)> {
    if event.recurrence.is_none() {
        return Ok((event, Vec::new()));
    }
    let account = registry.account_for_calendar(&event.calendar_id);
    let Some(account) = account.filter(|account| account != LOCAL_ID) else {
        return Ok((event, Vec::new()));
    };
    let cached = cache
        .read_event(&account, &event.calendar_id, &event.id)
        .map_err(|err| cal_core::Error::internal(err.to_string()))?;
    // Under the id the cache knows it by now, and as the series its provider has: one
    // that hands out no series as one reads an event without a repeat.
    let probe = match &cached {
        Some(row) => Event {
            id: row.id.clone(),
            recurrence: row.recurrence.clone(),
            ..event.clone()
        },
        None => event.clone(),
    };
    let cached = cached.filter(|row| row.recurrence.is_some());
    let rows = kept_series_rows(registry, cache, &probe.calendar_id, &probe.id)?;
    if trust == Trust::CompleteCache && rows.reach == SeriesReach::Complete {
        return Ok((cached.unwrap_or(event), rows.rows));
    }
    let (head, occurrences) = live_series(registry, cache, &probe).await?;
    if head.dates_are_rows() {
        // Its dates are others than its rule says, and nothing else can lay it out.
        let why = "dates-off-the-rule";
        let refusal = WriteRefusal::CopyUnreadable;
        return Err(cal_core::Error::refused(ErrorClass::Protocol, refusal, why));
    }
    Ok((head, occurrences))
}

/// The series `probe` as its provider has it, every date of it where its rule does not tell
/// them.
pub(crate) async fn live_series(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    probe: &Event,
) -> cal_core::Result<(Event, Vec<Event>)> {
    let account = registry.account_for_calendar(&probe.calendar_id);
    let adapter = account.and_then(|account| Some((registry.calendar_adapter(&account)?, account)));
    let (adapter, account) =
        adapter.ok_or_else(|| crate::registry::calendar_not_routable(&probe.calendar_id))?;
    let read = adapter.get_series_rows(probe).await?;
    let (heads, occurrences): (Vec<Event>, Vec<Event>) = read
        .into_iter()
        .partition(|row| !row.id.contains(OVERRIDE_ID_MARKER));
    let repeats = |row: &Event| {
        let shown = || cache.shown_event(&account, row.clone());
        row.recurrence.is_some() || shown().is_ok_and(|event| event.recurrence.is_some())
    };
    let head = heads.into_iter().find(repeats).ok_or_else(|| {
        cal_core::Error::NotFound(format!("the series '{}' is not at the provider", probe.id))
    })?;
    Ok((head, occurrences))
}

/// The series `event` as Aperio last read it, with the changed and cancelled occurrences it
/// keeps of it. `None` where it keeps no such series.
fn kept_series(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    event: &Event,
) -> cal_core::Result<Option<(Event, Vec<Event>)>> {
    let Some(account) = registry.account_for_calendar(&event.calendar_id) else {
        return Ok(None);
    };
    let kept = cache
        .read_event(&account, &event.calendar_id, &event.id)
        .map_err(|err| cal_core::Error::internal(err.to_string()))?;
    let Some(series) = kept.filter(|row| row.recurrence.is_some()) else {
        return Ok(None);
    };
    let rows = kept_series_rows(registry, cache, &series.calendar_id, &series.id)?.rows;
    Ok(Some((series, rows)))
}

/// The series `event`, to be written anew: moved to another calendar, copied,
/// duplicated. `live` asks the provider even where the cache vouches for every
/// row: for a move, whose original is deleted afterwards.
///
/// It comes back under the id it was asked by, its occurrences too. Exchange
/// folds the version into the id, so a head read just now has another one than
/// the row the surface holds, and occurrences that name another head would
/// read as none: the count would be zero, and every slot Exchange lists among
/// the exceptions a deletion.
///
/// Two facts Aperio keeps itself, the colour label and the sound, are taken
/// from `event`: no provider's answer has them. The label stays behind where
/// the provider's colour is another than the caller read:
/// [`crate::reads::ReadHost::whole_series`] names the one it has now.
///
/// Under a cancelled series no occurrence is marked cancelled ([`rows_under`]). Read as
/// deletions they would leave gaps in the new series, which stands as if it took place.
///
/// Where its provider cannot be asked now and `kept_will_do`, it comes as Aperio last read
/// it, which says so ([`WholeSeries::kept`]).
///
/// An occurrence names no series and is refused: it would answer "none
/// changed".
pub(crate) async fn whole_series(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    event: Event,
    live: bool,
    kept_will_do: bool,
) -> cal_core::Result<WholeSeries> {
    if event.id.contains(OVERRIDE_ID_MARKER) {
        return Err(cal_core::Error::invalid_input(format!(
            "'{}' names an occurrence, not a series",
            event.id
        )));
    }
    let (asked, sound) = (event.id.clone(), event.sound.clone());
    let (color_label, colour_read) = (event.color_label.clone(), event.color_hex.clone());
    let trust = if live {
        Trust::Provider
    } else {
        Trust::CompleteCache
    };
    let kept = match kept_will_do {
        true => kept_series(registry, cache, &event)?,
        false => None,
    };
    let read = stored_series(registry, cache, event, trust).await;
    let ((series, rows), kept) = match (read, kept) {
        (Err(err), Some((series, rows))) if can_wait(OperationKind::EditEvent, &err) => {
            let kept = KeptSeries {
                series: series.clone(),
                rows: rows_under(&series, rows.clone()),
                yours: Vec::new(),
            };
            ((series, rows), Some(kept))
        }
        (read, _) => (read?, None),
    };
    let whole = WholeSeries {
        rows: rows_under(&series, rows),
        series: Event {
            color_label: color_label.filter(|_| series.color_hex == colour_read),
            sound,
            ..series
        },
        kept,
    };
    Ok(whole.under(&asked))
}
