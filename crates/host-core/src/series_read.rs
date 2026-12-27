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

use cal_core::operation::{can_wait, OperationKind};
use cal_core::{Event, OVERRIDE_ID_MARKER};
use serde::Serialize;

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
///
/// Only serialized, as [`crate::cache::SeriesRows`]: the surfaces declare it
/// themselves, generic over their own event type.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WholeSeries {
    /// The series' own row.
    pub series: Event,
    /// Its changed and cancelled occurrences.
    pub rows: Vec<Event>,
    /// Whether this is what Aperio last read of it, as its provider could not be asked now.
    /// Only a move that waits may be made of it.
    pub as_kept: bool,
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
    let adapter = registry
        .calendar_adapter(&account)
        .ok_or_else(|| crate::registry::calendar_not_routable(&probe.calendar_id))?;
    let read = adapter.get_series_rows(&probe).await?;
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
/// Under a cancelled series no occurrence is marked cancelled. Exchange marks
/// each changed one so once the series is; read as deletions they would leave
/// gaps in the new series, which stands as if it took place. A deleted one
/// stays among the exceptions.
///
/// Where its provider cannot be asked now and `kept_will_do`, it comes as Aperio last read
/// it, which says so ([`WholeSeries::as_kept`]).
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
    let ((series, rows), as_kept) = match (read, kept) {
        (Err(err), Some(kept)) if can_wait(OperationKind::EditEvent, &err) => (kept, true),
        (read, _) => (read?, false),
    };
    let rows = rows.into_iter().map(|row| Event {
        cancelled: row.cancelled && !series.cancelled,
        ..row
    });
    let whole = WholeSeries {
        rows: rows.collect(),
        series: Event {
            color_label: color_label.filter(|_| series.color_hex == colour_read),
            sound,
            ..series
        },
        as_kept,
    };
    Ok(whole.under(&asked))
}
