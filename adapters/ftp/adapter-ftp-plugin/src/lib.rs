//! FTPS / plain-FTP sync adapter packaged as a plugin
//! (DESIGN.md §20).
//!
//! ## Init config
//!
//! ```json
//! {
//!   "host": "ftp.example.com",
//!   "port": 21,
//!   "user": "alice",
//!   "password": "hunter2",
//!   "path": "/aperio",
//!   "mode": "explicit"
//! }
//! ```
//!
//! `mode` is `"explicit"` (AUTH TLS upgrade, default port 21),
//! `"implicit"` (TLS-first, default port 990), or `"plain"`
//! (unencrypted — the host's frontend gates it behind a
//! warning).

/// This plugin's manifest, embedded from the crate's own directory.
///
/// Hosts read the manifest through this const rather than reaching across the
/// workspace for `../../<crate>/plugin.json`. Bytes, not a parsed
/// `PluginManifest`: the parsed type belongs to whichever `plugin-core` the
/// reader resolved, which need not be this crate's (DESIGN.md section 20).
pub const MANIFEST: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/plugin.json"));

use std::os::raw::{c_char, c_void};

use adapter_ftp::{FtpsMode, FtpsSyncAdapter};
use base64::Engine as _;
use plugin_sdk::plugin_core::abi::OpenInstanceResult;
use plugin_sdk::plugin_core::ffi::PluginCallResult;
use plugin_sdk::plugin_core::vtables::{AdapterVtable, SyncVtable};
use plugin_sdk::sync_core::{DeviceCursor, LogFile, LogFileName, MetaJson, Snapshot, SyncAdapter};
use plugin_sdk::{
    decode_args, error_response, ok_response, open_instance_with, sync_error_to_response,
    PluginInstance,
};
use serde::Deserialize;

plugin_sdk::sync_dispatch_helpers!(FtpsSyncAdapter);

#[derive(Debug, Deserialize)]
struct InitConfig {
    host: String,
    #[serde(default = "default_port")]
    port: u16,
    user: String,
    password: String,
    #[serde(default)]
    path: String,
    #[serde(default = "default_mode")]
    mode: String,
}

fn default_port() -> u16 {
    21
}
fn default_mode() -> String {
    "explicit".to_string()
}

/// # Safety
/// FFI export; `config_json` must be NUL-terminated UTF-8.
pub unsafe extern "C" fn plugin_open_instance(config_json: *const c_char) -> OpenInstanceResult {
    open_instance_with(config_json, |json| {
        let cfg: InitConfig =
            serde_json::from_str(json).map_err(|e| format!("malformed init config: {e}"))?;
        if cfg.host.trim().is_empty() || cfg.user.trim().is_empty() {
            return Err("host and user must not be empty".to_string());
        }
        // Refused rather than defaulted. Falling back to explicit would connect
        // differently than the caller asked with nothing said — and in the one
        // direction that matters, a value meant to be `plain` or `implicit`
        // silently becoming `explicit` is a failed connection the user cannot
        // explain. An empty value is the exception: it means "unset", and
        // explicit is the right answer to that.
        let mode = match cfg.mode.trim() {
            "" | "explicit" => FtpsMode::Explicit,
            "implicit" => FtpsMode::Implicit,
            "plain" => FtpsMode::Plain,
            other => return Err(format!("unknown FTPS mode `{other}`")),
        };
        Ok(FtpsSyncAdapter::new(
            cfg.host.trim(),
            cfg.port,
            cfg.user.trim(),
            cfg.password,
            cfg.path,
            mode,
        ))
    })
}

/// # Safety
/// FFI export.
pub unsafe extern "C" fn plugin_close_instance(handle: *mut c_void) {
    plugin_sdk::guarded_void("close_instance", || {
        PluginInstance::<FtpsSyncAdapter>::drop_handle(handle);
    })
}

unsafe extern "C" fn ffi_test_connection(
    h: *mut c_void,
    _a: *const u8,
    _l: usize,
) -> PluginCallResult {
    dispatch_unit(h, |p| async move { p.test_connection().await })
}

unsafe extern "C" fn ffi_fetch_meta(h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    dispatch(h, |p| async move { p.fetch_meta().await })
}

unsafe extern "C" fn ffi_push_meta(h: *mut c_void, a: *const u8, l: usize) -> PluginCallResult {
    let meta: MetaJson = match decode_args(a, l) {
        Ok(m) => m,
        Err(r) => return r,
    };
    dispatch_unit(h, |p| async move { p.push_meta(&meta).await })
}

unsafe extern "C" fn ffi_fetch_new_logs(
    h: *mut c_void,
    a: *const u8,
    l: usize,
) -> PluginCallResult {
    let cursor: DeviceCursor = match decode_args(a, l) {
        Ok(c) => c,
        Err(r) => return r,
    };
    dispatch(h, |p| async move { p.fetch_new_logs(&cursor).await })
}

