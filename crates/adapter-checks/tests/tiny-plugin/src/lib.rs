//! The tiny adapter as a plugin.

use std::ffi::{c_char, c_void};

use plugin_sdk::plugin_core::ffi::PluginCallResult;
use plugin_sdk::plugin_core::vtables::{AdapterVtable, ContactsVtable};
use plugin_sdk::plugin_core::OpenInstanceResult;
use plugin_sdk::{guarded_void, open_instance_with, PluginInstance};
use serde::Deserialize;

use crate::tiny::Tiny;

pub const MANIFEST: &[u8] = include_bytes!("../plugin.json");

plugin_sdk::cal_dispatch_helpers!(Tiny);

#[derive(Deserialize)]
#[allow(dead_code)]
struct InitConfig {
    server: String,
    token: String,
    #[serde(default)]
    certificate: String,
    state_dir: Option<String>,
    #[serde(default, rename = "__aperio_host_token")]
    host_token: Option<String>,
}

pub unsafe extern "C" fn open(config: *const c_char) -> OpenInstanceResult {
    open_instance_with(config, |json| {
        serde_json::from_str::<InitConfig>(json).map_err(|e| e.to_string())?;
        Ok(Tiny)
    })
}

pub unsafe extern "C" fn close(handle: *mut c_void) {
    guarded_void("close_instance", || {
        PluginInstance::<Tiny>::drop_handle(handle)
    })
}

unsafe extern "C" fn nobody(handle: *mut c_void, _: *const u8, _: usize) -> PluginCallResult {
    dispatch(handle, |it| async move {
        cal_core::ContactsFeature::list_contact_lists(it).await
    })
}

static CONTACTS: ContactsVtable = ContactsVtable {
    list_contact_lists: Some(nobody),
    get_contacts: Some(nobody),
    search_contacts: Some(nobody),
    create_contact: Some(nobody),
    update_contact: Some(nobody),
    delete_contact: Some(nobody),
    get_contact_photo: Some(nobody),
    ..ContactsVtable::empty()
};

pub static VTABLE: AdapterVtable = AdapterVtable {
    contacts: &CONTACTS,
    ..AdapterVtable::empty()
};

async fn look_up(_: String) -> Result<Vec<u8>, String> {
    Err("nobody is there".into())
}

plugin_sdk::declare_discover! { handler: look_up }

plugin_sdk::declare_lifecycle! {
    id: "com.example.tiny",
    name: "Tiny",
    version: "0.1.0",
    plugin_type: "adapter",
    vtable: VTABLE,
    open_instance: open,
    close_instance: close,
}

plugin_sdk::declare_linked! {
    manifest: MANIFEST,
    discover: yes,
}
