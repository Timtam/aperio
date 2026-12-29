//! Address books and the people in them.

use cal_core::contact_limits::ContactLoss;
use cal_core::visibility::Visibility;
use cal_core::{ColorLabelId, Contact, ContactPhoto, NewContact};
use host_core::contact_books::{BookView, ShownBook};
use host_core::contact_save::{self, PhotoChange};
use host_core::contact_sync::{ContactsSyncStatus, PREF_INCLUDE_READ_ONLY_ON_SYNC};
use host_core::registry::LOCAL_ID;
use host_core::user_prefs::UserPrefsRepo;
use host_core::wire::ContactListRow;
use plugin_core::FALLBACK_LANG;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { ContactCalls, host;
    /// Every address book with its account and what can be done in it, one its
    /// provider has no name for named in `lang`.
    Read list_contact_lists(lang: Option<String>) -> Vec<ContactListRow> =
        host.reads()
            .contact_lists(&host.plugin_manager, lang.as_deref().unwrap_or(FALLBACK_LANG))
            .await;
    /// The contacts of this device and of the accounts by address book, of the
    /// books this device shows.
    Read contact_books(language: String) -> Vec<ShownBook> = host.contact_books(&language).await;
    /// Those that match, asked of every account that has some: of the books this
    /// device shows, and of every directory.
    Lookup found_contacts(query: String, language: String) -> Vec<ShownBook> =
        host.found_contacts(&query, &language).await;
    /// The contacts of one address book.
    Read get_contacts(list_id: String) -> Vec<Contact> = host.reads().contacts(&list_id).await;
    /// The contacts that match, asked of every account that has some.
    Lookup search_contacts(query: String) -> Vec<Contact> =
        host.reads().search_contacts(&query).await;
    Send create_contact(list_id: String, contact: NewContact) -> Contact =
        contact_save::create_contact(&host.contact_writes(), &list_id, contact).await;
    /// Save a contact. `before` is the contact as the editor opened it: what
    /// somebody else changed since stays. `photo` is what the save makes of the
    /// picture, where the contact is still to be created.
    Send update_contact(
        contact: Contact,
        before: Option<Contact>,
        photo: Option<PhotoChange>,
    ) -> Contact =
        contact_save::update_contact(&host.contact_writes(), contact, before, photo).await;
    /// What `contact` would lose, saved over `before`, by moving to its book.
    Read contact_losses(contact: Contact, before: Contact) -> Vec<ContactLoss> =
        contact_save::contact_losses(&host.contact_writes(), &contact, &before).await;
    /// Delete a contact of the book `list_id`, or of this device without one.
    /// It comes back as it is shown where the deletion waits for its provider.
    Send delete_contact(id: String, list_id: Option<String>) -> Option<Contact> =
        contact_save::delete_contact(&host.contact_writes(), &id, list_id.as_deref()).await;
    /// The picture of a contact, asked of its provider.
    Lookup get_contact_photo(id: String, list_id: Option<String>) -> Option<ContactPhoto> =
        contact_save::contact_photo(&host.contact_writes(), &id, list_id.as_deref()).await;
    Send set_contact_photo(id: String, list_id: Option<String>, photo: ContactPhoto) -> () =
        contact_save::set_contact_photo(&host.contact_writes(), &id, list_id.as_deref(), photo)
            .await;
    Send delete_contact_photo(id: String, list_id: Option<String>) -> () =
        contact_save::delete_contact_photo(&host.contact_writes(), &id, list_id.as_deref()).await;
    /// Create an address book on this device.
    Send create_contact_list(name: String, color_label: Option<String>) -> ContactListRow =
        host.create_contact_list(&name, color_label);
    Send delete_contact_list(id: String) -> () = host.containers().delete_contact_list(&id);

    /// Read the contacts of every account again, those that cannot be changed
    /// too where that is set or asked for here. `false` where a pass was under
    /// way already.
    Slow sync_contacts_now(include_read_only: Option<bool>) -> bool =
        Ok::<_, HostError>(host.sync_contacts(include_read_only).await);
    /// When the contacts were last read, and whether they are being read now.
    Read get_contacts_sync_status() -> ContactsSyncStatus =
        Ok::<_, HostError>(host.contact_sync.status());
    /// Whether a pass also reads the address books that cannot be changed. For
    /// this device alone.
    Short set_contacts_include_read_only_on_sync(enabled: bool) -> () =
        UserPrefsRepo::new(&host.db.shared())
            .set(PREF_INCLUDE_READ_ONLY_ON_SYNC, if enabled { "true" } else { "false" })
            .map_err(HostError::internal);
    /// Forget the contacts that were read, but for those with a change that
    /// waits. The next look, or pass, reads them anew. Of how many accounts
    /// something was forgotten.
    Short clear_contacts_cache() -> usize = host.reads().clear_contacts().await;
}

impl Host {
    async fn contact_books(&self, language: &str) -> HostResult<Vec<ShownBook>> {
        let visibility = self.visibility()?;
        let view = self.book_view(&visibility, language);
        Ok(view.all(&self.reads()).await?)
    }

    async fn found_contacts(&self, query: &str, language: &str) -> HostResult<Vec<ShownBook>> {
        let visibility = self.visibility()?;
        let view = self.book_view(&visibility, language);
        Ok(view.found(&self.reads(), query).await?)
    }

    fn book_view<'a>(&'a self, visibility: &'a Visibility, language: &'a str) -> BookView<'a> {
        BookView {
            plugins: &self.plugin_manager,
            visibility,
            language,
        }
    }

    fn create_contact_list(
        &self,
        name: &str,
        color_label: Option<String>,
    ) -> HostResult<ContactListRow> {
        let colour = color_label.map(ColorLabelId);
        Ok(ContactListRow {
            inner: self.containers().create_contact_list(name, colour)?,
            account_id: LOCAL_ID.to_string(),
        })
    }

    async fn sync_contacts(&self, include_read_only: Option<bool>) -> bool {
        let all =
            include_read_only.unwrap_or_else(|| self.contact_sync.read_include_read_only_on_sync());
        self.cache_refresher.warm_contacts(all).await
    }
}
