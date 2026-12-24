//! Creating, changing and deleting a contact, its photo included: the one
//! write path of both hosts.
//!
//! Contacts are not on the sync log: those of the local store stay on this
//! device, an external book's provider brings them to the others itself.

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::{Contact, ContactPhoto, ContactsFeature, ItemRef, NewContact};

use crate::cache::{
    refresh_contacts, spawn_item_refresh, CacheObserver, CacheStore, RefreshCoordinator, SyncScope,
};
use crate::contact_versions;
use crate::registry::{contact_list_not_routable, AdapterRegistry, LOCAL_ID};
use crate::write_notice::WriteNotice;

/// What a contact's write needs from its host.
pub struct ContactWriteHost<'a> {
    pub local: &'a LocalAdapter,
    pub registry: &'a AdapterRegistry,
    pub cache: &'a Arc<CacheStore>,
    pub coord: &'a Arc<RefreshCoordinator>,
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
pub async fn update_contact(
    host: &ContactWriteHost<'_>,
    contact: Contact,
    before: Option<Contact>,
) -> cal_core::Result<Contact> {
    let list_id = contact.list_id.clone();
    let Some(book) = host.external(Some(&list_id))? else {
        let updated = host.local.update_contact(contact).await?;
        host.notice.contacts_changed();
        return Ok(updated);
    };
    let (ext, cache) = (book.ext.as_ref(), host.cache.as_ref());
    let updated = contact_versions::save(ext, cache, &book.account, contact, before).await;
    if let Ok(updated) = &updated {
        // Shown at once, and the next change is made from this version. The book,
        // read again, may bring nothing new then, and tell nobody.
        if let Err(err) = host.cache.put_contact(&book.account, updated) {
            tracing::warn!(?err, "a saved contact did not reach the cache");
        }
        host.notice.contacts_changed();
    }
    host.read_again(book);
    updated
}

/// Delete a contact. `list_id` is its book; without one it is the local
/// store's. Not where somebody made another one of it meanwhile
/// ([`contact_versions`]).
pub async fn delete_contact(
    host: &ContactWriteHost<'_>,
    id: &str,
    list_id: Option<&str>,
) -> cal_core::Result<()> {
    let Some(book) = host.external(list_id)? else {
        let contact = local_contact(list_id, id);
        host.local.delete_contact(&contact).await?;
        host.notice.contacts_changed();
        return Ok(());
    };
    let (ext, cache) = (book.ext.as_ref(), host.cache.as_ref());
    let deleted = contact_versions::delete(ext, cache, &book.account, book.list_id, id).await;
    host.read_again(book);
    deleted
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
    let deleted = book.ext.delete_contact_photo(&book.contact(id)).await;
    host.outdated(&book);
    deleted
}

#[cfg(test)]
#[path = "contact_save_tests.rs"]
mod tests;
