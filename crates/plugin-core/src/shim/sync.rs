//! `FfiSyncAdapter` — `sync_core::SyncAdapter` impl that
//! dispatches across the FFI boundary into a loaded plugin's
//! [`crate::vtables::SyncVtable`].
//!
//! Same shape as [`super::calendar::FfiCalendarAdapter`], but the
//! status-to-error mapping targets `sync_core::SyncError`
//! instead of `cal_core::Error`. The sync trait's argument types
//! (LogFile, Snapshot, MetaJson, LogFileName, DeviceCursor) all
//! already derive `Serialize` / `Deserialize` in sync-core so the
//! JSON bridge works without bespoke wire shapes.

use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use sync_core::error::{SyncError, SyncResult};
use sync_core::log::{LogFile, LogFileName};
use sync_core::meta::MetaJson;
use sync_core::snapshot::Snapshot;
use sync_core::{DeviceCursor, SyncAdapter};
use tracing::warn;

use crate::manager::LoadedInstance;
use crate::vtables::SyncVtable;

use super::call::{call_method, decode_payload, encode_args};
use cal_core::{ErrorClass, WriteError, WriteRefusal};

pub struct FfiSyncAdapter {
    instance: Arc<LoadedInstance>,
    vtable: VtableSnapshot,
}

#[derive(Clone, Copy)]
struct VtableSnapshot {
    test_connection: Option<crate::vtables::VtableMethodFn>,
    fetch_meta: Option<crate::vtables::VtableMethodFn>,
    push_meta: Option<crate::vtables::VtableMethodFn>,
    fetch_new_logs: Option<crate::vtables::VtableMethodFn>,
    push_log: Option<crate::vtables::VtableMethodFn>,
    fetch_snapshot: Option<crate::vtables::VtableMethodFn>,
    push_snapshot: Option<crate::vtables::VtableMethodFn>,
    delete_log: Option<crate::vtables::VtableMethodFn>,
    push_sound_asset: Option<crate::vtables::VtableMethodFn>,
    fetch_sound_asset: Option<crate::vtables::VtableMethodFn>,
}

