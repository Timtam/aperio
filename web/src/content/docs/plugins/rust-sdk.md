---
title: "The Rust SDK"
---

`plugin-sdk` lets you write a plugin as ordinary safe Rust: you implement
the `cal-core` traits, and a few macros generate the `extern "C"` glue, the
JSON marshalling, and the lifecycle exports. You should rarely touch a raw
pointer.

This mirrors how the bundled adapters (e.g. `adapter-todoist-plugin`)
are written — read one of those crates alongside this page.

## The shape of a plugin crate

```rust
use std::os::raw::{c_char, c_void};

use plugin_sdk::cal_core::{TasksFeature /*, CalendarFeature, … */};
use plugin_sdk::plugin_core::abi::OpenInstanceResult;
use plugin_sdk::plugin_core::ffi::PluginCallResult;
use plugin_sdk::plugin_core::vtables::{AdapterVtable, TasksVtable};
use plugin_sdk::{decode_args, guarded_void, open_instance_with, PluginInstance};

use my_adapter::MyAdapter; // your trait impl from the library crate

// Generates `dispatch` / `dispatch_unit` helpers bound to your type.
plugin_sdk::cal_dispatch_helpers!(MyAdapter);
```

### 1. Lifecycle: open / close

```rust
#[derive(serde::Deserialize)]
struct InitConfig { token: String }

/// # Safety: FFI export; `config_json` must be NUL-terminated UTF-8.
pub unsafe extern "C" fn plugin_open_instance(
    config_json: *const c_char,
) -> OpenInstanceResult {
    open_instance_with(config_json, |json| {
        let cfg: InitConfig = serde_json::from_str(json)
            .map_err(|e| format!("bad config: {e}"))?;
        Ok(MyAdapter::new(cfg.token))
    })
}

/// # Safety: `handle` must be from `plugin_open_instance`.
pub unsafe extern "C" fn plugin_close_instance(handle: *mut c_void) {
    guarded_void("close_instance", || {
        PluginInstance::<MyAdapter>::drop_handle(handle);
    })
}
```

### 2. One `ffi_*` wrapper per method

Each wrapper decodes its args, then calls your async trait method through
`dispatch` (for a value result) or `dispatch_unit` (for `()`):

```rust
unsafe extern "C" fn ffi_get_tasks(
    h: *mut c_void, a: *const u8, l: usize,
) -> PluginCallResult {
    let list_id: String = match decode_args(a, l) {
        Ok(v) => v,
        Err(r) => return r,   // marshalling error → straight back to host
    };
    dispatch(h, move |p| async move { p.get_tasks(&list_id).await })
}

// Multiple args → a small #[derive(Deserialize)] struct:
#[derive(serde::Deserialize)]
struct CreateTaskArgs { list_id: String, task: plugin_sdk::cal_core::NewTask }

unsafe extern "C" fn ffi_create_task(
    h: *mut c_void, a: *const u8, l: usize,
) -> PluginCallResult {
    let args: CreateTaskArgs = match decode_args(a, l) {
        Ok(v) => v, Err(r) => return r,
    };
    dispatch(h, move |p| async move {
        p.create_task(&args.list_id, args.task).await
    })
}
```

`decode_args` does the JSON decode; `dispatch`/`dispatch_unit` run your
async method on your plugin's own runtime and encode the result (or error).

### 3. Assemble the vtables

Fill the slots you implement; `..Vtable::empty()` leaves the rest `None`.
**Append** new slots at the end — never reorder.

```rust
pub static TASKS_VTABLE: TasksVtable = TasksVtable {
    list_task_lists: Some(ffi_list_task_lists),
    get_tasks: Some(ffi_get_tasks),
    create_task: Some(ffi_create_task),
    // … the methods you support …
    ..TasksVtable::empty()
};

// One pointer per family you serve; `..empty()` leaves the rest null and
// stamps `vtable_version` and `struct_size` for you.
pub static ADAPTER_VTABLE: AdapterVtable = AdapterVtable {
    tasks: &TASKS_VTABLE,
    ..AdapterVtable::empty()
};
```

### 4. Declare it

```rust
plugin_sdk::declare_lifecycle! {
    id: "com.example.my-plugin",
    name: "My Plugin",
    version: "0.1.0",
    plugin_type: "adapter",
    vtable: ADAPTER_VTABLE,
    open_instance: plugin_open_instance,
    close_instance: plugin_close_instance,
}

plugin_sdk::declare_linked! {
    manifest: MANIFEST,
}
```

`declare_linked!` writes `linked()`: your plugin for an app that builds it in
instead of loading it, as the phone does. `MANIFEST` is your `plugin.json`:
`pub const MANIFEST: &[u8] = include_bytes!("../plugin.json");`. Name the
optional exports your crate declares as well, in the same words as in
`declare_cdylib_exports!`, such as `interactive_auth: yes`.

### 5. Check it

`adapter-checks` holds what Aperio asks of every adapter. Take it as a
dev-dependency of the plugin crate, and write one line into its
`tests/aperio.rs`:

```rust
adapter_checks::every_check!(my_adapter_plugin, kinds: ["my-service"], secrets: ["api_token"]);
```

The checks read the sources of your adapter too, and find them by name: the
plugin crate lies in `<adapter>-plugin`, beside the adapter in `<adapter>`.

There is a test for each of these:

- Aperio takes the plugin in, and its capabilities are ones Aperio knows.
- Its optional exports are the ones its manifest speaks of.
- Its kinds have names, and everything it says is there in every language it
  speaks.
