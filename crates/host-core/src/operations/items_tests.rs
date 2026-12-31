//! Changed and deleted contacts that wait, by the one write path of contacts and
//! against a server that keeps versions.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use cal_core::account_gate::Family;
use cal_core::contact_diff::ContactField;
use cal_core::operation::{Hold, PendingMark, Subject};
use cal_core::{
    BusyDetail, BusyReach, Contact, ContactList, ContactPhoto, ContactsFeature, ItemRef,
    NewContact, Task, TaskList, TasksFeature,
};

use super::*;
use crate::account_gate::AccountGates;
use crate::cache::{
    refresh_contacts, CacheObserver, CacheRefreshStatus, CacheUpdatedPayload, RefreshCoordinator,
    SyncScope,
};
use crate::contact_save::{delete_contact, update_contact, ContactWriteHost};
use crate::operations::{PendingChange, PendingWhat, Run};
use crate::write_fixture::Store;

#[path = "contact_moves_tests.rs"]
mod contact_moves;
#[path = "new_contacts_tests.rs"]
mod new_contacts;

const ACC: &str = "acc-x";
const BOOK: &str = "book-a";

/// What the next writes come to.
enum Answer {
    /// Nothing is written.
    Fails(Error),
    /// It is written, and the answer says this.
    Lost(Error),
}

/// A server that writes only over the version it holds.
#[derive(Default)]
struct People {
    rows: Mutex<Vec<Contact>>,
    asked: Mutex<Vec<String>>,
    writes: Mutex<VecDeque<Answer>>,
    /// Its own version is no answer to it.
    weak: bool,
    /// Neither is none.
    stubborn: bool,
    /// The pictures it has, but for those of new contacts where it is `blind`.
    photos: Mutex<HashMap<String, ContactPhoto>>,
    blind: bool,
    /// It answers a creation as if the picture had not come through.
    silent: bool,
    /// How it writes down a contact that is saved.
    spells: Option<fn(&mut Contact)>,
    /// It finds a contact by the key it was created under.
    keyed: bool,
    /// The key each creation went out with, and the id of what it became.
    keys: Mutex<Vec<(Option<String>, Option<String>)>>,
    /// What reading a book leaves out of each contact.
    untold: Option<fn(&mut Contact)>,
    /// No book can be read.
    unread: Mutex<bool>,
    /// It does not say which version a save left.
    unnamed: Mutex<bool>,
    /// It lets nobody but these addresses into a new group.
    lets_in: Option<&'static [&'static str]>,
    /// The books it names.
    books: Mutex<Vec<ContactList>>,
}

impl People {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn row(&self, id: &str) -> Option<Contact> {
        let rows = self.rows.lock().unwrap();
        rows.iter().find(|row| row.id == id).cloned()
    }

    /// Somebody else changes a contact there.
    fn elsewhere(&self, id: &str, change: impl FnOnce(&mut Contact)) {
        let mut rows = self.rows.lock().unwrap();
        let row = rows.iter_mut().find(|row| row.id == id).unwrap();
        change(row);
        next_version(row);
    }

    /// Write what `apply` does to the contact `id` under `version`.
    fn write<T>(
        &self,
        id: &str,
        version: Option<&String>,
        apply: impl FnOnce(&mut Vec<Contact>, usize) -> T,
    ) -> cal_core::Result<T> {
        let answer = self.writes.lock().unwrap().pop_front();
        if let Some(Answer::Fails(err)) = answer {
            return Err(err);
        }
        let mut rows = self.rows.lock().unwrap();
        let Some(at) = rows.iter().position(|row| row.id == id) else {
            return Err(Error::NotFound(id.to_owned()));
        };
        let another = version.is_some() && (self.weak || version != rows[at].etag.as_ref());
        if another || self.stubborn {
            return Err(Error::Conflict("another version".into()));
        }
        let done = apply(&mut rows, at);
        match answer {
            Some(Answer::Lost(err)) => Err(err),
            _ => Ok(done),
        }
    }
}

