//! A save or a deletion against the version of the event the user saw.
//!
//! The provider writes only over that version and says [`Error::Conflict`] where
//! it holds another by now. Then the event is read again. A save is laid over what
//! stands there ([`laid_over`]): what somebody else changed stays, and so does what
//! the user changed. Only where both changed the same thing is it refused, with
//! nothing written. A deletion goes on where the event is still the one the user
//! saw ([`still_the_one_to_delete`]).
//!
//! Often nobody else changed anything: another occurrence of the series was saved
//! (CalDAV keeps them in one resource), a guest answered, or this app's own last
//! save has not been read back yet ([`CacheStore::note_own_save`]).
//!
//! No provider holds a version of an occurrence nobody changed on its own. Before
//! its first change it is therefore read, and laid over in the same way.

use cal_core::event_diff::{
    changed_fields, changed_since, is_as_seen, laid_over, makes_another, still_the_one_to_delete,
    takes_place_alike, ChangedBy, EventField,
};
use cal_core::occurrence_moves::{occurrences_along, SeriesMove};
use cal_core::{same_slot, CalendarFeature, Error, Event, ItemRef};
use chrono::{DateTime, Utc};

use crate::cache::{same_event, CacheStore, OwnCopy};
use crate::event_write::tell_what_changed;
use crate::reminders::{date_of, device_clock, occurrence_at};

/// How often a write goes out: each time but the first because somebody changed
/// the event between the read and the write.
const TRIES: usize = 3;

/// The event an edit names, as its provider holds it now.
enum Now {
    /// An occurrence without a row of its own as its series has it, under no
    /// version. A series comes with the occurrences that have one.
    Standing(Box<Event>, Vec<Event>),
    Gone,
    /// The provider reads no single event, or it was not found under its id.
    Unknown,
}

/// The cached copy of the event `id`.
pub(crate) fn cached(cache: &CacheStore, account: &str, calendar: &str, id: &str) -> Option<Event> {
    let row = cache.read_event(account, calendar, id);
    row.unwrap_or_else(|err| {
        tracing::warn!(?err, "reading a cached event failed");
        None
    })
}

async fn as_it_is_now(adapter: &dyn CalendarFeature, event: &Event) -> cal_core::Result<Now> {
    let Ok(occurrence) = cal_core::split_override_id(&event.id) else {
        return Ok(Now::Unknown);
    };
    let mut series = event.clone();
    if let Some((id, _)) = occurrence {
        series.id = id.to_string();
    }
    let rows = match adapter.get_series_rows(&series).await {
        Ok(rows) => rows,
        Err(Error::NotFound(_)) => return Ok(Now::Gone),
        Err(Error::Unsupported(_)) => return Ok(Now::Unknown),
        Err(err) => {
            tracing::warn!(%err, event_id = %event.id, "the event could not be read before a write");
            return Err(err);
        }
    };
    let find = |id: &str| rows.iter().find(|row| same_event(&row.id, id));
    let row = find(&event.id);
    let Some((series, slot)) = occurrence else {
        return Ok(match row {
            Some(row) => {
                let is_apart = |it: &&Event| !same_event(&it.id, &row.id);
                let apart = rows.iter().filter(is_apart).cloned().collect();
                Now::Standing(Box::new(row.clone()), apart)
            }
            None if rows.is_empty() => Now::Gone,
            None => Now::Unknown,
        });
    };
    if let Some(row) = row {
        return Ok(match row.cancelled {
            true => Now::Gone,
            false => Now::Standing(Box::new(row.clone()), Vec::new()),
        });
    }
    Ok(
        match find(series).map(|series| occurrence_at(series, slot)) {
            Some(Some(as_its_series)) => {
                let id = event.id.clone();
                let occurrence = Event {
                    id,
                    ..as_its_series
                };
                Now::Standing(Box::new(occurrence), Vec::new())
            }
            Some(None) => Now::Gone,
            None if rows.is_empty() => Now::Gone,
            None => Now::Unknown,
        },
    )
}

/// The copies an edit was made from, as far as they are known.
#[derive(Default)]
struct Seen {
    /// The one under the version the edit names.
    opened: Option<Event>,
    /// The one the user saw.
    shown: Option<Event>,
}

