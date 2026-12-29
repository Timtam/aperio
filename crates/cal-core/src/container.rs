//! What can be done with a calendar, a task list, an address book or a section itself, and
//! what is asked before one is gone. What it holds has rules of its own.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::message::{key, Sentence, Slot};
use crate::question::{Question, Sure};
use crate::visibility::SourceKind;

/// The account whose calendars, lists and books are kept by Aperio itself.
pub(crate) const OWN: &str = "local";

/// An entry of its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ContainerOffer {
    Rename,
    /// Put it below another list, or on the top level ([`places_for`]).
    Move,
    /// See and change who shares it.
    Members,
    /// Create, rename and delete its sections.
    Sections,
    /// Kept on this device where the account stores none, so any can have one.
    Colour,
    Delete,
}

/// A row of the lists of calendars, task lists or address books, as far as its menu needs it.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct ContainerFacts {
    pub kind: SourceKind,
    pub account_id: String,
    /// It is made up from an address book, and nothing of it is stored.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub shows_birthdays: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub read_only: bool,
    /// What a task list can.
    #[serde(default)]
    pub task_capabilities: Option<ListCan>,
}

/// The part of a list's capabilities that is about the list itself.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct ListCan {
    pub nested_projects: bool,
    pub manageable: bool,
    pub manageable_sections: bool,
    pub delete_lists: bool,
}

/// What the menu of `row` offers, in its order.
pub fn container_offers(row: ContainerFacts) -> Vec<ContainerOffer> {
    use ContainerOffer as O;
    if row.shows_birthdays {
        return Vec::new();
    }
    let is_own = row.account_id == OWN;
    let list = match row.kind {
        SourceKind::Tasks => row.task_capabilities.unwrap_or_default(),
        SourceKind::Calendars | SourceKind::Contacts => ListCan::default(),
    };
    let is_open = !row.read_only;
    // A calendar or list that takes no name is called by another on this device; a book
    // cannot be, and one only to read is a directory.
    let takes_name = is_open || row.kind != SourceKind::Contacts;
    [
        (takes_name, O::Rename),
        (is_own && list.nested_projects, O::Move),
        (is_open && list.manageable, O::Members),
        (is_open && list.manageable_sections, O::Sections),
        (true, O::Colour),
        (is_open && (is_own || list.delete_lists), O::Delete),
    ]
    .into_iter()
    .filter_map(|(is_offered, offer)| is_offered.then_some(offer))
    .collect()
}

/// A task list and where it stands.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ListPlace {
    pub id: String,
    pub account_id: String,
    pub parent_id: Option<String>,
}

/// Where a list can go.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ListPlaces {
    /// It is below another now, and can go to the top level.
    pub top: bool,
    /// The lists it can go below, in the order given: none it is below already, and none
    /// that is below it.
    pub below: Vec<String>,
}

/// Where the list `id` can go among `lists`. Only one of Aperio's own is moved here; a
/// provider's stand where they are put there.
pub fn places_for(id: &str, lists: &[ListPlace]) -> ListPlaces {
    let by_id: HashMap<&str, &ListPlace> = lists.iter().map(|one| (&*one.id, one)).collect();
    let Some(list) = by_id.get(id).filter(|list| list.account_id == OWN) else {
        return ListPlaces::default();
    };
    let is_below = |other: &ListPlace| {
        let mut seen = HashSet::new();
        let mut above = other.parent_id.as_deref();
        while let Some(at) = above.filter(|at| seen.insert(*at)) {
            if at == id {
                return true;
            }
            above = by_id.get(at).and_then(|one| one.parent_id.as_deref());
        }
        false
    };
    let below = lists.iter().filter(|other| {
        let is_there = list.parent_id.as_deref() == Some(&*other.id);
        other.id != id && other.account_id == OWN && !is_there && !is_below(other)
    });
    ListPlaces {
        top: list.parent_id.is_some(),
        below: below.map(|other| other.id.clone()).collect(),
    }
}

/// What a container that is deleted takes along.
#[derive(Clone, Debug, Default)]
pub struct Going {
    /// The account it is deleted at for all devices; none where it is Aperio's own.
    pub account: Option<String>,
    /// It is a calendar there as well, and its events go too.
    pub has_events: bool,
    /// The lists below it, which go with their tasks.
    pub below: Vec<String>,
}

/// Before a calendar, a list or a book goes with all it holds.
pub fn ask_container_deletion(kind: SourceKind, name: &str, going: Going) -> Question {
    let what = match kind {
        SourceKind::Calendars => "Calendar",
        SourceKind::Tasks => "TaskList",
        SourceKind::Contacts => "ContactList",
    };
    let of = |end: &str| key(format!("dialogs.confirm.delete{what}{end}"));
    let text = match (kind, going.account) {
        // No other kind is deleted at an account.
        (SourceKind::Tasks, Some(account)) => of(match going.has_events {
            true => "MessageWithEvents",
            false => "MessageExternal",
        })
        .with("account", account),
        _ => of("Message"),
    };
    let mut question = Sure::to_delete(of("Title"), text.with("name", name));
    if !going.below.is_empty() {
        let below: Vec<Slot> = going.below.into_iter().map(Slot::from).collect();
        let too = key("dialogs.confirm.deleteListsBelow").with("names", below);
        question.text = question.text.then(too);
    }
    question
}

/// Before the section `name` is deleted. Some providers delete its tasks with it.
pub fn ask_section_deletion(name: &str, takes_its_tasks: bool) -> Question {
    asked(
        "dialogs.task.section",
        match takes_its_tasks {
            true => "deleteWithTasks",
            false => "deleteAlone",
        },
        name,
    )
}

/// Before the colour label `name` is deleted.
pub fn ask_label_deletion(name: &str) -> Question {
    asked("dialogs.colorLabels", "deleteMessage", name)
}

/// Before the day marker `name` is deleted.
pub fn ask_marker_deletion(name: &str) -> Question {
    asked("dialogs.settings.dayMarkers", "deleteMessage", name)
}

/// Before the signature `name` is deleted.
pub fn ask_signature_deletion(name: &str) -> Question {
    asked("dialogs.settings.signatures", "deleteMessage", name)
}

fn asked(place: &str, text: &str, name: &str) -> Question {
    let at = |word: &str| -> Sentence { key(format!("{place}.{word}")) };
    Sure::to_delete(at("deleteTitle"), at(text).with("name", name))
}

#[cfg(test)]
#[path = "container_tests.rs"]
mod tests;
