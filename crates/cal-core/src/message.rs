//! What a frontend says to the reader, as the core hands it over: keys of the
//! locale files (`locales/<language>/translation.json`) and what fills their
//! slots. The core knows no language; each frontend looks the keys up in its
//! own (`say` in `shared/say.ts`, [`Texts::say`] for one written in Rust).

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rrule_parts::WEEKDAYS_FROM_MONDAY;

/// Sentences, one after the other. A frontend puts a space between them, and a
/// full stop where the one before ends without a mark.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(transparent)]
pub struct Message(pub Vec<Sentence>);

/// A sentence, or the clause that fills a slot of another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum Sentence {
    /// To look up in the reader's language.
    Key {
        key: String,
        #[serde(default)]
        slots: BTreeMap<String, Slot>,
    },
    /// Nobody translates it: what a provider said.
    Words { words: String },
}

/// What fills a slot of a sentence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum Slot {
    /// A title, a name, a provider's words.
    Text(String),
    /// Decides between one and many, where the slot is `count`.
    Count(u32),
    /// Said in the reader's language itself.
    Message(Message),
    /// The same where a sentence begins with it: its first letter is a capital one.
    First { first: Message },
    /// The days these instants are on here, written out and joined as a list.
    Days { days: Vec<DateTime<Utc>> },
    /// A day of a year nobody has to be told: "24 June".
    Day { day: NaiveDate },
    /// A day with its year.
    Date { date: NaiveDate },
    /// A day with its name: "Wednesday, June 24".
    Named { named: NaiveDate },
    /// A day with its name and its year.
    NamedDate { named_date: NaiveDate },
    /// The day and the time of an instant here.
    Moment { moment: DateTime<Utc> },
    /// The time of an instant here, without its day.
    Time { time: DateTime<Utc> },
    /// A time of day.
    Clock { clock: NaiveTime },
    /// Several of the same, joined as a list.
    List { list: Vec<Slot> },
}

/// The sentence `key`, its slots still empty.
pub fn key(key: impl Into<String>) -> Sentence {
    Sentence::Key {
        key: key.into(),
        slots: BTreeMap::new(),
    }
}

/// What nobody translates.
pub fn words(words: impl Into<String>) -> Sentence {
    Sentence::Words {
        words: words.into(),
    }
}

impl Sentence {
    /// The same with `slot` filled.
    #[must_use]
    pub fn with(mut self, slot: &str, value: impl Into<Slot>) -> Self {
        if let Self::Key { slots, .. } = &mut self {
            slots.insert(slot.to_owned(), value.into());
        }
        self
    }
}

impl Message {
    /// The same with `next` said after it.
    #[must_use]
    pub fn then(mut self, next: impl Into<Message>) -> Self {
        self.0.extend(next.into().0);
        self
    }
}

impl From<Sentence> for Message {
    fn from(sentence: Sentence) -> Self {
        Self(vec![sentence])
    }
}

impl From<&str> for Slot {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Slot {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<u32> for Slot {
    fn from(count: u32) -> Self {
        Self::Count(count)
    }
}

impl From<Vec<DateTime<Utc>>> for Slot {
    fn from(days: Vec<DateTime<Utc>>) -> Self {
        Self::Days { days }
    }
}

impl From<DateTime<Utc>> for Slot {
    fn from(moment: DateTime<Utc>) -> Self {
        Self::Moment { moment }
    }
}

impl From<NaiveTime> for Slot {
    fn from(clock: NaiveTime) -> Self {
        Self::Clock { clock }
    }
}

impl From<Vec<Slot>> for Slot {
    fn from(list: Vec<Slot>) -> Self {
        Self::List { list }
    }
}

impl From<Sentence> for Slot {
    fn from(sentence: Sentence) -> Self {
        Self::Message(sentence.into())
    }
}

impl From<Message> for Slot {
    fn from(message: Message) -> Self {
        Self::Message(message)
    }
}

/// The texts of one language (`locales/<language>/translation.json`), for a frontend
/// written in Rust. What TypeScript leaves to `Intl` stands in them under `dates`.
#[derive(Default)]
pub struct Texts(Value);

impl Texts {
    /// `file`: what the file of the language holds.
    pub fn read(file: &str) -> serde_json::Result<Self> {
        serde_json::from_str(file).map(Self)
    }

