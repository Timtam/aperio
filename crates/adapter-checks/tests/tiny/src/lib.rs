//! An adapter of nobody: one address book with nobody in it.

use async_trait::async_trait;
use cal_core::{
    Contact, ContactLimits, ContactList, ContactPhoto, ContactsFeature, Error, ItemRef, NewContact,
    Result,
};

pub struct Tiny;

fn nobody<T>() -> Result<T> {
    Err(Error::unreached("nobody is there"))
}

#[async_trait]
impl ContactsFeature for Tiny {
    async fn list_contact_lists(&self) -> Result<Vec<ContactList>> {
        Ok(vec![ContactList {
            id: "all".into(),
            name: "Everybody".into(),
            name_key: Some("list.all".into()),
            color: None,
            color_label: None,
            read_only: true,
            limits: ContactLimits::default(),
        }])
    }
    async fn get_contacts(&self, _: &str) -> Result<Vec<Contact>> {
        Ok(Vec::new())
    }
    async fn search_contacts(&self, _: &str) -> Result<Vec<Contact>> {
        Ok(Vec::new())
    }
    async fn create_contact(&self, _: &str, _: NewContact) -> Result<Contact> {
        nobody()
    }
    async fn update_contact(&self, _: Contact) -> Result<Contact> {
        nobody()
    }
    async fn delete_contact(&self, _: &ItemRef) -> Result<()> {
        nobody()
    }
    // One of those the trait has a default for: without its slot, nobody would see a picture.
    async fn get_contact_photo(&self, _: &str) -> Result<Option<ContactPhoto>> {
        nobody()
    }
}
