//! Day markers — a user-defined vocabulary of things worth noting about a
//! DAY, and one record per day saying which of them applied.
//!
//! This is deliberately its own small domain rather than a reuse of tasks. A
//! task has one status; this needs one per (marker, day). Modelling it as
//! recurring tasks would fill the planner with a year of instances the user
//! does not want there, push rows at providers that cannot interpret them, and
//! leave every task surface carrying an "unless it is a habit list" clause.
//! What is being described is a property of the date, so it lives on the date.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::message::{key, Message};
use crate::ColorLabelId;

/// One entry in the vocabulary the user can tick a day with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayMarker {
    pub id: String,
    /// Whatever the user wants it to be — a word, a sentence, an emoji. The
    /// point of the feature is that they choose how much to say.
    pub name: String,
    /// Short stand-in for the dense views (typically one emoji). `None` ⇒ the
    /// summaries fall back to the name.
    #[serde(default)]
    pub symbol: Option<String>,
    /// Reuses the app-wide colour vocabulary rather than inventing a second
    /// one. `None` ⇒ no colour of its own.
    #[serde(default)]
    pub color_label: Option<ColorLabelId>,
    /// User-chosen order. Readers sort by this, so the list reads back the way
    /// it was built.
    #[serde(default)]
    pub position: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// What a single day was marked with.
///
/// `markers` holds `DayMarker::id`s. Ids that no longer resolve are dropped by
/// the readers rather than repaired — that is also what makes a deleted marker
/// vanish from history without a migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayLog {
    /// The LOCAL calendar day, `YYYY-MM-DD`. The question is "how was
    /// Tuesday", not "what happened in this UTC window".
    pub day: NaiveDate,
    #[serde(default)]
    pub markers: Vec<String>,
    /// Room the design left open for a later "how was today" scale. `None`
    /// today, and every reader treats it as absent.
    #[serde(default)]
    pub rating: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

impl DayLog {
    /// An untouched day. Reads exactly like a stored row with nothing ticked,
    /// so callers never branch on "was there a row".
    ///
    /// `now` is a PARAMETER because the core does not read the clock
    /// (DESIGN §4.5, enforced by `tests/core_contracts.rs`). It was `Utc::now()`
    /// here, which is the one place in the whole crate that ever reached for a
    /// clock — and this crate is compiled into five places that disagree about
    /// what "now" means, the iOS widget extension worst of all: it re-renders
    /// from a snapshot written hours earlier, so a timestamp minted at render
    /// would claim the day had just been touched.
    ///
    /// The stamp is carried at all because a log has to be able to travel back
    /// to the store unchanged, not because an untouched day has an update time;
    /// callers that write pass the same instant they write with.
    pub fn empty(day: NaiveDate, now: DateTime<Utc>) -> Self {
        Self {
            day,
            markers: Vec::new(),
            rating: None,
            updated_at: now,
        }
    }

    /// Whether this day says anything at all — the test every summary uses
    /// before rendering itself.
    pub fn is_empty(&self) -> bool {
        self.markers.is_empty() && self.rating.is_none()
    }

    /// Give the day `marker`, or take it away.
    pub fn mark(&mut self, marker: &str, marked: bool) {
        self.markers.retain(|own| own != marker);
        if marked {
            self.markers.push(marker.to_owned());
        }
    }
}

/// What a day was marked with, for the calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayNote {
    pub day: NaiveDate,
    /// The symbols of its markers, for the eye alone; empty where none has one.
    pub symbols: String,
    /// The same by name, to be said along with the day. A screen reader calls a
    /// symbol something else than its reader does.
    pub spoken: Message,
}

