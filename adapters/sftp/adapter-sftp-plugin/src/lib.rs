//! SFTP sync adapter packaged as a plugin (DESIGN.md §20).
//!
//! ## Init config
//!
//! ```json
//! {
//!   "host": "ssh.example.com",
//!   "port": 22,
//!   "user": "alice",
//!   "path": "/home/alice/aperio",
//!   "auth_method": "password",
//!   "password": "…",
//!   "key_path": "/home/alice/.ssh/id_ed25519",
//!   "key_passphrase": "",
//!   "pinned_fingerprint": "SHA256:…"
//! }
//! ```

/// This plugin's manifest, embedded from the crate's own directory.
///
/// Hosts read the manifest through this const rather than reaching across the
/// workspace for `../../<crate>/plugin.json`. Bytes, not a parsed
/// `PluginManifest`: the parsed type belongs to whichever `plugin-core` the
/// reader resolved, which need not be this crate's (DESIGN.md section 20).
pub const MANIFEST: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/plugin.json"));

use std::os::raw::{c_char, c_void};
use std::path::PathBuf;
use std::sync::Arc;

use adapter_sftp::{HostKeyVerifier, InMemoryHostKeyVerifier, SftpAuth, SftpSyncAdapter};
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

plugin_sdk::sync_dispatch_helpers!(SftpSyncAdapter);

#[derive(Debug, Deserialize)]
struct InitConfig {
    host: String,
    #[serde(default = "default_port")]
    port: u16,
    user: String,
    path: String,
    #[serde(default = "default_auth_method")]
    auth_method: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    key_path: String,
    #[serde(default)]
    key_passphrase: String,
    #[serde(default)]
    pinned_fingerprint: String,
}

fn default_port() -> u16 {
    22
}
fn default_auth_method() -> String {
    "password".to_string()
}

/// Build the adapter from its init config, or say why not.
///
/// Split out of the FFI export so the refusals below can be tested as
/// ordinary Rust. They are the kind of rule that must not be taken on trust.
fn adapter_from_config(json: &str) -> Result<SftpSyncAdapter, String> {
    let cfg: InitConfig =
        serde_json::from_str(json).map_err(|e| format!("malformed init config: {e}"))?;
    if cfg.host.trim().is_empty() || cfg.user.trim().is_empty() || cfg.path.trim().is_empty() {
        return Err("host, user and path must not be empty".to_string());
    }
    let auth = match cfg.auth_method.as_str() {
        "password" => {
            if cfg.password.is_empty() {
                return Err("password auth requires non-empty password".to_string());
            }
            SftpAuth::Password {
                password: cfg.password,
            }
        }
        "key" => {
            if cfg.key_path.trim().is_empty() {
                return Err("key auth requires key_path".to_string());
            }
            let passphrase = if cfg.key_passphrase.is_empty() {
                None
            } else {
                Some(cfg.key_passphrase)
            };
            SftpAuth::PrivateKey {
                path: PathBuf::from(cfg.key_path.trim()),
                passphrase,
            }
        }
        other => return Err(format!("unknown auth_method: {other}")),
    };

    // §19.5. Without a pin this used to build a verifier with an empty
    // known-hosts map, and `InMemoryHostKeyVerifier` answers `AcceptAndRemember`
    // for anything it has not seen — it accepts whatever key the network
    // presents and treats it as the truth from then on. No error, no prompt,
    // and the first connection after that is indistinguishable from a
    // machine-in-the-middle.
    //
    // Both hosts already refuse before they get here: host_core::sync_target
    // refuses an unpinned host in `from_account` for an account target and in
    // `preview_adapter` for the wizard's form. This is the second lock on the
    // same door: the check that mattered lived entirely outside the thing it
    // protects, so any future caller reaching the plugin directly — another
    // host, a test harness, a path nobody has written yet — got blind
    // trust-on-first-use for free. A plugin that refuses cannot be talked into
    // it by a caller that forgot.
    //
    // Nothing legitimate arrives here without a pin. Learning a server's
    // fingerprint is `plugin_probe_host_key` below, a separate export that
    // does not consult a verifier at all.
    if cfg.pinned_fingerprint.trim().is_empty() {
        return Err(
            "refusing to connect without a pinned host key: confirm the server's \
             fingerprint first (DESIGN §19.5)"
                .to_string(),
        );
    }
    let host_port = format!("{}:{}", cfg.host.trim(), cfg.port);
    let verifier: Arc<dyn HostKeyVerifier> = Arc::new(InMemoryHostKeyVerifier::with_known(
        &host_port,
        cfg.pinned_fingerprint.trim(),
    ));
    Ok(SftpSyncAdapter::new(
        cfg.host.trim(),
        cfg.port,
        cfg.user.trim(),
        auth,
        PathBuf::from(cfg.path.trim()),
        verifier,
    ))
}

/// # Safety
/// FFI export; `config_json` must be NUL-terminated UTF-8.
pub unsafe extern "C" fn plugin_open_instance(config_json: *const c_char) -> OpenInstanceResult {
    open_instance_with(config_json, adapter_from_config)
}