- Its form can be filled in, and it says how fast it may be asked. A path on
  this device is marked `device_local`.
- Its form asks for what the plugin is opened with: every key is a field of
  the `struct InitConfig` in `src/lib.rs`, and what that cannot do without is
  required. So are the keys Aperio adds itself (`state_dir_field`,
  `host_channel`), which the plugin has to do without. So does what stays on
  one device, a `device_local` field or an access token: the account opens on
  the user's other devices too. Of serde's words only
  `default` and `rename = "…"` at a field can be read; any other is refused.
- It does what its capabilities promise, and whatever the adapter does beyond
  the defaults has its slot in the vtable.
- Every entry point catches its panics.
- The plugin crate names no Aperio crate but the SDK.
- Nothing writes the text of a refusal or a wait by hand. Aperio reads those as
  data, so build them with the constructors of `cal_core::Error`.

`kinds` are the names accounts are stored with, `secrets` the places their
credentials are kept in (each `secret_slot` of the manifest, and
`refresh_token` where people sign in). Once somebody uses your adapter neither
ever changes, which is why they stand here a second time. Three more can
follow, in this order: `assigns: Single` or `assigns: Multiple` where a task
can be given to people, `slow_enough: "why"` where the adapter needs no gap
between its calls, and `travels: "why"` where it is a place for the sync and
offers a calendar, tasks, contacts or meetings as well. The accounts of such an
adapter go to the user's other devices, so nothing in them may belong to one
device.

### Reading files for an import

A plugin that declares [`file_imports`](/plugins/manifest/#file_imports--files-your-plugin-reads-for-an-import)
reads the file in a plain function and lets the SDK write the export:

```rust
use plugin_sdk::cal_core::FileImport;
use plugin_sdk::ImportRequest;

fn import_file(request: ImportRequest) -> Result<FileImport, String> {
    // `request.format` is one of your manifest's ids, `request.content` the
    // file's bytes, `request.file_name` its name (never a path).
    parse(&request.content).map_err(|err| format!("not a calendar file: {err}"))
}

plugin_sdk::declare_import_file! {
    handler: import_file,
}
```

It is synchronous: no account, no network, only the file. The `Err` string
goes to the log; the person hears the host's own sentence that the file could
not be read. The companion `-cdylib` crate
opts in with `import_file: yes` in `declare_cdylib_exports!`, and
`declare_linked!` takes the same line.

## What you get for free

- **One dependency:** `plugin-sdk` re-exports `cal_core`, `sync_core`,
  `vc_core` and `plugin_core`, so `use plugin_sdk::cal_core::Event;` works and
  your `Cargo.toml` names exactly one Aperio crate. It is not only tidiness:
  every crate you name is a version you have to keep in step with Aperio, and
  a plugin in its own repository feels that four times over otherwise.
- **Safety:** you write `async fn` trait methods returning
  `cal_core::Result<T>`; the SDK turns `Err(Error::Unsupported(…))` etc.
  into the [error object](/plugins/abi-reference/#when-a-call-fails) the host
  reads (`plugin_sdk::write_error_response` writes it, should you ever build
  a response yourself). A busy provider, a save that landed in part
  and a refused write each have a constructor there
  (`Error::provider_busy_waiting`, `Error::after_landed`, `Error::refused`,
  with `Error::turned_down` for a status that turned a write down whole; a
  series rewrite that would lose changed occurrences and a zone a
  calendar cannot store have their own, `Error::exceptions_would_be_lost`
  and `Error::series_zone_not_storable`); the surfaces translate what they build — see [When a provider is busy, or a save lands in part](/developers/adapters/overview/#when-a-provider-is-busy-or-a-save-lands-in-part).
  The host reads those facts, never a text that spells them.
  An `interactive_auth` handler returns
  `Result<Vec<u8>, plugin_sdk::AuthFailure>`: a text converts into a refused
  sign-in, so `?` on text errors works, and a phase says its failure through
  `plugin_sdk::auth_error`, which keeps an error that says more than its kind
  (a busy token endpoint) as it is. A token endpoint never reached
  (`Error::unreached`) is a refused sign-in like any other,
  `<phase>: network error: …`.
- **Defaults:** trait methods you don't implement use `cal-core`'s defaults
  (e.g. `search_users` → empty, `add_task_list_member` → `Unsupported`), so
  you only wire the slots you actually support.
- **Forward compatibility:** when the host adds a new trait method/slot, an
  unrecompiled plugin simply has `None` there and the host falls back. The SDK
  stamps the `struct_size` that makes it work.
- **A panic costs the call, not the app:** every entry point the SDK emits or
  wraps catches, so an `unwrap` that goes wrong comes back as
  `PLUGIN_CALL_ERR_INTERNAL` with the panic's own message instead of aborting
  Aperio. If you hand-write a vtable slot that does not go through a dispatch
  helper, wrap its body in `plugin_sdk::guarded` — see
  [the ABI reference](/plugins/abi-reference/#nothing-may-unwind-across-the-boundary),
  including the caveat that Aperio's own bundled builds use `panic = "abort"`
  and so do not get this.
- **Logging:** your `tracing` / `log` output is forwarded to the host log
  automatically — the SDK exports `aperio_plugin_set_log` and installs a
  forwarding subscriber, so `warn!`/`info!`/… land in `aperio.log` with no
  extra code. See [Logging](/plugins/abi-reference/#logging).
