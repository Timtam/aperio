//! Creating, changing and deleting a contact, its photo included: the one
//! write path of both hosts.
//!
//! Contacts are not on the sync log: those of the local store stay on this
//! device, an external book's provider brings them to the others itself.
//!
//! One you create while its provider cannot take it waits with its picture
//! ([`crate::operations`]), under a name of Aperio's own until it stands. Whatever is done
//! to it by that name meanwhile is done to what waits.

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::operation::{is_own_name, Next, Subject};
use cal_core::{
    Contact, ContactPhoto, ContactsFeature, Error, ItemRef, Landed, NewContact, PHOTO_STEP,
};
use serde::Deserialize;

use crate::cache::{
    refresh_contacts, spawn_item_refresh, CacheObserver, CacheStore, RefreshCoordinator, SyncScope,
};
use crate::contact_versions;
use crate::operations::{Along, ItemBegun, ItemSent, Meant, Operations, Turn};
use crate::registry::{contact_list_not_routable, AdapterRegistry, LOCAL_ID};
use crate::write_notice::WriteNotice;

/// What a contact's write needs from its host.
pub struct ContactWriteHost<'a> {
    pub local: &'a LocalAdapter,
    pub registry: &'a AdapterRegistry,
    pub cache: &'a Arc<CacheStore>,
    pub coord: &'a Arc<RefreshCoordinator>,
    /// The changes that wait for their provider.
    pub operations: &'a Operations,
    /// Where a written book is read again, and who hears of it.
    pub runtime: tokio::runtime::Handle,
    pub observer: Arc<dyn CacheObserver>,
    pub notice: &'a dyn WriteNotice,
}

/// An external address book and the adapter that serves it.
struct Book<'a> {
    list_id: &'a str,
    account: String,
    ext: Arc<dyn ContactsFeature>,
}

impl Book<'_> {
    /// The contact `id` of this book, whatever its version: what is written of its
    /// picture touches nothing else.
    fn contact(&self, id: &str) -> ItemRef {
        ItemRef::new(self.list_id, id)
    }
}

/// What a save makes of a contact's picture.
#[derive(Debug, Clone, Deserialize)]
pub struct PhotoChange {
    /// The picture from here on; `None` takes it away.
    pub to: Option<ContactPhoto>,
}

/// The contact `id` of the local store.
fn local_contact(list_id: Option<&str>, id: &str) -> ItemRef {
    ItemRef::new(list_id.unwrap_or(LOCAL_ID), id)
}