    /// The text of `key`, or the key itself where there is none.
    pub fn text<'a>(&'a self, key: &'a str) -> &'a str {
        self.find(key).unwrap_or(key)
    }

    /// `message` in words, its instants on the clock of `device`: a space between its
    /// sentences, and a full stop where one ends without a mark and another follows. One
    /// that ends on "the 15th." has only that one; what fills a slot keeps the stops it has.
    pub fn say<Tz: TimeZone>(&self, message: &Message, device: &Tz) -> String {
        let mut said = String::new();
        for sentence in &message.0 {
            let (next, is_its_own) = match sentence {
                Sentence::Words { words } => (words.clone(), false),
                Sentence::Key { key, slots } => {
                    let form = self.form_of(key, slots);
                    let filled = slots.iter();
                    let filled = filled.map(|(slot, it)| (slot.clone(), self.in_words(it, device)));
                    let filled: Vec<_> = filled.collect();
                    let is_its_own = filled.iter().any(|(_, value)| value.ends_with(".."));
                    (fill(self.text(&form), filled), is_its_own)
                }
            };
            if !said.is_empty() {
                said += if said.ends_with(['.', '!', '?', '…']) {
                    " "
                } else {
                    ". "
                };
            }
            let next = next.trim();
            let ends_twice = !is_its_own && next.ends_with("..") && !next.ends_with("...");
            said += &next[..next.len() - usize::from(ends_twice)];
        }
        said
    }

    fn find(&self, key: &str) -> Option<&str> {
        let pointer = format!("/{}", key.replace('.', "/"));
        self.0.pointer(&pointer).and_then(Value::as_str)
    }

    /// The key of the text for one or for many, where the sentence counts and has a text
    /// of its own for that.
    fn form_of(&self, key: &str, slots: &BTreeMap<String, Slot>) -> String {
        let counted = match slots.get("count") {
            Some(Slot::Count(1)) => format!("{key}_one"),
            Some(_) => format!("{key}_other"),
            None => return key.to_owned(),
        };
        match self.find(&counted) {
            Some(_) => counted,
            None => key.to_owned(),
        }
    }

    fn in_words<Tz: TimeZone>(&self, slot: &Slot, device: &Tz) -> String {
        let here = |at: &DateTime<Utc>| at.with_timezone(device).naive_local();
        match slot {
            Slot::Text(text) => text.clone(),
            Slot::Count(count) => count.to_string(),
            Slot::Message(message) => self.say(message, device),
            Slot::First { first } => {
                let said = self.say(first, device);
                let mut letters = said.chars();
                let capital = letters.next().into_iter().flat_map(char::to_uppercase);
                capital.chain(letters).collect()
            }
            Slot::Days { days } => {
                self.listed(days.iter().map(|day| self.long_day(here(day).date())))
            }
            Slot::Day { day } => self.day("dates.dayMonth", *day),
            Slot::Date { date } => self.long_day(*date),
            Slot::Named { named } => self.day("dates.named", *named),
            Slot::NamedDate { named_date } => self.day("dates.namedDate", *named_date),
            Slot::Moment { moment } => {
                let moment = here(moment);
                let (day, time) = (self.long_day(moment.date()), clock(moment.time()));
                fill(self.text("dates.moment"), [("day", day), ("time", time)])
            }
            Slot::Time { time } => clock(here(time).time()),
            Slot::Clock { clock: time } => clock(*time),
            Slot::List { list } => self.listed(list.iter().map(|one| self.in_words(one, device))),
        }
    }

    fn long_day(&self, day: NaiveDate) -> String {
        self.day("dates.longDay", day)
    }

