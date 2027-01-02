//! When a synced row changed, field by field (`sync_row_clock`, DESIGN-sync-snapshot-coverage.md):
//! an older change does not win over a newer one of the same field, even where it arrives later.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sync_core::SyncEvent;

/// A synced row's clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowClock {
    /// The newest change the row has seen, of any kind.
    pub changed: DateTime<Utc>,
    /// The newest change that wrote the whole row — a create, a whole-row
    /// update or a delete. `None` while only field merges touched it.
    pub written: Option<DateTime<Utc>>,
    /// That newest whole-row write was a delete. A row gone without one —
    /// its list, calendar or parent task was deleted and took it along — is
    /// not deleted itself, and an edit moving it elsewhere still applies
    /// (review rounds 3 and 5 of #130).
    pub deleted: bool,
    /// Only seeded: a change this device had applied set it, on a row of
    /// unknown time ([`crate::SyncStore::seed_row_clock`]). The row holds that
    /// change or a newer one, so the next catch-up holds an applied change
    /// here too; the first newer change taken on the row makes its time
    /// known (review round 5 of #130).
    pub seeded: bool,
    /// None where all of its fields changed with the newest change, as far as anybody knows.
    pub fields: Option<FieldTimes>,
}

/// When each field of a row changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldTimes {
    /// Every field that is not in `of`. The epoch where nobody knows: each change is newer.
    pub others: DateTime<Utc>,
    pub of: BTreeMap<String, DateTime<Utc>>,
}

/// How a change writes its row, for the row's clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowWrite {
    /// A field merge, of these fields; of all where it names none.
    Fields(Option<Vec<String>>),
    /// The whole row: a create or a whole-row update.
    Whole,
    /// A delete.
    Delete,
}

impl RowWrite {
    /// How `event` writes its row.
    pub fn of(event: &SyncEvent) -> Self {
        if event.is_delete() {
            RowWrite::Delete
        } else if event.merges_fields() {
            RowWrite::Fields(event.changed_fields().map(<[_]>::to_vec))
        } else {
            RowWrite::Whole
        }
    }
}

impl RowClock {
    /// The clock of a row nobody knows more of than that `write` at `at`.
    pub fn of(at: DateTime<Utc>, write: RowWrite) -> Self {
        let is_whole = !matches!(write, RowWrite::Fields(_));
        Self {
            changed: at,
            written: is_whole.then_some(at),
            deleted: write == RowWrite::Delete,
            seeded: false,
            fields: match write {
                RowWrite::Fields(Some(names)) => Some(FieldTimes {
                    others: DateTime::UNIX_EPOCH,
                    of: names.into_iter().map(|name| (name, at)).collect(),
                }),
                _ => None,
            },
        }
    }

    /// `clock` of a row that says itself when it was written last. Where that is newer than all
    /// the clock has seen, nobody knows which field it was.
    pub fn stamped(clock: Option<Self>, written: Option<DateTime<Utc>>) -> Option<Self> {
        let stamp = written.map(|at| Self::of(at, RowWrite::Fields(None)));
        match (clock, stamp) {
            (Some(clock), Some(stamp))
                if stamp.changed.timestamp_micros() > clock.changed.timestamp_micros() =>
            {
                Some(clock.joined(&stamp))
            }
            (clock, stamp) => clock.or(stamp),
        }
    }

    /// When `field` changed last.
    pub fn time_of(&self, field: &str) -> DateTime<Utc> {
        let times = self.fields.as_ref();
        let time = times.and_then(|times| times.of.get(field)).copied();
        time.unwrap_or_else(|| self.others())
    }

    fn others(&self) -> DateTime<Utc> {
        self.fields.as_ref().map_or(self.changed, |it| it.others)
    }

    /// This clock and `next`, each time the later one. Whether the row is deleted goes by the
    /// newest write of the whole row, and whether the clock is seeded by the newest change. At the
    /// same time a seed takes over neither: a change held again keeps the first decision.
    pub fn joined(&self, next: &Self) -> Self {
        let takes_over = next.written.is_some_and(|at| {
            let same = self.written == Some(at) && !next.seeded;
            same || self.written.is_none_or(|ours| at > ours)
        });
        let others = self.others().max(next.others());
        let names = [self, next].into_iter().filter_map(|it| it.fields.as_ref());
        let names = names.flat_map(|times| times.of.keys());
        let times = names.map(|name| (name, self.time_of(name).max(next.time_of(name))));
        let of: BTreeMap<_, _> = times
            .filter(|(_, at)| *at > others)
            .map(|(name, at)| (name.clone(), at))
            .collect();
        let changed = self.changed.max(next.changed);
        Self {
            changed,
            written: self.written.max(next.written),
            deleted: match takes_over {
                true => next.deleted,
                false => self.deleted,
            },
            seeded: match self.changed.cmp(&next.changed) {
                std::cmp::Ordering::Less => next.seeded,
                std::cmp::Ordering::Equal => self.seeded && next.seeded,
                std::cmp::Ordering::Greater => self.seeded,
            },
            fields: (others < changed).then_some(FieldTimes { others, of }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).unwrap()
    }

    fn of(secs: i64, names: &[&str]) -> RowClock {
        let names = names.iter().map(ToString::to_string).collect();
        RowClock::of(at(secs), RowWrite::Fields(Some(names)))
    }

    /// Each field keeps the time of its own last change, in whatever order they come.
    #[test]
    fn a_field_keeps_its_own_time() {
        let made = RowClock::of(at(1), RowWrite::Whole);
        let (title, place) = (of(5, &["title"]), of(3, &["location"]));
        let one = made.joined(&title).joined(&place);
        assert_eq!(one, place.joined(&made).joined(&title));
        let times = ["title", "location", "color"].map(|name| one.time_of(name));
        assert_eq!(times, [at(5), at(3), at(1)]);
        assert_eq!((one.changed, one.written), (at(5), Some(at(1))));

        // A change of every field is one of each.
        let all = one.joined(&RowClock::of(at(4), RowWrite::Fields(None)));
        let times = ["title", "location", "color"].map(|name| all.time_of(name));
        assert_eq!(times, [at(5), at(4), at(4)]);
        let whole = all.joined(&RowClock::of(at(6), RowWrite::Whole));
        assert_eq!(whole.fields, None);
    }

    /// Of a row nobody knew anything of, only what changed has a time.
    #[test]
    fn what_nobody_knows_gives_way() {
        let title = of(5, &["title"]);
        assert_eq!(title.time_of("location"), DateTime::UNIX_EPOCH);
        // A clock from before fields had times of their own counts for all of them.
        let before = RowClock::of(at(4), RowWrite::Fields(None));
        assert_eq!(before.joined(&title).time_of("location"), at(4));
        assert_eq!(title.joined(&before).time_of("location"), at(4));
        // Nothing of the row changed but its stamp.
        let stamped = before.joined(&of(9, &[]));
        assert_eq!((stamped.changed, stamped.time_of("title")), (at(9), at(4)));
    }
}
