//! Address books and the people in them.

use cal_core::guests::{guest_offers, GuestOffer};
use cal_core::question::{Said, Step};
use cal_core::visibility::Visibility;
use cal_core::{Contact, ContactPhoto};
use host_core::contact_actions::{ContactActions, ContactDone, ContactToSave};
use host_core::contact_books::{BookView, ShownBook};
use host_core::contact_save;
use host_core::contact_sync::{ContactsSyncStatus, PREF_INCLUDE_READ_ONLY_ON_SYNC};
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
    /// The contacts to invite that match what is `typed`, asked of every account that has
    /// some.
    Lookup guest_offers(typed: String, guests: Vec<String>) -> Vec<GuestOffer> =
        (host.reads().search_contacts(&typed).await)
            .map(|found| guest_offers(&found, &guests, &typed));
    /// Save a contact as its editor has it, or create one. A book without a name of
    /// its own is called by its name in `lang`.
    Send save_contact(save: ContactToSave, said: Said, lang: Option<String>) -> Step<ContactDone> =
        Ok::<_, HostError>(host.contact_actions(lang.as_deref()).save(save, &said).await);
    /// Delete a contact, once `said` agrees to it.
    Send delete_contact(contact: Contact, said: Said) -> Step<ContactDone> =
        Ok::<_, HostError>(host.contact_actions(None).remove(&contact, &said).await);
    /// The picture of a contact, asked of its provider.
    Lookup get_contact_photo(id: String, list_id: Option<String>) -> Option<ContactPhoto> =
        contact_save::contact_photo(&host.contact_writes(), &id, list_id.as_deref()).await;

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
    fn contact_actions<'a>(&'a self, lang: Option<&'a str>) -> ContactActions<'a> {
        ContactActions {
            reads: self.reads(),
            writes: self.contact_writes(),
            lang: lang.unwrap_or(FALLBACK_LANG),
        }
    }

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

    async fn sync_contacts(&self, include_read_only: Option<bool>) -> bool {
        let all =
            include_read_only.unwrap_or_else(|| self.contact_sync.read_include_read_only_on_sync());
        self.cache_refresher.warm_contacts(all).await
    }
}
