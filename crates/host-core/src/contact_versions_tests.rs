//! Saves and deletions of contacts against a server that keeps versions, as
//! CardDAV, Google and Exchange do.

use std::sync::Mutex;

use async_trait::async_trait;
use cal_core::{ChangeSet, ContactList, NewContact};

use super::*;
use crate::write_fixture::Store;

const ACC: &str = "acc-x";
const BOOK: &str = "book-a";

/// A server that writes only over the version it holds. Its ids carry it, as
/// Exchange's do.
#[derive(Default)]
struct Server {
    rows: Mutex<Vec<Contact>>,
    /// What it was asked, in order: each write with the version it named.
    asked: Mutex<Vec<String>>,
    /// Somebody changes the contact anew before each of this many writes.
    busy_hands: Mutex<u32>,
    /// Its own version is no answer to it.
    weak: bool,
    /// Its book cannot be read.
    unread: bool,
    /// Its book can, but for the contact.
    untold: bool,
}

fn at_version(contact: Contact, version: &str) -> Contact {
    Contact {
        id: format!("c-1|{version}"),
        etag: Some(version.into()),
        ..contact
    }
}

/// The contact as opened: Ada, version 1.
fn opened() -> Contact {
    let contact = serde_json::json!({
        "id": "", "list_id": BOOK, "display_name": "Ada", "given_name": null,
        "family_name": null, "organization": null, "emails": [], "phone_numbers": [],
        "birthday": null, "notes": null,
        "created_at": "2026-08-01T00:00:00Z", "updated_at": "2026-08-01T00:00:00Z",
        "etag": null
    });
    at_version(serde_json::from_value(contact).unwrap(), "1")
}

impl Server {
    /// One that holds `contact`.
    fn holding(contact: Contact) -> Self {
        Self {
            rows: Mutex::new(vec![contact]),
            ..Self::default()
        }
    }