fn next_version(row: &mut Contact) {
    let version: u32 = row.etag.as_ref().map_or(0, |etag| etag.parse().unwrap());
    row.etag = Some((version + 1).to_string());
}

#[async_trait]
impl ContactsFeature for People {
    async fn list_contact_lists(&self) -> cal_core::Result<Vec<ContactList>> {
        Ok(self.books.lock().unwrap().clone())
    }
    async fn get_contacts(&self, book: &str) -> cal_core::Result<Vec<Contact>> {
        self.asked.lock().unwrap().push(format!("read {book}"));
        if *self.unread.lock().unwrap() {
            return Err(Error::unreached("no route"));
        }
        let mut rows = self.rows.lock().unwrap().clone();
        rows.retain(|row| row.list_id == book);
        Ok(rows)
    }
    async fn search_contacts(&self, _: &str) -> cal_core::Result<Vec<Contact>> {
        Ok(Vec::new())
    }
    async fn create_contact(&self, book: &str, new: NewContact) -> cal_core::Result<Contact> {
        let asked = format!("create {} in {book}", new.display_name);
        self.asked.lock().unwrap().push(asked);
        self.keys.lock().unwrap().push((new.key.clone(), None));
        let answer = self.writes.lock().unwrap().pop_front();
        if let Some(Answer::Fails(err)) = answer {
            return Err(err);
        }
        let mut rows = self.rows.lock().unwrap();
        let id = format!("new{}", rows.len());
        self.keys.lock().unwrap().last_mut().unwrap().1 = Some(id.clone());
        let photo = new.photo.clone().filter(|_| !self.blind);
        let mut row = Contact {
            id: id.clone(),
            etag: Some("1".into()),
            has_photo: photo.is_some(),
            ..new.not_yet_created(book, chrono::Utc::now())
        };
        if let (Some(members), Some(known)) = (&mut row.members, self.lets_in) {
            members.retain(|member| known.contains(&member.email.as_str()));
        }
        rows.push(row.clone());
        if let Some(photo) = photo {
            self.photos.lock().unwrap().insert(id, photo);
        }
        match answer {
            Some(Answer::Lost(err)) => Err(err),
            _ => Ok(Contact {
                has_photo: row.has_photo && !self.silent,
                ..row
            }),
        }
    }
    async fn created_contact_id(&self, _: &str, key: &str) -> cal_core::Result<Option<String>> {
        if !self.keyed {
            return Err(Error::Unsupported("no key".into()));
        }
        let keys = self.keys.lock().unwrap();
        let mut made = keys.iter().filter(|(of, _)| of.as_deref() == Some(key));
        Ok(made.find_map(|(_, id)| id.clone()))
    }
    async fn whole_contact(&self, contact: &Contact) -> cal_core::Result<Option<Contact>> {
        let Some(untold) = self.untold else {
            return Ok(None);
        };
        let mut whole = self
            .row(&contact.id)
            .ok_or_else(|| Error::NotFound("gone".into()))?;
        untold(&mut whole);
        Ok(Some(whole))
    }
    async fn get_contact_photo(&self, id: &str) -> cal_core::Result<Option<ContactPhoto>> {
        assert!(!is_own_name(id), "only Aperio knows it");
        Ok(self.photos.lock().unwrap().get(id).cloned())
    }
    async fn update_contact(&self, contact: Contact) -> cal_core::Result<Contact> {
        let asked = format!("save {}", contact.display_name);
        self.asked.lock().unwrap().push(asked);
        assert_eq!(
            (&contact.pending, &contact.was),
            (&None, &None),
            "never sent"
        );
        let (id, version) = (contact.id.clone(), contact.etag.clone());
        let unnamed = *self.unnamed.lock().unwrap();
        self.write(&id, version.as_ref(), |rows, at| {
            let before = rows[at].etag.clone();
            rows[at] = Contact {
                etag: before.clone(),
                ..contact
            };
            if let Some(spells) = self.spells {
                spells(&mut rows[at]);
            }
            next_version(&mut rows[at]);
            let named = rows[at].etag.clone().filter(|_| !unnamed);
            Contact {
                etag: named.or(before),
                ..rows[at].clone()
            }
        })
    }
    async fn delete_contact(&self, contact: &ItemRef) -> cal_core::Result<()> {
        let asked = format!("delete {} in {}", contact.id, contact.container_id);
        self.asked.lock().unwrap().push(asked);
        self.write(&contact.id, contact.version.as_ref(), |rows, at| {
            rows.remove(at);
        })
    }
}

