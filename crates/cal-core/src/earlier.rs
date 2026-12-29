//! What was written before under the title that is being typed. Most appointments and most
//! tasks are not new, and one of these fills the rest of the editor.

use std::cmp::Reverse;
use std::collections::hash_map::{Entry, HashMap};

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::message::{key, words, Message};
use crate::{Event, Task, TaskStatus};

/// One letter is in most of a calendar.
const SHORTEST: usize = 2;
/// So many are shown.
const MOST: usize = 6;
/// So many are found. With the next letter some of those shown fit no more, and the others
/// take their place before a new search is through.
const FOUND: usize = 30;

/// An earlier item that is offered.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Earlier<T> {
    /// Names it among the others. Its id alone does not: Google keeps an event's in every
    /// calendar, and two task servers count from the same 1.
    pub key: String,
    pub item: T,
    /// Where it comes from, and whether nothing new goes there.
    pub hint: Option<Message>,
}

/// The calendar or list an item is in.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub name: &'a str,
    pub read_only: bool,
}

/// What the choice goes by.
struct Facts<'a> {
    id: &'a str,
    title: &'a str,
    place: &'a str,
    /// Cancelled or done. Of a task that repeats, some servers leave a copy that no longer
    /// does with every turn, and that copy is always the newest.
    is_over: bool,
    at: DateTime<Utc>,
}

struct Found<T> {
    rank: u8,
    /// Whether nothing new goes where it is, and whether it is over.
    flaws: (bool, bool),
    at: DateTime<Utc>,
    offer: Earlier<T>,
}

/// Whether so much of a title is worth a search.
#[must_use]
pub fn is_enough(title: &str) -> bool {
    title.trim().chars().nth(SHORTEST - 1).is_some()
}

/// The events to offer for `title`, the best first, and more than are shown at once
/// ([`shown`]). `place` knows the calendars.
pub fn earlier_events<'a>(
    events: Vec<Event>,
    title: &str,
    place: impl Fn(&str) -> Option<Place<'a>>,
) -> Vec<Earlier<Event>> {
    // By when they were: the last time shows how it looks now.
    choose(events, title, place, |event| Facts {
        id: &event.id,
        title: &event.title,
        place: &event.calendar_id,
        is_over: event.cancelled,
        at: event.start,
    })
}

/// The tasks to offer for `title`, as [`earlier_events`]. `place` knows the lists.
pub fn earlier_tasks<'a>(
    tasks: Vec<Task>,
    title: &str,
    place: impl Fn(&str) -> Option<Place<'a>>,
) -> Vec<Earlier<Task>> {
    choose(tasks, title, place, |task| Facts {
        id: &task.id,
        title: &task.title,
        place: &task.list_id,
        is_over: matches!(task.status, TaskStatus::Completed | TaskStatus::Cancelled),
        at: task.updated_at,
    })
}

fn choose<'a, T>(
    items: Vec<T>,
    title: &str,
    place: impl Fn(&str) -> Option<Place<'a>>,
    facts: impl Fn(&T) -> Facts<'_>,
) -> Vec<Earlier<T>> {
    if !is_enough(title) {
        return Vec::new();
    }
    let typed = folded(title);
    let mut found: Vec<Found<T>> = Vec::new();
    // One of each title.
    let mut titles: HashMap<String, usize> = HashMap::new();
    for item in items {
        let facts = facts(&item);
        let name = folded(facts.title);
        let Some(rank) = rank(&name, &typed) else {
            continue;
        };
        let place = place(facts.place);
        let flaws = (place.is_none_or(|place| place.read_only), facts.is_over);
        let at = facts.at;
        let offer = |key, item| Earlier {
            key,
            item,
            hint: place.map(hint),
        };
        let key = format!("{}\n{}", facts.place, facts.id);
        match titles.entry(name) {
            Entry::Vacant(title) => {
                title.insert(found.len());
                let offer = offer(key, item);
                found.push(Found {
                    rank,
                    flaws,
                    at,
                    offer,
                });
            }
            Entry::Occupied(title) => {
                let held = &mut found[*title.get()];
                if (flaws, Reverse(at)) < (held.flaws, Reverse(held.at)) {
                    let offer = offer(key, item);
                    *held = Found {
                        rank,
                        flaws,
                        at,
                        offer,
                    };
                }
            }
        }
    }
    found.sort_by_key(|found| (found.rank, Reverse(found.at)));
    found.truncate(FOUND);
    found.into_iter().map(|found| found.offer).collect()
}