/// `now`, a series, without the deleted dates at which one of its occurrences `apart` stands
/// that this app knows of: some providers name the changed ones among the deleted, and a save
/// of this app may have made it one since the copy `seen`.
fn but_for_changed(now: &mut Event, apart: &[Event], here: &[Event], seen: &Event) {
    let known = seen.recurrence.as_ref().map(|it| it.exceptions.as_slice());
    let known = known.unwrap_or_default();
    let (all_day, repeat) = (now.all_day, now.recurrence.as_mut());
    let Some(repeat) = repeat else {
        return;
    };
    let stands = apart
        .iter()
        .filter(|row| !row.cancelled && is_among(row, here));
    let slots: Vec<_> = stands.filter_map(slot_of).collect();
    repeat.exceptions.retain(|at| {
        let is_changed = slots.iter().any(|slot| same_slot(*slot, *at, all_day));
        known.contains(at) || !is_changed
    });
}

fn is_among(row: &Event, rows: &[Event]) -> bool {
    rows.iter().any(|it| same_event(&it.id, &row.id))
}

/// The slot an occurrence with a row of its own stands in for.
fn slot_of(row: &Event) -> Option<DateTime<Utc>> {
    Some(cal_core::split_override_id(&row.id).ok()??.1)
}

/// `edit` of the series `seen` says where the changed occurrences it knows of go with it. Of
/// those that stand `apart` by now, the ones unknown `here` go in the same way: left where
/// they were, each would be shown beside the one the rule gives. `false` where only the edit
/// could say where to: the series is put on another clock, or it starts elsewhere and nothing
/// was shown of its first date, so it may have been moved from a later one on.
fn takes_along(
    edit: &mut Event,
    (seen, now): (&Event, &Event),
    apart: &[Event],
    here: &[Event],
) -> bool {
    let is_named = |row: &Event| {
        let mut named = edit.moved_occurrences.iter();
        slot_of(row).is_some_and(|slot| named.any(|it| same_slot(it.from, slot, seen.all_day)))
    };
    let is_new = |row: &&Event| !is_among(row, here) && !is_named(row);
    let unknown: Vec<_> = apart.iter().filter(is_new).cloned().collect();
    // One that is cut moves none of them, and they are there already where the series is.
    let stays = [seen, now].iter().any(|it| takes_place_alike(edit, it));
    if unknown.is_empty() || edit.truncate_tail_overrides || stays {
        return true;
    }
    let skipped = seen.recurrence.iter().flat_map(|it| it.exceptions.clone());
    let changed = [here, apart].concat().into_iter();
    let mut not_by_rule = skipped.chain(changed.filter_map(|row| slot_of(&row)));
    let is_first = |slot| same_slot(slot, seen.start, seen.all_day);
    let is_timed = !edit.all_day && !seen.all_day;
    let on_another_clock = is_timed && edit.tzid != seen.tzid;
    if on_another_clock || (edit.start != seen.start && not_by_rule.any(is_first)) {
        return false;
    }
    let moved = SeriesMove {
        was: seen,
        on_clock: seen,
        minutes: None,
        now: edit,
        cut: seen.start,
        whole: true,
        ends_by_date: false,
    };
    let along = occurrences_along(&moved, &unknown, device_clock());
    edit.moved_occurrences.extend(along);
    true
}

fn gone(id: &str) -> Error {
    Error::NotFound(format!("the event '{id}' is not at its provider any more"))
}