/// Which books the views were told to read again, and how often the list of the
/// pending changes was.
#[derive(Default)]
struct Views {
    books: Mutex<Vec<String>>,
    pending: Mutex<u32>,
}

impl CacheObserver for Views {
    fn cache_updated(&self, update: &CacheUpdatedPayload) {
        if update.scope == SyncScope::Contacts.as_str() {
            self.books.lock().unwrap().push(update.container_id.clone());
        }
    }
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {
        *self.pending.lock().unwrap() += 1;
    }
}

fn contact(id: &str) -> Contact {
    serde_json::from_value(serde_json::json!({
        "id": id, "list_id": BOOK, "display_name": id, "given_name": null,
        "family_name": null, "organization": null, "emails": [], "phone_numbers": [],
        "birthday": null, "notes": null,
        "created_at": "2026-08-01T00:00:00Z", "updated_at": "2026-08-01T00:00:00Z",
        "etag": "1"
    }))
    .unwrap()
}

struct Fixture {
    people: Arc<People>,
    views: Arc<Views>,
    coord: Arc<RefreshCoordinator>,
    operations: Arc<Operations>,
    /// Last: its folder goes only once nothing else holds the database.
    store: Store,
}

impl Fixture {
    /// An account with the contacts "Ada" and "Grace" in one book, read a moment ago.
    async fn new() -> Self {
        Self::with(People::default()).await
    }

    async fn with(people: People) -> Self {
        *people.rows.lock().unwrap() = vec![contact("Ada"), contact("Grace")];
        let (store, people) = (Store::new(), Arc::new(people));
        store.contact_account(ACC, "server", people.clone(), &[BOOK]);
        let views = Arc::new(Views::default());
        let operations = Arc::new(Operations::new(
            store.registry.clone(),
            store.cache.clone(),
            store.db.clone(),
            store.log.clone(),
            views.clone(),
        ));
        refresh_contacts(&store.cache, &*people, ACC, BOOK)
            .await
            .unwrap();
        people.asked();
        Self {
            store,
            people,
            views,
            coord: Arc::default(),
            operations,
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

    fn shown(&self, id: &str) -> Option<Contact> {
        let rows = self.store.cache.shown_contacts(ACC, BOOK).unwrap();
        rows.into_iter().find(|row| row.id == id)
    }

    /// Save what `change` makes of the contact as an editor opened just now shows it.
    async fn saves(
        &self,
        id: &str,
        change: impl FnOnce(&mut Contact),
    ) -> cal_core::Result<Contact> {
        let opened = self.shown(id).unwrap();
        self.saves_over(opened, change).await
    }

    /// [`Self::saves`] from an editor that showed `opened`.
    async fn saves_over(
        &self,
        opened: Contact,
        change: impl FnOnce(&mut Contact),
    ) -> cal_core::Result<Contact> {
        let mut edit = opened.clone();
        change(&mut edit);
        update_contact(&self.host(), edit, Some(opened), None).await
    }

    async fn deletes(&self, id: &str) -> cal_core::Result<Option<Contact>> {
        delete_contact(&self.host(), id, Some(BOOK)).await
    }

    /// The next write meets no connection.
    fn offline(&self) {
        self.answers(Answer::Fails(Error::unreached("no route")));
    }

    fn answers(&self, answer: Answer) {
        self.people.writes.lock().unwrap().push_back(answer);
    }

    /// The provider asks what `family` names to leave it alone.
    fn holds(&self, family: Option<Family>) {
        let wait = Some(std::time::Duration::from_secs(600));
        let reach = match family {
            Some(_) => BusyReach::Family,
            None => BusyReach::Account,
        };
        let busy = Error::provider_busy_waiting(BusyDetail::TooManyRequests, reach, wait);
        AccountGates::new(self.store.db.clone())
            .note(ACC, family, &busy)
            .unwrap();
    }

    /// Send what waits, once every pause is over.
    async fn later(&self) {
        self.pauses_over();
        self.operations.run(Run::Due).await;
    }

    fn pauses_over(&self) {
        for table in ["write_lanes", "write_operations"] {
            let sql = format!("UPDATE {table} SET not_before_ms = anchored_at_ms");
            self.store.db.with_conn(|c| c.execute(&sql, [])).unwrap();
        }
    }

    fn listed(&self) -> Vec<PendingChange> {
        self.operations.list().unwrap().changes
    }

    fn states(&self) -> Vec<OperationState> {
        self.listed()
            .into_iter()
            .map(|change| change.state)
            .collect()
    }
}

fn pending(contact: &Option<Contact>) -> Option<PendingMark> {
    contact.as_ref().unwrap().pending
}

fn notes(text: &str) -> impl FnOnce(&mut Contact) + '_ {
    move |row| row.notes = Some(text.into())
}

fn org(text: &str) -> impl FnOnce(&mut Contact) + '_ {
    move |row| row.organization = Some(text.into())
}

