//! What of a contact a change touches, and an edit of one laid over the copy its
//! provider holds now, as [`crate::event_diff`] and [`crate::task_diff`] do for an
//! event and a task.
//!
//! An editor sends the whole contact. Where somebody else changed it since it
//! was opened, writing that whole would take their change back, though the user
//! never touched it.

use serde::Serialize;

use crate::change::{Change, Remaining};
use crate::signatures::same_text;
use crate::{Contact, GroupMember};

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
    alike_by(a, b, T::eq)
}

/// [`alike`], where `same` says which are the same.
fn alike_by<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> bool {
    let has = |list: &[T], one: &T| list.iter().any(|other| same(other, one));
    a.iter().all(|one| has(b, one)) && b.iter().all(|one| has(a, one))
}

/// The parts of its name, without the one shown.
fn name_parts(contact: &Contact) -> [&Option<String>; 4] {
    [
        &contact.given_name,
        &contact.family_name,
        &contact.name_prefix,
        &contact.name_suffix,
    ]
}

fn has_name_parts(contact: &Contact) -> bool {
    name_parts(contact)
        .into_iter()
        .any(|part| !same(part, &None))
}

/// Whether `row` is called as `created`, which was to be created. A provider makes the name
/// shown from the parts, or the parts from the name shown.
pub(crate) fn is_called_as(row: &Contact, created: &Contact) -> bool {
    let shown = |contact: &Contact| Some(contact.display_name.clone());
    let parts = || {
        let pairs = name_parts(row).into_iter().zip(name_parts(created));
        has_name_parts(created) && pairs.into_iter().all(|(row, created)| same(row, created))
    };
    same(&shown(row), &shown(created)) || parts()
}