/// Save `edit`, which the host's guard has seen, at its provider. `copies` are
/// those of the event the host knows of; the one under the edit's own version is
/// the one it was made from. For an occurrence a copy of its series serves too: it
/// was shown as the series has it ([`first_change`]), whether or not it has got a row
/// of its own since.
///
/// Without a version the edit is written as it is, but for an occurrence, and without a
/// copy a changed event is refused. Where the provider turns away the very version it names
/// itself (a weak ETag no `If-Match` meets), it is asked without one.
pub(crate) async fn save(
    adapter: &dyn CalendarFeature,
    cache: &CacheStore,
    account: &str,
    edit: Event,
    copies: impl IntoIterator<Item = Event>,
) -> cal_core::Result<Event> {
    let mut event = edit;
    let of_it = |row: &Event| same_event(&row.id, &event.id);
    let (copies, others): (Vec<Event>, Vec<Event>) = copies.into_iter().partition(of_it);
    let version = event.etag.clone();
    let mut known = copies.iter();
    let mut opened = known
        .find(|row| version.is_some() && row.etag == version)
        .cloned();
    let as_its_series = copies.is_empty() || (opened.is_none() && !others.is_empty());
    let unversioned = version.is_none();
    if (as_its_series || unversioned) && !matches!(cal_core::split_override_id(&event.id), Ok(None))
    {
        // Without a version it may be shown with a change of yours that waited: from that
        // one the edit was made then.
        let as_shown = copies.into_iter().next().filter(|_| unversioned);
        return Box::pin(first_change(
            adapter, cache, account, event, others, as_shown,
        ))
        .await;
    }
    let shown = opened.clone();
    // Made from a copy this app has replaced since: over what it left then.
    let own = cache.own_save_over(account, &event.calendar_id, &event.id, version.as_deref());
    if let Some((replaced, OwnCopy { saved, others })) = own {
        let seen = opened.as_ref().unwrap_or(&replaced);
        let by = ChangedBy::ThisApp { others: &others };
        if let Some(over) = laid_over(&event, seen, &saved, by) {
            event = over;
            tell_what_changed(&mut event, Some(&saved), true);
            opened = Some(saved);
        }
    }
    let seen = Seen { opened, shown };
    Box::pin(send(adapter, cache, account, event, seen)).await
}

/// Save an occurrence its provider holds no row of, as far as this app knows. The
/// version `event` names is its series', and says nothing of the occurrence:
/// somebody may have given it a row of its own since. So it is read first, and the
/// edit is laid over what stands there, from the occurrence as the user saw it
/// (`own`), or as the series among `copies`, or else the cached one, had it. Where
/// none is known, or the provider reads no single event, it goes out without a version.
async fn first_change(
    adapter: &dyn CalendarFeature,
    cache: &CacheStore,
    account: &str,
    event: Event,
    copies: Vec<Event>,
    own: Option<Event>,
) -> cal_core::Result<Event> {
    let mut event = Event {
        etag: None,
        ..event
    };
    let Some((series, slot)) = cal_core::split_override_id(&event.id)? else {
        return send(adapter, cache, account, event, Seen::default()).await;
    };
    let calendar = event.calendar_id.clone();
    let shown = copies.into_iter().find(|row| same_event(&row.id, series));
    let shown = shown.or_else(|| cached(cache, account, &calendar, series));
    // The version of the series it was shown from. One shown by itself names none.
    let of = shown.as_ref().filter(|_| own.is_none());
    let of = of.and_then(|series| series.etag.clone());
    let from_series = |series: &Event| date_of(series, slot);
    let Some(as_shown) = own.or_else(|| shown.as_ref().map(from_series)) else {
        return send(adapter, cache, account, event, Seen::default()).await;
    };
    let mut seen = as_shown.clone();
    let changed = || Error::Conflict("the occurrence was changed".into());
    let own = cache.own_save_of_shown(account, &calendar, &seen);
    let (now, others) = match own {
        Some(own) => {
            let saved = Now::Standing(Box::new(own.saved), Vec::new());
            (saved, Some(own.others))
        }
        None => {
            // This app may have saved the whole series since it was shown.
            let own = cache.own_save_over(account, &calendar, series, of.as_deref());
            if let Some((_, OwnCopy { saved, others })) = own {
                let left = date_of(&saved, slot);
                let by = ChangedBy::ThisApp { others: &others };
                event = laid_over(&event, &seen, &left, by).ok_or_else(changed)?;
                seen = left;
            }
            let now = as_it_is_now(adapter, &event).await?;
            (now, None)
        }
    };
    let by = match &others {
        Some(others) => ChangedBy::ThisApp { others },
        None => ChangedBy::Anybody,
    };
    let opened = match now {
        Now::Standing(now, _) => {
            event = laid_over(&event, &seen, &now, by).ok_or_else(changed)?;
            tell_what_changed(&mut event, Some(&now), true);
            Some(*now)
        }
        Now::Gone => return Err(gone(&event.id)),
        Now::Unknown => None,
    };
    let seen = Seen {
        opened,
        shown: Some(as_shown),
    };
    send(adapter, cache, account, event, seen).await
}

