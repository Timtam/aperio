use serde_json::json;

use super::*;
use crate::message::spoken::say;

fn contact(id: &str, name: &str, emails: &[&str]) -> Contact {
    let emails: Vec<_> = emails
        .iter()
        .map(|value| json!({ "value": value }))
        .collect();
    serde_json::from_value(json!({
        "id": id, "list_id": "book", "display_name": name, "emails": emails, "phone_numbers": [],
        "created_at": "2026-12-30T10:00:00Z", "updated_at": "2026-12-30T10:00:00Z",
    }))
    .expect("a contact")
}

fn entered(guests: &[&str], entry: &str) -> (Vec<String>, String, bool) {
    let guests = guests.iter().map(|guest| (*guest).to_owned()).collect();
    let entered = enter_guest(guests, entry, Some("mailto:Me@Example.com"));
    (entered.guests, say("de", &entered.said), entered.is_refused)
}

#[test]
fn a_guest_has_a_mail_address() {
    for good in [
        "ada@example.com",
        "Ada Lovelace <ada@example.com>",
        "kim@intern",
    ] {
        let said = format!("{good} hinzugefügt.");
        let list = vec!["bob@example.com".to_owned(), good.to_owned()];
        assert_eq!(
            entered(&["bob@example.com"], &format!("  {good} ")),
            (list, said, false)
        );
    }
    for bad in [
        "",
        "  ",
        "Ada",
        "Raum 3",
        "ada@",
        "Ada <ada>",
        "a@x.de, b@x.de",
    ] {
        let said = "Gib eine gültige E-Mail-Adresse ein.".to_owned();
        assert_eq!(entered(&[], bad), (vec![], said, true), "{bad}");
    }
}

#[test]
fn nobody_is_invited_twice() {
    let ada = "Ada Lovelace <ada@example.com>";
    for same in [
        "ADA@example.com",
        "mailto:ada@example.com",
        "A. L. <ada@example.com>",
    ] {
        let said = "Steht bereits auf der Teilnehmerliste.".to_owned();
        assert_eq!(
            entered(&[ada], same),
            (vec![ada.to_owned()], said, false),
            "{same}"
        );
    }
}

#[test]
fn the_organizer_is_no_guest() {
    for me in ["me@example.com", "Me <ME@example.com>"] {
        let said = "Das ist der Organisator. Er gehört ohnehin zum Termin.".to_owned();
        assert_eq!(entered(&["me@example.com"], me).1, said);
        assert_eq!(entered(&[], me), (vec![], said, true));
    }
    // Where nobody knows who organizes it, everybody can be one.
    let entered = enter_guest(vec![], "me@example.com", None);
    assert_eq!(entered.guests, ["me@example.com"]);
}

#[test]
fn a_contact_is_offered_with_its_address() {
    let found = [
        contact("1", "Ada", &["", " ada@example.com ", "other@example.com"]),
        contact("2", "Nobody", &[]),
        contact("3", "Bob", &["bob@example.com"]),
        contact("4", "Ada", &["ada@example.com"]),
        contact("5", "carl@example.com", &["carl@example.com"]),
    ];
    let guests = ["BOB@example.com".to_owned()];
    let offers = guest_offers(&found, &guests, "a");
    let entries: Vec<_> = offers.iter().map(|it| it.entry.as_str()).collect();
    assert_eq!(entries, ["Ada <ada@example.com>", "carl@example.com"]);
    let first: Vec<_> = offers.iter().map(|it| it.is_first_choice).collect();
    assert_eq!(first, [true, false]);
}

#[test]
fn a_whole_address_means_the_one_it_is() {
    let mut found: Vec<_> = (0..9)
        .map(|n| {
            contact(
                &n.to_string(),
                "Joakim",
                &[&format!("{n}joakim@example.com")],
            )
        })
        .collect();
    let choice = |found: &[Contact], typed: &str| {
        let offers = guest_offers(found, &[], typed);
        assert!(offers.len() <= OFFERED);
        let chosen = offers.iter().position(|it| it.is_first_choice);
        chosen.map(|at| (at, offers[at].address.clone()))
    };
    assert_eq!(choice(&found, "kim@example.com"), None);
    found.push(contact("k", "Kim", &["Kim@example.com"]));
    let kim = Some((0, "Kim@example.com".to_owned()));
    assert_eq!(choice(&found, "kim@example.com"), kim);
}
