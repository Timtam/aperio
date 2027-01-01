use serde_json::json;

use super::*;
use crate::message::spoken::say;

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

/// The contact Ada with these `fields`.
fn ada(fields: serde_json::Value) -> Contact {
    let mut contact = json!({
        "id": "c", "list_id": "home", "display_name": "Ada", "emails": [], "phone_numbers": [],
        "created_at": "2026-08-01T00:00:00Z", "updated_at": "2026-08-01T00:00:00Z",
    });
    let all = contact.as_object_mut().unwrap();
    all.extend(fields.as_object().unwrap().clone());
    serde_json::from_value(contact).unwrap()
}

fn on(contact: &Contact) -> ContactForm {
    contact_form(ContactFormOn::Contact {
        contact: contact.clone(),
    })
}

fn new() -> ContactForm {
    contact_form(ContactFormOn::New {
        list_id: "home".into(),
    })
}

fn named(form: ContactForm, part: NamePart, to: &str) -> ContactForm {
    form.with(ContactFormChange::Name {
        part,
        to: to.into(),
    })
}

fn refused(form: &ContactForm, contact: Option<&Contact>) -> Option<String> {
    form.refused(contact).map(|why| say("de", &why))
}

#[test]
fn a_contact_nobody_changed_is_saved_as_it_is() {
    let contact = ada(json!({
        "given_name": "Ada", "family_name": "King", "name_prefix": "Lady", "notes": "Turin",
        "emails": [{ "value": "ada@example.org", "label": "Ferienhaus" }],
        "phone_numbers": ["123"], "birthday": "1815-12-10", "anniversary": "1835-07-08",
        "addresses": [{ "label": "home", "city": "London" }], "etag": "7", "has_photo": true,
    }));
    let form = on(&contact);
    assert_eq!(form.emails[0].label, "Ferienhaus");
    assert_eq!(form.phone_numbers[0].label, "");
    assert_eq!(form.refused(Some(&contact)), None);
    assert_eq!(form.over(&contact), contact);
}

#[test]
fn a_new_one_has_what_was_typed() {
    let form = ContactForm {
        display_name: " Emmy ".into(),
        organization: "  ".into(),
        birthday: Some(date("1882-03-23")),
        ..new()
    };
    let photo = ContactPhoto {
        content_type: "image/png".into(),
        data: vec![1],
    };
    let made = form.as_new(None, Some(photo.clone()));
    assert_eq!(made.display_name, "Emmy");
    assert_eq!(made.organization, None);
    assert_eq!(made.birthday, Some(date("1882-03-23")));
    assert_eq!(made.photo, Some(photo));
}

/// "Prof. Dr. Max Mustermann jun." is made as you type, until you write a name of your own.
#[test]
fn the_name_shown_follows_its_parts() {
    let form = named(new(), NamePart::Organization, "Example GmbH");
    assert_eq!(form.display_name, "Example GmbH");
    let form = named(form, NamePart::FamilyName, " Mustermann ");
    assert_eq!(form.display_name, "Mustermann");
    let form = named(form, NamePart::NamePrefix, "Prof. Dr.");
    let form = named(form, NamePart::GivenName, "Max");
    let form = named(form, NamePart::NameSuffix, "jun.");
    assert_eq!(form.display_name, "Prof. Dr. Max Mustermann jun.");

    let own = ContactForm {
        display_name: "Maxi".into(),
        ..form
    };
    let own = named(own, NamePart::GivenName, "Moritz");
    assert_eq!(own.display_name, "Maxi");
    let emptied = ContactForm {
        display_name: " ".into(),
        ..own
    };
    let form = named(emptied, NamePart::NamePrefix, "");
    assert_eq!(form.display_name, "Moritz Mustermann jun.");

    let group = ContactForm {
        is_group: true,
        ..new()
    };
    let group = named(group, NamePart::Organization, "Example GmbH");
    assert_eq!(group.display_name, "");
}

#[test]
fn a_row_nobody_filled_is_dropped() {
    let rows = [
        ContactRows::Emails,
        ContactRows::PhoneNumbers,
        ContactRows::Urls,
        ContactRows::Addresses,
    ];
    let rows = rows.map(|of| ContactFormChange::Another { of });
    let mut form = rows.into_iter().fold(new(), ContactForm::with);
    let labels = [&form.emails, &form.phone_numbers, &form.urls].map(|rows| &*rows[0].label);
    assert_eq!(labels, ["home", "mobile", "home"]);
    assert_eq!(form.addresses[0].label, "home");
    let empty = form.as_new(None, None);
    assert!(empty.emails.is_empty() && empty.phone_numbers.is_empty() && empty.urls.is_empty());
    assert!(empty.addresses.is_empty(), "a label alone is no address");

    form.phone_numbers[0].value = " 123 ".into();
    form.addresses[0].city = "Rom".into();
    let made = form.as_new(None, None);
    let phone = ContactValue {
        value: "123".into(),
        label: Some("mobile".into()),
    };
    assert_eq!(made.phone_numbers, [phone]);
    assert_eq!(made.addresses[0].city.as_deref(), Some("Rom"));
    assert_eq!(made.addresses[0].label.as_deref(), Some("home"));
}

/// The team: one with a name, one without, and one whose provider has no mail address.
fn team() -> Contact {
    ada(json!({
        "display_name": "Team", "job_title": "kept", "organization": "Example",
        "members": [
            { "name": "Ada", "email": "ada@example.org" },
            { "name": null, "email": "emmy@example.org" },
            { "name": "Grace", "email": "/o=Example/cn=grace" },
        ],
    }))
}

