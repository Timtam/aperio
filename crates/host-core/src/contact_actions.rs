//! What you do with a contact, on the desktop and on the phone: what is asked before, the
//! write with its picture, and what is said after (DESIGN-core-frontends.md §3.36).
//!
//! The writes themselves are in [`crate::contact_save`]; here they are put into words.

use cal_core::contact_form::ContactForm;
use cal_core::contact_limits::ContactPart;
use cal_core::contact_move::{ask_losses, original_words};
use cal_core::failure_words::{write_failure_reason, Failure};
use cal_core::message::{key, Message, Sentence};
use cal_core::moved_words::ContainerNames;
use cal_core::operation::is_own_name;
use cal_core::outcome::Outcome;
use cal_core::question::{Halt, Said, Step, Sure};
use cal_core::{Contact, ContactPhoto, Error, Landed, PHOTO_STEP};
use serde::{Deserialize, Serialize};

use crate::contact_save::{
    contact_losses, create_contact, delete_contact, delete_contact_photo, set_contact_photo,
    update_contact, ContactWriteHost, PhotoChange,
};
use crate::reads::ReadHost;
use crate::waiting_words::{SavedItem, WaitingFacts};
use crate::wire::ContactListRow;

/// A contact as its editor has it.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactToSave {
    pub form: ContactForm,
    /// The contact as it was opened; none for a new one.
    pub contact: Option<Contact>,
    /// What the save makes of its picture; none leaves that as it is.
    pub photo: Option<PhotoChange>,
}

/// What became of what you did with a contact.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactDone {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The contact as it stands; a deleted one only until its deletion has arrived.
    pub contact: Option<Contact>,
}

/// What you do with contacts.
pub struct ContactActions<'a> {
    pub reads: ReadHost<'a>,
    pub writes: ContactWriteHost<'a>,
    /// The language of the books that have no name of their own.
    pub lang: &'a str,
}

impl ContactDone {
    fn of(outcome: Outcome, contact: Option<Contact>) -> Self {
        Self { outcome, contact }
    }

    fn failed(err: &Error) -> Self {
        Self::of(Outcome::failed(err), None)
    }
}

