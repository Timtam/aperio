//! Whom you invite, while you enter them (DESIGN-core-frontends.md §3.41).

use serde::{Deserialize, Serialize};

use crate::attendee::{format, is_mail_address, parse, same_address};
use crate::message::{key, Message, Sentence};
use crate::Contact;

/// So many contacts are offered at once.
const OFFERED: usize = 8;

/// The guests after one was entered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GuestEntered {
    pub guests: Vec<String>,
    pub said: Message,
    /// Nobody can be invited by it, or it is the organizer. It stays in its field.
    pub is_refused: bool,
}

/// A contact that can be invited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GuestOffer {
    pub id: String,
    pub list_id: String,
    pub was: Option<String>,
    /// What is entered with it.
    pub entry: String,
    pub name: String,
    pub address: String,
    /// The one to go on with where nobody chooses another.
    pub is_first_choice: bool,
}

fn address_of(guest: &str) -> String {
    parse(guest).1
}

fn is_among(guests: &[String], address: &str) -> bool {
    let is_it = |guest: &String| same_address(&address_of(guest), address);
    guests.iter().any(is_it)
}

fn said(word: &str) -> Sentence {
    key(format!("dialogs.event.attendees.{word}"))
}

/// `entry` among the guests: a mail address, with a name before it or without. The
/// `organizer` is part of the event anyway.
#[must_use]
pub fn enter_guest(mut guests: Vec<String>, entry: &str, organizer: Option<&str>) -> GuestEntered {
    let entry = entry.trim();
    let address = address_of(entry);
    let is_nobody = !is_mail_address(&address);
    let is_organizer = organizer.is_some_and(|organizer| same_address(organizer, &address));
    let is_refused = is_nobody || is_organizer;
    let sentence = if is_nobody {
        said("invalid")
    } else if is_organizer {
        said("isOrganizer")
    } else if is_among(&guests, &address) {
        said("alreadyOnList")
    } else {
        guests.push(entry.to_owned());
        said("added").with("name", entry)
    };
    GuestEntered {
        guests,
        said: sentence.into(),
        is_refused,
    }
}

/// Those of the `found` contacts to offer: with an address, and not among the guests yet.
/// The first one is to go on with, but for who typed a whole address: that means the one it
/// is, and nobody it is a part of.
#[must_use]
pub fn guest_offers(found: &[Contact], guests: &[String], typed: &str) -> Vec<GuestOffer> {
    let mut offers: Vec<GuestOffer> = Vec::new();
    for contact in found {
        let mut values = contact.emails.iter().map(|email| email.value.trim());
        let Some(address) = values.find(|address| is_mail_address(address)) else {
            continue;
        };
        let entry = format(Some(&contact.display_name), address);
        // One person in two address books is one guest.
        if is_among(guests, address) || offers.iter().any(|it| it.entry == entry) {
            continue;
        }
        offers.push(GuestOffer {
            id: contact.id.clone(),
            list_id: contact.list_id.clone(),
            was: contact.was.clone(),
            entry,
            name: contact.display_name.clone(),
            address: address.to_owned(),
            is_first_choice: false,
        });
    }
    let first = if is_mail_address(typed) {
        offers
            .iter()
            .position(|it| same_address(&it.address, typed))
    } else {
        (!offers.is_empty()).then_some(0)
    };
    if let Some(at) = first {
        offers[at].is_first_choice = true;
        // Among those shown, wherever it was found.
        offers[..=at].rotate_right(1);
    }
    offers.truncate(OFFERED);
    offers
}

#[cfg(test)]
#[path = "guests_tests.rs"]
mod tests;
