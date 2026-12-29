//! Where appointments, tasks and contacts come from, as a frontend lists it: every account
//! with its calendars, its task lists and its address books.
//!
//! The local account comes first, then the others by name. A task list stands below the
//! list it belongs to (Vikunja and Todoist nest their projects). An account that only
//! stores the dataset has no place here, unless a source of it is known.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::collation::{compare_names, CollationLanguage};

const LOCAL: &str = "local";

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountOfSources {
    pub id: String,
    pub display_name: String,
    pub holds_data: bool,
}

/// A calendar, a task list or an address book.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SourceRow {
    pub id: String,
    pub account_id: String,
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub parent_id: Option<String>,
    /// Whether this device shows what is in it.
    pub shown: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SourceRows {
    pub accounts: Vec<AccountOfSources>,
    pub calendars: Vec<SourceRow>,
    pub task_lists: Vec<SourceRow>,
    pub contact_lists: Vec<SourceRow>,
    /// The app's language tag, for the order of the names.
    pub language: String,
}

/// How much of what stands below is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum Shown {
    All,
    Some,
    /// Also where nothing stands below.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SourceKind {
    Calendars,
    Tasks,
    Contacts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountSources {
    pub id: String,
    pub shown: Shown,
    /// One for each kind it has sources of.
    pub sections: Vec<SourceSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SourceSection {
    pub kind: SourceKind,
    pub shown: Shown,
    pub sources: Vec<Source>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Source {
    pub id: String,
    pub shown: bool,
    /// The lists that belong to it.
    pub sources: Vec<Source>,
}

/// The accounts in the order they are listed, each with its sources.
pub fn source_tree(rows: &SourceRows) -> Vec<AccountSources> {
    let language = CollationLanguage::from_tag(&rows.language);
    let kinds = [
        (SourceKind::Calendars, &rows.calendars),
        (SourceKind::Tasks, &rows.task_lists),
        (SourceKind::Contacts, &rows.contact_lists),
    ];
    let mut accounts: Vec<_> = rows.accounts.iter().collect();
    accounts.sort_by(|a, b| {
        let local_first = (b.id == LOCAL).cmp(&(a.id == LOCAL));
        local_first.then_with(|| compare_names(&a.display_name, &b.display_name, language))
    });
    let with_sources = accounts.into_iter().map(|account| {
        let section = |(kind, rows): (SourceKind, &Vec<SourceRow>)| {
            let own = rows.iter().filter(|row| row.account_id == account.id);
            section_of(kind, own.collect(), language)
        };
        let sections: Vec<_> = kinds.into_iter().filter_map(section).collect();
        (account.holds_data || !sections.is_empty()).then(|| AccountSources {
            id: account.id.clone(),
            shown: together(sections.iter().map(|section| section.shown)),
            sections,
        })
    });
    with_sources.flatten().collect()
}

fn section_of(
    kind: SourceKind,
    mut rows: Vec<&SourceRow>,
    language: CollationLanguage,
) -> Option<SourceSection> {
    if rows.is_empty() {
        return None;
    }
    rows.sort_by(|a, b| -> Ordering { compare_names(&a.name, &b.name, language) });
    let as_shown = |row: &&SourceRow| match row.shown {
        true => Shown::All,
        false => Shown::None,
    };
    Some(SourceSection {
        kind,
        shown: together(rows.iter().map(as_shown)),
        sources: nested(&rows),
    })
}

/// What several parts are together.
fn together(parts: impl Iterator<Item = Shown>) -> Shown {
    parts
        .reduce(|a, b| if a == b { a } else { Shown::Some })
        .unwrap_or(Shown::None)
}

/// Each row below the one it belongs to. One whose parent is not among them stands at the
/// top, and so does the first of a circle: none may be missing.
fn nested(rows: &[&SourceRow]) -> Vec<Source> {
    let known: HashSet<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    let mut below: HashMap<&str, Vec<&SourceRow>> = HashMap::new();
    let mut top = Vec::new();
    for &row in rows {
        match row.parent_id.as_deref() {
            Some(parent) if parent != row.id && known.contains(parent) => {
                below.entry(parent).or_default().push(row)
            }
            _ => top.push(row),
        }
    }
    let mut placed = HashSet::new();
    let circles = rows.iter().copied();
    top.into_iter()
        .chain(circles)
        .filter_map(|row| placed_below(row, &below, &mut placed))
        .collect()
}

/// `row` with what belongs to it; nothing where it has its place already.
fn placed_below<'a>(
    row: &'a SourceRow,
    below: &HashMap<&str, Vec<&'a SourceRow>>,
    placed: &mut HashSet<&'a str>,
) -> Option<Source> {
    if !placed.insert(&row.id) {
        return None;
    }
    let own = below.get(row.id.as_str()).into_iter().flatten();
    let sources = own.filter_map(|row| placed_below(row, below, placed));
    Some(Source {
        id: row.id.clone(),
        shown: row.shown,
        sources: sources.collect(),
    })
}

#[cfg(test)]
#[path = "sources_tests.rs"]
mod tests;
