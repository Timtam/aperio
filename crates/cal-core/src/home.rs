//! Where something new goes: an event to a calendar, a task to a list, a person to an
//! address book.

use serde::Deserialize;

use crate::message::{key, Message};

/// One that is listed.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Home {
    pub id: String,
    pub read_only: bool,
    /// Whether this device shows it.
    pub shown: bool,
}

/// The ids to choose from: of those that can be written to the shown ones, and the hidden
/// ones too where you want them offered. `current` is always among them, so that a form
/// shows where its item is.
pub fn homes_offered(listed: &[Home], hidden_too: bool, current: Option<&str>) -> Vec<String> {
    let offered = |home: &&Home| {
        current == Some(home.id.as_str()) || (!home.read_only && (hidden_too || home.shown))
    };
    let offered = listed.iter().filter(offered);
    offered.map(|home| home.id.clone()).collect()
}

/// Where it goes unless you choose: to the one that was `asked` for, to the one used last
/// where that is offered, to the first that is shown, to the first at all. Never to one
/// that can only be read.
pub fn home_for_new(
    listed: &[Home],
    hidden_too: bool,
    asked: Option<&str>,
    last_used: Option<&str>,
) -> Option<String> {
    let writable = || listed.iter().filter(|home| !home.read_only);
    let named = |id: Option<&str>| writable().find(|home| Some(home.id.as_str()) == id);
    named(asked)
        .or_else(|| named(last_used).filter(|home| hidden_too || home.shown))
        .or_else(|| writable().find(|home| home.shown))
        .or_else(|| writable().next())
        .map(|home| home.id.clone())
}

/// One by its name.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NamedHome {
    pub id: String,
    pub name: String,
    pub read_only: bool,
}

/// Where a new item goes that an earlier one is filled into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilledGoes<'a> {
    /// To where the earlier one is.
    There,
    /// It stays where it is: you put it there.
    Stays,
    /// It stays, because the home of this name takes nothing new.
    ReadOnly(&'a str),
    /// It stays, because nobody knows the home of the earlier one here.
    Unknown,
}

impl<'a> FilledGoes<'a> {
    pub(crate) fn of(earlier_in: &str, homes: &'a [NamedHome], stays: bool) -> Self {
        if stays {
            return Self::Stays;
        }
        match homes.iter().find(|home| home.id == earlier_in) {
            Some(home) if home.read_only => Self::ReadOnly(&home.name),
            Some(_) => Self::There,
            None => Self::Unknown,
        }
    }

    /// Why it does not go to where the earlier one is, as `sentences` has it, where a home is
    /// called `home`. `goes_to` is its own.
    pub(crate) fn note(
        self,
        sentences: &str,
        home: &str,
        goes_to: &str,
        homes: &[NamedHome],
    ) -> Option<Message> {
        let (why, refuses) = match self {
            Self::There | Self::Stays => return None,
            Self::ReadOnly(name) => ("ReadOnly", Some(name)),
            Self::Unknown => ("Unknown", None),
        };
        let own = homes.iter().find(|home| home.id == goes_to);
        let into = own.map_or("", |_| "Into");
        let mut said = key(format!("{sentences}{why}{into}"));
        if let Some(name) = refuses {
            said = said.with(home, name);
        }
        if let Some(own) = own {
            said = said.with("target", own.name.as_str());
        }
        Some(said.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(id: &str, read_only: bool, shown: bool) -> Home {
        Home {
            id: id.to_owned(),
            read_only,
            shown,
        }
    }

    fn homes() -> Vec<Home> {
        vec![
            home("holidays", true, true),
            home("old", false, false),
            home("work", false, true),
            home("home", false, true),
        ]
    }

    #[test]
    fn offered_is_what_can_be_written_to_and_is_shown() {
        assert_eq!(homes_offered(&homes(), false, None), ["work", "home"]);
        assert_eq!(homes_offered(&homes(), true, None), ["old", "work", "home"]);
        let with_its_own = homes_offered(&homes(), false, Some("holidays"));
        assert_eq!(with_its_own, ["holidays", "work", "home"]);
        assert_eq!(
            homes_offered(&homes(), false, Some("work")),
            ["work", "home"]
        );
    }

    #[test]
    fn something_new_goes_where_you_asked_or_put_the_last_one() {
        let goes = |hidden_too, asked, last_used| {
            home_for_new(&homes(), hidden_too, asked, last_used).unwrap()
        };
        assert_eq!(goes(false, None, None), "work", "the first that is shown");
        assert_eq!(goes(false, None, Some("home")), "home");
        assert_eq!(goes(false, Some("work"), Some("home")), "work");
        assert_eq!(goes(false, Some("old"), None), "old", "named is named");
        assert_eq!(goes(false, None, Some("old")), "work");
        assert_eq!(goes(true, None, Some("old")), "old");
        for gone in ["holidays", "deleted"] {
            assert_eq!(goes(true, Some(gone), Some(gone)), "work", "{gone}");
        }
    }

    #[test]
    fn a_hidden_one_is_better_than_none_and_one_only_to_read_is_not() {
        let hidden = [home("holidays", true, true), home("old", false, false)];
        assert_eq!(
            home_for_new(&hidden, false, None, None).as_deref(),
            Some("old")
        );
        assert_eq!(home_for_new(&hidden[..1], true, None, None), None);
    }

    #[test]
    fn one_that_does_not_go_where_the_earlier_one_is_says_why() {
        let named = |id: &str, read_only| NamedHome {
            id: id.to_owned(),
            name: id.to_uppercase(),
            read_only,
        };
        let homes = [named("work", false), named("feed", true)];
        let note = |earlier_in, stays, goes_to| {
            let goes = FilledGoes::of(earlier_in, &homes, stays);
            let note = goes.note("dialogs.task.prefillList", "list", goes_to, &homes);
            note.map(|note| crate::message::spoken::say("de", &note))
        };
        assert_eq!(note("work", false, "work"), None);
        assert_eq!(note("feed", true, "work"), None);
        let says = |earlier_in, goes_to| note(earlier_in, false, goes_to).unwrap();
        assert_eq!(
            says("feed", "work"),
            "„FEED“ nimmt keine neuen Aufgaben an. Die Aufgabe kommt in „WORK“."
        );
        assert!(says("feed", "").starts_with("Die frühere Aufgabe liegt in „FEED“"));
        assert!(says("gone", "work").ends_with("Die Aufgabe kommt in „WORK“."));
        assert!(says("gone", "").ends_with("Die Liste unten bleibt, wie sie ist."));
    }
}
