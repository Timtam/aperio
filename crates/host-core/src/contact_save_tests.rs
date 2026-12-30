//! The one write path of contacts, against the real local store and cache, with
//! a recording provider and a recording notice.

use std::sync::Mutex;

use async_trait::async_trait;
use cal_core::{ContactList, Error};

use super::*;
use crate::cache::{CacheRefreshStatus, CacheUpdatedPayload};
use crate::write_fixture::Store;

const ACC: &str = "acc-x";

/// A provider that says what it was asked. Where it is `lost`, every write breaks
/// off, so that nobody knows whether it landed.
#[derive(Default)]
struct Provider {
    asked: Mutex<Vec<String>>,
    lost: bool,
}

impl Provider {
    fn wrote(&self, asked: String) -> cal_core::Result<()> {
        self.asked.lock().unwrap().push(asked);
        match self.lost {
            true => Err(Error::Network("connection reset".into())),
            false => Ok(()),
        }
    }
}

#[async_trait]
impl ContactsFeature for Provider {
    async fn list_contact_lists(&self) -> cal_core::Result<Vec<ContactList>> {
        Ok(Vec::new())
    }
    async fn get_contacts(&self, book: &str) -> cal_core::Result<Vec<Contact>> {
        self.asked.lock().unwrap().push(format!("read {book}"));
        Ok(vec![contact("c-1", book)])
    }
    async fn search_contacts(&self, _: &str) -> cal_core::Result<Vec<Contact>> {
        Ok(Vec::new())
    }
    async fn create_contact(&self, book: &str, new: NewContact) -> cal_core::Result<Contact> {
        self.wrote(format!("create {} in {book}", new.display_name))?;
        Ok(contact("c-1", book))
    }
    async fn update_contact(&self, contact: Contact) -> cal_core::Result<Contact> {
        self.wrote(format!("update {}", contact.id))?;
        Ok(contact)
    }
    async fn delete_contact(&self, contact: &ItemRef) -> cal_core::Result<()> {
        self.wrote(format!("delete {} in {}", contact.id, contact.container_id))
    }
    async fn set_contact_photo(&self, contact: &ItemRef, _: ContactPhoto) -> cal_core::Result<()> {
        self.wrote(format!(
            "photo of {} in {}",
            contact.id, contact.container_id
        ))
    }
    async fn delete_contact_photo(&self, contact: &ItemRef) -> cal_core::Result<()> {
        self.wrote(format!(
            "no photo of {} in {}",
            contact.id, contact.container_id
        ))
    }
}

/// Hands on which books were read again.
struct Views(tokio::sync::mpsc::UnboundedSender<String>);

impl CacheObserver for Views {
    fn cache_updated(&self, payload: &CacheUpdatedPayload) {
        if payload.scope == SyncScope::Contacts.as_str() {
            self.0.send(payload.container_id.clone()).unwrap();
        }
    }
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {}
}

/// The contact `id` of `book`, with nothing but a name.
fn contact(id: &str, book: &str) -> Contact {
    serde_json::from_value(serde_json::json!({
        "id": id, "list_id": book, "display_name": "Ada", "given_name": null,
        "family_name": null, "organization": null, "emails": [], "phone_numbers": [],
        "birthday": null, "addresses": [], "notes": null, "has_photo": false,
        "created_at": "2026-08-01T00:00:00Z", "updated_at": "2026-08-01T00:00:00Z",
        "etag": null
    }))
    .unwrap()
}

fn new_contact() -> NewContact {
    serde_json::from_value(serde_json::to_value(contact("", "")).unwrap()).unwrap()
}

fn photo() -> ContactPhoto {
    ContactPhoto {
        content_type: "image/png".into(),
        data: vec![1, 2, 3],
    }
}

/// The store, an account whose `provider` serves "book-a", and the views.
struct Fixture {
    provider: Arc<Provider>,
    coord: Arc<RefreshCoordinator>,
    views: Arc<Views>,
    operations: Operations,
    read: tokio::sync::mpsc::UnboundedReceiver<String>,
    /// Last: its folder goes only once nothing else holds the database.
    store: Store,
}

impl Fixture {
    fn new(provider: Provider) -> Self {
        let (store, provider) = (Store::new(), Arc::new(provider));
        store.contact_account(ACC, "server", provider.clone(), &["book-a"]);
        let (views, read) = tokio::sync::mpsc::unbounded_channel();
        let views = Arc::new(Views(views));
        let operations = Operations::new(
            store.registry.clone(),
            store.cache.clone(),
            store.db.clone(),
            store.log.clone(),
            views.clone(),
        );
        Self {
            store,
            provider,
            coord: Arc::default(),
            views,
            operations,
            read,
        }
    }

    fn host(&self) -> ContactWriteHost<'_> {
        ContactWriteHost {
            local: &self.store.local,
            registry: &self.store.registry,
            cache: &self.store.cache,
            coord: &self.coord,
            operations: &self.operations,
            runtime: tokio::runtime::Handle::current(),
            observer: self.views.clone(),
            notice: &self.store.heard,
        }
    }

    /// Run the write `what` on the contact `id` of `book`.
    async fn write(&self, what: &str, id: &str, book: &str) -> cal_core::Result<()> {
        let host = self.host();
        match what {
            "create" => create_contact(&host, book, new_contact()).await.map(drop),
            "update" => update_contact(&host, contact(id, book), None, None)
                .await
                .map(drop),
            "delete" => delete_contact(&host, id, Some(book)).await.map(drop),
            "photo" => set_contact_photo(&host, id, Some(book), photo()).await,
            _ => delete_contact_photo(&host, id, Some(book)).await,
        }
    }

    fn generation(&self) -> u64 {
        let cache = &self.store.cache;
        cache.refresh_generation(ACC, SyncScope::Contacts, "book-a")
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.provider.asked.lock().unwrap())
    }
}

