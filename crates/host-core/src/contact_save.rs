//! Creating, changing and deleting a contact, its photo included: the one
//! write path of both hosts.
//!
//! Contacts are not on the sync log: those of the local store stay on this
//! device, an external book's provider brings them to the others itself.

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::operation::{Next, Subject};
use cal_core::{Contact, ContactPhoto, ContactsFeature, Error, ItemRef, Landed, NewContact};

use crate::cache::{
    refresh_contacts, spawn_item_refresh, CacheObserver, CacheStore, RefreshCoordinator, SyncScope,
};
use crate::contact_versions;
use crate::operations::{ItemBegun, ItemSent, Operations, Turn};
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

    fn begin(
        &self,
        book: &Book<'_>,
        id: &str,
        next: Next<Contact>,
        before: Option<&Contact>,
    ) -> cal_core::Result<ItemBegun<Contact>> {
        let operations = self.operations;
        operations.begin_item(&book.account, book.list_id, id, next, before, false)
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
pub async fn create_contact(
    host: &ContactWriteHost<'_>,
    list_id: &str,
    contact: NewContact,
) -> cal_core::Result<Contact> {
    let Some(book) = host.external(Some(list_id))? else {
        let created = host.local.create_contact(list_id, contact).await?;
        host.notice.contacts_changed();
        return Ok(created);
    };
    let created = book.ext.create_contact(list_id, contact).await;
    host.read_again(book);
    created
}

/// Save an edited contact in its own book: nothing moves a contact to another
/// one. `before` is the contact as the editor opened it: where somebody else
/// changed it since, the edit goes over what stands there now, and is refused with
/// nothing written where both changed the same thing ([`contact_versions`]).
///
/// Where its provider cannot be reached the edit waits ([`Operations`]): the
/// contact as it is shown from here on, which says so ([`Contact::pending`]).
pub async fn update_contact(
    host: &ContactWriteHost<'_>,
    contact: Contact,
    before: Option<Contact>,
) -> cal_core::Result<Contact> {
    let contact = as_kept(contact);
    let before = before.map(as_kept);
    let (list_id, id) = (contact.list_id.clone(), contact.id.clone());
    let Some(book) = host.external(Some(&list_id))? else {
        let updated = host.local.update_contact(contact).await?;
        host.notice.contacts_changed();
        return Ok(updated);
    };
    let (ext, cache) = (book.ext.as_ref(), host.cache.as_ref());
    let _turn = host.turn(&book, &id).await;
    let next = Next::Edit(Box::new(contact.clone()));
    let begun = host.begin(&book, &id, next, before.as_ref())?;
    let (sent, contact, before) = match begun {
        ItemBegun::Waits((shown, _)) => {
            host.notice.contacts_changed();
            return Ok(*shown);
        }
        ItemBegun::Goes { sent, edit } => match edit {
            Some(made) => (sent, made.0, Some(made.1)),
            None => (sent, contact, before),
        },
    };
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

/// Delete a contact. `list_id` is its book; without one it is the local
/// store's. Not where somebody made another one of it meanwhile
/// ([`contact_versions`]). One that is gone already counts as deleted.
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
    let _turn = host.turn(&book, id).await;
    let sent = match host.begin(&book, id, Next::Delete, None)? {
        ItemBegun::Waits((shown, _)) => {
            host.notice.contacts_changed();
            return Ok(Some(*shown));
        }
        ItemBegun::Goes { sent, .. } => sent,
    };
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
        ..contact
    }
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
    let _turn = host.turn(&book, id).await;
    let set = book.ext.set_contact_photo(&book.contact(id), photo).await;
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
    let _turn = host.turn(&book, id).await;
    let deleted = book.ext.delete_contact_photo(&book.contact(id)).await;
    host.outdated(&book);
    deleted
}

#[cfg(test)]
#[path = "contact_save_tests.rs"]
mod tests;