/// Without a connection the edit is kept and shown, and goes out later, over what the
/// provider has by then.
#[tokio::test]
async fn an_edit_without_a_connection_waits() {
    let f = Fixture::new().await;
    f.offline();
    let shown = f.saves("Ada", notes("Met in Turin")).await.unwrap();
    assert_eq!(shown.notes.as_deref(), Some("Met in Turin"));
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(f.shown("Ada"), Some(shown));
    assert_eq!(pending(&f.shown("Grace")), None);
    assert_eq!(f.people.row("Ada").unwrap().notes, None);
    assert!(!f.store.heard.take().is_empty(), "a birthday may be in it");

    let listed = f.listed();
    assert_eq!((listed.len(), listed[0].title.as_str()), (1, "Ada"));
    assert_eq!(listed[0].item_id.as_deref(), Some("Ada"));
    let Some(PendingWhat::Contact(what)) = &listed[0].what else {
        panic!("{listed:?}");
    };
    assert_eq!(what.fields, [ContactField::Notes]);
    assert_eq!(what.before.notes, None);

    f.people.elsewhere("Ada", org("Analytical Engines"));
    f.people.asked();
    f.later().await;
    assert_eq!(f.people.asked(), ["read book-a", "save Ada"]);
    let row = f.people.row("Ada").unwrap();
    assert_eq!(row.notes.as_deref(), Some("Met in Turin"));
    assert_eq!(row.organization.as_deref(), Some("Analytical Engines"));
    assert_eq!(f.shown("Ada"), Some(row));
    assert_eq!(f.states(), [OperationState::Landed]);
    assert!(f.views.books.lock().unwrap().contains(&BOOK.to_owned()));
}

