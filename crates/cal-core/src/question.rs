//! How the core asks before it goes on (DESIGN-core-frontends.md §3.5).
//!
//! Something that has to ask keeps nothing in between: it is started again with the
//! answers given so far, and says what it wants to know next, that nothing is left to
//! ask, or that it is through.
//! A frontend shows one question after the other and hands the answers back.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::message::{key, Message, Sentence};

/// How far it has come.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step<T> {
    /// Nothing is done yet: start it again with an answer to this.
    Ask(Question),
    /// All is answered, and nothing is done yet: put the last question away and start
    /// it again to go ahead.
    Ready(Ahead),
    /// It does not go, or did not.
    Refused {
        why: Message,
    },
    Done(T),
}

/// Nothing is left to ask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Ahead {
    /// It is written one step after the other, which can take up to a minute: a frontend
    /// says so meanwhile.
    pub in_steps: bool,
}

/// Why it stops for now.
#[derive(Clone, Debug, PartialEq)]
pub enum Halt {
    Ask(Question),
    Ready(Ahead),
    Refused(Message),
}

impl<T> From<Halt> for Step<T> {
    fn from(halt: Halt) -> Self {
        match halt {
            Halt::Ask(question) => Self::Ask(question),
            Halt::Ready(ahead) => Self::Ready(ahead),
            Halt::Refused(why) => Self::Refused { why },
        }
    }
}

impl<T> From<Result<T, Halt>> for Step<T> {
    fn from(come: Result<T, Halt>) -> Self {
        come.map_or_else(Self::from, Self::Done)
    }
}

impl<T> Step<T> {
    /// What was done, or what it stopped at.
    pub fn or_halt(self) -> Result<T, Halt> {
        match self {
            Self::Done(done) => Ok(done),
            Self::Ask(question) => Err(Halt::Ask(question)),
            Self::Ready(ahead) => Err(Halt::Ready(ahead)),
            Self::Refused { why } => Err(Halt::Refused(why)),
        }
    }
}

/// The answers given so far: the choice taken, by the question's id.
pub type Answers = BTreeMap<String, String>;

/// What you said so far of something that asks.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Said {
    pub answers: Answers,
    /// Nothing was left to ask ([`Step::Ready`]): do it.
    pub go: bool,
}

impl Said {
    /// Goes ahead where nothing is left to ask. A last question is put away first.
    pub fn goes(&self) -> Result<(), Halt> {
        match self.go || self.answers.is_empty() {
            true => Ok(()),
            false => Err(Halt::Ready(Ahead::default())),
        }
    }

    /// Before something is deleted: goes ahead once you are [`Sure`], as `question` asks.
    pub fn before_deletion(&self, question: impl FnOnce() -> Question) -> Result<(), Halt> {
        match Sure::answered(&self.answers) {
            Some(Sure) => self.goes(),
            None => Err(Halt::Ask(question())),
        }
    }
}

/// A question with at least one choice. Whoever takes none leaves everything as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Question {
    pub id: String,
    pub title: Message,
    pub text: Message,
    pub choices: Vec<Choice>,
    /// Put it away once it is answered, and go ahead: nothing is left to ask, or it takes a
    /// while to know.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub then: Option<Ahead>,
    /// What the button is called that takes none of them; without one it cancels.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub leave: Option<Box<Message>>,
    /// What is said once it was left so, where a frontend does not only go back.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub left: Option<Box<Message>>,
    /// The first focus is on that button: each of the choices changes something.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub leaves_first: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Choice {
    pub id: String,
    pub label: Message,
    /// It takes something away for good.
    pub destructive: bool,
}

/// Choices a question offers, by the names their answers go by.
pub trait Choices: Copy + PartialEq + 'static {
    /// The question's id.
    const QUESTION: &'static str;
    const ALL: &'static [Self];
    fn id(self) -> &'static str;

    /// The one taken; `None` where the question was not answered yet.
    fn answered(answers: &Answers) -> Option<Self> {
        let taken = answers.get(Self::QUESTION)?;
        Self::ALL.iter().copied().find(|one| one.id() == taken)
    }

    /// The question, still without its choices.
    fn ask(title: Sentence, text: impl Into<Message>) -> Question {
        Question {
            id: Self::QUESTION.to_owned(),
            title: title.into(),
            text: text.into(),
            choices: Vec::new(),
            then: None,
            leave: None,
            left: None,
            leaves_first: false,
        }
    }

    fn choice(self, label: Sentence) -> Choice {
        Choice {
            id: self.id().to_owned(),
            label: label.into(),
            destructive: false,
        }
    }

    /// The same, where it takes something away.
    fn taking(self, label: Sentence) -> Choice {
        Choice {
            destructive: true,
            ..self.choice(label)
        }
    }
}

impl Question {
    /// Something to be read, and to close.
    pub fn to_read(id: &str, title: Sentence, text: Message) -> Self {
        Self {
            id: id.to_owned(),
            title: title.into(),
            text,
            choices: Vec::new(),
            then: None,
            leave: Some(Box::new(key("dialogs.eventGroupCarry.dismiss").into())),
            left: None,
            leaves_first: false,
        }
    }

