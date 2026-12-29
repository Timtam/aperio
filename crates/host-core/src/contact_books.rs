//! The contacts as a view lists them: under their address books, each book's by name.

use cal_core::message::{key, Message};
use cal_core::visibility::{SourceKind, Visibility};
use cal_core::{compare_names, CollationLanguage, Contact};
use plugin_core::PluginManager;
use serde::Serialize;
use tracing::warn;

use crate::reads::ReadHost;
use crate::registry::LOCAL_ID;
use crate::wire::ContactListRow;

/// An address book and those of its contacts that are to be shown.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ShownBook {
    pub id: String,
    /// "Family (3 contacts)".
    pub heading: Message,
    /// `None` of a book that is not listed.
    pub name: Option<String>,
    pub account_id: Option<String>,
    pub read_only: bool,
    pub contacts: Vec<Contact>,
}

/// Whose books, and how they are listed.
pub struct BookView<'a> {
    pub plugins: &'a PluginManager,
    /// Which books this device shows.
    pub visibility: &'a Visibility,
    pub language: &'a str,
}

impl BookView<'_> {
    /// Every book with all its contacts, an empty one too.
    pub async fn all(&self, reads: &ReadHost<'_>) -> cal_core::Result<Vec<ShownBook>> {
        let mut books = Vec::new();
        let mut listed = self.in_order(reads).await?;
        listed.retain(|row| self.shows(&row.inner.id, row.inner.read_only));
        for book in listed {
            // One book that cannot be read takes no other with it.
            let contacts = reads.contacts(&book.inner.id).await.unwrap_or_else(|err| {
                warn!(book = %book.inner.id, ?err, "the contacts of a book are missing");
                Vec::new()
            });
            books.push(self.shown(Some(book), contacts));
        }
        Ok(books)
    }

    /// The contacts that match `query`, asked of every account that has some.
    pub async fn found(
        &self,
        reads: &ReadHost<'_>,
        query: &str,
    ) -> cal_core::Result<Vec<ShownBook>> {
        let mut listed = self.in_order(reads).await?;
        let mut found = reads.search_contacts(query).await?;
        let is_hidden = |book: &str| {
            let known = listed.iter().find(|row| row.inner.id == book);
            !self.shows(book, known.is_some_and(|row| row.inner.read_only))
        };
        found.retain(|contact| !is_hidden(&contact.list_id));
        listed.retain(|row| self.shows(&row.inner.id, row.inner.read_only));
        let mut books = Vec::new();
        for book in listed {
            let (its_own, others) = found
                .into_iter()
                .partition(|contact| contact.list_id == book.inner.id);
            found = others;
            books.push(self.shown(Some(book), its_own));
        }
        books.push(self.shown(None, found));
        books.retain(|book| !book.contacts.is_empty());
        Ok(books)
    }

    fn shows(&self, book: &str, read_only: bool) -> bool {
        self.visibility.shows(SourceKind::Contacts, book, read_only)
    }

    /// Those of this device first, then those that can be written to. A directory with
    /// thousands of people comes last: the books somebody keeps would be hard to reach
    /// below it.
    async fn in_order(&self, reads: &ReadHost<'_>) -> cal_core::Result<Vec<ContactListRow>> {
        let mut listed = reads.contact_lists(self.plugins, self.language).await?;
        listed.sort_by_key(|book| (book.inner.read_only, book.account_id != LOCAL_ID));
        Ok(listed)
    }

    fn shown(&self, book: Option<ContactListRow>, mut contacts: Vec<Contact>) -> ShownBook {
        let language = CollationLanguage::from_tag(self.language);
        contacts.sort_by(|a, b| compare_names(&a.display_name, &b.display_name, language));
        let count = u32::try_from(contacts.len()).unwrap_or(u32::MAX);
        let Some(ContactListRow { inner, account_id }) = book else {
            return ShownBook {
                id: String::new(),
                heading: key("views.contacts.groupOrphans")
                    .with("count", count)
                    .into(),
                name: None,
                account_id: None,
                // Nobody knows where a change of it would go.
                read_only: true,
                contacts,
            };
        };
        let heading = key("views.contacts.groupLabel").with("name", inner.name.as_str());
        ShownBook {
            id: inner.id,
            heading: heading.with("count", count).into(),
            name: Some(inner.name),
            account_id: Some(account_id),
            read_only: inner.read_only,
            contacts,
        }
    }
}
