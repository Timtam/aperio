//! `FfiContactsAdapter` — `cal_core::ContactsFeature` impl that
//! dispatches across the FFI boundary into a loaded plugin's
//! [`crate::vtables::ContactsVtable`].
//!
//! Same shape as [`super::calendar::FfiCalendarAdapter`]; see
//! that file's module doc for the canonical pattern.
//!
//! Photo bytes cross the bridge inside the `ContactPhoto` struct
//! that cal-core already uses — base64-encoded, the same shape
//! the existing local adapter persists to SQLite.

use std::sync::Arc;

use async_trait::async_trait;
use cal_core::adapter::{ChangeSet, ContactsFeature, ItemRef};
use cal_core::error::{Error, Result};
use cal_core::types::{Contact, ContactList, ContactPhoto, NewContact};
use serde::Serialize;
use tracing::warn;

use crate::manager::{InFlightGuard, LoadedInstance};
use crate::vtables::ContactsVtable;

use super::call::{cal_error, call_method, decode_payload, encode_args};

pub struct FfiContactsAdapter {
    _instance: Arc<LoadedInstance>,
    handle_addr: usize,
    vtable: VtableSnapshot,
    /// In-flight counter handle shared with the
    /// [`crate::manager::LoadedPlugin`]. Every FFI-dispatching
    /// trait method brackets its body with an [`InFlightGuard`]
    /// derived from this Arc so the host's unload path can
    /// observe a deterministic "is anything in flight" gate.
    in_flight: Arc<std::sync::atomic::AtomicUsize>,
}

#[derive(Clone, Copy)]
struct VtableSnapshot {
    list_contact_lists: Option<crate::vtables::VtableMethodFn>,
    get_contacts: Option<crate::vtables::VtableMethodFn>,
    search_contacts: Option<crate::vtables::VtableMethodFn>,
    create_contact: Option<crate::vtables::VtableMethodFn>,
    update_contact: Option<crate::vtables::VtableMethodFn>,
    delete_contact: Option<crate::vtables::VtableMethodFn>,
    rename_contact_list: Option<crate::vtables::VtableMethodFn>,
    get_contact_photo: Option<crate::vtables::VtableMethodFn>,
    set_contact_photo: Option<crate::vtables::VtableMethodFn>,
    delete_contact_photo: Option<crate::vtables::VtableMethodFn>,
    invalidate_contacts_cache: Option<crate::vtables::VtableMethodFn>,
    get_contacts_delta: Option<crate::vtables::VtableMethodFn>,
    whole_contact: Option<crate::vtables::VtableMethodFn>,
    created_contact_id: Option<crate::vtables::VtableMethodFn>,
}

impl FfiContactsAdapter {
    /// Wrap a loaded plugin instance's contacts surface. Returns
    /// `None` if the plugin doesn't declare the contacts
    /// capability (the [`crate::vtables::AdapterVtable::contacts`] slot
    /// is null) or the sub-vtable fails the minimum-surface
    /// check.
    pub fn new(instance: Arc<LoadedInstance>) -> Option<Self> {
        let plugin = instance.plugin().clone();
        // Null pointer, or a layout this host cannot read — either way the
        // plugin is not callable. `adapter_vtable` reads `vtable_version` before
        // it trusts anything else in the struct.
        let Some(outer) = super::adapter_vtable(&plugin) else {
            warn!(
                plugin_id = %plugin.manifest.id,
                host_abi = crate::ABI_VERSION,
                "contacts plugin has no vtable this host can read; refusing to wrap",
            );
            return None;
        };
        if outer.contacts.is_null() {
            return None;
        }
        // Copied, not borrowed. A reference would assert this host's whole
        // struct is there, and the point of `read_vtable` is that a plugin
        // built against a shorter revision only wrote a prefix of it — the
        // slots it never had arrive as `None` rather than as whatever bytes
        // follow the plugin's struct in its data segment.
        //
        // SAFETY: the pointer is non-null (checked above) and points at a
        // vtable in the plugin's library; the LoadedPlugin Arc inside the
        // instance keeps that library alive.
        let vtable = match unsafe { crate::vtables::read_vtable(outer.contacts) } {
            Ok(vtable) => vtable,
            // Named, not lumped: "wrong revision" and "you left
            // struct_size at zero" send a plugin author to different
            // fields, and this line is the only thing that tells them
            // which surface went missing and why.
            Err(why) => {
                warn!(
                    plugin_id = %plugin.manifest.id,
                    %why,
                    "refusing to wrap the contacts surface: its vtable is unreadable",
                );
                return None;
            }
        };
        let vtable_ref: &ContactsVtable = &vtable;
        if !vtable_ref.has_minimum_surface() {
            warn!(
                plugin_id = %plugin.manifest.id,
                "contacts plugin's vtable lacks list_contact_lists; refusing to wrap",
            );
            return None;
        }
        let snapshot = VtableSnapshot {
            list_contact_lists: vtable_ref.list_contact_lists,
            get_contacts: vtable_ref.get_contacts,
            search_contacts: vtable_ref.search_contacts,
            create_contact: vtable_ref.create_contact,
            update_contact: vtable_ref.update_contact,
            delete_contact: vtable_ref.delete_contact,
            rename_contact_list: vtable_ref.rename_contact_list,
            get_contact_photo: vtable_ref.get_contact_photo,
            set_contact_photo: vtable_ref.set_contact_photo,
            delete_contact_photo: vtable_ref.delete_contact_photo,
            invalidate_contacts_cache: vtable_ref.invalidate_contacts_cache,
            get_contacts_delta: vtable_ref.get_contacts_delta,
            whole_contact: vtable_ref.whole_contact,
            created_contact_id: vtable_ref.created_contact_id,
        };
        let handle_addr = instance.handle() as usize;
        let in_flight = Arc::clone(plugin.in_flight_handle());
        Some(Self {
            _instance: instance,
            handle_addr,
            vtable: snapshot,
            in_flight,
        })
    }
}