/// A deletion waits too, with the contact in sight until it arrived.
#[tokio::test]
async fn a_deletion_without_a_connection_waits() {
    let f = Fixture::new().await;
    f.offline();
    let shown = f.deletes("Ada").await.unwrap();
    assert_eq!(pending(&shown), Some(PendingMark::Deleting));
    assert_eq!(f.shown("Ada"), shown);
    f.people.asked();
    f.later().await;
    assert_eq!(f.people.asked(), ["read book-a", "delete Ada in book-a"]);
    assert_eq!((f.shown("Ada"), f.people.row("Ada")), (None, None));
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// What arrives at once is in no list, and what is gone already counts as deleted.
#[tokio::test]
async fn what_arrives_at_once_waits_nowhere() {
    let f = Fixture::new().await;
    let saved = f.saves("Ada", notes("Turin")).await.unwrap();
    assert_eq!(saved.pending, None);
    assert_eq!(f.shown("Ada"), f.people.row("Ada"));
    assert_eq!(f.deletes("Ada").await.unwrap(), None);
    assert_eq!(f.shown("Ada"), None);
    f.people.rows.lock().unwrap().clear();
    assert_eq!(f.deletes("Grace").await.unwrap(), None);
    assert_eq!(f.shown("Grace"), None);
    assert!(f.listed().is_empty());
    assert_eq!(*f.views.pending.lock().unwrap(), 0);
}

/// What the provider turns away is said at once, and nothing waits.
#[tokio::test]
async fn what_is_turned_away_is_said_at_once() {
    for deletes in [false, true] {
        let f = Fixture::new().await;
        f.answers(Answer::Fails(Error::server_refused(403, "read only")));
        let refused = match deletes {
            true => f.deletes("Ada").await.map(drop),
            false => f.saves("Ada", notes("Turin")).await.map(drop),
        };
        assert!(refused.is_err());
        assert!(f.listed().is_empty());
        assert_eq!(f.shown("Ada"), Some(contact("Ada")));
    }
}

/// While the provider wants to be left alone a save does not ask it.
#[tokio::test]
async fn a_save_waits_where_the_provider_is_busy() {
    let f = Fixture::new().await;
    f.holds(Some(Family::Contacts));
    let shown = f.saves("Ada", notes("Turin")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    let deleted = f.deletes("Grace").await.unwrap();
    assert_eq!(pending(&deleted), Some(PendingMark::Deleting));
    f.later().await;
    assert_eq!(f.people.asked(), [] as [String; 0]);
    let list = f.operations.list().unwrap();
    assert_eq!(list.accounts[0].hold, Some(Hold::Busy));
    let holds: Vec<_> = list.changes.iter().map(|change| change.hold).collect();
    assert_eq!(holds, [Some(Hold::Busy); 2]);
    // Asked for by hand it goes.
    let id = &list.changes[1].id;
    f.operations.retry(id).await.unwrap();
    assert_eq!(f.people.asked(), ["read book-a", "delete Grace in book-a"]);
}

/// Edits that wait are one change, sent once. What is saved over nothing is none.
#[tokio::test]
async fn edits_that_wait_are_one_change() {
    let f = Fixture::new().await;
    f.offline();
    f.saves("Ada", notes("Turin")).await.unwrap();
    let shown = f.saves("Ada", org("Engines")).await.unwrap();
    assert_eq!(shown.notes.as_deref(), Some("Turin"));
    assert_eq!(f.states(), [OperationState::Waiting]);
    f.people.asked();
    f.later().await;
    assert_eq!(f.people.asked(), ["read book-a", "save Ada"]);

    f.offline();
    f.saves("Grace", notes("COBOL")).await.unwrap();
    let back = f.saves("Grace", |row| row.notes = None).await.unwrap();
    assert_eq!(back, contact("Grace"));
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// An editor opened before another change was put aside saves what it changed itself,
/// unless the two say something else of the same thing.
#[tokio::test]
async fn an_older_editor_says_only_what_it_changed() {
    let f = Fixture::new().await;
    let opened = f.shown("Ada").unwrap();
    f.offline();
    f.saves("Ada", notes("Turin")).await.unwrap();
    let both = f.saves_over(opened.clone(), org("Engines")).await.unwrap();
    assert_eq!(both.notes.as_deref(), Some("Turin"));
    assert_eq!(both.organization.as_deref(), Some("Engines"));

    f.people.asked();
    let clash = f.saves_over(opened, notes("London")).await;
    assert!(matches!(clash, Err(Error::Conflict(_))), "{clash:?}");
    assert_eq!(f.shown("Ada"), Some(both));
    assert_eq!(f.people.asked(), [] as [String; 0]);
}

/// A book is read again for what may have arrived there without an answer.
async fn read_again() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

/// Saved again, a contact stays, whether its deletion was sent or not. Where it was and
/// arrived, there is nothing to change any more.
#[tokio::test]
async fn a_save_takes_a_deletion_back() {
    let f = Fixture::new().await;
    f.offline();
    f.deletes("Ada").await.unwrap();
    let kept = f.saves("Ada", notes("Turin")).await.unwrap();
    assert_eq!(kept.pending, Some(PendingMark::NotSent));
    f.later().await;
    assert_eq!(f.people.row("Ada").unwrap().notes.as_deref(), Some("Turin"));

    for arrived in [false, true] {
        let f = Fixture::new().await;
        let lost = Error::Network("timed out".into());
        f.answers(match arrived {
            true => Answer::Lost(lost),
            false => Answer::Fails(lost),
        });
        let shown = f.deletes("Ada").await.unwrap();
        assert_eq!(pending(&shown), Some(PendingMark::Deleting));
        f.saves("Ada", notes("Turin")).await.unwrap();
        read_again().await;
        f.people.asked();
        f.later().await;
        let row = f.people.row("Ada");
        assert_eq!(row.is_none(), arrived);
        let states = f.states();
        if arrived {
            let (landed, refused) = (OperationState::Landed, OperationState::Refused);
            assert_eq!(states, [landed, refused], "and it says so");
        } else {
            assert_eq!(f.people.asked(), ["read book-a", "save Ada"]);
            assert_eq!(states, [OperationState::Landed]);
            assert_eq!(row.unwrap().notes.as_deref(), Some("Turin"));
        }
    }
}

/// A save whose answer got lost is looked up before anything is sent once more.
#[tokio::test]
async fn a_save_without_an_answer_is_looked_up() {
    for arrived in [false, true] {
        let f = Fixture::new().await;
        let lost = Error::Network("timed out".into());
        f.answers(match arrived {
            true => Answer::Lost(lost),
            false => Answer::Fails(lost),
        });
        let shown = f.saves("Ada", notes("Turin")).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        read_again().await;
        f.people.asked();
        f.later().await;
        let sent: &[&str] = match arrived {
            true => &["read book-a"],
            false => &["read book-a", "save Ada"],
        };
        assert_eq!(f.people.asked(), sent);
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.people.row("Ada").unwrap().notes.as_deref(), Some("Turin"));
    }
}

/// Somebody else changed the same thing meanwhile: you decide.
#[tokio::test]
async fn a_change_of_the_same_thing_is_a_question() {
    for keep_mine in [true, false] {
        let f = Fixture::new().await;
        f.offline();
        f.saves("Ada", notes("Turin")).await.unwrap();
        f.people.elsewhere("Ada", notes("London"));
        f.later().await;
        assert_eq!(f.states(), [OperationState::Question]);
        assert_eq!(pending(&f.shown("Ada")), Some(PendingMark::Question));
        let listed = f.listed().remove(0);
        let Some(PendingWhat::Contact(what)) = listed.what else {
            panic!("{listed:?}");
        };
        assert_eq!(what.their_fields, [ContactField::Notes]);
        assert_eq!(what.theirs.unwrap().notes.as_deref(), Some("London"));
        assert!(what.can_keep_mine);

        assert!(f.operations.decide(&listed.id, keep_mine).unwrap());
        f.later().await;
        let mine = f.people.row("Ada").unwrap().notes;
        let kept = if keep_mine { "Turin" } else { "London" };
        assert_eq!(mine.as_deref(), Some(kept));
        assert_eq!(f.shown("Ada"), f.people.row("Ada"));
    }
}

/// Of a contact to delete you are asked where it became another one meanwhile, and
/// not for a phone number more.
#[tokio::test]
async fn a_deletion_asks_where_the_contact_became_another() {
    for renamed in [true, false] {
        let f = Fixture::new().await;
        f.offline();
        f.deletes("Ada").await.unwrap();
        f.people.elsewhere("Ada", |row| match renamed {
            true => row.display_name = "Charles".into(),
            false => row.notes = Some("more".into()),
        });
        f.later().await;
        let state = match renamed {
            true => OperationState::Question,
            false => OperationState::Landed,
        };
        assert_eq!(f.states(), [state]);
        assert_eq!(f.people.row("Ada").is_some(), renamed);
    }
}

/// A server that turns away its own versions gets the change without one.
#[tokio::test]
async fn a_server_that_turns_its_own_version_away_is_asked_without() {
    for deletes in [false, true] {
        let f = Fixture::with(People {
            weak: true,
            ..People::default()
        })
        .await;
        f.offline();
        match deletes {
            true => f.deletes("Ada").await.map(drop).unwrap(),
            false => f.saves("Ada", notes("Turin")).await.map(drop).unwrap(),
        }
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed]);
        let row = f.people.row("Ada");
        assert_eq!(row.and_then(|row| row.notes).is_none(), deletes);
    }
}

