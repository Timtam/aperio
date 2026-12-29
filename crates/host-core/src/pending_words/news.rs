//! What is said of the changes that are over or need you since the last time.

use cal_core::message::{key, Message, Slot};
use cal_core::operation::OperationState;
use cal_core::reminder_words::ItemKind;
use cal_core::{ErrorClass, WriteRefusal};
use serde::{Deserialize, Serialize};

use super::change::{arrived_in_part, lacks_its_photo, reason_words, Instead, Told};
use super::{counted, said, PendingWords};
use crate::operations::PendingNews;

/// Something that was asked for where nobody is told what becomes of it, such as of Siri,
/// and that has not arrived.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RequestedItem {
    /// The id its save gave back.
    pub item: String,
    pub of: ItemKind,
}

/// What a provider turned away of what was asked for so.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RefusedRequest {
    pub item: String,
    pub said: Message,
}

/// What is new of the changes.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ToldNews {
    /// To be said as one announcement: a second would cut the first off. Empty where there
    /// is nothing to say.
    pub said: Message,
    /// One of them needs you or is not saved.
    pub urgent: bool,
    /// What was turned away of what was requested; `said` says nothing of those.
    pub refused_requests: Vec<RefusedRequest>,
    /// The requested items nothing more is to come of.
    pub requests_over: Vec<String>,
}

/// The states that are news, what needs you first; the last is only told.
const STATES: [(OperationState, &str); 4] = [
    (OperationState::Question, "question"),
    (OperationState::Refused, "refused"),
    (OperationState::GivenUp, "given_up"),
    (OperationState::Landed, "landed"),
];

impl PendingWords {
    /// What is said of `news`; what was `requested` is told apart where it was turned away.
    pub fn news(&self, news: &[PendingNews], requested: &[RequestedItem]) -> ToldNews {
        let mut told = ToldNews::default();
        let mut rest = Vec::new();
        for change in news {
            let asked = requested.iter().find(|it| it.item == change.item);
            // One that asks you something may still be turned away.
            if asked.is_some() && change.state != OperationState::Question {
                told.requests_over.push(change.item.clone());
            }
            match asked.and_then(|asked| refused_request(change, asked.of)) {
                Some(said) => told.refused_requests.push(RefusedRequest {
                    item: change.item.clone(),
                    said,
                }),
                None => rest.push(change),
            }
        }
        told.urgent = rest.iter().any(|it| it.state != OperationState::Landed);
        told.said = self.announcement(&rest);
        if told.urgent {
            told.said = told.said.then(said("news.where"));
        }
        told
    }

    fn announcement(&self, news: &[&PendingNews]) -> Message {
        let is_bare = |change: &PendingNews| {
            change.state == OperationState::Landed && lacks_its_photo(change.reason.as_ref())
        };
        let mut all = Message::default();
        for (state, word) in STATES {
            let those = news.iter().filter(|change| {
                // Of a series whose provider brought deleted occurrences back, a sentence of
                // its own names them.
                change.state == state && !is_bare(change) && change.back.is_empty()
            });
            let those: Vec<_> = those.copied().collect();
            let is_partly = state == OperationState::Refused
                && (those.iter()).any(|change| arrived_in_part(change.reason.as_ref()));
            all = match those.as_slice() {
                [] => continue,
                [one] => all.then(self.one(one, word, is_partly)),
                many => {
                    let of = if is_partly { "manyPartly" } else { "many" };
                    all.then(counted(&format!("news.{word}.{of}"), many.len()))
                }
            };
        }
        // The original of one you moved stays, as nothing else has the picture.
        for (word, is_moved) in [("withoutPhoto", false), ("withoutPhotoMoved", true)] {
            let those = news
                .iter()
                .filter(|change| is_bare(change) && change.origin.is_some() == is_moved);
            let names: Vec<Slot> = those
                .map(|change| {
                    said("value.quoted")
                        .with("text", change.title.as_str())
                        .into()
                })
                .collect();
            if !names.is_empty() {
                let sentence = counted(&format!("news.landed.{word}"), names.len());
                all = all.then(sentence.with("names", names));
            }
        }
        for series in news.iter().filter(|change| !change.back.is_empty()) {
            // What is left to delete is an entry of its own.
            let count = u32::try_from(series.back.len()).unwrap_or(u32::MAX);
            all = all
                .then(key("dialogs.event.isSaved").with("title", series.title.as_str()))
                .then(
                    key("dialogs.event.deletionsNotRestored")
                        .with("count", count)
                        .with("days", series.back.clone()),
                );
        }
        all
    }

    fn one(&self, change: &PendingNews, state: &str, is_partly: bool) -> Message {
        let told = Told::from(change);
        let instead = told.instead();
        let refused = change.reason.as_ref();
        let refused = refused.filter(|_| change.state == OperationState::Refused);
        let is = |class| refused.is_some_and(|reason| reason.class == class);
        let is_gone = is(ErrorClass::NotFound);
        let why = if is_gone {
            "gone."
        } else if refused.is_some_and(|it| it.refusal == Some(WriteRefusal::SubtasksBelow)) {
            "below."
        } else if is(ErrorClass::Conflict) && matches!(told.word(), "edit" | "answer") {
            // A change nobody can decide about, such as of a series whose occurrences
            // somebody changed meanwhile.
            "outdated."
        } else {
            ""
        };
        // Nothing is deleted there again: the new part stays as it is.
        let stays = change.state == OperationState::Refused && change.new_part_stays && !is_gone;
        let made = match instead {
            _ if stays => "cutAlone",
            Some(instead) => Instead::word(instead),
            None => told.word(),
        };
        let word = match is_partly {
            true => "partly".to_owned(),
            false => format!("{why}{made}"),
        };
        said(&format!("news.{state}.{word}"))
            .with("title", self.title(&told))
            .into()
    }
}

/// That a request was turned away, and why; `None` for one it was not, or without a reason.
fn refused_request(change: &PendingNews, of: ItemKind) -> Option<Message> {
    let reason = change.reason.as_ref()?;
    if change.state != OperationState::Refused {
        return None;
    }
    let title = change.title.as_str();
    let why = match (reason.class, of) {
        // Not the new item is what the provider does not find.
        (ErrorClass::NotFound, _) => said("news.refused.gone.create").with("title", title),
        (_, of) => key(match of {
            ItemKind::Event => "mobile.spoken.event.failed",
            ItemKind::Task => "mobile.spoken.task.failed",
        })
        .with("title", title)
        .with("reason", reason_words(reason)),
    };
    Some(Message::from(why).then(said("news.where")))
}