    /// The same with `choice` offered after the others.
    #[must_use]
    pub fn or(mut self, choice: Choice) -> Self {
        self.choices.push(choice);
        self
    }

    /// The same with `label` on the button that takes no choice.
    #[must_use]
    pub fn or_leave(mut self, label: Sentence) -> Self {
        self.leave = Some(Box::new(label.into()));
        self
    }

    /// The same with `said` once it was left.
    #[must_use]
    pub fn left_with(mut self, said: Message) -> Self {
        self.left = Some(Box::new(said));
        self
    }

    /// A last question about `text`, which is read anew before it goes ahead. Whoever takes
    /// `yes` agrees to that text alone ([`Self::is_agreed`]).
    pub fn to_agree(id: &str, title: Sentence, text: Message, yes: Agree, then: Ahead) -> Self {
        let Agree { label, destructive } = yes;
        // Whatever it asks about, by its words.
        let choice = format!("{text:?}");
        Self {
            id: id.to_owned(),
            title: title.into(),
            text,
            choices: vec![Choice {
                id: choice,
                label: label.into(),
                destructive,
            }],
            then: Some(then),
            leave: None,
            left: None,
            leaves_first: false,
        }
    }

    /// Whether `answers` agree to all that this asks about.
    pub fn is_agreed(&self, answers: &Answers) -> bool {
        let taken = answers.get(&self.id);
        self.choices.iter().any(|choice| Some(&choice.id) == taken)
    }
}

/// The only choice of a question that is agreed to, or not.
pub struct Agree {
    pub label: Sentence,
    pub destructive: bool,
}

/// Whether something is to go at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sure;

impl Choices for Sure {
    const QUESTION: &'static str = "sure";
    const ALL: &'static [Self] = &[Self];

    fn id(self) -> &'static str {
        "yes"
    }
}

impl Sure {
    /// Before something is deleted.
    pub fn to_delete(title: Sentence, text: Sentence) -> Question {
        Self::ask(title, text).or(Self.taking(key("dialogs.confirm.confirm")))
    }

    /// Before an editor closes in which something was typed that is not saved.
    pub fn to_discard() -> Question {
        Self::ask(key("dialogs.discard.title"), key("dialogs.discard.text"))
            .or(Self.taking(key("dialogs.discard.discard")))
            .or_leave(key("dialogs.discard.goOn"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Colour {
        Red,
        Blue,
    }

    impl Choices for Colour {
        const QUESTION: &'static str = "colour";
        const ALL: &'static [Self] = &[Self::Red, Self::Blue];

        fn id(self) -> &'static str {
            match self {
                Self::Red => "red",
                Self::Blue => "blue",
            }
        }
    }

    #[test]
    fn an_answer_is_read_by_its_question() {
        let answers = |said: &str| Answers::from([("colour".to_owned(), said.to_owned())]);
        assert_eq!(Colour::answered(&Answers::new()), None);
        assert_eq!(Colour::answered(&answers("blue")), Some(Colour::Blue));
        assert_eq!(Colour::answered(&answers("green")), None, "asked again");
    }

    /// The first focus is on what loses nothing.
    #[test]
    fn what_was_typed_goes_only_by_a_choice_of_its_own() {
        let asked = Sure::to_discard();
        let german = |message: &Message| crate::message::spoken::say("de", message);
        assert_eq!(german(&asked.title), "Änderungen verwerfen?");
        assert_eq!(asked.choices.len(), 1);
        assert_eq!(german(&asked.choices[0].label), "Verwerfen");
        assert!(asked.choices[0].destructive);
        assert_eq!(german(asked.leave.as_deref().unwrap()), "Weiter bearbeiten");
    }

    #[test]
    fn you_agree_to_what_you_were_asked_and_to_nothing_else() {
        let about = |count: u32| {
            let text = key("q").with("count", count).into();
            let yes = Agree {
                label: key("y"),
                destructive: true,
            };
            Question::to_agree("sure", key("t"), text, yes, Ahead::default())
        };
        let answers = Answers::from([("sure".to_owned(), about(1).choices[0].id.clone())]);
        assert!(about(1).is_agreed(&answers));
        assert!(!about(2).is_agreed(&answers), "one more is lost by now");
        assert!(!about(1).is_agreed(&Answers::new()));
    }

    #[test]
    fn a_frontend_reads_how_far_it_has_come() {
        let question = Colour::ask(key("t"), key("q"))
            .or(Colour::Red.choice(key("r")))
            .or(Colour::Blue.taking(key("b")));
        let sentence = |name: &str| serde_json::json!([{ "key": name, "slots": {} }]);
        assert_eq!(
            serde_json::to_value(Step::<()>::Ask(question)).unwrap(),
            serde_json::json!({
                "step": "ask",
                "id": "colour",
                "title": sentence("t"),
                "text": sentence("q"),
                "choices": [
                    { "id": "red", "label": sentence("r"), "destructive": false },
                    { "id": "blue", "label": sentence("b"), "destructive": true },
                ],
            })
        );
        let ready = Step::<()>::Ready(Ahead { in_steps: true });
        assert_eq!(
            serde_json::to_value(ready).unwrap(),
            serde_json::json!({ "step": "ready", "in_steps": true })
        );
    }
}
