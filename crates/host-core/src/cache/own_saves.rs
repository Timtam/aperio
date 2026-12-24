//! What this app's own saves left of an event at its provider, until its
//! calendar has been read again.
//!
//! A save only marks the calendar as old ([`CacheStore::invalidate`]). Until the
//! refresh has landed, seconds later at Exchange, every surface still shows the
//! event from before it, under the version from before it. A change made from
//! that row, a second drag say, meets a provider that has moved on, and by the
//! user's own hand: it is no conflict. So each save is remembered here with the
//! copies it replaced. What somebody else had changed since such a copy is noted
//! beside it: the save took it along, and the user has not seen it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use cal_core::event_diff::{changed_since, EventField};
use cal_core::Event;

use super::{event_key, CacheStore};

/// Per account and calendar, its events by [`event_key`].
pub(super) type OwnSaves = Arc<Mutex<HashMap<(String, String), HashMap<String, OwnSave>>>>;

/// One event as this app last saved it.
#[derive(Debug)]
pub(super) struct OwnSave {
    /// The copies its saves were made from, which a surface may still show.
    replaced: Vec<Replaced>,
    saved: Event,
    /// The calendar's event writes ended when it was remembered
    /// ([`super::EventProof::writes_seen`]).
    writes_seen: u64,
}

#[derive(Debug)]
struct Replaced {
    copy: Event,
    /// What somebody else changed since.
    others: Vec<EventField>,
}

/// What this app last left of an event.
#[derive(Debug)]
pub(crate) struct OwnCopy {
    pub saved: Event,
    /// What of it somebody else changed since the copy it was asked for.
    pub others: Vec<EventField>,
}

/// Whether two ids name the same event, whatever version of it.
pub(crate) fn same_event(a: &str, b: &str) -> bool {
    event_key(a) == event_key(b)
}

impl CacheStore {
    /// A save made from `opened` has landed over the provider's copy `over`, and
    /// `saved` is what came back.
    pub(crate) fn note_own_save(
        &self,
        account: &str,
        opened: Option<Event>,
        over: Option<&Event>,
        saved: &Event,
    ) {
        let calendar = saved.calendar_id.as_str();
        let (_, writes_seen) = self.event_proof_mark(account, calendar);
        let mut saves = self.own_saves.lock().expect("own saves poisoned");
        let of_calendar = saves
            .entry((account.to_string(), calendar.to_string()))
            .or_default();
        let earlier = of_calendar.remove(&event_key(&saved.id));
        let since = |copy: &Event| over.map_or_else(Vec::new, |over| changed_since(over, copy));
        let mut replaced = earlier.map_or_else(Vec::new, |own| {
            let others = since(&own.saved);
            let mut copies = own.replaced;
            for copy in &mut copies {
                copy.others.extend(&others);
            }
            let copy = own.saved;
            copies.push(Replaced { copy, others });
            copies
        });
        let known = |row: &Event| {
            let mut copies = replaced.iter();
            row.etag.is_some() && copies.any(|own| own.copy.etag == row.etag)
        };
        if let Some(copy) = opened.filter(|row| !known(row)) {
            let others = since(&copy);
            replaced.push(Replaced { copy, others });
        }
        let own = OwnSave {
            replaced,
            saved: saved.as_read(),
            writes_seen,
        };
        of_calendar.insert(event_key(&saved.id), own);
    }

    /// Where a copy of the event `id` with the version `etag` is one this app's
    /// own saves replaced: that copy, and what the last of them left.
    pub(crate) fn own_save_over(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
        etag: Option<&str>,
    ) -> Option<(Event, OwnCopy)> {
        let etag = etag?;
        let saves = self.own_saves.lock().expect("own saves poisoned");
        let own = saves
            .get(&(account.to_string(), calendar.to_string()))?
            .get(&event_key(id))?;
        // Never the saved copy itself, where the provider names one version twice.
        if own.saved.etag.as_deref() == Some(etag) {
            return None;
        }
        let mut copies = own.replaced.iter().rev();
        let replaced = copies.find(|own| own.copy.etag.as_deref() == Some(etag))?;
        let left = OwnCopy {
            saved: own.saved.clone(),
            others: replaced.others.clone(),
        };
        Some((replaced.copy.clone(), left))
    }

    /// What this app's own last save left of the event `id`, where the calendar
    /// has not been read again since. Nothing where `shown`, the cached row, is of
    /// a version no save of this app replaced or left: a read of a part of the
    /// calendar brought it, and it is newer.
    pub(crate) fn own_save(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
        shown: Option<&Event>,
    ) -> Option<OwnCopy> {
        let saves = self.own_saves.lock().expect("own saves poisoned");
        let own = saves
            .get(&(account.to_string(), calendar.to_string()))?
            .get(&event_key(id))?;
        let others = match shown {
            Some(row) if row.etag == own.saved.etag => Vec::new(),
            Some(row) => {
                let mut copies = own.replaced.iter().rev();
                let replaced = copies.find(|own| own.copy.etag == row.etag)?;
                replaced.others.clone()
            }
            // Whichever copy the user saw.
            None => {
                let copies = own.replaced.iter();
                copies.flat_map(|own| own.others.clone()).collect()
            }
        };
        let saved = own.saved.clone();
        Some(OwnCopy { saved, others })
    }

    /// [`Self::own_save`] of an occurrence the user saw as `shown`, as its series has it.
    /// That names no version, and a change that waited went over the occurrence as its
    /// provider had it by then: what was different there already is somebody else's too.
    pub(crate) fn own_save_of_shown(
        &self,
        account: &str,
        calendar: &str,
        shown: &Event,
    ) -> Option<OwnCopy> {
        let mut own = self.own_save(account, calendar, &shown.id, None)?;
        let saves = self.own_saves.lock().expect("own saves poisoned");
        let first = saves
            .get(&(account.to_string(), calendar.to_string()))
            .and_then(|of_calendar| of_calendar.get(&event_key(&shown.id)))
            .and_then(|own| own.replaced.first());
        let already = first.map(|first| changed_since(&first.copy, shown));
        own.others.extend(already.unwrap_or_default());
        Some(own)
    }

    /// The calendar has been read whole, from `writes_seen` ended writes on: every
    /// save remembered before that shows in its rows by now.
    pub(super) fn own_saves_read(&self, account: &str, calendar: &str, writes_seen: u64) {
        let mut saves = self.own_saves.lock().expect("own saves poisoned");
        let key = (account.to_string(), calendar.to_string());
        if let Some(of_calendar) = saves.get_mut(&key) {
            of_calendar.retain(|_, own| own.writes_seen >= writes_seen);
            if of_calendar.is_empty() {
                saves.remove(&key);
            }
        }
    }
}

#[cfg(test)]
#[path = "own_saves_tests.rs"]
mod tests;