fn hint(place: Place<'_>) -> Message {
    match place.read_only {
        true => key("suggestions.hintReadOnly").with("name", place.name),
        false => words(place.name),
    }
    .into()
}

/// Which of the items with these `titles`, found for what was typed a moment ago, are shown
/// under what is `typed` now.
#[must_use]
pub fn shown(titles: &[String], typed: &str) -> Vec<bool> {
    let mut left = if is_enough(typed) { MOST } else { 0 };
    let typed = folded(typed);
    let mut is_shown = |title: &String| {
        let fits = left > 0 && rank(&folded(title), &typed).is_some();
        left -= usize::from(fits);
        fits
    };
    titles.iter().map(&mut is_shown).collect()
}

/// Case and spacing mean nothing here. An umlaut does.
fn folded(title: &str) -> String {
    let words: Vec<_> = title.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// How well `title` fits what is typed: all of it, its beginning, or the beginning of a
/// word in it.
fn rank(title: &str, typed: &str) -> Option<u8> {
    if title == typed {
        Some(0)
    } else if title.starts_with(typed) {
        Some(1)
    } else {
        title.contains(&format!(" {typed}")).then_some(2)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(id: &str, calendar: &str, title: &str, day: &str) -> Event {
        serde_json::from_value(json!({
            "id": id, "calendar_id": calendar, "title": title, "all_day": false,
            "start": format!("{day}T08:00:00Z"), "end": format!("{day}T09:00:00Z"),
            "reminders": [], "attendees": [],
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap()
    }

    fn task(id: &str, list: &str, title: &str, status: &str, day: &str) -> Task {
        serde_json::from_value(json!({
            "id": id, "list_id": list, "title": title, "status": status,
            "priority": "medium", "reminders": [], "subtasks": [],
            "created_at": "2026-01-01T00:00:00Z", "updated_at": format!("{day}T08:00:00Z")
        }))
        .unwrap()
    }

    /// "work" takes new items, "feed" does not, and nothing is known of any other.
    fn place(id: &str) -> Option<Place<'static>> {
        let place = |name, read_only| Some(Place { name, read_only });
        match id {
            "work" => place("Arbeit", false),
            "feed" => place("Abo", true),
            _ => None,
        }
    }

    fn titles(events: Vec<Event>, title: &str) -> Vec<String> {
        let offers = earlier_events(events, title, place);
        offers.into_iter().map(|offer| offer.item.title).collect()
    }

    #[test]
    fn a_title_is_found_by_its_words_beginnings_the_closest_first() {
        let named = |title: &str, day: &str| event(title, "work", title, day);
        let events = || {
            vec![
                named("Understanding standup rules", "2026-06-09"),
                named("Team  Standup", "2026-06-08"),
                named("Standup Team", "2026-06-01"),
                named("Standup Vertrieb", "2026-06-02"),
                named("standup", "2026-01-01"),
                named("Understanding", "2026-06-10"),
            ]
        };
        let found = [
            "standup",
            "Standup Vertrieb",
            "Standup Team",
            "Understanding standup rules",
            "Team  Standup",
        ];
        assert_eq!(titles(events(), " STANDUP "), found);
        assert_eq!(titles(events(), "team standup"), ["Team  Standup"]);
        for too_little in ["", "  ", "s", " s "] {
            assert!(titles(events(), too_little).is_empty());
        }
    }

    #[test]
    fn an_offer_goes_with_the_letter_it_does_not_fit() {
        let still = |typed: &str| shown(&["Team  Standup".into()], typed) == [true];
        for typed in ["te", "team st", "STANDUP", " team standup"] {
            assert!(still(typed), "{typed}");
        }
        for typed in ["", "t", "teams", "tandup"] {
            assert!(!still(typed), "{typed}");
        }
    }

    #[test]
    fn six_are_shown_and_others_take_their_place() {
        let many = (1..=40).map(|n| {
            let title = format!("Lauf {n}");
            event(
                &title,
                "work",
                &title,
                &format!("2026-0{}-{:02}", 1 + n / 28, 1 + n % 28),
            )
        });
        let found = titles(many.collect(), "lauf");
        let last: Vec<_> = (11..=40).rev().map(|n| format!("Lauf {n}")).collect();
        assert_eq!(found, last);
        let shown = |typed: &str| -> Vec<&str> {
            let shown = shown(&found, typed).into_iter().zip(&found);
            shown
                .filter_map(|(is, title)| is.then_some(&title[5..]))
                .collect()
        };
        assert_eq!(shown("lauf"), ["40", "39", "38", "37", "36", "35"]);
        assert_eq!(shown("lauf 2"), ["29", "28", "27", "26", "25", "24"]);
        assert_eq!(shown("lauf 21"), ["21"]);
    }

    #[test]
    fn an_umlaut_counts() {
        let greetings = vec![event("e", "work", "Grüße", "2026-06-01")];
        assert!(titles(greetings.clone(), "grusse").is_empty());
        assert_eq!(titles(greetings, "GRÜ"), ["Grüße"]);
    }

    #[test]
    fn of_one_title_the_one_that_can_be_used_is_offered_and_then_the_newest() {
        let chosen = |events: &[&Event]| {
            let events = events.iter().map(|event| (*event).clone()).collect();
            let offers = earlier_events(events, "physio", place);
            assert_eq!(offers.len(), 1);
            offers[0].item.id.clone()
        };
        let old = event("old", "work", "Physio", "2026-01-01");
        let new = event("new", "work", "physio", "2026-05-01");
        let mut off = event("off", "work", "Physio", "2026-06-01");
        off.cancelled = true;
        let feed = event("feed", "feed", "Physio", "2026-07-01");
        let gone = event("gone", "gone", "Physio", "2026-08-01");
        assert_eq!(chosen(&[&old, &new]), "new");
        assert_eq!(chosen(&[&new, &old]), "new");
        assert_eq!(chosen(&[&off, &old]), "old");
        assert_eq!(chosen(&[&off, &feed, &gone]), "off");
        assert_eq!(chosen(&[&feed, &gone]), "gone");
    }

    /// The copy a server leaves of every turn is the newest of its title, and repeats no
    /// more.
    #[test]
    fn a_task_still_to_do_is_offered_before_what_is_left_of_it() {
        for over in ["completed", "cancelled"] {
            let left = task("9", "work", "Bericht", over, "2026-06-20");
            let live = task("1", "work", "Bericht", "in_progress", "2026-06-01");
            let offers = earlier_tasks(vec![left.clone(), live], "bericht", place);
            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0].item.id, "1");
            assert_eq!(earlier_tasks(vec![left], "bericht", place)[0].item.id, "9");
        }
    }

    #[test]
    fn an_offer_says_where_it_comes_from_and_is_named_by_it() {
        let events = vec![
            event("1", "work", "Lauf A", "2026-06-03"),
            event("1", "feed", "Lauf B", "2026-06-02"),
            event("1", "gone", "Lauf C", "2026-06-01"),
        ];
        let offers = earlier_events(events, "lauf", place);
        let hints: Vec<_> = offers.iter().map(|offer| offer.hint.clone()).collect();
        let read_only = key("suggestions.hintReadOnly").with("name", "Abo");
        assert_eq!(
            hints,
            [Some(words("Arbeit").into()), Some(read_only.into()), None]
        );
        let keys: Vec<_> = offers.iter().map(|offer| &*offer.key).collect();
        assert_eq!(keys, ["work\n1", "feed\n1", "gone\n1"]);
    }
}