async fn call_then_decode<T, A>(
    method: Option<crate::vtables::VtableMethodFn>,
    instance_addr: usize,
    args: &A,
) -> Result<T>
where
    T: serde::de::DeserializeOwned,
    A: Serialize,
{
    let bytes = encode_args(args).map_err(|e| Error::Internal(format!("encode args: {e}")))?;
    let bytes = call_method(method, instance_addr, bytes)
        .await
        .map_err(|err| cal_error(*err))?;
    decode_payload(&bytes).map_err(|e| Error::Protocol(format!("decode plugin response: {e}")))
}

async fn call_for_unit<A: Serialize>(
    method: Option<crate::vtables::VtableMethodFn>,
    instance_addr: usize,
    args: &A,
) -> Result<()> {
    let bytes = encode_args(args).map_err(|e| Error::Internal(format!("encode args: {e}")))?;
    call_method(method, instance_addr, bytes)
        .await
        .map_err(|err| cal_error(*err))?;
    Ok(())
}

#[derive(Serialize)]
struct CreateContactArgs<'a> {
    list_id: &'a str,
    contact: NewContact,
}

#[derive(Serialize)]
struct RenameContactListArgs<'a> {
    list_id: &'a str,
    new_name: &'a str,
}

#[derive(Serialize)]
struct SetContactPhotoArgs<'a> {
    contact: &'a ItemRef,
    photo: ContactPhoto,
}

#[derive(Serialize)]
struct CreatedIdArgs<'a> {
    list_id: &'a str,
    key: &'a str,
}

#[async_trait]
impl ContactsFeature for FfiContactsAdapter {
    async fn list_contact_lists(&self) -> Result<Vec<ContactList>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.list_contact_lists, self.handle_addr, &()).await
    }

    async fn get_contacts(&self, list_id: &str) -> Result<Vec<Contact>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.get_contacts, self.handle_addr, &list_id).await
    }

    async fn search_contacts(&self, query: &str) -> Result<Vec<Contact>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.search_contacts, self.handle_addr, &query).await
    }

    async fn create_contact(&self, list_id: &str, contact: NewContact) -> Result<Contact> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = CreateContactArgs { list_id, contact };
        call_then_decode(self.vtable.create_contact, self.handle_addr, &args).await
    }

    async fn update_contact(&self, contact: Contact) -> Result<Contact> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.update_contact, self.handle_addr, &contact).await
    }

    async fn delete_contact(&self, contact: &ItemRef) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_for_unit(self.vtable.delete_contact, self.handle_addr, contact).await
    }

    async fn rename_contact_list(&self, list_id: &str, new_name: &str) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = RenameContactListArgs { list_id, new_name };
        call_for_unit(self.vtable.rename_contact_list, self.handle_addr, &args).await
    }

    async fn get_contact_photo(&self, contact_id: &str) -> Result<Option<ContactPhoto>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.get_contact_photo, self.handle_addr, &contact_id).await
    }

    async fn created_contact_id(&self, list_id: &str, key: &str) -> Result<Option<String>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = CreatedIdArgs { list_id, key };
        call_then_decode(self.vtable.created_contact_id, self.handle_addr, &args).await
    }

    async fn whole_contact(&self, contact: &Contact) -> Result<Option<Contact>> {
        if self.vtable.whole_contact.is_none() {
            return Ok(None);
        }
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.whole_contact, self.handle_addr, contact).await
    }

    async fn set_contact_photo(&self, contact: &ItemRef, photo: ContactPhoto) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = SetContactPhotoArgs { contact, photo };
        call_for_unit(self.vtable.set_contact_photo, self.handle_addr, &args).await
    }

    async fn delete_contact_photo(&self, contact: &ItemRef) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_for_unit(self.vtable.delete_contact_photo, self.handle_addr, contact).await
    }

    async fn invalidate_contacts_cache(&self) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_for_unit(self.vtable.invalidate_contacts_cache, self.handle_addr, &()).await
    }

    fn offers_changes(&self) -> bool {
        self.vtable.get_contacts_delta.is_some()
    }

    async fn get_contacts_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> Result<ChangeSet<Contact>> {
        // Null slot → Unsupported via `call_method`; the host falls
        // back to a full `get_contacts`.
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = GetContactsDeltaArgs {
            list_id,
            since_token,
        };
        call_then_decode(self.vtable.get_contacts_delta, self.handle_addr, &args).await
    }
}

#[derive(Serialize)]
struct GetContactsDeltaArgs<'a> {
    list_id: &'a str,
    since_token: Option<&'a str>,
}
