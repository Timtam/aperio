//! What a frontend says to the reader, as the core hands it over: keys of the
//! locale files (`locales/<language>/translation.json`) and what fills their
//! slots. The core knows no language; each frontend looks the keys up in its
//! own (`say` in `shared/say.ts`).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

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
    /// The days these instants are on here, written out and joined as a list.
    Days { days: Vec<DateTime<Utc>> },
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

/// What a reader hears, for tests: a frontend's own way of saying a message.
#[cfg(any(test, feature = "test-support"))]
pub mod spoken {
    use serde_json::Value;

    use super::*;

    fn texts(language: &str) -> Value {
        let path = format!(
            "{}/../../locales/{language}/translation.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// `message` in `language`. Every key it names has to be there, and has to
    /// have exactly the slots it fills.
    pub fn say(language: &str, message: &Message) -> String {
        say_with(&texts(language), message)
    }

    fn say_with(texts: &Value, message: &Message) -> String {
        let mut said = String::new();
        for sentence in &message.0 {
            let next = match sentence {
                Sentence::Words { words } => words.clone(),
                Sentence::Key { key, slots } => filled(texts, key, slots),
            };
            if !said.is_empty() {
                said += if said.ends_with(['.', '!', '?', '…']) {
                    " "
                } else {
                    ". "
                };
            }
            said += next.trim();
        }
        said
    }

    fn filled(texts: &Value, key: &str, slots: &BTreeMap<String, Slot>) -> String {
        let form = match slots.get("count") {
            Some(Slot::Count(1)) => "_one",
            Some(_) => "_other",
            None => "",
        };
        let pointer = format!("/{}{form}", key.replace('.', "/"));
        let mut text = texts
            .pointer(&pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("no text {key}{form}"))
            .to_owned();
        for (slot, value) in slots {
            let place = format!("{{{{{slot}}}}}");
            assert!(
                text.contains(&place) || slot == "count",
                "{key} has no {slot}: {text}"
            );
            let value = match value {
                Slot::Text(text) => text.clone(),
                Slot::Count(count) => count.to_string(),
                Slot::Message(message) => say_with(texts, message),
                Slot::Days { days } => {
                    let days = days.iter().map(|day| day.format("%Y-%m-%d").to_string());
                    days.collect::<Vec<_>>().join(", ")
                }
            };
            text = text.replace(&place, &value);
        }
        assert!(!text.contains("{{"), "{key} is not filled: {text}");
        text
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
}