impl ContactActions<'_> {
    /// Save a contact as its editor has it, or create it.
    pub async fn save(&self, save: ContactToSave, said: &Said) -> Step<ContactDone> {
        Box::pin(self.asked_and_saved(save, said)).await.into()
    }

    async fn asked_and_saved(&self, save: ContactToSave, said: &Said) -> Result<ContactDone, Halt> {
        let ContactToSave {
            form,
            contact,
            photo,
        } = save;
        let refused = |why: Message| Ok(ContactDone::of(Outcome::refused(why), None));
        if let Some(why) = form.refused(contact.as_ref()) {
            return refused(why);
        }
        let books = self.books().await;
        let own = contact.as_ref().map(|contact| contact.list_id.as_str());
        if let Some(book) = read_only(&books, own.into_iter().chain([form.list_id.as_str()])) {
            let why = key("views.contacts.saveReadOnly").with("name", form.display_name.trim());
            return refused(why.with("book", book).into());
        }
        // A group has none.
        let photo = photo.filter(|_| !form.is_group);
        let Some(contact) = contact else {
            return Ok(self.create(&form, photo.and_then(|photo| photo.to)).await);
        };
        let names = books.into_iter().map(|row| (row.inner.id, row.inner.name));
        let names: ContainerNames = names.collect();
        let edited = form.over(&contact);
        if edited.list_id != contact.list_id {
            let losses = contact_losses(&self.writes, &edited, &contact).await;
            let mut losses = match losses {
                Ok(losses) => losses,
                Err(err) => return Ok(ContactDone::failed(&err)),
            };
            // One it gets now goes along.
            losses.retain(|loss| photo.is_none() || loss.part != ContactPart::Photo);
            let book = names.get(&edited.list_id).unwrap_or(&edited.list_id);
            let question = ask_losses(&edited.display_name, book, &losses);
            if let Some(question) = question.filter(|it| !it.is_agreed(&said.answers)) {
                return Err(Halt::Ask(question));
            }
        }
        said.goes()?;
        Ok(self.change(edited, contact, photo, &names).await)
    }

    async fn create(&self, form: &ContactForm, photo: Option<ContactPhoto>) -> ContactDone {
        let has_photo = photo.is_some();
        let new = form.as_new(None, photo);
        let done = key("actions.added").with("title", new.display_name.as_str());
        let lacks = key("dialogs.contact.createdWithoutPhoto").with("name", &*new.display_name);
        let created = create_contact(&self.writes, &form.list_id, new).await;
        let created = match created {
            Ok(created) => created,
            Err(err) => return ContactDone::failed(&err),
        };
        let outcome = match has_photo && !created.has_photo {
            true => Outcome::partly(lacks),
            false => Outcome::whole(self.saved(done, &created)),
        };
        ContactDone::of(outcome, Some(created))
    }

    /// Save `edited` over `before`, and what becomes of its picture.
    async fn change(
        &self,
        edited: Contact,
        before: Contact,
        photo: Option<PhotoChange>,
        books: &ContainerNames,
    ) -> ContactDone {
        let done = key("actions.saved").with("title", edited.display_name.as_str());
        let is_moved = edited.list_id != before.list_id;
        let id = before.id.clone();
        let saved = update_contact(&self.writes, edited, Some(before), photo.clone()).await;
        let saved = match saved {
            Ok(saved) => saved,
            Err(err) => {
                let facts = err.to_write_error();
                let of_photo = is_own_name(&id) && facts.step.as_deref() == Some(PHOTO_STEP);
                let Some(cause) = facts.cause.filter(|_| of_photo) else {
                    return ContactDone::failed(&err);
                };
                let said = Message::from(done).then(photo_failed(&Error::from(*cause)));
                return ContactDone::of(Outcome::partly(said), None);
            }
        };
        let left = original_words(&saved, books);
        if !left.0.is_empty() {
            return ContactDone::of(Outcome::partly(left), Some(saved));
        }
        let said = self.saved(done, &saved);
        // One still to be created takes it along, and so does one that is written anew
        // elsewhere.
        let went_along = is_own_name(&saved.id) || (is_moved && saved.id != id);
        let failed = match photo.filter(|_| !went_along) {
            Some(photo) => self.change_photo(&saved, photo).await.err(),
            None => None,
        };
        let outcome = match failed {
            Some(err) => Outcome::partly(said.then(photo_failed(&err))),
            None => Outcome::whole(said),
        };
        ContactDone::of(outcome, Some(saved))
    }

    async fn change_photo(&self, of: &Contact, photo: PhotoChange) -> cal_core::Result<()> {
        let (id, book) = (of.id.as_str(), Some(of.list_id.as_str()));
        match photo.to {
            Some(photo) => set_contact_photo(&self.writes, id, book, photo).await,
            None => delete_contact_photo(&self.writes, id, book).await,
        }
    }

    /// Delete a contact, once you said so.
    pub async fn remove(&self, contact: &Contact, said: &Said) -> Step<ContactDone> {
        self.asked_and_removed(contact, said).await.into()
    }

    async fn asked_and_removed(&self, contact: &Contact, said: &Said) -> Result<ContactDone, Halt> {
        let book = contact.list_id.as_str();
        let books = self.books().await;
        // A search finds some of a book no account lists. Nobody knows where to delete those.
        let is_listed = books.is_empty() || books.iter().any(|row| row.inner.id == book);
        if !is_listed || read_only(&books, [book]).is_some() {
            return Err(Halt::Refused(key("views.contacts.deleteReadOnly").into()));
        }
        let name = contact.display_name.as_str();
        said.before_deletion(|| {
            let text = key("dialogs.contact.deleteMessage").with("name", name);
            Sure::to_delete(key("dialogs.contact.deleteTitle"), text)
        })?;
        Ok(
            match delete_contact(&self.writes, &contact.id, Some(book)).await {
                Ok(waits) => {
                    let said = match &waits {
                        Some(shown) => self.waiting().of_deletion(&SavedItem::from(shown)),
                        None => key("actions.deleted").with("title", name).into(),
                    };
                    ContactDone::of(Outcome::whole(said), waits)
                }
                Err(err) => ContactDone::failed(&err),
            },
        )
    }

    async fn books(&self) -> Vec<ContactListRow> {
        let plugins = self.writes.registry.plugins();
        let books = self.reads.contact_lists(plugins, self.lang).await;
        books.unwrap_or_else(|err| {
            tracing::warn!(%err, "the address books could not be read to name them");
            Vec::new()
        })
    }

    fn waiting(&self) -> WaitingFacts {
        WaitingFacts::read(self.writes.operations, &self.reads.db.shared())
    }

    /// `done`, and that it waits where it does.
    fn saved(&self, done: Sentence, saved: &Contact) -> Message {
        let waits = self.waiting().of_saved(&[SavedItem::from(saved)], false);
        Message::from(done).then(waits)
    }
}

/// The first of the books `ids` that nothing can be written into, by its name.
fn read_only<'a>(
    books: &'a [ContactListRow],
    ids: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let book = |id| books.iter().find(|row| row.inner.id == id);
    let mut found = ids.into_iter().filter_map(book);
    let book = found.find(|row| row.inner.read_only)?;
    Some(&book.inner.name)
}

/// Behind the sentence of a contact that stands: that its picture is the one it was, or that
/// nobody knows. One is taken away before the next is sent, and an answer may get lost.
fn photo_failed(err: &Error) -> Sentence {
    let word = match err.landed() {
        Landed::Never => "photoNotChanged",
        Landed::Maybe | Landed::Partly => "photoInDoubt",
    };
    let facts = err.to_write_error();
    let cause = facts.cause.filter(|_| facts.leftover.is_some());
    let reason = match cause {
        Some(cause) => write_failure_reason(&Failure::from(&*cause)),
        None => write_failure_reason(&Failure::from(err)),
    };
    key(format!("dialogs.contact.{word}")).with("reason", reason)
}

#[cfg(test)]
mod tests {
    use cal_core::message::spoken::say;

    use super::*;

    #[test]
    fn a_picture_that_may_have_changed_is_not_said_to_be_the_old_one() {
        let said = |err: &Error| say("de", &photo_failed(err).into());
        let reason = |said: &str| {
            let from = said.split_once("Grund: ").unwrap().1;
            from.split_once(". ").unwrap().0.to_owned()
        };
        let unchanged = said(&Error::Authentication("no".into()));
        assert!(unchanged.starts_with("Das Foto ließ sich nicht ändern. Grund: "));
        let unknown = "Ob sich das Foto geändert hat, ist unklar. Grund: ";
        let lost = said(&Error::Network("timeout".into()));
        assert!(lost.starts_with(unknown), "{lost}");
        // The old one was taken away, and the new one did not arrive.
        let half = said(&Error::Authentication("no".into()).after_landed(PHOTO_STEP));
        assert!(half.starts_with(unknown), "{half}");
        assert_eq!(reason(&half), reason(&unchanged));
    }
}