/// `edit` of the occurrence `id` that leaves its series, made from it as it was `shown`,
/// over what its provider holds of it now: what you left alone goes along as it stands
/// there, and not as a row of the series' had it.
pub(crate) async fn over_what_stands(
    adapter: &dyn CalendarFeature,
    id: &str,
    edit: &Event,
    shown: &Event,
) -> cal_core::Result<Event> {
    let alone = |row: &Event| Event {
        id: id.to_owned(),
        recurrence: None,
        ..row.clone()
    };
    let now = match as_it_is_now(adapter, &alone(shown)).await? {
        Now::Standing(now, _) => alone(&now),
        Now::Gone => return Err(gone(id)),
        Now::Unknown => return Ok(edit.clone()),
    };
    let over = laid_over(&alone(edit), &alone(shown), &now, ChangedBy::Anybody);
    over.ok_or_else(|| Error::Conflict("the occurrence was changed".into()))
}

/// Write `event` at its provider. The deleted occurrences that stand again after it are
/// deleted no more in the answer. Of those still to delete ([`Event::deletions_left`]) it
/// names the ones the series takes place at: where a provider could not look, it names each
/// one it knows of.
pub(crate) async fn update(adapter: &dyn CalendarFeature, event: Event) -> cal_core::Result<Event> {
    let mut saved = adapter.update_event(event).await?;
    let mut left = std::mem::take(&mut saved.deletions_left);
    if let Some(repeat) = &mut saved.recurrence {
        let back = [&*left, &*saved.deletions_not_restored].concat();
        let stands = |gone| {
            back.iter()
                .any(|slot| same_slot(gone, *slot, saved.all_day))
        };
        repeat.exceptions.retain(|gone| !stands(*gone));
    }
    let named = left.len();
    left.retain(|slot| occurrence_at(&saved, *slot).is_some());
    if left.len() < named {
        let dropped = named - left.len();
        tracing::info!(
            dropped,
            "deleted occurrences the series no longer takes place at"
        );
    }
    saved.deletions_left = left;
    Ok(saved)
}

/// Write `event`, laying it over what stands at the provider as often as somebody
/// else got there first.
async fn send(
    adapter: &dyn CalendarFeature,
    cache: &CacheStore,
    account: &str,
    mut event: Event,
    seen: Seen,
) -> cal_core::Result<Event> {
    let Seen { mut opened, shown } = seen;
    for tries_left in (0..TRIES).rev() {
        let refused = match update(adapter, event.clone()).await {
            Ok(saved) => {
                cache.note_own_save(account, shown, opened.as_ref(), &saved);
                return Ok(saved);
            }
            Err(err) if tries_left > 0 && matches!(err, Error::Conflict(_)) => err,
            Err(err) => return Err(err),
        };
        let Some(seen) = opened.take() else {
            return Err(refused);
        };
        match as_it_is_now(adapter, &event).await {
            Ok(Now::Standing(mut now, apart)) => {
                let here = cache.apart(account, &event.calendar_id, &event.id);
                if !takes_along(&mut event, (&seen, &now), &apart, &here) {
                    return Err(refused);
                }
                but_for_changed(&mut now, &apart, &here, &seen);
                // This app's own last save, where its answer named no version.
                let own = cache.own_save(account, &event.calendar_id, &event.id, Some(&seen));
                let own = own.filter(|own| changed_fields(&now, &own.saved).is_empty());
                let by = match &own {
                    Some(own) => ChangedBy::ThisApp {
                        others: &own.others,
                    },
                    None => ChangedBy::Anybody,
                };
                let Some(over) = laid_over(&event, &seen, &now, by) else {
                    return Err(refused);
                };
                let contradicts = now.etag == event.etag;
                event = over;
                tell_what_changed(&mut event, Some(&now), true);
                if contradicts {
                    event.etag = None;
                }
                opened = Some(*now);
            }
            Ok(Now::Gone) => return Err(gone(&event.id)),
            Ok(Now::Unknown) | Err(_) => return Err(refused),
        }
    }
    unreachable!("the last try returns")
}