    fn row(&self) -> Option<Contact> {
        self.rows.lock().unwrap().first().cloned()
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    /// Whether a write under `version` goes, and the version it then has.
    fn admits(&self, what: &str, version: Option<&String>) -> cal_core::Result<String> {
        let named = version.map_or("any", String::as_str);
        self.asked.lock().unwrap().push(format!("{what} {named}"));
        let mut rows = self.rows.lock().unwrap();
        let Some(row) = rows.first_mut() else {
            return Err(match self.weak {
                true => Error::Conflict("another version".into()),
                false => Error::NotFound("not here".into()),
            });
        };
        let mut hands = self.busy_hands.lock().unwrap();
        if *hands > 0 {
            *hands -= 1;
            row.notes = Some(format!("by hand {hands}"));
            let next = format!("{}+", row.etag.as_deref().unwrap());
            *row = at_version(row.clone(), &next);
        }
        if version.is_some() && (self.weak || version != row.etag.as_ref()) {
            return Err(Error::Conflict("changed".into()));
        }
        Ok(format!("{}+", row.etag.as_deref().unwrap()))
    }
}

#[async_trait]
impl ContactsFeature for Server {
    async fn list_contact_lists(&self) -> cal_core::Result<Vec<ContactList>> {
        Ok(Vec::new())
    }
    async fn get_contacts(&self, book: &str) -> cal_core::Result<Vec<Contact>> {
        self.asked.lock().unwrap().push(format!("read {book}"));
        if self.unread {
            return Err(Error::Network("no answer".into()));
        }
        Ok(self.rows.lock().unwrap().clone())
    }
    async fn get_contacts_delta(
        &self,
        book: &str,
        _: Option<&str>,
    ) -> cal_core::Result<ChangeSet<Contact>> {
        if !self.untold {
            return Err(Error::Unsupported("no delta".into()));
        }
        self.asked.lock().unwrap().push(format!("read {book}"));
        Ok(ChangeSet {
            unfetched: vec!["c-1".into()],
            full_resync: true,
            ..ChangeSet::default()
        })
    }
    async fn search_contacts(&self, _: &str) -> cal_core::Result<Vec<Contact>> {
        Ok(Vec::new())
    }
    async fn create_contact(&self, _: &str, _: NewContact) -> cal_core::Result<Contact> {
        unreachable!("nothing is created here")
    }
    async fn update_contact(&self, contact: Contact) -> cal_core::Result<Contact> {
        let version = self.admits("save", contact.etag.as_ref())?;
        let saved = at_version(contact, &version);
        *self.rows.lock().unwrap() = vec![saved.clone()];
        Ok(saved)
    }
    async fn delete_contact(&self, contact: &ItemRef) -> cal_core::Result<()> {
        self.admits("delete", contact.version.as_ref())?;
        self.rows.lock().unwrap().clear();
        Ok(())
    }
}

/// An edit of the contact as opened: a new job.
fn edit() -> Contact {
    Contact {
        job_title: Some("Analyst".into()),
        ..opened()
    }
}

/// What somebody else made of it: another note, and version 2.
fn noted() -> Contact {
    let contact = Contact {
        notes: Some("theirs".into()),
        ..opened()
    };
    at_version(contact, "2")
}

async fn save_over(server: &Server, before: Option<Contact>) -> cal_core::Result<Contact> {
    let store = Store::new();
    save(server, &store.cache, ACC, edit(), before).await
}

#[tokio::test]
async fn an_edit_of_the_version_held_goes_as_it_is() {
    let server = Server::holding(opened());
    let saved = save_over(&server, Some(opened())).await.unwrap();
    assert_eq!(saved, at_version(edit(), "1+"));
    assert_eq!(server.asked(), ["save 1"]);
}

/// What somebody else changed stays beside the edit. The copy it was made from is
/// the one the editor opened, or the one the cache holds under that version.
#[tokio::test]
async fn an_edit_goes_over_what_somebody_else_changed() {
    for cached in [false, true] {
        let server = Server::holding(noted());
        let store = Store::new();
        store.contact_account(
            ACC,
            "server",
            std::sync::Arc::new(Server::default()),
            &[BOOK],
        );
        let rows = [if cached { opened() } else { noted() }];
        store.cache.replace_list_contacts(ACC, BOOK, &rows).unwrap();
        let before = (!cached).then(opened);
        let saved = save(&server, &store.cache, ACC, edit(), before).await;
        let saved = saved.unwrap();
        assert_eq!(
            (saved.job_title.as_deref(), saved.notes.as_deref()),
            (Some("Analyst"), Some("theirs"))
        );
        assert_eq!(server.row(), Some(saved));
        assert_eq!(server.asked(), ["save 1", "read book-a", "save 2"]);
    }
}

/// Where both changed the same thing, where nothing says what the edit was made
/// from, and where the book cannot be read, nothing is written.
#[tokio::test]
async fn an_edit_that_would_lose_something_is_refused() {
    let same = |job: &str| Contact {
        job_title: Some(job.into()),
        ..noted()
    };
    let server = Server::holding(same("Countess"));
    let refused = save_over(&server, Some(opened())).await;
    assert!(matches!(refused, Err(Error::Conflict(_))), "{refused:?}");
    assert_eq!(server.row(), Some(same("Countess")));

    for before in [None, Some(noted())] {
        let server = Server::holding(noted());
        let refused = save_over(&server, before).await;
        assert!(matches!(refused, Err(Error::Conflict(_))), "{refused:?}");
        assert_eq!(server.asked(), ["save 1"]);
    }

    let server = Server {
        unread: true,
        ..Server::holding(noted())
    };
    let refused = save_over(&server, Some(opened())).await;
    assert!(matches!(refused, Err(Error::Conflict(_))), "{refused:?}");
    assert_eq!(server.asked(), ["save 1", "read book-a"]);

    let server = Server::default();
    let gone = save_over(&server, Some(opened())).await;
    assert!(matches!(gone, Err(Error::NotFound(_))), "{gone:?}");
}

/// A contact that is there and does not read is not gone: the edit is refused, and a deletion
/// does not count as done.
#[tokio::test]
async fn a_contact_that_was_not_told_is_not_gone() {
    let server = Server {
        untold: true,
        ..Server::holding(noted())
    };
    let refused = save_over(&server, Some(opened())).await;
    assert!(matches!(refused, Err(Error::Conflict(_))), "{refused:?}");
    assert_eq!(server.asked(), ["save 1", "read book-a"]);
    let refused = delete_seen(&server, BOOK, &opened(), |_, _| true).await;
    assert!(matches!(refused, Err(Error::Conflict(_))), "{refused:?}");
    assert!(server.row().is_some());
}

/// Changed again and again, it is tried three times. A server that turns away the
/// version it names itself is asked without one.
#[tokio::test]
async fn an_edit_is_tried_a_few_times() {
    for (hands, lands) in [(2, true), (3, false)] {
        let server = Server {
            busy_hands: Mutex::new(hands),
            ..Server::holding(opened())
        };
        let saved = save_over(&server, Some(opened())).await;
        assert_eq!(saved.is_ok(), lands, "{hands}: {saved:?}");
        let writes = server
            .asked()
            .iter()
            .filter(|a| a.starts_with("save"))
            .count();
        assert_eq!(writes, 3);
    }
    let server = Server {
        weak: true,
        ..Server::holding(opened())
    };
    save_over(&server, Some(opened())).await.unwrap();
    let asked = server.asked();
    assert_eq!(asked, ["save 1", "read book-a", "save any"]);
}

/// A deletion goes on while the contact is the one the cache shows.
#[tokio::test]
async fn a_deletion_takes_the_contact_the_user_saw() {
    let renamed = Contact {
        display_name: "Grace".into(),
        ..noted()
    };
    let read = ["delete 1", "read book-a"];
    let rows: [(Contact, bool, bool, Vec<&str>); 5] = [
        (opened(), false, true, vec!["delete 1"]),
        (noted(), false, true, [&read[..], &["delete 2"]].concat()),
        (renamed, false, false, read.to_vec()),
        (opened(), true, true, [&read[..], &["delete any"]].concat()),
        (
            noted(),
            true,
            true,
            [&read[..], &["delete 2", "read book-a", "delete any"]].concat(),
        ),
    ];
    for (held, weak, goes, asked) in rows {
        let server = Server {
            weak,
            ..Server::holding(held.clone())
        };
        let store = Store::new();
        store.contact_account(
            ACC,
            "server",
            std::sync::Arc::new(Server::default()),
            &[BOOK],
        );
        let shown = [opened()];
        store
            .cache
            .replace_list_contacts(ACC, BOOK, &shown)
            .unwrap();
        let deleted = delete(&server, &store.cache, ACC, BOOK, &opened().id).await;
        assert_eq!(server.asked(), asked);
        assert_eq!(server.row().is_none(), goes);
        match deleted {
            Ok(()) => assert!(goes),
            Err(err) => assert!(!goes && matches!(err, Error::Conflict(_)), "{err:?}"),
        }
    }
    // Gone already, though the server says no more than that the version is another.
    let server = Server {
        weak: true,
        ..Server::default()
    };
    let (store, id) = (Store::new(), opened().id);
    let adapter = std::sync::Arc::new(Server::default());
    store.contact_account(ACC, "server", adapter, &[BOOK]);
    let shown = [opened()];
    let kept = store.cache.replace_list_contacts(ACC, BOOK, &shown);
    kept.unwrap();
    delete(&server, &store.cache, ACC, BOOK, &id).await.unwrap();
    assert_eq!(server.asked(), read);

    // One the cache does not know is deleted as it stands.
    let server = Server::holding(noted());
    let store = Store::new();
    let id = opened().id;
    delete(&server, &store.cache, ACC, BOOK, &id).await.unwrap();
    assert_eq!(server.asked(), ["delete any"]);
}