impl ContactWriteHost<'_> {
    /// The external book a contact lies in; `None` for the local store, which
    /// also has every contact named without its book and every unknown book. A
    /// book no live adapter serves is an error, in words both shells hand on.
    fn external<'b>(&self, list_id: Option<&'b str>) -> cal_core::Result<Option<Book<'b>>> {
        let account = |list_id| self.registry.account_for_contact_list(list_id);
        let Some((list_id, account)) = list_id
            .and_then(|list_id| Some((list_id, account(list_id)?)))
            .filter(|(_, account)| account != LOCAL_ID)
        else {
            return Ok(None);
        };
        let Some(ext) = self.registry.contact_adapter(&account) else {
            return Err(contact_list_not_routable(list_id));
        };
        Ok(Some(Book {
            list_id,
            account,
            ext,
        }))
    }

    /// The right to write the contact `id`: no other change of it is on its way.
    async fn turn(&self, book: &Book<'_>, id: &str) -> Turn {
        let operations = self.operations;
        operations
            .turn_of(Subject::Contact, &book.account, id)
            .await
    }

    /// [`Self::turn`], and the id the contact goes by now: one you created may have come to
    /// stand while it was waited for.
    async fn turn_now(&self, book: &Book<'_>, id: &str) -> (String, Turn) {
        let now = |id| {
            let operations = self.operations;
            operations.named_now::<Contact>(&book.account, book.list_id, id)
        };
        let named = now(id);
        let turn = self.turn(book, &named).await;
        let again = now(&named);
        if again == named {
            return (named, turn);
        }
        drop(turn);
        let turn = self.turn(book, &again).await;
        (again, turn)
    }

    /// [`Operations::not_there_yet`] for a contact.
    fn not_there_yet(&self, book: &Book<'_>, id: &str) -> Option<Error> {
        let operations = self.operations;
        operations.not_there_yet::<Contact>(&book.account, book.list_id, id)
    }

    /// The id the contact goes by now that Aperio still named `id` itself when its turn
    /// was taken, where it came to stand since: something else that arrived showed it.
    fn came_to_stand(&self, book: &Book<'_>, id: &str) -> Option<String> {
        let operations = self.operations;
        let now = operations.named_now::<Contact>(&book.account, book.list_id, id);
        (now != id).then_some(now)
    }

    /// `photo` is the picture of the contact `id` from here on, which its provider does not
    /// have yet: it goes out with that.
    fn keep_new_photo(
        &self,
        book: &Book<'_>,
        id: &str,
        photo: Option<&ContactPhoto>,
    ) -> cal_core::Result<()> {
        let operations = self.operations;
        let kept = operations.keep_new_photo(&book.account, book.list_id, id, photo);
        match kept.map_err(|err| Error::internal(err.to_string()))? {
            true => {
                self.notice.contacts_changed();
                Ok(())
            }
            false => self.not_there_yet(book, id).map_or(Ok(()), Err),
        }
    }

    /// The contact as `shown`, saved a moment ago and still to be created, with what the
    /// same save makes of its picture. Its turn is held, so none of it is on its way yet.
    fn with_photo(
        &self,
        book: &Book<'_>,
        shown: Contact,
        photo: Option<PhotoChange>,
    ) -> cal_core::Result<Contact> {
        let Some(photo) = photo.filter(|_| is_own_name(&shown.id)) else {
            return Ok(shown);
        };
        let photo = photo.to;
        let Err(err) = self.keep_new_photo(book, &shown.id, photo.as_ref()) else {
            return Ok(Contact {
                has_photo: photo.is_some(),
                ..shown
            });
        };
        match self.came_to_stand(book, &shown.id) {
            Some(id) => Ok(Contact {
                was: Some(shown.id.clone()),
                id,
                ..shown
            }),
            None => Err(err.after_landed(PHOTO_STEP)),
        }
    }

    /// The right to write the picture of the contact `id`, which is `photo` from here on,
    /// and the id that goes by now. `None` where its provider does not have it yet: the
    /// picture goes out with it.
    async fn turn_for_photo(
        &self,
        book: &Book<'_>,
        id: &str,
        photo: Option<&ContactPhoto>,
    ) -> cal_core::Result<Option<(String, Turn)>> {
        let (id, turn) = self.turn_now(book, id).await;
        if !is_own_name(&id) {
            return Ok(Some((id, turn)));
        }
        let Err(err) = self.keep_new_photo(book, &id, photo) else {
            return Ok(None);
        };
        let now = self.came_to_stand(book, &id).ok_or(err)?;
        drop(turn);
        let turn = self.turn(book, &now).await;
        Ok(Some((now, turn)))
    }

    fn begin(
        &self,
        book: &Book<'_>,
        id: &str,
        next: Next<Contact>,
        before: Option<&Contact>,
    ) -> cal_core::Result<ItemBegun<Contact>> {
        let operations = self.operations;
        let how = Meant::default();
        operations.begin_item(&book.account, book.list_id, id, next, before, how)
    }

    /// The write `sent` failed with `err`. `Some`, the contact as it is shown,
    /// where it waits now. The book is read again unless nothing can have changed
    /// there.
    fn failed(&self, book: Book<'_>, sent: &ItemSent, err: &Error) -> Option<Contact> {
        let shown = self.operations.item_failed(sent, err);
        if shown.is_some() {
            self.notice.contacts_changed();
        }
        if shown.is_none() || err.landed() != Landed::Never {
            self.read_again(book);
        }
        shown
    }

    /// What the cache holds of a book counts as old: the next read asks its
    /// provider. Failed or not: a save may have landed in part (decision 273),
    /// and a write whose answer was lost may have landed (277).
    fn outdated(&self, book: &Book<'_>) {
        let _ = self
            .cache
            .invalidate(&book.account, SyncScope::Contacts, book.list_id);
    }

    /// [`Self::outdated`], and the book is read again right away, in the
    /// background: its birthdays reach the reminder planner once the fresh rows
    /// are in. Reading the cache at once would find the rows from before the
    /// write, and nothing else may read this book soon, say when it is not
    /// shown.
    fn read_again(&self, book: Book<'_>) {
        self.outdated(&book);
        let Book {
            list_id,
            account,
            ext,
        } = book;
        let (cache, of, list) = (Arc::clone(self.cache), account.clone(), list_id.to_string());
        spawn_item_refresh(
            &self.runtime,
            Arc::clone(&self.observer),
            Arc::clone(self.cache),
            Arc::clone(self.coord),
            SyncScope::Contacts,
            account,
            list_id.to_string(),
            move || async move { refresh_contacts(&cache, ext.as_ref(), &of, &list).await },
        );
    }
}