/// A server that turns away every version, and none as well, gets the change twice.
/// Then it stays in the list as turned away.
#[tokio::test]
async fn a_change_no_version_answers_is_turned_away() {
    let f = Fixture::with(People {
        weak: true,
        stubborn: true,
        ..People::default()
    })
    .await;
    f.offline();
    f.saves("Ada", notes("Turin")).await.unwrap();
    f.people.asked();
    for _ in 0..2 {
        f.later().await;
    }
    let (read, save) = ("read book-a", "save Ada");
    assert_eq!(f.people.asked(), [read, save, read, save, read]);
    assert_eq!(f.states(), [OperationState::Refused]);
}

/// The settings of the account changed since: the change asks, and what you save now
/// goes to the server the account has.
#[tokio::test]
async fn a_change_made_for_another_server_asks() {
    let f = Fixture::new().await;
    f.offline();
    f.saves("Ada", notes("Turin")).await.unwrap();
    let moved = r#"UPDATE accounts SET config_json = '{"server_url":"https://two"}'"#;
    f.store.db.with_conn(|c| c.execute(moved, [])).unwrap();
    f.people.asked();
    let saved = f.saves("Ada", org("Engines")).await.unwrap();
    assert_eq!(saved.pending, None);
    assert_eq!(f.people.asked()[0], "save Ada");
    f.later().await;
    assert_eq!(f.states(), [OperationState::Question]);
}