/// Whether nobody else has changed the event since the copy `opened` of it was read, as
/// its provider holds it now, or else the cache. A save this app remembers
/// ([`CacheStore::note_own_save`]) is no such change. Nor is anything else under a
/// version it knows: a provider need not keep all that it was sent, nor as it was
/// written, and what came back from a save is the event as sent.
pub(crate) async fn is_as_opened(
    adapter: &dyn CalendarFeature,
    cache: &CacheStore,
    account: &str,
    opened: &Event,
) -> cal_core::Result<bool> {
    let (calendar, id) = (&opened.calendar_id, &opened.id);
    let now = match as_it_is_now(adapter, opened).await? {
        Now::Standing(mut now, apart) => {
            let here = cache.apart(account, calendar, id);
            but_for_changed(&mut now, &apart, &here, opened);
            Some(*now)
        }
        Now::Gone => return Err(gone(id)),
        Now::Unknown => cached(cache, account, calendar, id),
    };
    let Some(now) = now else {
        return Ok(true);
    };
    let own = cache.own_save_over(account, calendar, id, opened.etag.as_deref());
    let (seen, others) = match &own {
        Some((_, own)) => (&own.saved, own.others.as_slice()),
        None => (opened, [].as_slice()),
    };
    // Of what somebody else changed before such a save, `opened` may say something already.
    let since = changed_since(seen, opened);
    let unseen = |field: &EventField| *field != EventField::ColorHex && since.contains(field);
    let same = now.etag.is_some() && now.etag == seen.etag;
    Ok(!others.iter().any(unseen) && (same || is_as_seen(&now, seen)))
}

/// Delete what `item` names at its provider: an event, or one occurrence, which its
/// series skips from then on. One without a row of its own (`has_row`) is named by its
/// slot.
pub(crate) async fn remove(
    adapter: &dyn CalendarFeature,
    item: &ItemRef,
    has_row: bool,
    send_cancellations: bool,
) -> cal_core::Result<()> {
    match cal_core::split_override_id(&item.id)?.filter(|_| !has_row) {
        Some((series, slot)) => {
            let series = item.sibling(series);
            adapter
                .add_event_exdate(&series, slot, send_cancellations)
                .await
        }
        None => adapter.delete_event(item, send_cancellations).await,
    }
}

/// Delete the event `id` of `calendar` at its provider, as the user saw it: as the
/// cache holds it, or as this app last saved it. What is gone already is deleted.
pub(crate) async fn delete(
    adapter: &dyn CalendarFeature,
    cache: &CacheStore,
    account: &str,
    calendar: &str,
    id: &str,
    send_cancellations: bool,
) -> cal_core::Result<()> {
    let mut item = ItemRef::new(calendar, id);
    let shown = cached(cache, account, calendar, id);
    if !matches!(cal_core::split_override_id(id), Ok(None)) {
        // It names no version: the slot is what goes, whatever stands there by now.
        return remove(adapter, &item, shown.is_some(), send_cancellations).await;
    }
    let own = cache.own_save(account, calendar, id, shown.as_ref());
    if let (Some(own), Some(shown)) = (&own, &shown) {
        // The save took along what somebody else had changed. Nobody has seen that.
        if (own.others.iter()).any(|field| makes_another(*field, &own.saved, shown)) {
            return Err(Error::Conflict("the event was changed meanwhile".into()));
        }
    }
    let Some(seen) = own.map(|own| own.saved).or(shown) else {
        return adapter.delete_event(&item, send_cancellations).await;
    };
    item.version.clone_from(&seen.etag);
    for _ in 1..TRIES {
        let refused = match adapter.delete_event(&item, send_cancellations).await {
            Err(err) if matches!(err, Error::Conflict(_)) => err,
            answered => return answered,
        };
        match as_it_is_now(adapter, &seen).await {
            Ok(Now::Standing(now, _)) if still_the_one_to_delete(&now, &seen) => {
                item.version = now.etag.filter(|etag| item.version.as_ref() != Some(etag));
            }
            Ok(Now::Gone) => return Ok(()),
            _ => return Err(refused),
        }
    }
    adapter.delete_event(&item, send_cancellations).await
}

#[cfg(test)]
#[path = "event_versions_tests.rs"]
mod tests;
