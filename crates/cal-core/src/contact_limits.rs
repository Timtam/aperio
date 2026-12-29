//! What an address book cannot keep of a contact that comes from another one, so that you
//! hear of it before the contact is moved there.
//!
//! Each provider has its own places for what a contact says: Exchange three addresses for
//! mail and one website, Outlook one postal address of each kind. An adapter says so with
//! the book ([`crate::ContactList::limits`]). It is kept with that, so it is known offline as
//! well.

use serde::{Deserialize, Serialize};

use crate::{Contact, ContactAddress, ContactValue, GroupMember};

/// What of a contact a book may have no place for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ContactPart {
    /// The name shown, where that is not made of the other parts of the name.
    DisplayName,
    NamePrefix,
    NameSuffix,
    Organization,
    Emails,
    PhoneNumbers,
    Urls,
    Addresses,
    Anniversary,
    Notes,
    /// Who is in a group.
    Members,
    /// A picture its book has only the address of. No limit names it: nothing of it can be
    /// written elsewhere.
    Photo,
}

/// A book keeps at most so many of something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactLimit {
    pub part: ContactPart,
    /// Of those filed under one of these only. Empty: of those that no other limit of the same
    /// part is for, and of those that found no place there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    pub at_most: usize,
    /// Those of other labels may have what is left of its places.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
}

impl ContactLimit {
    /// The book keeps none of it.
    pub const fn none(part: ContactPart) -> Self {
        Self::at_most(part, 0)
    }

    pub const fn at_most(part: ContactPart, at_most: usize) -> Self {
        Self {
            part,
            labels: Vec::new(),
            at_most,
            open: false,
        }
    }

    /// The book has `at_most` places for those filed under one of `labels`.
    pub fn labelled(part: ContactPart, labels: &[&str], at_most: usize) -> Self {
        Self {
            labels: labels.iter().map(|label| (*label).to_owned()).collect(),
            ..Self::at_most(part, at_most)
        }
    }

    /// The book has one place for one filed under one of `labels`, or else for any other.
    pub fn first_for(part: ContactPart, labels: &[&str]) -> Self {
        Self {
            open: true,
            ..Self::labelled(part, labels, 1)
        }
    }
}

/// The limits of a book. What none is named for it keeps whole.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactLimits {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub person: Vec<ContactLimit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<ContactLimit>,
    /// Only a contact of the same account can be a member of a group.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub members_are_contacts: bool,
    /// Reading the book does not tell who has a picture of its own: each contact says it has
    /// one, or shows the one of somebody's public profile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pictures_untold: bool,
    /// Reading the book leaves out some of what a person in it says: only the contact read by
    /// itself has it all. Of a group's members some may be left out in any book.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub listed_in_part: bool,
}

impl ContactLimits {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// What a book has no place for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactLoss {
    pub part: ContactPart,
    /// Each of them, as you know it.
    pub values: Vec<String>,
}

/// What a book with these `limits` would leave out of `contact`.
pub fn left_out(contact: &Contact, limits: &ContactLimits) -> Vec<ContactLoss> {
    let limits = match contact.members {
        Some(_) => &limits.group,
        None => &limits.person,
    };
    let mut parts: Vec<ContactPart> = Vec::new();
    for limit in limits {
        if !parts.contains(&limit.part) {
            parts.push(limit.part);
        }
    }
    let losses = parts.into_iter().map(|part| ContactLoss {
        part,
        values: without_place(said(contact, part), limits, part),
    });
    losses.filter(|loss| !loss.values.is_empty()).collect()
}

/// What of `said` finds no place: each takes one of those for its label, or else a common one.
fn without_place(said: Vec<Said>, limits: &[ContactLimit], part: ContactPart) -> Vec<String> {
    let of_it = limits.iter().filter(|limit| limit.part == part);
    let mut places: Vec<(&ContactLimit, usize)> = of_it.map(|it| (it, it.at_most)).collect();
    let is_for = |limit: &ContactLimit, label: &Option<String>| {
        let is_it = |own: &String| {
            label
                .as_ref()
                .is_some_and(|it| it.eq_ignore_ascii_case(own))
        };
        limit.labels.iter().any(is_it)
    };
    let mut take = |fits: &dyn Fn(&ContactLimit) -> bool| {
        let free = places.iter_mut().find(|(it, left)| *left > 0 && fits(it));
        free.map(|(_, left)| *left -= 1).is_some()
    };
    let homeless: Vec<Said> = said
        .into_iter()
        .filter(|it| !take(&|limit| is_for(limit, &it.label)))
        .collect();
    let left = homeless
        .into_iter()
        .filter(|_| !take(&|limit| limit.open || limit.labels.is_empty()));
    left.map(|it| it.value).collect()
}