unsafe extern "C" fn ffi_push_log(h: *mut c_void, a: *const u8, l: usize) -> PluginCallResult {
    let log: LogFile = match decode_args(a, l) {
        Ok(l) => l,
        Err(r) => return r,
    };
    dispatch_unit(h, |p| async move { p.push_log(&log).await })
}

unsafe extern "C" fn ffi_fetch_snapshot(
    h: *mut c_void,
    _a: *const u8,
    _l: usize,
) -> PluginCallResult {
    dispatch(h, |p| async move { p.fetch_snapshot().await })
}

unsafe extern "C" fn ffi_push_snapshot(h: *mut c_void, a: *const u8, l: usize) -> PluginCallResult {
    let snap: Snapshot = match decode_args(a, l) {
        Ok(s) => s,
        Err(r) => return r,
    };
    dispatch_unit(h, |p| async move { p.push_snapshot(&snap).await })
}

unsafe extern "C" fn ffi_delete_log(h: *mut c_void, a: *const u8, l: usize) -> PluginCallResult {
    let name: LogFileName = match decode_args(a, l) {
        Ok(n) => n,
        Err(r) => return r,
    };
    dispatch_unit(h, |p| async move { p.delete_log(&name).await })
}

#[derive(Debug, Deserialize)]
struct PushSoundAssetArgs {
    hash: String,
    extension: String,
    bytes_base64: String,
}

unsafe extern "C" fn ffi_push_sound_asset(
    h: *mut c_void,
    a: *const u8,
    l: usize,
) -> PluginCallResult {
    let args: PushSoundAssetArgs = match decode_args(a, l) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let bytes = match base64::engine::general_purpose::STANDARD.decode(args.bytes_base64.as_bytes())
    {
        Ok(b) => b,
        Err(err) => {
            return error_response(
                plugin_sdk::plugin_core::ffi::PLUGIN_CALL_ERR_INVALID,
                &format!("bad base64: {err}"),
            )
        }
    };
    dispatch_unit(h, move |p| {
        let hash = args.hash;
        let extension = args.extension;
        async move { p.push_sound_asset(&hash, &extension, &bytes).await }
    })
}

#[derive(Debug, Deserialize)]
struct FetchSoundAssetArgs {
    hash: String,
    extension: String,
}

unsafe extern "C" fn ffi_fetch_sound_asset(
    h: *mut c_void,
    a: *const u8,
    l: usize,
) -> PluginCallResult {
    plugin_sdk::guarded(|| {
        let args: FetchSoundAssetArgs = match decode_args(a, l) {
            Ok(a) => a,
            Err(r) => return r,
        };
        let inst = match instance(h) {
            Ok(i) => i,
            Err(r) => return r,
        };
        let p: &'static FtpsSyncAdapter = unsafe {
            std::mem::transmute::<&FtpsSyncAdapter, &'static FtpsSyncAdapter>(inst.plugin())
        };
        let outcome = inst
            .runtime()
            .block_on(async move { p.fetch_sound_asset(&args.hash, &args.extension).await });
        match outcome {
            Ok(None) => ok_response(&Option::<String>::None),
            Ok(Some(bytes)) => {
                let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                ok_response(&Some(b64))
            }
            Err(err) => sync_error_to_response(err),
        }
    })
}

pub static SYNC_VTABLE: SyncVtable = SyncVtable {
    test_connection: Some(ffi_test_connection),
    fetch_meta: Some(ffi_fetch_meta),
    push_meta: Some(ffi_push_meta),
    fetch_new_logs: Some(ffi_fetch_new_logs),
    push_log: Some(ffi_push_log),
    fetch_snapshot: Some(ffi_fetch_snapshot),
    push_snapshot: Some(ffi_push_snapshot),
    delete_log: Some(ffi_delete_log),
    push_sound_asset: Some(ffi_push_sound_asset),
    fetch_sound_asset: Some(ffi_fetch_sound_asset),
    ..SyncVtable::empty()
};

/// The outer vtable the host reads. One pointer per feature family;
/// this plugin serves sync and leaves the rest null.
pub static ADAPTER_VTABLE: AdapterVtable = AdapterVtable {
    sync: &SYNC_VTABLE,
    ..AdapterVtable::empty()
};

plugin_sdk::declare_lifecycle! {
    id: "com.aperio.sync-adapter-ftp",
    name: "Aperio FTPS",
    version: "0.1.0",
    plugin_type: "adapter",
    vtable: ADAPTER_VTABLE,
    open_instance: plugin_open_instance,
    close_instance: plugin_close_instance,
}

plugin_sdk::declare_linked! {
    manifest: MANIFEST,
}