/// The note of `log`: its markers in the order of the vocabulary, not in the one
/// they were ticked in. A marker that is no longer there is left out, and a day
/// that has no other says nothing.
pub fn day_note(log: &DayLog, vocabulary: &[DayMarker]) -> Option<DayNote> {
    let markers: Vec<&DayMarker> = vocabulary
        .iter()
        .filter(|marker| log.markers.contains(&marker.id))
        .collect();
    if markers.is_empty() {
        return None;
    }
    let symbols = markers.iter().filter_map(|marker| marker.symbol.as_deref());
    let names: Vec<&str> = markers.iter().map(|marker| marker.name.trim()).collect();
    Some(DayNote {
        day: log.day,
        symbols: symbols
            .map(str::trim)
            .filter(|symbol| !symbol.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        spoken: Message(vec![
            key("dialogs.dayLog.summary").with("names", names.join(", "))
        ]),
    })
}

/// `markers`, in their order, with `id` brought to `to` (0 = first) and numbered
/// anew. `None` where nothing moves.
pub fn moved(markers: &[DayMarker], id: &str, to: usize) -> Option<Vec<DayMarker>> {
    let from = markers.iter().position(|marker| marker.id == id)?;
    if to == from || to >= markers.len() {
        return None;
    }
    let mut markers = markers.to_vec();
    let marker = markers.remove(from);
    markers.insert(to, marker);
    for (position, marker) in (0..).zip(&mut markers) {
        marker.position = position;
    }
    Some(markers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(id: &str, symbol: Option<&str>, position: i64) -> DayMarker {
        DayMarker {
            id: id.to_owned(),
            name: format!(" {id} name"),
            symbol: symbol.map(str::to_owned),
            color_label: None,
            position,
            created_at: DateTime::UNIX_EPOCH,
            updated_at: DateTime::UNIX_EPOCH,
        }
    }

    fn log(markers: &[&str]) -> DayLog {
        let day = NaiveDate::from_ymd_opt(2026, 5, 2).unwrap();
        let mut log = DayLog::empty(day, DateTime::UNIX_EPOCH);
        log.markers = markers.iter().map(|&id| id.to_owned()).collect();
        log
    }

    #[test]
    fn a_day_reads_in_the_order_of_the_vocabulary() {
        let vocabulary = [
            marker("sport", Some(" S "), 0),
            marker("read", None, 1),
            marker("sun", Some("*"), 2),
        ];
        let note = |markers: &[&str]| day_note(&log(markers), &vocabulary);
        let of = note(&["sun", "gone", "read", "sport"]).unwrap();
        assert_eq!(of.symbols, "S *");
        let names = "sport name, read name, sun name";
        assert_eq!(
            of.spoken,
            Message(vec![key("dialogs.dayLog.summary").with("names", names)])
        );
        assert_eq!(note(&["read"]).unwrap().symbols, "");
        assert_eq!(note(&["gone"]), None);
        assert_eq!(note(&[]), None);
    }

    #[test]
    fn a_marker_is_given_once_and_taken_away() {
        let mut day = log(&["sport"]);
        day.mark("sun", true);
        day.mark("sport", true);
        assert_eq!(day.markers, ["sun", "sport"]);
        day.mark("sun", false);
        day.mark("sun", false);
        assert_eq!(day.markers, ["sport"]);
    }

    #[test]
    fn a_moved_marker_numbers_the_list_anew() {
        // Two share a place, as after two devices that moved at once.
        let markers = [
            marker("a", None, 0),
            marker("b", None, 4),
            marker("c", None, 4),
        ];
        let order = |id: &str, to: usize| {
            let moved = moved(&markers, id, to)?;
            let places = moved.iter().map(|m| (m.id.clone(), m.position));
            Some(places.collect::<Vec<_>>())
        };
        let places = |ids: [&str; 3]| Some(ids.iter().map(|&id| id.to_owned()).zip(0..).collect());
        assert_eq!(order("c", 0), places(["c", "a", "b"]));
        assert_eq!(order("a", 2), places(["b", "c", "a"]));
        assert_eq!(order("a", 1), places(["b", "a", "c"]));
        assert_eq!(order("a", 0), None);
        assert_eq!(order("a", 3), None);
        assert_eq!(order("gone", 1), None);
    }
}