/// Tasks of the same account, for what they and the contacts share.
struct Lists(Mutex<Vec<String>>);

#[async_trait]
impl TasksFeature for Lists {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(Vec::new())
    }
    async fn get_tasks(&self, list: &str) -> cal_core::Result<Vec<Task>> {
        self.0.lock().unwrap().push(format!("read {list}"));
        Ok(vec![crate::cache::tests::task("t1")])
    }
    async fn create_task(&self, _: &str, _: cal_core::NewTask) -> cal_core::Result<Task> {
        unreachable!("nothing here creates a task")
    }
    async fn update_task(&self, task: Task) -> cal_core::Result<Task> {
        self.0.lock().unwrap().push(format!("save {}", task.title));
        Ok(task)
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("nothing here deletes a task")
    }
    async fn list_sections(&self, _: &str) -> cal_core::Result<Vec<cal_core::Section>> {
        Ok(Vec::new())
    }
}

/// A provider busy with the contacts alone, for a time it does not name, gets no more
/// of them for a while. The tasks go on.
#[tokio::test]
async fn a_provider_busy_with_the_contacts_still_gets_the_tasks() {
    for run in [Run::Due, Run::Everything] {
        let f = Fixture::new().await;
        for name in ["Ada", "Grace"] {
            f.offline();
            f.saves(name, notes("Turin")).await.unwrap();
        }
        let row = crate::cache::tests::task("t1");
        let mut target = row.clone();
        target.title = "Mine".into();
        let change = Change::edit(row, target).unwrap();
        crate::operations::tests::keep(&f.store.db, ACC, "list-1", change);
        let lists = Arc::new(Lists(Mutex::default()));
        let tasks = Arc::clone(&lists) as Arc<dyn TasksFeature>;
        let registry = &f.store.registry;
        registry.register_host_adapter(ACC, None, Some(tasks));
        let busy = Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Family);
        f.answers(Answer::Fails(busy));
        f.people.asked();
        f.pauses_over();
        f.operations.run(run.clone()).await;
        assert_eq!(f.people.asked(), ["read book-a", "save Ada"], "{run:?}");
        assert_eq!(*lists.0.lock().unwrap(), ["read list-1", "save Mine"]);

        let list = f.operations.list().unwrap();
        let of = |change: &PendingChange| (change.kind.subject(), change.state, change.hold);
        let (contact, waits) = (Subject::Contact, OperationState::Waiting);
        assert_eq!(
            list.changes.iter().map(of).collect::<Vec<_>>(),
            [
                (contact, waits, Some(Hold::Busy)),
                (contact, waits, Some(Hold::Busy)),
                (Subject::Task, OperationState::Landed, None),
            ]
        );
        assert!(list.changes[0].next_at_ms.is_some());
        // Nothing of them is asked meanwhile, neither by itself nor by a save.
        f.operations.run(Run::Due).await;
        let more = f.saves("Ada", org("Engines")).await.unwrap();
        assert_eq!(more.pending, Some(PendingMark::NotSent));
        assert_eq!(f.people.asked(), [] as [String; 0]);
        let left = f.operations.left().unwrap();
        assert!(left.next_in.unwrap() > std::time::Duration::from_secs(20));

        f.later().await;
        let sent = ["read book-a", "save Ada", "save Grace"];
        assert_eq!(f.people.asked(), sent);
        assert_eq!(f.states(), [OperationState::Landed; 3]);
        let held = f.store.db.with_conn(|c| {
            c.query_row("SELECT COUNT(*) FROM write_lanes", [], |r| {
                r.get::<_, i64>(0)
            })
        });
        assert_eq!(held.unwrap(), 0, "nothing holds the account");
    }
}

