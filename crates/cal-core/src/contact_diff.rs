//! What of a contact a change touches, and an edit of one laid over the copy its
//! provider holds now, as [`crate::event_diff`] and [`crate::task_diff`] do for an
//! event and a task.
//!
//! An editor sends the whole contact. Where somebody else changed it since it
//! was opened, writing that whole would take their change back, though the user
//! never touched it.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::change::{Change, Remaining};
use crate::signatures::same_text;
use crate::Contact;

/// What of a contact changes as one thing. Its picture is a write of its own. It is
/// written as its [`token`](Self::token).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ContactField {
    /// The parts of the name and the name shown: a provider makes the one from
    /// the others.
    Name,
    Organization,
    JobTitle,
    Department,
    Emails,
    PhoneNumbers,
    Urls,
    Birthday,
    Anniversary,
    Notes,
    Addresses,
    /// Who is in a group, and whether it is one.
    Members,
}

fn same(a: &Option<String>, b: &Option<String>) -> bool {
    same_text(a.as_deref(), b.as_deref())
}

/// Whether two lists hold the same, whatever the order and however often: some
/// providers hand a list back in an order of their own, or an entry twice.
fn alike<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    a.iter().all(|one| b.contains(one)) && b.iter().all(|one| a.contains(one))
}

/// The addresses of a group's members; `None` for a person.
fn addresses(contact: &Contact) -> Option<BTreeSet<String>> {
    let members = contact.members.as_ref()?;
    let address = |member: &crate::GroupMember| member.email.trim().to_lowercase();
    Some(members.iter().map(address).collect())
}

impl ContactField {
    /// Every field.
    pub const ALL: [Self; 12] = [
        Self::Name,
        Self::Organization,
        Self::JobTitle,
        Self::Department,
        Self::Emails,
        Self::PhoneNumbers,
        Self::Urls,
        Self::Birthday,
        Self::Anniversary,
        Self::Notes,
        Self::Addresses,
        Self::Members,
    ];

    /// The word a stored change names it by.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Organization => "organization",
            Self::JobTitle => "job-title",
            Self::Department => "department",
            Self::Emails => "emails",
            Self::PhoneNumbers => "phone-numbers",
            Self::Urls => "urls",
            Self::Birthday => "birthday",
            Self::Anniversary => "anniversary",
            Self::Notes => "notes",
            Self::Addresses => "addresses",
            Self::Members => "members",
        }
    }

    /// Whether two copies of a contact say the same here, whatever the order.
    pub fn same(self, a: &Contact, b: &Contact) -> bool {
        match self {
            Self::Name => {
                a.display_name.trim() == b.display_name.trim()
                    && same(&a.given_name, &b.given_name)
                    && same(&a.family_name, &b.family_name)
                    && same(&a.name_prefix, &b.name_prefix)
                    && same(&a.name_suffix, &b.name_suffix)
            }
            Self::Organization => same(&a.organization, &b.organization),
            Self::JobTitle => same(&a.job_title, &b.job_title),
            Self::Department => same(&a.department, &b.department),
            Self::Emails => alike(&a.emails, &b.emails),
            Self::PhoneNumbers => alike(&a.phone_numbers, &b.phone_numbers),
            Self::Urls => alike(&a.urls, &b.urls),
            Self::Birthday => a.birthday == b.birthday,
            Self::Anniversary => a.anniversary == b.anniversary,
            Self::Notes => same(&a.notes, &b.notes),
            Self::Addresses => alike(&a.addresses, &b.addresses),
            Self::Members => addresses(a) == addresses(b),
        }
    }

    /// Take what `from` says here over into `to`.
    fn take(self, from: &Contact, to: &mut Contact) {
        match self {
            Self::Name => {
                to.display_name.clone_from(&from.display_name);
                to.given_name.clone_from(&from.given_name);
                to.family_name.clone_from(&from.family_name);
                to.name_prefix.clone_from(&from.name_prefix);
                to.name_suffix.clone_from(&from.name_suffix);
            }
            Self::Organization => to.organization.clone_from(&from.organization),
            Self::JobTitle => to.job_title.clone_from(&from.job_title),
            Self::Department => to.department.clone_from(&from.department),
            Self::Emails => to.emails.clone_from(&from.emails),
            Self::PhoneNumbers => to.phone_numbers.clone_from(&from.phone_numbers),
            Self::Urls => to.urls.clone_from(&from.urls),
            Self::Birthday => to.birthday = from.birthday,
            Self::Anniversary => to.anniversary = from.anniversary,
            Self::Notes => to.notes.clone_from(&from.notes),
            Self::Addresses => to.addresses.clone_from(&from.addresses),
            Self::Members => to.members.clone_from(&from.members),
        }
    }

    /// Whether they say it in the same order, too: the first address is the one
    /// Aperio writes to.
    pub(crate) fn alike(self, a: &Contact, b: &Contact) -> bool {
        let mut taken = b.clone();
        self.take(a, &mut taken);
        taken == *b
    }
}