/// Create a contact in the book `list_id`.
///
/// Where its provider cannot be reached it is created later, with its picture: the contact
/// returned then has a name of Aperio's own and says that it waits.
pub async fn create_contact(
    host: &ContactWriteHost<'_>,
    list_id: &str,
    mut contact: NewContact,
) -> cal_core::Result<Contact> {
    let Some(book) = host.external(Some(list_id))? else {
        let created = host.local.create_contact(list_id, contact).await?;
        host.notice.contacts_changed();
        return Ok(created);
    };
    contact.photo = contact.photo.filter(|photo| !photo.data.is_empty());
    let operations = host.operations;
    let new = operations.new_contact(list_id, contact.clone());
    let along = Along {
        photo: contact.photo.as_ref(),
        ..Along::default()
    };
    let begun = operations.begin_new(&book.account, list_id, new, along, Meant::default())?;
    let sent = match begun {
        ItemBegun::Waits((shown, _)) => {
            host.notice.contacts_changed();
            return Ok(*shown);
        }
        ItemBegun::Goes { sent, .. } => sent,
    };
    match book.ext.create_contact(list_id, contact).await {
        Ok(mut created) => {
            operations.new_saved(&sent, &created);
            created.was = sent.own_name();
            host.read_again(book);
            Ok(created)
        }
        Err(err) => host.failed(book, &sent, &err).ok_or(err),
    }
}

/// Save an edited contact in its own book: nothing moves a contact to another
/// one, but for one no provider has yet. `before` is the contact as the editor
/// opened it: where somebody else changed it since, the edit goes over what stands
/// there now, and is refused with nothing written where both changed the same thing
/// ([`contact_versions`]).
///
/// Where its provider cannot be reached the edit waits ([`Operations`]): the
/// contact as it is shown from here on, which says so ([`Contact::pending`]).
///
/// `photo` is what the same save makes of its picture. It is taken along only where the
/// contact is still to be created (its id is its own name, [`Contact::was`], then), so that
/// it goes out as you left it. Of one that stands, [`set_contact_photo`] writes it afterwards.
pub async fn update_contact(
    host: &ContactWriteHost<'_>,
    contact: Contact,
    before: Option<Contact>,
    photo: Option<PhotoChange>,
) -> cal_core::Result<Contact> {
    // The surface goes on with the row it showed.
    let was = contact.was.clone();
    let saved = save_contact(host, contact, before, photo).await?;
    Ok(Contact {
        was: saved.was.or(was),
        ..saved
    })
}