/// Something a contact says, and what it is filed under.
struct Said {
    label: Option<String>,
    value: String,
}

/// What `contact` says there, the first to be kept first.
fn said(contact: &Contact, part: ContactPart) -> Vec<Said> {
    let one = |value: Option<String>| {
        let value = value.filter(|value| !value.trim().is_empty());
        let said = value.map(|value| Said { label: None, value });
        said.into_iter().collect()
    };
    match part {
        ContactPart::DisplayName => one(name_of_its_own(contact)),
        ContactPart::NamePrefix => one(contact.name_prefix.clone()),
        ContactPart::NameSuffix => one(contact.name_suffix.clone()),
        ContactPart::Organization => one(contact.organization.clone()),
        ContactPart::Notes => one(contact.notes.clone()),
        ContactPart::Anniversary => one(contact.anniversary.map(|day| day.to_string())),
        ContactPart::Emails => channels(&contact.emails),
        ContactPart::PhoneNumbers => channels(&contact.phone_numbers),
        ContactPart::Urls => {
            let kept = main_website(&contact.urls);
            let (first, rest): (Vec<_>, Vec<_>) = (contact.urls.iter())
                .partition(|url| kept.is_some_and(|it| std::ptr::eq(it, *url)));
            channels(first.into_iter().chain(rest))
        }
        ContactPart::Addresses => contact.addresses.iter().filter_map(address).collect(),
        ContactPart::Members => {
            let named = contact.members.iter().flatten().map(GroupMember::called);
            named.map(|value| Said { label: None, value }).collect()
        }
        ContactPart::Photo => Vec::new(),
    }
}

/// The name `contact` is shown by, where it has parts as well and is not made of those, in
/// whatever order.
fn name_of_its_own(contact: &Contact) -> Option<String> {
    let words = |parts: &[&Option<String>]| {
        let said = parts.iter().filter_map(|part| part.as_deref());
        let split = |it: &str| {
            let words = it.split(|c: char| c.is_whitespace() || c == ',');
            let words = words.filter(|word| !word.is_empty()).map(str::to_lowercase);
            words.collect::<Vec<_>>()
        };
        let mut words: Vec<String> = said.flat_map(split).collect();
        words.sort();
        words
    };
    let (given, family) = (&contact.given_name, &contact.family_name);
    let (before, after) = (&contact.name_prefix, &contact.name_suffix);
    if words(&[before, given, family, after]).is_empty() {
        return None;
    }
    let shown = Some(contact.display_name.clone());
    let is_made_of = |parts: &[&Option<String>]| words(parts) == words(&[&shown]);
    let is_made = is_made_of(&[given, family])
        || is_made_of(&[before, given, family])
        || is_made_of(&[given, family, after])
        || is_made_of(&[before, given, family, after]);
    shown.filter(|_| !is_made)
}

fn channels<'a>(values: impl IntoIterator<Item = &'a ContactValue>) -> Vec<Said> {
    let values = values.into_iter().filter(|it| !it.value.trim().is_empty());
    let said = values.map(|it| Said {
        label: it.label.as_ref().map(|label| label.trim().to_owned()),
        value: it.value.trim().to_owned(),
    });
    said.collect()
}

fn address(it: &ContactAddress) -> Option<Said> {
    let parts = [
        &it.street,
        &it.postal_code,
        &it.city,
        &it.region,
        &it.country,
    ];
    let parts = parts.into_iter().flatten().map(|part| part.trim());
    // A street may have several lines.
    let parts = parts.flat_map(str::lines).filter(|part| !part.is_empty());
    let value = parts.collect::<Vec<_>>().join(", ");
    (!value.is_empty()).then(|| Said {
        label: it.label.as_ref().map(|label| label.trim().to_owned()),
        value,
    })
}

/// The website a provider keeps that has a place for one only: the one filed under work, as
/// that place is a company's at each of them, or else the first.
pub fn main_website(urls: &[ContactValue]) -> Option<&ContactValue> {
    let usable = || urls.iter().filter(|url| !url.value.trim().is_empty());
    let is_of_work = |url: &&ContactValue| {
        let label = url.label.as_deref().map(str::trim);
        matches!(label, Some("work") | Some("business"))
    };
    usable().find(is_of_work).or_else(|| usable().next())
}

#[cfg(test)]
#[path = "contact_limits_tests.rs"]
mod tests;