    fn day(&self, form: &str, day: NaiveDate) -> String {
        let month = format!("dates.months.{}", day.month());
        let named = WEEKDAYS_FROM_MONDAY[day.weekday().num_days_from_monday() as usize];
        let weekday = format!("dates.weekdays.{}", named.word());
        fill(
            self.text(form),
            [
                ("weekday", self.text(&weekday).to_owned()),
                ("day", day.day().to_string()),
                ("month", self.text(&month).to_owned()),
                ("year", day.year().to_string()),
            ],
        )
    }

    /// "a, b and c".
    fn listed(&self, names: impl Iterator<Item = String>) -> String {
        let mut names: Vec<_> = names.collect();
        let last = names.pop().unwrap_or_default();
        if names.is_empty() {
            return last;
        }
        let rest = names.join(self.text("recurrenceSummary.list.separator"));
        let and = self.text("recurrenceSummary.list.and");
        fill(and, [("rest", rest), ("last", last)])
    }
}

fn clock(time: NaiveTime) -> String {
    time.format("%H:%M").to_string()
}

/// `text` with its slots filled. What fills one is not looked at again: a title may
/// have braces of its own.
fn fill<K: Into<String>>(text: &str, slots: impl IntoIterator<Item = (K, String)>) -> String {
    let slots: BTreeMap<String, _> = slots.into_iter().map(|(k, v)| (k.into(), v)).collect();
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((slot, next)) = after.split_once("}}") else {
            break;
        };
        filled += before;
        filled += slots.get(slot).map_or("", String::as_str);
        rest = next;
    }
    filled + rest
}

/// What a reader hears, for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod spoken {
    use super::*;

