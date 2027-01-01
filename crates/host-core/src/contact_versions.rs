//! Changing and deleting a contact of a provider over the version the user saw, as
//! [`crate::event_versions`] does for an event.
//!
//! Where the provider holds another version by now, it writes nothing, and the book
//! is read again: no provider's adapter reads a single contact. A save is laid over
//! what stands there ([`laid_over`]). Often nobody else changed anything the user
//! sees: the picture was set a moment ago, which is a write of its own.

use cal_core::change::{Change, Remaining};
use cal_core::contact_diff::{laid_over, still_the_one_to_delete};
use cal_core::{Contact, ContactsFeature, Error, ItemRef};

use crate::cache::{changes_since, native_id, same_contact, CacheStore};

/// How often a write goes out: each time but the first because somebody changed
/// the contact between the read and the write.
const TRIES: usize = 3;

/// A contact as its provider holds it now.
enum Now {
    Standing(Box<Contact>),
    Gone,
    /// Its book could not be read.
    Unknown,
}

async fn as_it_is_now(adapter: &dyn ContactsFeature, book: &str, id: &str) -> Now {
    let (rows, unread) = match whole_book(adapter, book).await {
        Ok(read) => read,
        Err(err) => {
            tracing::warn!(%err, book, "the book of a changed contact could not be read again");
            return Now::Unknown;
        }
    };
    match rows.into_iter().find(|row| same_contact(&row.id, id)) {
        Some(row) => Now::Standing(Box::new(row)),
        None if unread.iter().any(|unread| unread == native_id(id)) => Now::Unknown,
        None => Now::Gone,
    }
}

/// Every contact of `book`, and the native ids of those that are there and did not read.
async fn whole_book(
    adapter: &dyn ContactsFeature,
    book: &str,
) -> cal_core::Result<(Vec<Contact>, Vec<String>)> {
    let all = adapter.get_contacts_delta(book, None);
    Ok(match changes_since(adapter.offers_changes(), all).await? {
        Some(all) => (all.changes, all.unfetched),
        None => (adapter.get_contacts(book).await?, Vec::new()),
    })
}

fn gone(id: &str) -> Error {
    Error::NotFound(format!(
        "the contact '{id}' is not at its provider any more"
    ))
}

/// A contact that is to go to another book, as its provider holds it now.
pub(crate) struct Leaving {
    /// With what a listing of its book does not tell.
    pub whole: Contact,
    /// As a listing has it: what it is compared with once it is deleted.
    pub listed: Contact,
}

/// `seen`, a contact of `book` as the cache holds it, as it is now. `None` where its book
/// cannot be read, and a listing tells everything: then `seen` is all there is to go by.
pub(crate) async fn leaving(
    adapter: &dyn ContactsFeature,
    book: &str,
    seen: &Contact,
) -> cal_core::Result<Option<Leaving>> {
    let listed = match as_it_is_now(adapter, book, &seen.id).await {
        Now::Standing(now) => *now,
        Now::Gone => return Err(gone(&seen.id)),
        Now::Unknown => {
            let listed = seen.clone();
            let whole = adapter.whole_contact(seen).await?;
            return Ok(whole.map(|whole| Leaving { whole, listed }));
        }
    };
    let whole = adapter.whole_contact(&listed).await?;
    let whole = whole.unwrap_or_else(|| listed.clone());
    Ok(Some(Leaving { whole, listed }))
}

/// The contact `id` as its book shows it, with the changes that wait.
pub(crate) fn shown(cache: &CacheStore, account: &str, book: &str, id: &str) -> Option<Contact> {
    let rows = cache.shown_contacts(account, book);
    let rows = rows.unwrap_or_else(|err| {
        tracing::warn!(?err, "reading a contact as its book shows it failed");
        Vec::new()
    });
    rows.into_iter().find(|row| row.id == id)
}

/// What the cache holds of a contact.
fn cached(cache: &CacheStore, account: &str, book: &str, id: &str) -> Option<Contact> {
    let read = cache.read_contact(account, book, id);
    read.unwrap_or_else(|err| {
        tracing::warn!(?err, "reading the cached contact before its write failed");
        None
    })
}