/// `row` with what `from` says in `fields`; everything else, the id and the version
/// tag included, stays the row's.
pub(crate) fn with_contact_fields(
    row: &Contact,
    from: &Contact,
    fields: &[ContactField],
) -> Contact {
    let mut out = row.clone();
    for field in fields {
        field.take(from, &mut out);
    }
    out
}

/// What of the contact as it is `now` speaks against deleting it, for a user who saw
/// `seen`: another name, or a group where a person was. A new number makes nobody
/// else of them.
pub(crate) fn contact_against_deletion(now: &Contact, seen: &Contact) -> Vec<ContactField> {
    let mut against = Vec::new();
    if !ContactField::Name.same(now, seen) {
        against.push(ContactField::Name);
    }
    if now.members.is_some() != seen.members.is_some() {
        against.push(ContactField::Members);
    }
    against
}

/// `edit`, made from the copy `opened`, laid over the contact as its provider
/// holds it `now`: what the edit left alone is taken as it stands there, the
/// contact's id and version with it.
///
/// `None` where one of the two would be lost and only the user can say which:
/// somebody else changed the same thing to something different.
pub fn laid_over(edit: &Contact, opened: &Contact, now: &Contact) -> Option<Contact> {
    let Some(change) = Change::edit(opened.clone(), edit.clone()) else {
        return Some(now.clone());
    };
    match change.remaining(Some(now)) {
        Remaining::Send(over) => Some(*over),
        Remaining::Nothing => Some(now.clone()),
        Remaining::Ask(_) | Remaining::Gone => None,
    }
}

