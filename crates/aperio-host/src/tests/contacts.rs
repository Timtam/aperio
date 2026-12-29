use std::sync::Arc;

use host_core::cache::SyncScope;

use super::*;

/// A local address book: a device has none before its user makes one.
pub(super) fn make_book(host: &Opened) -> String {
    id_of(
        &host
            .ask("create_contact_list", json!({ "name": "Contacts" }))
            .unwrap(),
    )
}

pub(super) fn new_contact(name: &str, birthday: Option<&str>) -> Value {
    json!({
        "display_name": name, "given_name": null, "family_name": null, "organization": null,
        "emails": ["ada@example.com"], "phone_numbers": ["+44 20 7946 0000"],
        "birthday": birthday, "notes": null, "addresses": [], "members": null, "photo": null
    })
}

pub(super) fn make_contact(host: &Opened, book: &str, contact: Value) -> Value {
    let new = json!({ "list_id": book, "contact": contact });
    host.ask("create_contact", new).unwrap()
}

#[test]
fn a_contact_is_made_found_changed_and_deleted() {
    let (_dir, host) = open_host();
    let book = make_book(&host);
    let books = host.ask("list_contact_lists", json!({})).unwrap();
    assert_eq!(row(&books, &book)["account_id"], "local");

    let mut contact = make_contact(&host, &book, new_contact("Ada Lovelace", None));
    let id = id_of(&contact);
    let found = host
        .ask("search_contacts", json!({ "query": "Lovelace" }))
        .unwrap();
    assert_eq!(row(&found, &id)["display_name"], "Ada Lovelace");

    let view = json!({ "query": "Lovelace", "language": "de" });
    let books = host.ask("found_contacts", view).unwrap();
    assert_eq!(books[0]["contacts"][0]["id"], json!(id));
    hide(&host, "contacts", &book);
    let view = json!({ "language": "de" });
    assert_eq!(host.ask("contact_books", view).unwrap(), json!([]));

    contact["display_name"] = json!("Augusta Ada King");
    host.ask("update_contact", json!({ "contact": contact }))
        .unwrap();
    let listed = || {
        host.ask("get_contacts", json!({ "list_id": book }))
            .unwrap()
    };
    assert_eq!(row(&listed(), &id)["display_name"], "Augusta Ada King");

    host.ask("delete_contact", json!({ "id": id, "list_id": book }))
        .unwrap();
    assert!(row(&listed(), &id).is_null());
}

#[test]
fn a_contact_has_the_photo_it_was_given() {
    let (_dir, host) = open_host();
    let book = make_book(&host);
    let contact = make_contact(&host, &book, new_contact("Bob", None));
    assert_eq!(contact["has_photo"], false);
    let of = json!({ "id": contact["id"], "list_id": book });
    let photo = || host.ask("get_contact_photo", of.clone()).unwrap();
    assert_eq!(photo(), Value::Null);

    // `hello`, as base64.
    let picture = json!({ "content_type": "image/png", "data": "aGVsbG8=" });
    let mut with_picture = of.clone();
    with_picture["photo"] = picture.clone();
    host.ask("set_contact_photo", with_picture).unwrap();
    assert_eq!(photo(), picture);
    host.ask("delete_contact_photo", of.clone()).unwrap();
    assert_eq!(photo(), Value::Null);
}

/// Birthdays are a calendar of their own, which nobody can change.
#[test]
fn a_birthday_is_an_event_of_its_calendar() {
    let (_dir, host) = open_host();
    let book = make_book(&host);
    make_contact(
        &host,
        &book,
        new_contact("Ada Lovelace", Some("1990-06-15")),
    );
    let calendars = host.ask("list_calendars", json!({})).unwrap();
    let mut calendars = calendars.as_array().unwrap().iter();
    let birthdays = calendars
        .find(|c| c["id"].as_str().unwrap().starts_with("aperio-birthdays:"))
        .expect("a calendar once a contact has a birthday");
    assert_eq!(birthdays["read_only"], true);

    let events = host
        .ask("get_events", covering_range(&id_of(birthdays)))
        .unwrap();
    assert_eq!(events.as_array().unwrap().len(), 1, "{events}");
    // The age too, for a reminder to say it.
    assert_eq!(events[0]["title"], "Ada Lovelace (36)");
    assert_eq!(events[0]["all_day"], true);
}

/// A contacts account whose deletes and photo writes lose their answer:
/// they may have landed.
struct LostContactWrites;

#[async_trait::async_trait]
impl cal_core::ContactsFeature for LostContactWrites {
    async fn list_contact_lists(&self) -> cal_core::Result<Vec<cal_core::ContactList>> {
        Ok(Vec::new())
    }
    async fn get_contacts(&self, _: &str) -> cal_core::Result<Vec<cal_core::Contact>> {
        Ok(Vec::new())
    }
    async fn search_contacts(&self, _: &str) -> cal_core::Result<Vec<cal_core::Contact>> {
        Ok(Vec::new())
    }
    async fn create_contact(
        &self,
        _: &str,
        _: cal_core::NewContact,
    ) -> cal_core::Result<cal_core::Contact> {
        unreachable!("nothing is created")
    }
    async fn update_contact(&self, _: cal_core::Contact) -> cal_core::Result<cal_core::Contact> {
        unreachable!("nothing is updated")
    }
    async fn delete_contact(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        Err(cal_core::Error::Network("connection reset".into()))
    }
    async fn set_contact_photo(
        &self,
        _: &cal_core::ItemRef,
        _: cal_core::ContactPhoto,
    ) -> cal_core::Result<()> {
        Err(partly_saved("photo"))
    }
    async fn delete_contact_photo(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        Err(partly_saved("photo"))
    }
}

/// A contact whose deletion lost its answer, or whose photo stands in part (the
/// old picture gone), may have changed at the provider, so its address book is
/// read again (decision 277).
#[test]
fn a_write_that_may_have_landed_has_its_address_book_read_again() {
    let (_dir, host) = open_host();
    host.registry
        .register_host_contacts("acc-x", Arc::new(LostContactWrites));
    host.registry.note_contact_list_route("AB1", "acc-x");
    let generation = || {
        host.cache
            .refresh_generation("acc-x", SyncScope::Contacts, "AB1")
    };
    let of = json!({ "id": "c-1", "list_id": "AB1" });
    let mut with_photo = of.clone();
    with_photo["photo"] = json!({ "content_type": "image/jpeg", "data": "/9j/" });
    for (call, arguments) in [
        ("delete_contact", of.clone()),
        ("set_contact_photo", with_photo),
        ("delete_contact_photo", of),
    ] {
        let before = generation();
        assert!(host.ask(call, arguments).is_err());
        assert!(generation() > before, "{call}");
    }
}