async fn save_contact(
    host: &ContactWriteHost<'_>,
    contact: Contact,
    before: Option<Contact>,
    photo: Option<PhotoChange>,
) -> cal_core::Result<Contact> {
    let mut contact = as_kept(contact);
    let mut before = before.map(as_kept);
    if is_own_name(&contact.id) {
        let from = before.as_ref().map(|before| before.list_id.clone());
        let from = from.filter(|from| *from != contact.list_id);
        if let (Some(from), Some(before)) = (from, before.as_ref()) {
            return create_elsewhere(host, contact, before, &from, photo.as_ref()).await;
        }
    }
    let list_id = contact.list_id.clone();
    let Some(book) = host.external(Some(&list_id))? else {
        let updated = host.local.update_contact(contact).await?;
        host.notice.contacts_changed();
        return Ok(updated);
    };
    let (ext, cache) = (book.ext.as_ref(), host.cache.as_ref());
    let (id, turn) = host.turn_now(&book, &contact.id).await;
    for contact in std::iter::once(&mut contact).chain(&mut before) {
        contact.id.clone_from(&id);
    }
    let next = Next::Edit(Box::new(contact.clone()));
    let begun = host.begin(&book, &id, next, before.as_ref())?;
    let (sent, mut contact, before) = match begun {
        ItemBegun::Waits((shown, _)) => {
            host.notice.contacts_changed();
            return host.with_photo(&book, *shown, photo);
        }
        ItemBegun::Goes { sent, edit } => match edit {
            Some(made) => (sent, made.0, Some(made.1)),
            None => (sent, contact, before),
        },
    };
    if let Some(err) = host.not_there_yet(&book, &id) {
        let Some(now) = host.came_to_stand(&book, &id) else {
            return Err(err);
        };
        drop(turn);
        let before = before.map(|before| Contact {
            id: now.clone(),
            ..before
        });
        contact.id = now;
        return Box::pin(save_contact(host, contact, before, photo)).await;
    }
    match contact_versions::save(ext, cache, &book.account, contact, before).await {
        Ok(saved) => {
            // Shown at once, and the next change is made from this version. The book,
            // read again, may bring nothing new then, and tell nobody.
            host.operations.item_saved(&sent, Some(&saved));
            host.notice.contacts_changed();
            host.read_again(book);
            Ok(saved)
        }
        Err(err) => match host.failed(book, &sent, &err) {
            Some(shown) => Ok(shown),
            None => Err(err),
        },
    }
}

/// `contact`, saved over `before`, which no provider has yet and that waits in the book
/// `from`, is to be created in its own book instead. Refused where it may be on its way
/// already: it would stand in both. On this device it stands at once, and `photo` is left
/// to who asked, as for any contact that stands.
async fn create_elsewhere(
    host: &ContactWriteHost<'_>,
    contact: Contact,
    before: &Contact,
    from: &str,
    photo: Option<&PhotoChange>,
) -> cal_core::Result<Contact> {
    let operations = host.operations;
    let internal = |err: crate::db::DbError| Error::internal(err.to_string());
    let gone = || Error::NotFound("the contact to move is gone".into());
    let stands = || Error::Conflict("the contact to move stands at its provider by now".into());
    let Some(old) = host.external(Some(from))? else {
        return Err(gone());
    };
    // Nobody sends it meanwhile.
    let (id, _turn) = host.turn_now(&old, &contact.id).await;
    let not_alone = || match host.came_to_stand(&old, &id) {
        Some(_) => stands(),
        None => host.not_there_yet(&old, &id).unwrap_or_else(stands),
    };
    let place = (old.account.as_str(), from);
    if let Some(book) = host.external(Some(&contact.list_id))? {
        let edit = (&contact, before);
        let photo = photo.map(|photo| photo.to.as_ref());
        let moved = operations.new_contact_moved(place, &book.account, edit, photo);
        let moved = moved.map_err(internal)??.ok_or_else(not_alone)?;
        host.notice.contacts_changed();
        return Ok(moved);
    }
    // Nothing waits for this device: it stands there at once.
    let new = operations.contact_here_alone(place, &contact, before);
    let new = new.map_err(internal)?.ok_or_else(not_alone)?;
    let created = host.local.create_contact(&contact.list_id, new).await?;
    let to = (LOCAL_ID, contact.list_id.as_str(), created.id.as_str());
    operations.went_elsewhere::<Contact>((place.0, place.1, &id), to);
    host.notice.contacts_changed();
    Ok(created)
}

