---
title: "Example: hello-world"
---

The smallest plugin that loads and that an account can be made of: an adapter
that declares the `calendar` capability and returns an empty calendar list.
Copy this, then grow it.

## Layout

```text
hello-world/
├── plugin.json
├── Cargo.toml
└── src/
    └── lib.rs
```

## `plugin.json`

```json
{
  "id": "com.example.hello-world",
  "name": "Hello World",
  "version": "0.1.0",
  "plugin_type": "adapter",
  "capabilities": ["calendar"],
  "abi_version": 7,
  "min_app_version": "0.1.0",
  "adapter_kind": "hello-world",
  "account": { "fields": [] },
  "author": "You",
  "description": "Minimal example calendar adapter."
}
```

## `Cargo.toml`

```toml
[package]
name = "hello-world"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
plugin-sdk = { path = "../aperio/crates/plugin-sdk" }
async-trait = "0.1"
serde = "1"
```

## `src/lib.rs`

```rust
use std::os::raw::{c_char, c_void};

use async_trait::async_trait;
use plugin_sdk::cal_core::{
    Calendar, CalendarFeature, DateRange, Error, Event, FreeBusy, ItemRef, NewEvent, Result,
};
use plugin_sdk::plugin_core::abi::OpenInstanceResult;
use plugin_sdk::plugin_core::ffi::PluginCallResult;
use plugin_sdk::plugin_core::vtables::{AdapterVtable, CalendarVtable};
use plugin_sdk::{guarded_void, open_instance_with, PluginInstance};

plugin_sdk::cal_dispatch_helpers!(HelloAdapter);

// ── The adapter ───────────────────────────────────────────────
pub struct HelloAdapter;

#[async_trait]
impl CalendarFeature for HelloAdapter {
    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        Ok(vec![]) // ← a real adapter returns the provider's calendars
    }
    async fn get_events(&self, _cal: &str, _r: DateRange) -> Result<Vec<Event>> {
        Ok(vec![])
    }
    // These have to be there too. Everything else in the trait has a default.
    async fn create_event(&self, _cal: &str, _e: NewEvent) -> Result<Event> {
        Err(Error::Unsupported("read-only example".into()))
    }
    async fn update_event(&self, _e: Event) -> Result<Event> {
        Err(Error::Unsupported("read-only example".into()))
    }
    async fn delete_event(&self, _e: &ItemRef, _cancel: bool) -> Result<()> {
        Err(Error::Unsupported("read-only example".into()))
    }
    async fn get_free_busy(&self, _who: &[&str], _r: DateRange) -> Result<Vec<FreeBusy>> {
        Ok(vec![])
    }
}

// ── Lifecycle ─────────────────────────────────────────────────
/// # Safety: FFI export.
pub unsafe extern "C" fn plugin_open_instance(
    config: *const c_char,
) -> OpenInstanceResult {
    open_instance_with(config, |_json| Ok(HelloAdapter))
}

/// # Safety: `handle` from `plugin_open_instance`.
pub unsafe extern "C" fn plugin_close_instance(handle: *mut c_void) {
    guarded_void("close_instance", || {
        PluginInstance::<HelloAdapter>::drop_handle(handle);
    })
}

// ── ABI glue ──────────────────────────────────────────────────
unsafe extern "C" fn ffi_list_calendars(
    h: *mut c_void, _a: *const u8, _l: usize,
) -> PluginCallResult {
    dispatch(h, |p| async move { p.list_calendars().await })
}

pub static CALENDAR_VTABLE: CalendarVtable = CalendarVtable {
    list_calendars: Some(ffi_list_calendars),
    ..CalendarVtable::empty()
};

pub static ADAPTER_VTABLE: AdapterVtable = AdapterVtable {
    calendar: &CALENDAR_VTABLE,
    ..AdapterVtable::empty()
};

plugin_sdk::declare_lifecycle! {
    id: "com.example.hello-world",
    name: "Hello World",
    version: "0.1.0",
    plugin_type: "adapter",
    vtable: ADAPTER_VTABLE,
    open_instance: plugin_open_instance,
    close_instance: plugin_close_instance,
}

// The functions the host looks for in the library.
plugin_sdk::declare_cdylib_exports! { plugin_crate: crate }
```

`dispatch` comes from `cal_dispatch_helpers!`. Only `list_calendars` has a
wrapper here, and the other slots of the vtable stay `None`; a real adapter
writes one for each method it has, as in [The Rust SDK](/plugins/rust-sdk/).

## Build & try

```sh
cargo build --release
```

Package the resulting shared library with `plugin.json` into a `.aperio`
archive, install it in the app's plugin settings, and you'll see an account
that lists no calendars — your foothold for a real adapter.