/// Whether the contact the user deletes is still the one they saw, `seen`, as its
/// provider holds it `now`.
pub fn still_the_one_to_delete(now: &Contact, seen: &Contact) -> bool {
    contact_against_deletion(now, seen).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ContactAddress, ContactValue, GroupMember};
    use chrono::{NaiveDate, TimeZone, Utc};

    fn value(value: &str, label: &str) -> ContactValue {
        ContactValue {
            value: value.into(),
            label: Some(label.into()),
        }
    }

    fn member(email: &str) -> GroupMember {
        GroupMember {
            name: None,
            email: email.into(),
        }
    }

    fn ada() -> Contact {
        let at = Utc.with_ymd_and_hms(2026, 8, 1, 0, 0, 0).unwrap();
        Contact {
            id: "c-1".into(),
            list_id: "book".into(),
            display_name: "Ada Lovelace".into(),
            given_name: Some("Ada".into()),
            family_name: Some("Lovelace".into()),
            name_prefix: None,
            name_suffix: None,
            organization: Some("Analytical".into()),
            emails: vec![value("ada@example.com", "home")],
            phone_numbers: vec![value("1", "home"), value("2", "work")],
            urls: Vec::new(),
            birthday: NaiveDate::from_ymd_opt(1815, 12, 10),
            anniversary: None,
            job_title: None,
            department: None,
            notes: Some("Engine".into()),
            members: None,
            has_photo: false,
            addresses: Vec::new(),
            created_at: at,
            updated_at: at,
            etag: Some("1".into()),
            pending: None,
        }
    }

    type Set = fn(&mut Contact);

    fn with(sets: &[Set]) -> Contact {
        let mut contact = ada();
        for set in sets {
            set(&mut contact);
        }
        contact
    }

    /// One change of each thing, and another of the same.
    const CHANGES: [(Set, Set); 12] = [
        (
            |c| c.given_name = Some("Augusta".into()),
            |c| c.display_name = "Countess".into(),
        ),
        (
            |c| c.organization = None,
            |c| c.organization = Some("Engine".into()),
        ),
        (
            |c| c.job_title = Some("Countess".into()),
            |c| c.job_title = Some("Analyst".into()),
        ),
        (
            |c| c.department = Some("Notes".into()),
            |c| c.department = Some("Tables".into()),
        ),
        (
            |c| c.emails = Vec::new(),
            |c| c.emails.push(value("a@example.com", "work")),
        ),
        (
            |c| c.phone_numbers = vec![value("3", "home")],
            |c| c.phone_numbers = vec![value("1", "home")],
        ),
        (
            |c| c.urls = vec![value("https://a.example", "work")],
            |c| c.urls = vec![value("https://b.example", "work")],
        ),
        (
            |c| c.birthday = None,
            |c| c.birthday = NaiveDate::from_ymd_opt(1815, 12, 11),
        ),
        (
            |c| c.anniversary = NaiveDate::from_ymd_opt(1835, 7, 8),
            |c| c.anniversary = NaiveDate::from_ymd_opt(1835, 7, 9),
        ),
        (|c| c.notes = None, |c| c.notes = Some("Numbers".into())),
        (
            |c| c.addresses = vec![ContactAddress::default()],
            |c| {
                c.addresses = vec![ContactAddress {
                    city: Some("London".into()),
                    ..ContactAddress::default()
                }]
            },
        ),
        (
            |c| c.members = Some(Vec::new()),
            |c| c.members = Some(vec![member("a@example.com")]),
        ),
    ];

    /// Yours and theirs both stay where they are of different things. Of the same
    /// thing, only where both say the same.
    #[test]
    fn a_change_goes_over_what_somebody_else_changed() {
        assert_eq!(CHANGES.len(), ContactField::ALL.len());
        let version: Set = |c| {
            c.id = "c-1|2".into();
            c.etag = Some("2".into());
            c.has_photo = true;
        };
        for (at, (mine, other)) in CHANGES.into_iter().enumerate() {
            for (their_at, (theirs, _)) in CHANGES.into_iter().enumerate() {
                let over = laid_over(&with(&[mine]), &ada(), &with(&[theirs, version]));
                let both = with(&[theirs, mine, version]);
                assert_eq!(over, Some(both), "{at} over {their_at}");
            }
            let now = with(&[other, version]);
            assert_eq!(laid_over(&with(&[mine]), &ada(), &now), None, "{at}");
            // Nothing edited here: theirs stands.
            assert_eq!(laid_over(&ada(), &ada(), &now), Some(now), "{at}");
        }
    }

    /// What a provider hands back in another shape is nobody's change.
    #[test]
    fn another_shape_of_the_same_is_no_change() {
        let opened = with(&[
            |c| c.members = Some(vec![member("a@example.com")]),
            |c| c.notes = Some("Engine\nNumbers".into()),
        ]);
        let now = Contact {
            phone_numbers: vec![value("2", "work"), value("1", "home"), value("1", "home")],
            notes: Some(" Engine\r\nNumbers\n".into()),
            job_title: Some(String::new()),
            members: Some(vec![member("A@example.com"), member("a@example.com")]),
            ..opened.clone()
        };
        let edit = Contact {
            phone_numbers: vec![value("3", "home")],
            notes: None,
            job_title: Some("Analyst".into()),
            members: Some(Vec::new()),
            ..opened.clone()
        };
        assert_eq!(laid_over(&edit, &opened, &now), Some(edit));
        // The order the user gives a list is a change.
        let edit = Contact {
            phone_numbers: vec![value("2", "work"), value("1", "home")],
            ..opened.clone()
        };
        assert_eq!(laid_over(&edit, &opened, &opened), Some(edit));
    }

    /// Somebody of another name is somebody else; a new number makes nobody else.
    #[test]
    fn a_contact_is_deleted_while_it_is_the_one_seen() {
        for (at, (theirs, _)) in CHANGES.into_iter().enumerate() {
            let other = at == 0 || at == 11;
            let goes = still_the_one_to_delete(&with(&[theirs]), &ada());
            assert_eq!(goes, !other, "{at}");
        }
        let grown = with(&[|c| c.members = Some(vec![member("a@example.com")])]);
        assert!(still_the_one_to_delete(&grown, &with(&[CHANGES[11].0])));
    }
}