impl FfiSyncAdapter {
    /// Wrap a loaded sync-adapter plugin instance so it can be
    /// handed to the orchestrator as `Arc<dyn SyncAdapter>`.
    /// Returns `None` if the vtable pointer is NULL or the
    /// minimum-surface check fails (the sync trait needs at
    /// least fetch_meta / push_meta / fetch_new_logs / push_log
    /// to do anything useful).
    pub fn new(instance: Arc<LoadedInstance>) -> Option<Self> {
        let plugin = instance.plugin().clone();
        // Null pointer, or a layout this host cannot read — either way the
        // plugin is not callable. `adapter_vtable` reads `vtable_version` before
        // it trusts anything else in the struct.
        let Some(outer) = super::adapter_vtable(&plugin) else {
            warn!(
                plugin_id = %plugin.manifest.id,
                host_abi = crate::ABI_VERSION,
                "sync plugin has no vtable this host can read; refusing to wrap",
            );
            return None;
        };
        if outer.sync.is_null() {
            // The plugin does not serve this family. Not an error here: the
            // registry asks every shim and lets the null answer decide.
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
        let vtable = match unsafe { crate::vtables::read_vtable(outer.sync) } {
            Ok(vtable) => vtable,
            // Named, not lumped: "wrong revision" and "you left
            // struct_size at zero" send a plugin author to different
            // fields, and this line is the only thing that tells them
            // which surface went missing and why.
            Err(why) => {
                warn!(
                    plugin_id = %plugin.manifest.id,
                    %why,
                    "refusing to wrap the sync surface: its vtable is unreadable",
                );
                return None;
            }
        };
        let vtable_ref: &SyncVtable = &vtable;
        if !vtable_ref.has_minimum_surface() {
            warn!(
                plugin_id = %plugin.manifest.id,
                "sync plugin's vtable lacks fetch_meta/push_meta/fetch_new_logs/push_log; refusing to wrap",
            );
            return None;
        }
        let snapshot = VtableSnapshot {
            test_connection: vtable_ref.test_connection,
            fetch_meta: vtable_ref.fetch_meta,
            push_meta: vtable_ref.push_meta,
            fetch_new_logs: vtable_ref.fetch_new_logs,
            push_log: vtable_ref.push_log,
            fetch_snapshot: vtable_ref.fetch_snapshot,
            push_snapshot: vtable_ref.push_snapshot,
            delete_log: vtable_ref.delete_log,
            push_sound_asset: vtable_ref.push_sound_asset,
            fetch_sound_asset: vtable_ref.fetch_sound_asset,
        };
        Some(Self {
            instance,
            vtable: snapshot,
        })
    }
}

/// The sync error a plugin failed with, by its kind: folded where the sync
/// error has no variant of its own, the words in front saying what it was.
/// A sync error has no place for facts; it keeps the text they read as.
fn sync_error(err: WriteError) -> SyncError {
    let detail = err.text();
    if err.refusal == Some(WriteRefusal::ProviderBusy) || err.busy.is_some() {
        return SyncError::Busy(detail);
    }
    match err.class {
        ErrorClass::Unsupported => SyncError::Protocol(format!("plugin missing method: {detail}")),
        ErrorClass::InvalidInput => SyncError::Protocol(format!("plugin rejected args: {detail}")),
        ErrorClass::Auth => SyncError::Auth(detail),
        ErrorClass::Forbidden => SyncError::Forbidden(detail),
        ErrorClass::Network | ErrorClass::Unreached => SyncError::Network(detail),
        ErrorClass::NotFound => SyncError::NotFound(detail),
        ErrorClass::Protocol => SyncError::Protocol(detail),
        ErrorClass::Io => SyncError::Io(detail),
        ErrorClass::Conflict => SyncError::Protocol(format!("conflict: {detail}")),
        ErrorClass::Internal => SyncError::Internal(detail),
    }
}

async fn call_then_decode<T, A>(
    method: Option<crate::vtables::VtableMethodFn>,
    instance: &Arc<LoadedInstance>,
    args: &A,
) -> SyncResult<T>
where
    T: serde::de::DeserializeOwned,
    A: Serialize,
{
    let bytes = encode_args(args).map_err(|e| SyncError::Internal(format!("encode args: {e}")))?;
    let bytes = call_method(method, instance, bytes)
        .await
        .map_err(|err| sync_error(*err))?;
    decode_payload(&bytes).map_err(|e| SyncError::Protocol(format!("decode plugin response: {e}")))
}

async fn call_for_unit<A: Serialize>(
    method: Option<crate::vtables::VtableMethodFn>,
    instance: &Arc<LoadedInstance>,
    args: &A,
) -> SyncResult<()> {
    let bytes = encode_args(args).map_err(|e| SyncError::Internal(format!("encode args: {e}")))?;
    call_method(method, instance, bytes)
        .await
        .map_err(|err| sync_error(*err))?;
    Ok(())
}

#[derive(Serialize)]
struct PushSoundAssetArgs<'a> {
    hash: &'a str,
    extension: &'a str,
    bytes_base64: String,
    _phantom: std::marker::PhantomData<&'a ()>,
}

#[derive(Serialize)]
struct FetchSoundAssetArgs<'a> {
    hash: &'a str,
    extension: &'a str,
}

#[async_trait]
impl SyncAdapter for FfiSyncAdapter {
    async fn test_connection(&self) -> SyncResult<()> {
        call_for_unit(self.vtable.test_connection, &self.instance, &()).await
    }

    async fn fetch_meta(&self) -> SyncResult<Option<MetaJson>> {
        call_then_decode(self.vtable.fetch_meta, &self.instance, &()).await
    }