/// # Safety
/// FFI export.
pub unsafe extern "C" fn plugin_close_instance(handle: *mut c_void) {
    plugin_sdk::guarded_void("close_instance", || {
        PluginInstance::<SftpSyncAdapter>::drop_handle(handle);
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
        let p: &'static SftpSyncAdapter = unsafe {
            std::mem::transmute::<&SftpSyncAdapter, &'static SftpSyncAdapter>(inst.plugin())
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
    id: "com.aperio.sync-adapter-sftp",
    name: "Aperio SFTP",
    version: "0.1.0",
    plugin_type: "adapter",
    vtable: ADAPTER_VTABLE,
    open_instance: plugin_open_instance,
    close_instance: plugin_close_instance,
}

plugin_sdk::declare_linked! {
    manifest: MANIFEST,
    probe_host_key: yes,
}

// ─────────────────────────────────────────────────────────────
// TOFU host-key probe (§19.5 first-use / key-change trust flow)
// ─────────────────────────────────────────────────────────────
//
// The host calls this right before it would otherwise open an
// SFTP instance so it can render the trust dialog. The probe
// connects, captures the server's SHA-256 fingerprint, drops
// the connection without authenticating — pure observation, no
// state mutation.
//
// The host owns the pinned-key store (kept in user_prefs); the
// plugin just reports what the server presents. The host then
// renders "first use" / "fingerprint changed" / "unchanged"
// based on its own comparison.

#[derive(Debug, Deserialize)]
struct ProbeArgs {
    host: String,
    #[serde(default = "default_port")]
    port: u16,
}

#[derive(Debug, serde::Serialize)]
struct ProbeResult {
    fingerprint: String,
}

async fn plugin_probe_host_key(args_json: String) -> Result<Vec<u8>, String> {
    let args: ProbeArgs =
        serde_json::from_str(&args_json).map_err(|e| format!("malformed probe args: {e}"))?;
    let host = args.host.trim();
    if host.is_empty() {
        return Err("host must not be empty".to_string());
    }
    // `probe_host_key_fingerprint` doesn't consult the verifier
    // and aborts before authenticating — auth + base_path +
    // verifier are placeholders here.
    let adapter = SftpSyncAdapter::new(
        host,
        args.port,
        "probe",
        SftpAuth::Password {
            password: String::new(),
        },
        PathBuf::from("/"),
        Arc::new(InMemoryHostKeyVerifier::new()),
    );
    let fingerprint = adapter
        .probe_host_key_fingerprint()
        .await
        .map_err(|e| format!("SFTP probe: {e}"))?;
    serde_json::to_vec(&ProbeResult { fingerprint })
        .map_err(|e| format!("serialise probe result: {e}"))
}

plugin_sdk::declare_probe_host_key! {
    handler: plugin_probe_host_key,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(pin: &str) -> String {
        serde_json::json!({
            "host": "ssh.example.invalid",
            "port": 22,
            "user": "alice",
            "path": "/home/alice/aperio",
            "auth_method": "password",
            "password": "swordfish",
            "pinned_fingerprint": pin,
        })
        .to_string()
    }

    #[test]
    fn a_pinned_host_key_opens_the_adapter() {
        assert!(adapter_from_config(&config("SHA256:abcd1234")).is_ok());
    }

    #[test]
    fn no_pin_is_refused_rather_than_trusted_on_first_use() {
        // The whole point. Before this, an empty pin built a verifier with an
        // empty known-hosts map, which answers AcceptAndRemember to any key it
        // has not seen — so the connection succeeded against whatever answered
        // and remembered it as the truth.
        let err = adapter_from_config(&config("")).expect_err("must refuse");
        assert!(err.contains("pinned host key"), "unhelpful message: {err}");
    }

    #[test]
    fn a_pin_of_only_whitespace_is_no_pin() {
        // It reaches the verifier trimmed, so an untrimmed check would let a
        // space through as a "pin" and land back on blind trust.
        assert!(adapter_from_config(&config("   ")).is_err());
    }

    #[test]
    fn an_absent_pin_field_is_no_pin_either() {
        // `pinned_fingerprint` is `#[serde(default)]`, so a caller that simply
        // omits it must not be treated more kindly than one that sends "".
        let cfg = serde_json::json!({
            "host": "ssh.example.invalid",
            "port": 22,
            "user": "alice",
            "path": "/home/alice/aperio",
            "auth_method": "password",
            "password": "swordfish",
        })
        .to_string();
        assert!(adapter_from_config(&cfg).is_err());
    }

    #[test]
    fn the_other_refusals_still_come_first() {
        // The pin check sits after the auth checks, so a config that is wrong
        // in two ways still reports the field the user can act on rather than
        // the security rule they have not reached yet.
        let cfg = serde_json::json!({
            "host": "ssh.example.invalid",
            "port": 22,
            "user": "alice",
            "path": "/home/alice/aperio",
            "auth_method": "password",
            "password": "",
            "pinned_fingerprint": "",
        })
        .to_string();
        let err = adapter_from_config(&cfg).expect_err("must refuse");
        assert!(err.contains("password"), "got: {err}");
    }
}