/// Save `edit` at its provider. `before` is the contact as the editor opened it;
/// without one, what the cache holds under the edit's own version counts as that.
///
/// Without a version the edit is written as it is, and without a copy a changed
/// contact is refused. Where the provider turns away the very version it names
/// itself, it is asked without one.
pub(crate) async fn save(
    adapter: &dyn ContactsFeature,
    cache: &CacheStore,
    account: &str,
    edit: Contact,
    before: Option<Contact>,
) -> cal_core::Result<Contact> {
    let mut contact = edit;
    let book = contact.list_id.clone();
    let held = cached(cache, account, &book, &contact.id);
    let mut opened = before.into_iter().chain(held).find(|row| {
        contact.etag.is_some() && row.etag == contact.etag && same_contact(&row.id, &contact.id)
    });
    for tries_left in (0..TRIES).rev() {
        let refused = match adapter.update_contact(contact.clone()).await {
            Err(err) if tries_left > 0 && matches!(err, Error::Conflict(_)) => err,
            answered => return answered,
        };
        let Some(seen) = opened.take() else {
            return Err(refused);
        };
        match as_it_is_now(adapter, &book, &contact.id).await {
            Now::Standing(now) => {
                let Some(over) = laid_over(&contact, &seen, &now) else {
                    return Err(refused);
                };
                let contradicts = now.etag == contact.etag;
                contact = over;
                if contradicts {
                    contact.etag = None;
                }
                opened = Some(*now);
            }
            Now::Gone => return Err(gone(&contact.id)),
            Now::Unknown => return Err(refused),
        }
    }
    unreachable!("the last try returns")
}

/// Delete the contact `id` of `book` at its provider, as the user saw it: as the
/// cache holds it. One that is gone already is deleted.
pub(crate) async fn delete(
    adapter: &dyn ContactsFeature,
    cache: &CacheStore,
    account: &str,
    book: &str,
    id: &str,
) -> cal_core::Result<()> {
    match cached(cache, account, book, id) {
        Some(seen) => delete_seen(adapter, book, &seen, still_the_one_to_delete).await,
        None => adapter.delete_contact(&ItemRef::new(book, id)).await,
    }
}

/// Delete `copied` of `book` at its provider, which was moved to another book: it goes only
/// as it was copied, as nothing else has what somebody else changed since.
pub(crate) async fn delete_original(
    adapter: &dyn ContactsFeature,
    book: &str,
    copied: &Contact,
) -> cal_core::Result<()> {
    let is_as_copied = |now: &Contact, copied: &Contact| match Change::deletion(copied.clone())
        .remaining_of_moved(Some(now))
    {
        Remaining::Send(_) => true,
        Remaining::Nothing | Remaining::Ask(_) | Remaining::Gone => false,
    };
    delete_seen(adapter, book, copied, is_as_copied).await
}

/// Delete `seen` of `book`, unless it `goes` no more as it stands there now.
async fn delete_seen(
    adapter: &dyn ContactsFeature,
    book: &str,
    seen: &Contact,
    goes: impl Fn(&Contact, &Contact) -> bool,
) -> cal_core::Result<()> {
    let mut item = ItemRef::new(book, &seen.id);
    item.version.clone_from(&seen.etag);
    for _ in 1..TRIES {
        let refused = match adapter.delete_contact(&item).await {
            Err(err) if matches!(err, Error::Conflict(_)) => err,
            answered => return answered,
        };
        match as_it_is_now(adapter, book, &seen.id).await {
            Now::Standing(now) if goes(&now, seen) => {
                let named = item.version.take();
                item.id.clone_from(&now.id);
                item.version = now.etag.filter(|etag| named.as_ref() != Some(etag));
            }
            Now::Gone => return Ok(()),
            _ => return Err(refused),
        }
    }
    adapter.delete_contact(&item).await
}

#[cfg(test)]
#[path = "contact_versions_tests.rs"]
mod tests;
