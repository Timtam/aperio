//! What this device shows of your calendars, your task lists and your address books.
//!
//! Only what you chose is kept, so what is new comes into view by itself. An address book
//! that can only be read is the exception: the directory of a company has thousands of
//! people, and it waits until you show it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// What is listed: calendars, task lists or address books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SourceKind {
    Calendars,
    Tasks,
    Contacts,
}

/// What you chose to show (`true`) and to hide, each by its id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Visibility {
    pub calendars: BTreeMap<String, bool>,
    pub tasks: BTreeMap<String, bool>,
    pub contacts: BTreeMap<String, bool>,
}

/// The one of each kind you put something new into last on this device, by its id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LastUsed(pub BTreeMap<SourceKind, String>);

/// One that is listed.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ListedSource {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub read_only: bool,
}

impl Visibility {
    fn of(&self, kind: SourceKind) -> &BTreeMap<String, bool> {
        match kind {
            SourceKind::Calendars => &self.calendars,
            SourceKind::Tasks => &self.tasks,
            SourceKind::Contacts => &self.contacts,
        }
    }

    pub fn shows(&self, kind: SourceKind, id: &str, read_only: bool) -> bool {
        let by_itself = kind != SourceKind::Contacts || !read_only;
        self.of(kind).get(id).copied().unwrap_or(by_itself)
    }

    /// The ids of `listed` that are shown.
    pub fn shown(&self, kind: SourceKind, listed: Vec<ListedSource>) -> Vec<String> {
        let shown = |one: &ListedSource| self.shows(kind, &one.id, one.read_only);
        let kept = listed.into_iter().filter(shown);
        kept.map(|one| one.id).collect()
    }

    pub fn hidden_calendars(&self) -> BTreeSet<String> {
        let hidden = self.calendars.iter().filter(|(_, shown)| !**shown);
        hidden.map(|(id, _)| id.clone()).collect()
    }

    /// Show or hide these from now on.
    pub fn set(&mut self, kind: SourceKind, ids: Vec<String>, shown: bool) {
        let chosen = match kind {
            SourceKind::Calendars => &mut self.calendars,
            SourceKind::Tasks => &mut self.tasks,
            SourceKind::Contacts => &mut self.contacts,
        };
        chosen.extend(ids.into_iter().map(|id| (id, shown)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(rows: &[(&str, bool)]) -> Vec<ListedSource> {
        let row = |(id, read_only): &(&str, bool)| ListedSource {
            id: (*id).to_owned(),
            read_only: *read_only,
        };
        rows.iter().map(row).collect()
    }

    #[test]
    fn what_is_new_is_shown_and_what_you_hid_is_not() {
        let mut visibility = Visibility::default();
        let rows = [("work", false), ("holidays", true)];
        for kind in [SourceKind::Calendars, SourceKind::Tasks] {
            assert_eq!(visibility.shown(kind, listed(&rows)), ["work", "holidays"]);
        }
        visibility.set(SourceKind::Calendars, vec!["work".into()], false);
        assert_eq!(
            visibility.shown(SourceKind::Calendars, listed(&rows)),
            ["holidays"]
        );
        assert_eq!(
            visibility.shown(SourceKind::Tasks, listed(&rows)),
            ["work", "holidays"]
        );
        assert_eq!(
            visibility.hidden_calendars(),
            BTreeSet::from(["work".to_owned()])
        );

        visibility.set(SourceKind::Calendars, vec!["work".into()], true);
        assert!(visibility.shows(SourceKind::Calendars, "work", false));
        assert!(visibility.hidden_calendars().is_empty());
    }

    #[test]
    fn a_directory_waits_until_you_show_it() {
        let mut visibility = Visibility::default();
        let rows = [("friends", false), ("everybody", true)];
        assert_eq!(
            visibility.shown(SourceKind::Contacts, listed(&rows)),
            ["friends"]
        );
        visibility.set(SourceKind::Contacts, vec!["everybody".into()], true);
        assert_eq!(
            visibility.shown(SourceKind::Contacts, listed(&rows)),
            ["friends", "everybody"]
        );
    }

    /// Kept by an older version without one of them, the others hold.
    #[test]
    fn a_kind_that_is_missing_is_as_if_nothing_was_chosen() {
        let read: Visibility = serde_json::from_str(r#"{"tasks":{"a":false}}"#).unwrap();
        assert!(!read.shows(SourceKind::Tasks, "a", false));
        assert!(read.shows(SourceKind::Calendars, "a", false));
    }
}
