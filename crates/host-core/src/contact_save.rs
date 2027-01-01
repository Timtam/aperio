//! Creating, changing and deleting a contact, its photo included: the one
//! write path of both hosts.
//!
//! Contacts are not on the sync log: those of the local store stay on this
//! device, an external book's provider brings them to the others itself.
//!
//! One you create while its provider cannot take it waits with its picture
//! ([`crate::operations`]), under a name of Aperio's own until it stands. Whatever is done
//! to it by that name meanwhile is done to what waits.

use std::collections::HashSet;
use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::contact_diff::{laid_over, with_untold};
use cal_core::contact_limits::{left_out, ContactLimit, ContactLimits, ContactLoss, ContactPart};
use cal_core::operation::{is_own_name, Next, PendingMark, SavedBy, Subject};
use cal_core::{
    Contact, ContactPhoto, ContactsFeature, Error, GroupMember, ItemRef, Landed, NewContact,
    OriginalDeletion, OriginalLeft, PHOTO_STEP,
};
use serde::Deserialize;

use crate::cache::{
    refresh_contacts, spawn_item_refresh, CacheObserver, CacheStore, RefreshCoordinator, SyncScope,
};
use crate::contact_versions::{self, Leaving};
use crate::moves::original_left;
use crate::operations::{
    key_of_new, Along, ItemBegun, ItemSent, Meant, Operations, Replaces, Turn,
};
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
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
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

    /// What `book` has no place for, as it was last read.
    fn limits(&self, book: &Book<'_>) -> cal_core::Result<ContactLimits> {
        let books = self.cache.read_contact_lists(&book.account);
        let books = books.map_err(|err| Error::internal(err.to_string()))?;
        let found = books.into_iter().find(|it| it.id == book.list_id);
        Ok(found.map(|book| book.limits).unwrap_or_default())
    }

    /// Of `members`, those that can be in a group of the book `target` (`None`: one of this
    /// device), and the others.
    fn members_there(
        &self,
        target: Option<&Book<'_>>,
        members: Option<&[GroupMember]>,
    ) -> cal_core::Result<(Vec<GroupMember>, Vec<GroupMember>)> {
        let members = members.unwrap_or_default().to_vec();
        let mut known: Option<HashSet<String>> = None;
        if let Some(book) = target.filter(|_| !members.is_empty()) {
            let limits = self.limits(book)?;
            if limits
                .group
                .contains(&ContactLimit::none(ContactPart::Members))
            {
                return Ok((Vec::new(), members));
            }
            if limits.members_are_contacts {
                let unread = |err: crate::db::DbError| Error::internal(err.to_string());
                let mut emails = HashSet::new();
                for list in self
                    .cache
                    .read_contact_lists(&book.account)
                    .map_err(unread)?
                {
                    let people = self.cache.shown_contacts(&book.account, &list.id);
                    let people = people.map_err(unread)?.into_iter();
                    let of_them = people
                        .filter(|it| it.members.is_none())
                        .flat_map(|it| it.emails);
                    emails.extend(of_them.map(|email| email.value.trim().to_lowercase()));
                }
                known = Some(emails);
            }
        }
        let is_there = |member: &GroupMember| {
            let email = member.email.trim();
            let is_known = |known: &HashSet<String>| known.contains(&email.to_lowercase());
            !email.is_empty() && known.as_ref().is_none_or(is_known)
        };
        Ok(members.into_iter().partition(is_there))
    }

    /// `contact`, saved over `before`, over all that `book` holds of it now, and it as a
    /// listing of the book has it. What somebody else changed since it was opened goes along.
    /// `None` where the book cannot be read and has told everything, or has none of it yet.
    async fn as_it_leaves(
        &self,
        book: &Book<'_>,
        contact: &Contact,
        before: &Contact,
    ) -> cal_core::Result<Option<(Contact, Contact)>> {
        let (account, list) = (book.account.as_str(), book.list_id);
        let id = self
            .operations
            .named_now::<Contact>(account, list, &contact.id);
        if is_own_name(&id) {
            return Ok(None);
        }
        let Some(seen) = self.operations.original::<Contact>((account, list), &id) else {
            return Ok(None);
        };
        let leaving = contact_versions::leaving(book.ext.as_ref(), list, &seen).await?;
        let Some(Leaving { whole, listed }) = leaving else {
            return Ok(None);
        };
        self.operations
            .was_read_again((account, list), &seen, &listed);
        // What you changed before, and still waits.
        let shown = contact_versions::shown(self.cache, account, list, &id);
        let shown = shown.map_or_else(|| seen.clone(), as_kept);
        let now = laid_over(&shown, &seen, &listed);
        let over = now.and_then(|now| laid_over(contact, before, &now));
        let over = over.ok_or_else(changed_since)?;
        // What a listing leaves out is no change of anybody.
        let mut over = with_untold(over, &listed, &whole);
        over.list_id.clone_from(&contact.list_id);
        Ok(Some((over, listed)))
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

    /// An error where the contact `id` is not shown in the book `list` any more, as its copy
    /// waits to take its place: whoever changes it still had it open.
    fn still_here(&self, account: &str, list: &str, id: &str) -> cal_core::Result<()> {
        match (self.operations).is_moved_away::<Contact>(account, list, id) {
            true => Err(moved_away()),
            false => Ok(()),
        }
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
    contact: NewContact,
) -> cal_core::Result<Contact> {
    let Some(book) = host.external(Some(list_id))? else {
        let created = host.local.create_contact(list_id, contact).await?;
        host.notice.contacts_changed();
        return Ok(created);
    };
    let (created, _) = create_in(host, book, contact, None).await?;
    Ok(created)
}

/// Create `contact` in `book`, or keep it to be created later. Where it stands and takes the
/// place of another one, with the deletion of that: the caller sends it.
async fn create_in(
    host: &ContactWriteHost<'_>,
    book: Book<'_>,
    mut contact: NewContact,
    replaces: Option<Replaces<'_, Contact>>,
) -> cal_core::Result<(Contact, Option<ItemSent>)> {
    contact.photo = contact.photo.filter(|photo| !photo.data.is_empty());
    let (operations, list_id) = (host.operations, book.list_id);
    let new = operations.new_contact(list_id, contact.clone());
    // It is looked for by this where the answer got lost.
    contact.key = key_of_new(&new.id);
    let along = Along {
        photo: contact.photo.as_ref(),
        replaces,
        ..Along::default()
    };
    let begun = operations.begin_new(&book.account, list_id, new, along, Meant::default())?;
    let sent = match begun {
        ItemBegun::Waits((shown, _)) => {
            host.notice.contacts_changed();
            return Ok((*shown, None));
        }
        ItemBegun::Goes { sent, .. } => sent,
    };
    let has_photo = contact.photo.is_some() && contact.members.is_none();
    let members = members_of(contact.members.as_ref());
    match book.ext.create_contact(list_id, contact).await {
        Ok(mut created) => {
            let is_whole = (created.has_photo || !has_photo)
                && members_of(created.members.as_ref()) >= members;
            let next = match is_whole {
                true => operations.new_saved(&sent, &created),
                // Only what it was to take the place of has the rest, so that stays.
                false => {
                    operations.copy_saved(&sent, &created);
                    None
                }
            };
            created.was = sent.own_name();
            host.read_again(book);
            Ok((created, next))
        }
        Err(err) => match host.failed(book, &sent, &err) {
            Some(shown) => Ok((shown, None)),
            None => Err(err),
        },
    }
}

/// What would be lost of `contact`, saved over `before`, were it moved from the book of that
/// one to its own: what the new book has no place for, and what the old one does not hand out.
pub async fn contact_losses(
    host: &ContactWriteHost<'_>,
    contact: &Contact,
    before: &Contact,
) -> cal_core::Result<Vec<ContactLoss>> {
    let source = host.external(Some(&before.list_id))?;
    let whole = match &source {
        Some(book) => host.as_it_leaves(book, contact, before).await?,
        None => None,
    };
    let contact = whole.as_ref().map_or(contact, |(whole, _)| whole);
    let mut lost = Vec::new();
    if let (Some(book), true) = (&source, contact.has_photo) {
        if !host.limits(book)?.pictures_untold
            && contact_photo(host, &contact.id, Some(book.list_id))
                .await?
                .is_none()
        {
            let (part, values) = (ContactPart::Photo, Vec::new());
            lost.push(ContactLoss { part, values });
        }
    }
    let target = host.external(Some(&contact.list_id))?;
    let limits = target.as_ref().map(|book| host.limits(book)).transpose()?;
    let limits = limits.unwrap_or_default();
    lost.extend(left_out(contact, &limits));
    if !lost.iter().any(|loss| loss.part == ContactPart::Members) {
        let (_, left) = host.members_there(target.as_ref(), contact.members.as_deref())?;
        // Whom nobody knows is nobody's loss.
        let named = left.iter().map(GroupMember::called);
        let values: Vec<String> = named.filter(|name| !name.is_empty()).collect();
        if !values.is_empty() {
            let part = ContactPart::Members;
            lost.push(ContactLoss { part, values });
        }
    }
    Ok(lost)
}

/// Save an edited contact. In another book than it was opened in it is moved there
/// ([`move_contact`]). `before` is the contact as the editor
/// opened it: where somebody else changed it since, the edit goes over what stands
/// there now, and is refused with nothing written where both changed the same thing
/// ([`contact_versions`]).
///
/// Where its provider cannot be reached the edit waits ([`Operations`]): the
/// contact as it is shown from here on, which says so ([`Contact::pending`]).
///
/// `photo` is what the same save makes of its picture. It is taken along only where the
/// contact is still to be created (its id is its own name, [`Contact::was`], then), so that
/// it goes out as you left it, and where it is moved. Of one that stands,
/// [`set_contact_photo`] writes it afterwards.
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
    let from = before.as_ref().map(|before| before.list_id.clone());
    let from = from.filter(|from| *from != contact.list_id);
    if let (Some(from), Some(before)) = (from, before.as_ref()) {
        if is_own_name(&contact.id) {
            return create_elsewhere(host, contact, before, &from, photo.as_ref()).await;
        }
        let is_here = |list: &str| host.external(Some(list)).map(|book| book.is_none());
        // On this device it is one row that is of another book from here on.
        if !(is_here(&from)? && is_here(&contact.list_id)?) {
            return move_contact(host, contact, before, &from, photo).await;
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
    host.still_here(&book.account, &list_id, &id)?;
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

/// Move `contact`, saved over `before`, from the book `from` to its own. It is created there
/// FIRST, so that a move that fails halfway leaves two rather than none. The original goes
/// after that, now or once its provider takes that. One that is still there is said on the
/// contact returned ([`Contact::original_left_in`]), and is no error, which would invite moving
/// it again.
///
/// Where the other book cannot take it now it waits: the contact as it is shown from here on.
/// Its original is not shown on this device until then, and goes once the copy stands.
///
/// Its picture goes along. Where that cannot be read nothing is moved, and where the other
/// provider does not take it the original stays: nothing else would have it.
async fn move_contact(
    host: &ContactWriteHost<'_>,
    contact: Contact,
    before: &Contact,
    from: &str,
    photo: Option<PhotoChange>,
) -> cal_core::Result<Contact> {
    let operations = host.operations;
    let source = host.external(Some(from))?;
    let target = host.external(Some(&contact.list_id))?;
    let account = source.as_ref().map_or(LOCAL_ID, |book| &book.account);
    let (id, _turn) = match &source {
        Some(book) => host.turn_now(book, &contact.id).await,
        None => {
            let turn = operations.turn_of(Subject::Contact, LOCAL_ID, &contact.id);
            (contact.id.clone(), turn.await)
        }
    };
    host.still_here(account, from, &id)?;
    if let Some(err) = source.as_ref().and_then(|it| host.not_there_yet(it, &id)) {
        return Err(err);
    }
    let seen = operations.original::<Contact>((account, from), &id);
    let seen = seen.ok_or_else(|| Error::NotFound("the contact to move is gone".into()))?;
    let contact = Contact {
        id: id.clone(),
        ..contact.clone()
    };
    let leaves = match &source {
        Some(book) => host.as_it_leaves(book, &contact, before).await?,
        None => None,
    };
    let (mut over, seen) = match leaves {
        Some(leaves) => leaves,
        // Its book cannot be read now: what was read of it last goes.
        None => {
            let shown = source
                .as_ref()
                .and_then(|book| contact_versions::shown(host.cache, &book.account, from, &id));
            let shown = as_kept(shown.unwrap_or_else(|| seen.clone()));
            let over = laid_over(&contact, before, &shown).ok_or_else(changed_since)?;
            (over, seen)
        }
    };
    let photo = match photo {
        Some(photo) => photo.to,
        // One that is only an address was said before ([`contact_losses`]).
        None if over.has_photo => contact_photo(host, &id, Some(from)).await?,
        None => None,
    };
    let has_photo = photo.as_ref().is_some_and(|photo| !photo.data.is_empty());
    let has_photo = has_photo && over.members.is_none();
    // Those that cannot be members there were said before, too.
    let (members, _) = host.members_there(target.as_ref(), over.members.as_deref())?;
    let sent = members_of(Some(&members));
    over.members = over.members.map(|_| members);
    let new = NewContact::copy_of(&over, photo);
    let is_there = target.is_some();
    let (mut created, deletion) = match target {
        Some(book) => {
            let replaces = Replaces {
                account,
                list: from,
                item: &seen,
                apart: &[],
                yours: &[],
                unread: false,
            };
            create_in(host, book, new, Some(replaces)).await?
        }
        None => {
            let created = host.local.create_contact(&contact.list_id, new).await?;
            host.notice.contacts_changed();
            (created, None)
        }
    };
    if created.pending.is_some() {
        return Ok(created);
    }
    let left = |deletion| {
        let container = from.to_owned();
        Some(OriginalLeft {
            container,
            deletion,
        })
    };
    created.original_left_in = match (source, deletion) {
        _ if has_photo && !created.has_photo => left(OriginalDeletion::Kept),
        _ if members_of(created.members.as_ref()) < sent => left(OriginalDeletion::Kept),
        (Some(book), Some(sent)) => original_goes(host, book, &seen, &sent).await,
        // It goes out with what waits of it already.
        (Some(_), None) if is_there => left(OriginalDeletion::Waits),
        (Some(book), None) => {
            let how = Meant {
                by: SavedBy::Aperio,
                tells: false,
            };
            let begun =
                operations.begin_item(&book.account, from, &id, Next::<Contact>::Delete, None, how);
            match begun {
                Ok(ItemBegun::Goes { sent, .. }) => original_goes(host, book, &seen, &sent).await,
                Ok(ItemBegun::Waits(_)) => left(OriginalDeletion::Waits),
                Err(err) => still_there(from, &err),
            }
        }
        (None, _) => match host.local.delete_contact_sync(&id) {
            Ok(()) | Err(Error::NotFound(_)) => None,
            Err(err) => still_there(from, &err),
        },
    };
    host.notice.contacts_changed();
    Ok(created)
}

/// Send the deletion `sent` of the original of a moved contact, which stood in `book` as it was
/// `copied`. `Some` where it is still there.
async fn original_goes(
    host: &ContactWriteHost<'_>,
    book: Book<'_>,
    copied: &Contact,
    sent: &ItemSent,
) -> Option<OriginalLeft> {
    let from = book.list_id;
    let err = match contact_versions::delete_original(book.ext.as_ref(), from, copied).await {
        Ok(()) | Err(Error::NotFound(_)) => {
            host.operations.item_saved::<Contact>(sent, None);
            host.read_again(book);
            return None;
        }
        Err(err) => err,
    };
    let Some(shown) = host.failed(book, sent, &err) else {
        return still_there(from, &err);
    };
    Some(OriginalLeft {
        container: from.to_owned(),
        deletion: match shown.pending {
            Some(PendingMark::NotSaved) => OriginalDeletion::Refused,
            _ => OriginalDeletion::Waits,
        },
    })
}

fn still_there(from: &str, err: &Error) -> Option<OriginalLeft> {
    tracing::warn!(%err, "the original of a moved contact may still be there");
    Some(original_left(from, err))
}

/// How many members a group has.
fn members_of(members: Option<&Vec<GroupMember>>) -> usize {
    members.map_or(0, Vec::len)
}

fn changed_since() -> Error {
    Error::Conflict("the contact to move was changed since it was opened".into())
}

fn moved_away() -> Error {
    Error::NotFound("the contact was moved to another address book".into())
}

/// `contact`, saved over `before`, which no provider has yet and that waits in the book
/// `from`, is to be created in its own book instead. Refused where it may be on its way
/// already: it would stand in both. On this device it stands at once.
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
    let mut new = new.map_err(internal)?.ok_or_else(not_alone)?;
    if let Some(photo) = photo {
        new.photo.clone_from(&photo.to);
    }
    let created = host.local.create_contact(&contact.list_id, new).await?;
    let to = (LOCAL_ID, contact.list_id.as_str(), created.id.as_str());
    operations.went_elsewhere::<Contact>((place.0, place.1, &id), to, false);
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
    host.still_here(&book.account, book.list_id, id)?;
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
        original_left_in: None,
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