#[test]
fn a_group_has_a_member_on_each_line() {
    let team = team();
    let form = on(&team);
    let lines = "Ada <ada@example.org>\nemmy@example.org\nGrace </o=Example/cn=grace>";
    assert_eq!(form.members, lines);
    assert_eq!(form.over(&team), team, "also what a group does not show");

    let more = ContactForm {
        members: format!("{lines}\n\n Hedy <hedy@example.org> "),
        ..form.clone()
    };
    let members = more.over(&team).members.unwrap();
    assert_eq!(members[..3], team.members.clone().unwrap());
    let hedy = GroupMember {
        name: Some("Hedy".into()),
        email: "hedy@example.org".into(),
        reference: None,
    };
    assert_eq!(members[3..], [hedy]);

    let lacks = ContactForm {
        members: "ada@example.org\nLise".into(),
        ..form
    };
    let why = "„Lise“ ist kein Mitglied: Es fehlt eine gültige E-Mail-Adresse.";
    assert_eq!(refused(&lacks, Some(&team)).as_deref(), Some(why));
    let person = ContactForm {
        is_group: false,
        ..lacks
    };
    assert_eq!(refused(&person, Some(&team)), None, "nobody sees the lines");
}

/// Its provider knows more of them than an address, and some have none.
#[test]
fn a_member_stays_the_one_its_provider_knows() {
    let team = ada(json!({
        "display_name": "Team",
        "members": [
            { "name": "Ada", "email": "home@example.org", "reference": "1" },
            { "name": null, "email": "", "reference": "2" },
            { "name": " Grace\n Hopper ", "email": "", "reference": "3" },
            { "name": "Ada", "email": "home@example.org", "reference": "4" },
            { "name": "Emmy", "email": "home@example.org", "reference": "5" },
        ],
    }));
    let form = on(&team);
    let ada = "Ada <home@example.org>";
    let lines = [ada, "Grace Hopper", ada, "Emmy <home@example.org>"];
    assert_eq!(form.members.lines().collect::<Vec<_>>(), lines);

    let left = |lines: &[&str]| {
        let form = ContactForm {
            members: lines.join("\n"),
            ..form.clone()
        };
        assert_eq!(refused(&form, Some(&team)), None);
        let members = form.over(&team).members.unwrap();
        let names = members
            .iter()
            .map(|it| it.reference.clone().unwrap_or_default());
        names.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(left(&lines), "1 3 4 5 2", "who is on no line stays");
    assert_eq!(left(&lines[..2]), "1 3 2");
    assert_eq!(left(&["Grace Hopper", ada]), "3 1 2");
    assert_eq!(left(&[]), "2");

    let copy = NewContact::copy_of(&team, None).members.unwrap();
    assert_eq!(copy.len(), 5);
    assert!(copy.iter().all(|it| it.reference.is_none()));
}

#[test]
fn a_person_that_becomes_a_group_keeps_nothing_of_one() {
    let contact = ada(json!({ "given_name": "Ada", "phone_numbers": ["123"], "notes": "n" }));
    let group = ContactForm {
        is_group: true,
        members: "emmy@example.org".into(),
        ..on(&contact)
    };
    let edited = group.over(&contact);
    assert_eq!(edited.given_name, None);
    assert!(edited.phone_numbers.is_empty());
    assert_eq!(edited.notes.as_deref(), Some("n"));
    assert_eq!(edited.members.unwrap().len(), 1);
    let back = on(&team());
    let person = ContactForm {
        is_group: false,
        ..back
    };
    assert_eq!(person.over(&team()).members, None);
}

#[test]
fn it_needs_a_name_and_a_book() {
    let why = refused(&new(), None);
    assert_eq!(why.as_deref(), Some("Bitte gib einen Anzeigenamen ein."));
    let nowhere = ContactForm {
        display_name: "Ada".into(),
        ..ContactForm::default()
    };
    let why = refused(&nowhere, None);
    assert_eq!(why.as_deref(), Some("Bitte wähle ein Kontaktbuch."));
}

#[test]
fn a_picture_nobody_takes_is_refused_when_it_is_chosen() {
    let refused = |of, bytes| photo_refused(of, bytes).map(|why| say("de", &why));
    assert_eq!(refused("image/png", MOST_PHOTO_BYTES), None);
    let big = refused("image/jpeg", MOST_PHOTO_BYTES + 1);
    assert_eq!(big.as_deref(), Some("Bild ist größer als 5 MB."));
    let heic = refused("image/heic", 1);
    let why = "Bitte wähle ein JPEG-, PNG- oder GIF-Bild.";
    assert_eq!(heic.as_deref(), Some(why));
}

/// Closing the editor then asks.
#[test]
fn something_is_lost_with_what_was_typed_alone() {
    let opened = on(&ada(json!({ "emails": ["ada@example.org"] })));
    assert!(!opened.is_changed(&opened));
    let mut form = opened.clone();
    for of in [ContactRows::Emails, ContactRows::Addresses] {
        form = form.with(ContactFormChange::Another { of });
    }
    assert!(!form.is_changed(&opened), "rows nobody filled in");
    form.addresses[0].city = "London".into();
    assert!(form.is_changed(&opened));
    assert!(named(opened.clone(), NamePart::GivenName, "Augusta").is_changed(&opened));
}