    pub fn texts(language: &str) -> Texts {
        let path = format!(
            "{}/../../locales/{language}/translation.json",
            env!("CARGO_MANIFEST_DIR")
        );
        Texts::read(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// `message` in `language`, on the clock of Greenwich. Every key it names has to be
    /// there, and has to have exactly the slots it fills.
    pub fn say(language: &str, message: &Message) -> String {
        let texts = texts(language);
        check(&texts, message);
        texts.say(message, &Utc)
    }

    fn check(texts: &Texts, message: &Message) {
        for sentence in &message.0 {
            let Sentence::Key { key, slots } = sentence else {
                continue;
            };
            let key = texts.form_of(key, slots);
            let text = texts.find(&key).unwrap_or_else(|| panic!("no text {key}"));
            for (slot, value) in slots {
                assert!(
                    text.contains(&format!("{{{{{slot}}}}}")) || slot == "count",
                    "{key} has no {slot}: {text}"
                );
                check_slot(texts, value);
            }
            let places = text
                .split("{{")
                .skip(1)
                .filter_map(|at| at.split_once("}}"));
            for (place, _) in places {
                assert!(slots.contains_key(place), "{key} is not filled: {text}");
            }
        }
    }

    fn check_slot(texts: &Texts, slot: &Slot) {
        match slot {
            Slot::Message(message) | Slot::First { first: message } => check(texts, message),
            Slot::List { list } => list.iter().for_each(|one| check_slot(texts, one)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_crosses_as_keys_words_and_slots() {
        let message = Message::from(
            key("saved")
                .with("title", "Lunch")
                .with("count", 2)
                .with("reason", words("it rained")),
        )
        .then(key("later"));
        let json = serde_json::json!([
            { "key": "saved", "slots": {
                "title": "Lunch", "count": 2, "reason": [{ "words": "it rained" }]
            } },
            { "key": "later", "slots": {} }
        ]);
        assert_eq!(serde_json::to_value(&message).unwrap(), json);
        assert_eq!(serde_json::from_value::<Message>(json).unwrap(), message);
    }

    #[test]
    fn a_message_is_said_as_the_language_writes_it() {
        let instant = |at: &str| at.parse::<DateTime<Utc>>().unwrap();
        let days = |days: &[&str]| -> Vec<_> { days.iter().map(|day| instant(day)).collect() };
        // Eastwards the day has changed already.
        let east = chrono::FixedOffset::east_opt(2 * 3600).unwrap();
        let said = |language: &str, slot: Slot| {
            let texts = Texts::read(&format!(
                r#"{{ "at": "- {{{{it}}}}", "dates": {}, "recurrenceSummary": {} }}"#,
                spoken::texts(language).0["dates"],
                spoken::texts(language).0["recurrenceSummary"],
            ));
            texts
                .unwrap()
                .say(&key("at").with("it", slot).into(), &east)
        };
        let evening = "2026-03-14T22:30:00Z";
        let next = "2026-10-01T08:00:00Z";
        let last = "2027-01-02T08:00:00Z";
        for (slot, german, english) in [
            (Slot::from(days(&[])), "-", "-"),
            (
                days(&[evening]).into(),
                "- 15. März 2026",
                "- March 15, 2026",
            ),
            (
                days(&[evening, next, last]).into(),
                "- 15. März 2026, 1. Oktober 2026 und 2. Januar 2027",
                "- March 15, 2026, October 1, 2026 and January 2, 2027",
            ),
            (
                Slot::Day {
                    day: NaiveDate::from_ymd_opt(2026, 6, 24).unwrap(),
                },
                "- 24. Juni",
                "- June 24",
            ),
            (
                Slot::Date {
                    date: NaiveDate::from_ymd_opt(2026, 6, 24).unwrap(),
                },
                "- 24. Juni 2026",
                "- June 24, 2026",
            ),
            (
                Slot::Named {
                    named: NaiveDate::from_ymd_opt(2026, 6, 24).unwrap(),
                },
                "- Mittwoch, 24. Juni",
                "- Wednesday, June 24",
            ),
            (
                Slot::NamedDate {
                    named_date: NaiveDate::from_ymd_opt(2026, 6, 24).unwrap(),
                },
                "- Mittwoch, 24. Juni 2026",
                "- Wednesday, June 24, 2026",
            ),
            (
                instant(evening).into(),
                "- 15. März 2026 um 00:30",
                "- March 15, 2026 at 00:30",
            ),
        ] {
            assert_eq!(said("de", slot.clone()), german);
            assert_eq!(said("en", slot), english);
        }
    }

    #[test]
    fn a_sentence_begins_with_a_capital_and_ends_once() {
        let texts = r#"{ "on": "{{days}} it repeats", "ends": "It repeats {{days}}.",
                        "detail": "Password: {{value}}" }"#;
        let texts = Texts::read(texts).unwrap();
        let said = |message: Message| texts.say(&message, &Utc);
        let first = |words_: &str| Slot::First {
            first: words(words_).into(),
        };
        let on = |days: &str| said(key("on").with("days", first(days)).into());
        assert_eq!(on("on Mondays"), "On Mondays it repeats");
        assert_eq!(on("über Nacht"), "Über Nacht it repeats");
        assert_eq!(on(""), "it repeats");
        let ends = |days: &str| said(key("ends").with("days", days).into());
        assert_eq!(ends("on the 15."), "It repeats on the 15.");
        assert_eq!(ends("and so on..."), "It repeats and so on....");
        let detail = key("detail").with("value", "abc..");
        assert_eq!(said(detail.into()), "Password: abc..");
    }

    #[test]
    fn what_fills_a_slot_is_left_as_it_is() {
        let texts = Texts::read(
            r#"{ "gone": "{{title}} is gone", "one": { "left_one": "{{count}} is left" } }"#,
        )
        .unwrap();
        let said = |message: Message| texts.say(&message, &Utc);
        let title = "{{title}} of {{count}}";
        assert_eq!(
            said(
                Message::from(key("gone").with("title", title))
                    .then(key("one.left").with("count", 1))
            ),
            "{{title}} of {{count}} is gone. 1 is left"
        );
        // Better the name of a text than nothing at all.
        assert_eq!(said(key("no.such").into()), "no.such");
    }
}