/// A provider that asks to be left alone with the one only holds the changes of that,
/// and an account nothing serves with the one still sends the other.
#[tokio::test]
async fn tasks_and_contacts_do_not_wait_for_each_other() {
    for held in [Subject::Task, Subject::Contact] {
        for unserved in [false, true] {
            let f = Fixture::new().await;
            let lists = Arc::new(Lists(Mutex::default()));
            let serves = |subject| !unserved || subject != held;
            f.offline();
            f.saves("Ada", notes("Turin")).await.unwrap();
            let row = crate::cache::tests::task("t1");
            let mut target = row.clone();
            target.title = "Mine".into();
            let change = Change::edit(row, target).unwrap();
            crate::operations::tests::keep(&f.store.db, ACC, "list-1", change);
            f.people.asked();
            if !serves(Subject::Contact) {
                f.store.registry.unregister(ACC);
            }
            if serves(Subject::Task) {
                let tasks = Arc::clone(&lists) as Arc<dyn TasksFeature>;
                let registry = &f.store.registry;
                registry.register_host_adapter(ACC, None, Some(tasks));
            }
            if !unserved {
                f.holds(Some(match held {
                    Subject::Task => Family::Tasks,
                    _ => Family::Contacts,
                }));
            }
            f.pauses_over();
            let account = f.operations.list().unwrap().accounts.remove(0);
            assert_eq!(account.hold, None, "the other one goes");
            f.later().await;
            let tasks_asked = !lists.0.lock().unwrap().is_empty();
            assert_eq!(tasks_asked, held == Subject::Contact, "{held:?} {unserved}");
            assert_eq!(!f.people.asked().is_empty(), held == Subject::Task);
            let left = f.operations.left().unwrap();
            assert_eq!(left.waiting.len(), usize::from(!unserved));
            let list = f.operations.list().unwrap();
            let waits = |change: &&PendingChange| change.state == OperationState::Waiting;
            let waiting: Vec<_> = list.changes.iter().filter(waits).collect();
            assert_eq!(waiting.len(), 1);
            assert_eq!(waiting[0].kind.subject(), held);
            assert_eq!(waiting[0].hold, (!unserved).then_some(Hold::Busy));
        }
    }
}
