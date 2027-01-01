use chrono::NaiveDate;

use super::*;
use crate::GroupMember;

fn value(value: &str, label: &str) -> ContactValue {
    ContactValue {
        value: value.into(),
        label: (!label.is_empty()).then(|| label.into()),
    }
}

fn contact(change: impl FnOnce(&mut Contact)) -> Contact {
    let mut contact = serde_json::from_value(serde_json::json!({
        "id": "ada", "list_id": "book", "display_name": "Ada", "given_name": null,
        "family_name": null, "organization": null, "emails": [], "phone_numbers": [],
        "birthday": null, "notes": null, "etag": null,
        "created_at": "2026-12-01T08:00:00Z", "updated_at": "2026-12-01T08:00:00Z"
    }))
    .unwrap();
    change(&mut contact);
    contact
}

fn of_person(person: Vec<ContactLimit>) -> ContactLimits {
    ContactLimits {
        person,
        ..ContactLimits::default()
    }
}

/// What is lost of `part`, where that is all there is to lose.
fn lost(contact: &Contact, limits: Vec<ContactLimit>) -> Vec<String> {
    let mut losses = left_out(contact, &of_person(limits));
    assert!(losses.len() < 2);
    losses.pop().map_or_else(Vec::new, |loss| loss.values)
}

#[test]
fn a_book_without_limits_keeps_everything() {
    let ada = contact(|it| {
        it.name_prefix = Some("Dr.".into());
        it.emails = vec![value("a@x.org", "work"); 9];
    });
    assert_eq!(left_out(&ada, &ContactLimits::default()), []);
}

#[test]
fn what_goes_beyond_the_places_is_named() {
    let ada = contact(|it| {
        it.emails = ["a@x.org", "b@x.org", " ", "c@x.org"]
            .map(|it| value(it, ""))
            .to_vec();
    });
    let two = vec![ContactLimit::at_most(ContactPart::Emails, 2)];
    assert_eq!(lost(&ada, two), ["c@x.org"]);
    let three = vec![ContactLimit::at_most(ContactPart::Emails, 3)];
    assert_eq!(lost(&ada, three), [""; 0]);
}

#[test]
fn a_place_for_a_label_is_for_that_label_only() {
    let limits = || {
        vec![
            ContactLimit::labelled(ContactPart::PhoneNumbers, &["fax"], 1),
            ContactLimit::at_most(ContactPart::PhoneNumbers, 1),
        ]
    };
    let ada = contact(|it| {
        it.phone_numbers = vec![value("1", "home"), value("2", "work"), value("3", "Fax")];
    });
    assert_eq!(lost(&ada, limits()), ["2"]);
    // A second one takes a common place, where one is free.
    let ada = contact(|it| it.phone_numbers = vec![value("1", "fax"), value("2", "fax")]);
    assert_eq!(lost(&ada, limits()), [""; 0]);
}

#[test]
fn the_website_that_is_kept_is_not_named() {
    let ada = contact(|it| it.urls = vec![value("own.org", "home"), value("firm.org", "work")]);
    let one = vec![ContactLimit::at_most(ContactPart::Urls, 1)];
    assert_eq!(lost(&ada, one), ["own.org"]);
    let kept = main_website(&ada.urls).map(|it| it.value.as_str());
    assert_eq!(kept, Some("firm.org"));
}

#[test]
fn an_address_is_named_in_one_line() {
    let ada = contact(|it| {
        it.addresses = vec![ContactAddress {
            label: Some("home".into()),
            street: Some("Main St 1\nApt 2".into()),
            city: Some("Berlin".into()),
            region: None,
            postal_code: Some("10115".into()),
            country: Some(" ".into()),
        }];
    });
    let none = vec![ContactLimit::none(ContactPart::Addresses)];
    assert_eq!(lost(&ada, none), ["Main St 1, Apt 2, 10115, Berlin"]);
}

#[test]
fn a_group_has_limits_of_its_own() {
    let member = |name: Option<&str>, email: &str| GroupMember {
        name: name.map(Into::into),
        email: email.into(),
        reference: None,
    };
    let team = contact(|it| {
        it.anniversary = NaiveDate::from_ymd_opt(2020, 5, 1);
        it.members = Some(vec![
            member(Some("Bo"), "b@x.org"),
            member(None, "c@x.org"),
            member(None, ""),
        ]);
    });
    let limits = ContactLimits {
        person: vec![ContactLimit::none(ContactPart::Anniversary)],
        group: vec![ContactLimit::none(ContactPart::Members)],
        ..ContactLimits::default()
    };
    let members = ContactLoss {
        part: ContactPart::Members,
        values: vec!["Bo".into(), "c@x.org".into()],
    };
    assert_eq!(left_out(&team, &limits), [members]);
}

/// Each has a place of its own there, and what is left over goes to whoever comes first.
#[test]
fn a_place_first_for_a_label_is_open_to_others_after_that() {
    let limits = || {
        let first = |labels: &[&str]| ContactLimit::first_for(ContactPart::PhoneNumbers, labels);
        vec![
            first(&["home", "privat"]),
            first(&["work"]),
            first(&["other"]),
        ]
    };
    let numbers = |those: &[(&str, &str)]| {
        let those = those.iter().map(|(it, label)| value(it, label)).collect();
        contact(|it| it.phone_numbers = those)
    };
    let ada = numbers(&[("1", "home"), ("2", "home"), ("3", "work"), ("4", "other")]);
    assert_eq!(lost(&ada, limits()), ["2"]);
    let ada = numbers(&[
        ("1", "privat"),
        ("2", "home"),
        ("3", "Ferienhaus"),
        ("4", ""),
    ]);
    assert_eq!(lost(&ada, limits()), ["4"]);
}

#[test]
fn a_name_made_of_its_parts_is_not_named() {
    let shown_as = |name: &str| {
        contact(|it| {
            it.display_name = name.into();
            it.name_prefix = Some("Dr.".into());
            it.given_name = Some("Ada".into());
            it.family_name = Some("King Lovelace".into());
        })
    };
    let none = || vec![ContactLimit::none(ContactPart::DisplayName)];
    for made in [
        "Ada King Lovelace",
        "King Lovelace, Ada",
        "dr. Ada King Lovelace",
    ] {
        assert_eq!(lost(&shown_as(made), none()), [""; 0], "{made}");
    }
    for own in ["Countess", "Ada", "Ada Lovelace"] {
        assert_eq!(lost(&shown_as(own), none()), [own]);
    }
    // Without parts it is the name itself that goes out.
    let bare = contact(|it| it.display_name = "Countess".into());
    assert_eq!(lost(&bare, none()), [""; 0]);
}