    async fn push_meta(&self, meta: &MetaJson) -> SyncResult<()> {
        call_for_unit(self.vtable.push_meta, &self.instance, meta).await
    }

    async fn fetch_new_logs(&self, since: &DeviceCursor) -> SyncResult<Vec<LogFile>> {
        call_then_decode(self.vtable.fetch_new_logs, &self.instance, since).await
    }

    async fn push_log(&self, log: &LogFile) -> SyncResult<()> {
        call_for_unit(self.vtable.push_log, &self.instance, log).await
    }

    async fn fetch_snapshot(&self) -> SyncResult<Option<Snapshot>> {
        call_then_decode(self.vtable.fetch_snapshot, &self.instance, &()).await
    }

    async fn push_snapshot(&self, snapshot: &Snapshot) -> SyncResult<()> {
        call_for_unit(self.vtable.push_snapshot, &self.instance, snapshot).await
    }

    async fn delete_log(&self, name: &LogFileName) -> SyncResult<()> {
        call_for_unit(self.vtable.delete_log, &self.instance, name).await
    }

    async fn push_sound_asset(&self, hash: &str, extension: &str, bytes: &[u8]) -> SyncResult<()> {
        use base64::Engine as _;
        let args = PushSoundAssetArgs {
            hash,
            extension,
            bytes_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
            _phantom: std::marker::PhantomData,
        };
        call_for_unit(self.vtable.push_sound_asset, &self.instance, &args).await
    }

    async fn fetch_sound_asset(&self, hash: &str, extension: &str) -> SyncResult<Option<Vec<u8>>> {
        use base64::Engine as _;
        let args = FetchSoundAssetArgs { hash, extension };
        let maybe_b64: Option<String> =
            call_then_decode(self.vtable.fetch_sound_asset, &self.instance, &args).await?;
        match maybe_b64 {
            None => Ok(None),
            Some(s) => base64::engine::general_purpose::STANDARD
                .decode(s)
                .map(Some)
                .map_err(|e| {
                    SyncError::Protocol(format!("plugin returned bad base64 for sound asset: {e}"))
                }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind a sync plugin fails with lands in the closest sync error,
    /// folded with its words where the sync error has no variant of its own.
    #[test]
    fn a_sync_plugin_error_is_the_sync_error_of_its_kind() {
        for (class, expected) in [
            (ErrorClass::Auth, SyncError::Auth("t".into())),
            (ErrorClass::Forbidden, SyncError::Forbidden("t".into())),
            (ErrorClass::NotFound, SyncError::NotFound("t".into())),
            (
                ErrorClass::Conflict,
                SyncError::Protocol("conflict: t".into()),
            ),
            (ErrorClass::Network, SyncError::Network("t".into())),
            (ErrorClass::Unreached, SyncError::Network("t".into())),
            (ErrorClass::Protocol, SyncError::Protocol("t".into())),
            (
                ErrorClass::InvalidInput,
                SyncError::Protocol("plugin rejected args: t".into()),
            ),
            (
                ErrorClass::Unsupported,
                SyncError::Protocol("plugin missing method: t".into()),
            ),
            (ErrorClass::Internal, SyncError::Internal("t".into())),
            (ErrorClass::Io, SyncError::Io("t".into())),
        ] {
            assert_eq!(
                format!("{:?}", sync_error(WriteError::new(class, "t"))),
                format!("{expected:?}"),
                "{class:?}"
            );
        }
    }

    /// A sync error has no place for facts: it keeps the text they read as,
    /// never an empty one.
    #[test]
    fn a_sync_plugin_error_with_facts_keeps_their_text() {
        let busy: WriteError = serde_json::from_value(serde_json::json!({
            "class": "network",
            "busy": { "detail": "http-429" },
            "wait_ms": 30000
        }))
        .unwrap();
        assert_eq!(
            format!("{:?}", sync_error(busy)),
            format!(
                "{:?}",
                SyncError::Busy("provider-busy: http-429 wait=30".into())
            )
        );
    }
}