/// A book of a provider is read again after every write, also after one that
/// failed: it may have landed. The view hears of it once the rows are in, and the
/// planner at once where the store has the change already.
#[tokio::test]
async fn a_written_book_is_read_again() {
    for lost in [false, true] {
        let writes = [
            ("create", "create Ada in book-a"),
            ("update", "update c-1"),
            ("delete", "delete c-1 in book-a"),
        ];
        for (write, sent) in writes {
            let mut f = Fixture::new(Provider {
                lost,
                ..Provider::default()
            });
            let before = f.generation();
            let written = f.write(write, "c-1", "book-a").await;
            // A new one waits until it is known whether it stands.
            let waits = lost && write == "create";
            assert_eq!(written.is_err(), lost && !waits, "{write}: {written:?}");
            assert!(f.generation() > before, "{write}");
            assert_eq!(f.read.recv().await.as_deref(), Some("book-a"), "{write}");
            assert_eq!(f.asked(), [sent, "read book-a"]);
            let shown = waits || (!lost && write != "create");
            let heard = f.store.heard.take();
            assert_eq!(!heard.is_empty(), shown, "{write}: {heard:?}");
        }
    }
}

/// A saved contact shows at once, under the version its provider gave it, before
/// its book has been read again. A failed save shows nothing.
#[tokio::test]
async fn a_saved_contact_shows_at_once() {
    for lost in [false, true] {
        let mut f = Fixture::new(Provider {
            lost,
            ..Provider::default()
        });
        let cache = Arc::clone(&f.store.cache);
        let old = contact("c-1|k1", "book-a");
        let other = contact("c-2|k1", "book-a");
        let rows = [old.clone(), other.clone()];
        cache.replace_list_contacts(ACC, "book-a", &rows).unwrap();
        let edit = Contact {
            id: "c-1|k2".into(),
            display_name: "Grace".into(),
            ..old.clone()
        };
        let saved = update_contact(&f.host(), edit.clone(), None, None).await;
        assert_eq!(saved.is_err(), lost);
        let mut shown = cache.read_contacts(ACC, "book-a").unwrap();
        shown.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(shown, [if lost { old } else { edit }, other]);
        // The answer of the provider's next read stands for all of it.
        f.read.recv().await.unwrap();
        assert_eq!(
            cache.read_contacts(ACC, "book-a").unwrap(),
            [contact("c-1", "book-a")]
        );
    }
}

/// A picture says nothing the planner needs, so the book only counts as old.
#[tokio::test]
async fn a_picture_makes_its_book_old_and_reads_nothing() {
    for lost in [false, true] {
        for (write, sent) in [
            ("photo", "photo of c-1 in book-a"),
            ("none", "no photo of c-1 in book-a"),
        ] {
            let mut f = Fixture::new(Provider {
                lost,
                ..Provider::default()
            });
            let before = f.generation();
            let written = f.write(write, "c-1", "book-a").await;
            assert_eq!(written.is_err(), lost, "{write}: {written:?}");
            assert!(f.generation() > before, "{write}");
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
            assert!(f.read.try_recv().is_err(), "{write}");
            assert_eq!(f.asked(), [sent]);
        }
    }
}

/// The local store's contacts, also one named without its book: the planner hears
/// of them, a picture aside, and the other devices do not.
#[tokio::test]
async fn a_local_contact_reaches_the_planner() {
    let f = Fixture::new(Provider::default());
    let (local, host) = (&f.store.local, f.host());
    let book = local.create_contact_list("Friends", None, None).unwrap().id;
    let mut made = create_contact(&host, &book, new_contact()).await.unwrap();
    assert_eq!(f.store.heard.take(), ["contacts changed"]);
    let id = made.id.clone();

    made.display_name = "Grace".into();
    let saved = update_contact(&host, made, None, None).await.unwrap();
    assert_eq!(saved.display_name, "Grace");
    assert_eq!(f.store.heard.take(), ["contacts changed"]);

    let has_photo = || async { local.get_contact_photo(&id).await.unwrap().is_some() };
    set_contact_photo(&host, &id, None, photo()).await.unwrap();
    assert!(has_photo().await);
    let book = Some(book.as_str());
    delete_contact_photo(&host, &id, book).await.unwrap();
    assert!(!has_photo().await);
    assert_eq!(f.store.heard.take(), [] as [String; 0]);

    delete_contact(&host, &id, None).await.unwrap();
    assert_eq!(f.store.heard.take(), ["contacts changed"]);
    let gone = delete_contact(&host, &id, book).await;
    assert!(matches!(gone, Err(Error::NotFound(_))), "{gone:?}");
    assert_eq!(f.store.heard.take(), [] as [String; 0]);
    assert_eq!(f.asked(), [] as [String; 0]);
    assert_eq!(f.store.told().await, [] as [String; 0]);
}

/// A book whose account is gone is said to be gone, never taken for a local one.
#[tokio::test]
async fn a_book_nothing_serves_is_refused() {
    let f = Fixture::new(Provider::default());
    f.store
        .registry
        .note_contact_list_route("book-gone", "acc-gone");
    for write in ["create", "update", "delete", "photo", "none"] {
        let refused = f.write(write, "c-1", "book-gone").await;
        assert!(matches!(refused, Err(Error::NotFound(_))), "{write}");
    }
    assert_eq!(f.asked(), [] as [String; 0]);
    assert_eq!(f.store.heard.take(), [] as [String; 0]);
}