/// Whether `row` may be `created`, which is called so ([`is_called_as`]): a provider keeps
/// none of some things, and nothing else says something else. A group is no person.
pub(crate) fn may_be(row: &Contact, created: &Contact) -> bool {
    let says_nothing_else = |field: ContactField| {
        let named = field == ContactField::Name && is_called_as(row, created);
        named || field.same(row, created) || field.is_blank(row)
    };
    row.members.is_some() == created.members.is_some()
        && ContactField::ALL.into_iter().all(says_nothing_else)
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
                let mut parts = name_parts(a).into_iter().zip(name_parts(b));
                a.display_name.trim() == b.display_name.trim() && parts.all(|(a, b)| same(a, b))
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
            Self::Members => match (&a.members, &b.members) {
                (Some(a), Some(b)) => alike_by(a, b, GroupMember::is_same_as),
                (a, b) => a.is_some() == b.is_some(),
            },
        }
    }

    /// Whether a contact says nothing here: it stands as one of which only the name was
    /// ever told.
    pub(crate) fn is_blank(self, contact: &Contact) -> bool {
        match self {
            Self::Name => contact.display_name.trim().is_empty() && !has_name_parts(contact),
            Self::Organization => same(&contact.organization, &None),
            Self::JobTitle => same(&contact.job_title, &None),
            Self::Department => same(&contact.department, &None),
            Self::Emails => contact.emails.is_empty(),
            Self::PhoneNumbers => contact.phone_numbers.is_empty(),
            Self::Urls => contact.urls.is_empty(),
            Self::Birthday => contact.birthday.is_none(),
            Self::Anniversary => contact.anniversary.is_none(),
            Self::Notes => same(&contact.notes, &None),
            Self::Addresses => contact.addresses.is_empty(),
            Self::Members => contact.members.as_ref().is_none_or(Vec::is_empty),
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

/// `edit`, made from the row `listed` of a listing of its book, with what only the contact
/// read by itself, `whole`, tells. Where you changed something of which the listing told only
/// a part, yours stands beside what it left out.
pub fn with_untold(edit: Contact, listed: &Contact, whole: &Contact) -> Contact {
    let mut out = Contact {
        has_photo: whole.has_photo,
        ..edit
    };
    let untold = |field: &ContactField| !field.alike(listed, whole);
    for field in ContactField::ALL.into_iter().filter(untold) {
        if field.alike(&out, listed) {
            field.take(whole, &mut out);
            continue;
        }
        let part = |yours: &mut Option<String>, listed: &Option<String>, whole: &Option<String>| {
            if same(yours, listed) {
                yours.clone_from(whole);
            }
        };
        match field {
            ContactField::Name => {
                part(&mut out.given_name, &listed.given_name, &whole.given_name);
                part(
                    &mut out.family_name,
                    &listed.family_name,
                    &whole.family_name,
                );
                part(
                    &mut out.name_prefix,
                    &listed.name_prefix,
                    &whole.name_prefix,
                );
                part(
                    &mut out.name_suffix,
                    &listed.name_suffix,
                    &whole.name_suffix,
                );
            }
            ContactField::Notes if same(&listed.notes, &None) => {
                let both = [whole.notes.as_deref(), out.notes.as_deref()];
                out.notes = Some(both.into_iter().flatten().collect::<Vec<_>>().join("\n"));
            }
            ContactField::Emails => {
                beside(
                    &mut out.emails,
                    &listed.emails,
                    &whole.emails,
                    PartialEq::eq,
                );
            }
            ContactField::PhoneNumbers => {
                let (listed, whole) = (&listed.phone_numbers, &whole.phone_numbers);
                beside(&mut out.phone_numbers, listed, whole, PartialEq::eq);
            }
            ContactField::Urls => {
                beside(&mut out.urls, &listed.urls, &whole.urls, PartialEq::eq);
            }
            ContactField::Addresses => {
                let (listed, whole) = (&listed.addresses, &whole.addresses);
                beside(&mut out.addresses, listed, whole, PartialEq::eq);
            }
            ContactField::Members => {
                let listed = listed.members.as_deref().unwrap_or_default();
                let whole = whole.members.as_deref().unwrap_or_default();
                let yours = out.members.get_or_insert_with(Vec::new);
                beside(yours, listed, whole, GroupMember::is_same_as);
            }
            _ => {}
        }
    }
    out
}

/// Put what `listed` leaves out of `whole` after `yours`. `same` says which are the same.
fn beside<T: Clone>(yours: &mut Vec<T>, listed: &[T], whole: &[T], same: impl Fn(&T, &T) -> bool) {
    let has = |list: &[T], one: &T| list.iter().any(|other| same(other, one));
    let untold = whole.iter().filter(|it| !has(listed, it));
    let more: Vec<T> = untold.filter(|it| !has(yours, it)).cloned().collect();
    yours.extend(more);
}

/// Whether the contact the user deletes is still the one they saw, `seen`, as its
/// provider holds it `now`.
pub fn still_the_one_to_delete(now: &Contact, seen: &Contact) -> bool {
    contact_against_deletion(now, seen).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::Found;
    use crate::{ContactAddress, ContactValue};
    use chrono::{NaiveDate, TimeZone, Utc};

    fn value(value: &str, label: &str) -> ContactValue {
        ContactValue {
            value: value.into(),
            label: Some(label.into()),
        }
    }

    fn member(email: &str) -> GroupMember {
        GroupMember {
            email: email.into(),
            ..GroupMember::default()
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
            was: None,
            original_left_in: None,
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

    /// What only the contact read by itself tells is nobody's change: it goes along, also
    /// beside what you changed there.
    #[test]
    fn what_a_listing_leaves_out_goes_beside_your_edit() {
        let home = |street: &str| ContactAddress {
            street: Some(street.into()),
            ..ContactAddress::default()
        };
        let listed = Contact {
            notes: None,
            ..ada()
        };
        let whole = Contact {
            name_prefix: Some("Dr.".into()),
            addresses: vec![home("St James Square")],
            notes: Some("Met in Turin".into()),
            has_photo: true,
            ..listed.clone()
        };
        assert_eq!(with_untold(listed.clone(), &listed, &whole), whole);
        let edit = Contact {
            family_name: Some("King".into()),
            addresses: vec![home("Ockham Park")],
            notes: Some("Likes horses".into()),
            organization: Some("Royal Society".into()),
            ..listed.clone()
        };
        let expected = Contact {
            name_prefix: Some("Dr.".into()),
            addresses: vec![home("Ockham Park"), home("St James Square")],
            notes: Some("Met in Turin\nLikes horses".into()),
            has_photo: true,
            ..edit.clone()
        };
        assert_eq!(with_untold(edit, &listed, &whole), expected);

        let mary = GroupMember {
            name: Some("Mary".into()),
            ..member("")
        };
        let group = |members: &[GroupMember]| Contact {
            members: Some(members.to_vec()),
            ..ada()
        };
        let listed = group(&[member("ada@example.com")]);
        let whole = group(&[member("ada@example.com"), mary.clone()]);
        let edit = group(&[member("grace@example.com")]);
        let over = with_untold(edit, &listed, &whole);
        assert_eq!(over.members, Some(vec![member("grace@example.com"), mary]));
    }

    /// Two may share an address, and a new address makes nobody else of a member.
    #[test]
    fn a_member_is_whom_the_provider_names() {
        let named = |name: &str, email: &str, reference: &str| GroupMember {
            name: Some(name.into()),
            email: email.into(),
            reference: (!reference.is_empty()).then(|| reference.into()),
        };
        let same = |a: &[GroupMember], b: &[GroupMember]| {
            let group = |members: &[GroupMember]| Contact {
                members: Some(members.to_vec()),
                ..ada()
            };
            let same = ContactField::Members.same(&group(a), &group(b));
            assert_eq!(same, ContactField::Members.same(&group(b), &group(a)));
            same
        };
        let (bo, cy) = (named("Bo", "x@x.org", "1"), named("Cy", "x@x.org", "2"));
        assert!(same(&[bo.clone(), cy.clone()], &[cy.clone(), bo.clone()]));
        assert!(!same(&[bo.clone(), cy.clone()], std::slice::from_ref(&bo)));
        assert!(same(
            std::slice::from_ref(&bo),
            &[named("Bo B", "bo@x.org", "1")]
        ));
        // Whoever was typed is known by the address.
        assert!(same(std::slice::from_ref(&bo), &[named("", "X@x.org", "")]));
        assert!(!same(&[bo], &[named("Bo", "", "")]));
        let (dee, eve) = (named("Dee", "", "3"), named("Eve", "", ""));
        assert!(same(std::slice::from_ref(&dee), &[named("Dee", "", "")]));
        assert!(!same(&[dee], &[eve]));
        assert!(!ContactField::Members.same(&ada(), &with(&[|c| c.members = Some(Vec::new())])));
    }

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

    /// A provider makes the name shown from the parts, or keeps only that.
    #[test]
    fn a_new_contact_is_looked_for_by_either_of_its_names() {
        let new = Change::new_item(ada());
        let shown_only: Set = |c| (c.given_name, c.family_name) = (None, None);
        let parts_only: Set = |c| c.display_name = "Lovelace, Ada".into();
        let other: Set = |c| c.family_name = Some("Byron".into());
        assert!(new.is_called_as(&with(&[shown_only])));
        assert!(new.is_called_as(&with(&[parts_only])));
        assert!(!new.is_called_as(&with(&[parts_only, other])));
        // Nobody has all of no name.
        let nameless = Change::new_item(with(&[shown_only]));
        assert!(!nameless.is_called_as(&with(&[shown_only, parts_only])));
    }

    /// The one that says the same, or says nothing of some of it, is it. One that says
    /// something else may be somebody else's.
    #[test]
    fn a_new_contact_is_found_by_what_it_says() {
        let new = Change::new_item(ada());
        let version: Set = |c| {
            c.id = "c-9".into();
            c.has_photo = true;
        };
        for (at, (theirs, _)) in CHANGES.into_iter().enumerate() {
            let row = with(&[theirs, version]);
            // Another given name, but called the same; no organization, address, birthday
            // or notes, which some providers keep none of.
            let is_it = [0, 1, 4, 7, 9].contains(&at);
            let found = if is_it { Found::Is(&row) } else { Found::Maybe };
            assert_eq!(new.found([&row]), found, "{at}");
        }
        let group = Change::new_item(with(&[|c| c.members = Some(Vec::new())]));
        assert_eq!(group.found([&ada()]), Found::Maybe, "a person is no group");
    }

    /// Who is in a group goes out in requests of its own at some providers. What else is
    /// missing in the provider's own answer, it keeps none of.
    #[test]
    fn a_new_group_still_lacks_its_members() {
        let group = with(&[CHANGES[11].1]);
        let new = Change::new_item(group.clone());
        assert_eq!(new.left_of_new(&group, true), None);
        let empty = with(&[CHANGES[11].0, |c| c.notes = None]);
        let left = new.left_of_new(&empty, true).unwrap();
        assert_eq!(left.fields, [ContactField::Members]);
        let left = new.left_of_new(&empty, false).unwrap();
        assert_eq!(left.fields, [ContactField::Notes, ContactField::Members]);
        // An empty group has nobody to add.
        let new = Change::new_item(with(&[CHANGES[11].0]));
        assert_eq!(new.left_of_new(&ada(), true), None);
    }

    #[test]
    fn a_search_reads_names_organization_and_addresses() {
        for needle in ["lovelace", "ada", "analytic", "ada@"] {
            assert!(ada().matches(needle), "{needle}");
        }
        for needle in ["engine", "byron", "home"] {
            assert!(!ada().matches(needle), "{needle}");
        }
    }
}