/// Delete a contact. `list_id` is its book; without one it is the local
/// store's. Not where somebody made another one of it meanwhile
/// ([`contact_versions`]). One that is gone already counts as deleted, and one that waits
/// to be created never goes out.
///
/// `Some`, the contact as it is shown, where the deletion waits: it stays in sight
/// until it arrived.
pub async fn delete_contact(
    host: &ContactWriteHost<'_>,
    id: &str,
    list_id: Option<&str>,
) -> cal_core::Result<Option<Contact>> {
    let Some(book) = host.external(list_id)? else {
        let contact = local_contact(list_id, id);
        host.local.delete_contact(&contact).await?;
        host.notice.contacts_changed();
        return Ok(None);
    };
    let (ext, cache) = (book.ext.as_ref(), host.cache.as_ref());
    let (id, turn) = host.turn_now(&book, id).await;
    let id = id.as_str();
    let operations = host.operations;
    if operations.drop_here::<Contact>(&book.account, book.list_id, id, false) {
        host.notice.contacts_changed();
        return Ok(None);
    }
    let sent = match host.begin(&book, id, Next::Delete, None)? {
        ItemBegun::Waits((shown, _)) => {
            host.notice.contacts_changed();
            return Ok(Some(*shown));
        }
        ItemBegun::Goes { sent, .. } => sent,
    };
    if let Some(err) = host.not_there_yet(&book, id) {
        if let Some(now) = host.came_to_stand(&book, id) {
            drop(turn);
            return Box::pin(delete_contact(host, &now, list_id)).await;
        }
        return match err {
            // Gone already is what you wanted.
            Error::NotFound(_) => Ok(None),
            err => Err(err),
        };
    }
    match contact_versions::delete(ext, cache, &book.account, book.list_id, id).await {
        Ok(()) | Err(Error::NotFound(_)) => {
            host.operations.item_saved::<Contact>(&sent, None);
            host.notice.contacts_changed();
            host.read_again(book);
            Ok(None)
        }
        Err(err) => match host.failed(book, &sent, &err) {
            Some(shown) => Ok(Some(shown)),
            None => Err(err),
        },
    }
}

/// `contact` without what only the views say of it.
fn as_kept(contact: Contact) -> Contact {
    Contact {
        pending: None,
        was: None,
        ..contact
    }
}

/// The picture of a contact, `None` where it has none. `list_id` is its book; without one
/// it is the local store's.
pub async fn contact_photo(
    host: &ContactWriteHost<'_>,
    id: &str,
    list_id: Option<&str>,
) -> cal_core::Result<Option<ContactPhoto>> {
    let Some(book) = host.external(list_id)? else {
        return host.local.get_contact_photo(id).await;
    };
    let operations = host.operations;
    let id = operations.named_now::<Contact>(&book.account, book.list_id, id);
    if is_own_name(&id) {
        let photo = operations.new_photo(&book.account, book.list_id, &id);
        return photo.map_err(|err| Error::internal(err.to_string()));
    }
    book.ext.get_contact_photo(&id).await
}

/// Set or replace a contact's picture. The cached contact says whether there
/// is one, so the book counts as old; no reminder hangs on it.
pub async fn set_contact_photo(
    host: &ContactWriteHost<'_>,
    id: &str,
    list_id: Option<&str>,
    photo: ContactPhoto,
) -> cal_core::Result<()> {
    let Some(book) = host.external(list_id)? else {
        let contact = local_contact(list_id, id);
        return host.local.set_contact_photo(&contact, photo).await;
    };
    let Some((id, _turn)) = host.turn_for_photo(&book, id, Some(&photo)).await? else {
        return Ok(());
    };
    let set = book.ext.set_contact_photo(&book.contact(&id), photo).await;
    host.outdated(&book);
    set
}

/// Take a contact's picture away; nothing else of it changes. Fine where it has
/// none.
pub async fn delete_contact_photo(
    host: &ContactWriteHost<'_>,
    id: &str,
    list_id: Option<&str>,
) -> cal_core::Result<()> {
    let Some(book) = host.external(list_id)? else {
        let contact = local_contact(list_id, id);
        return host.local.delete_contact_photo(&contact).await;
    };
    let Some((id, _turn)) = host.turn_for_photo(&book, id, None).await? else {
        return Ok(());
    };
    let deleted = book.ext.delete_contact_photo(&book.contact(&id)).await;
    host.outdated(&book);
    deleted
}

#[cfg(test)]
#[path = "contact_save_tests.rs"]
mod tests;
