//! `FfiVcAdapter` — `vc_core::VcAdapter` impl that dispatches
//! across the FFI boundary into a loaded plugin's
//! [`crate::vtables::VcVtable`].
//!
//! Same shape as [`super::sync::FfiSyncAdapter`] — single
//! vtable (no multi-capability wrapper because videoconference
//! plugins are single-capability by design) + spawn_blocking
//! dispatch; a failure is the core error the plugin answered with.

use std::sync::Arc;

use async_trait::async_trait;
use cal_core::{Error, Result};
use serde::Serialize;
use tracing::warn;
use vc_core::{Meeting, MeetingChange, MeetingId, MeetingRemoval, NewMeeting, VcAdapter};

use crate::manager::{InFlightGuard, LoadedInstance};
use crate::vtables::VcVtable;

use super::call::{cal_error, call_method, decode_payload, encode_args};

pub struct FfiVcAdapter {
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
    create_meeting: Option<crate::vtables::VtableMethodFn>,
    get_meeting: Option<crate::vtables::VtableMethodFn>,
    delete_meeting: Option<crate::vtables::VtableMethodFn>,
    resolve_meeting: Option<crate::vtables::VtableMethodFn>,
    list_meetings: Option<crate::vtables::VtableMethodFn>,
    update_meeting: Option<crate::vtables::VtableMethodFn>,
}

impl FfiVcAdapter {
    /// Wrap a loaded vc-adapter plugin instance so it can be
    /// handed to the host as `Arc<dyn VcAdapter>`. Returns
    /// `None` if the vtable pointer is NULL or the minimum-
    /// surface check fails (need at least create_meeting +
    /// delete_meeting to be useful — see
    /// [`VcVtable::has_minimum_surface`]).
    pub fn new(instance: Arc<LoadedInstance>) -> Option<Self> {
        let plugin = instance.plugin().clone();
        // Null pointer, or a layout this host cannot read — either way the
        // plugin is not callable. `adapter_vtable` reads `vtable_version` before
        // it trusts anything else in the struct.
        let Some(outer) = super::adapter_vtable(&plugin) else {
            warn!(
                plugin_id = %plugin.manifest.id,
                host_abi = crate::ABI_VERSION,
                "vc plugin has no vtable this host can read; refusing to wrap",
            );
            return None;
        };
        if outer.videoconference.is_null() {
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
        let vtable = match unsafe { crate::vtables::read_vtable(outer.videoconference) } {
            Ok(vtable) => vtable,
            // Named, not lumped: "wrong revision" and "you left
            // struct_size at zero" send a plugin author to different
            // fields, and this line is the only thing that tells them
            // which surface went missing and why.
            Err(why) => {
                warn!(
                    plugin_id = %plugin.manifest.id,
                    %why,
                    "refusing to wrap the videoconference surface: its vtable is unreadable",
                );
                return None;
            }
        };
        let vtable_ref: &VcVtable = &vtable;
        if !vtable_ref.has_minimum_surface() {
            warn!(
                plugin_id = %plugin.manifest.id,
                "vc plugin's vtable lacks create_meeting/delete_meeting; refusing to wrap",
            );
            return None;
        }
        let snapshot = VtableSnapshot {
            create_meeting: vtable_ref.create_meeting,
            get_meeting: vtable_ref.get_meeting,
            delete_meeting: vtable_ref.delete_meeting,
            resolve_meeting: vtable_ref.resolve_meeting,
            list_meetings: vtable_ref.list_meetings,
            update_meeting: vtable_ref.update_meeting,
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

#[async_trait]
impl VcAdapter for FfiVcAdapter {
    async fn create_meeting(&self, spec: NewMeeting) -> Result<Meeting> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.create_meeting, self.handle_addr, &spec).await
    }

    async fn get_meeting(&self, id: &MeetingId) -> Result<Option<Meeting>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.get_meeting, self.handle_addr, id).await
    }

    async fn delete_meeting(&self, removal: MeetingRemoval) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_for_unit(self.vtable.delete_meeting, self.handle_addr, &removal).await
    }

    async fn update_meeting(&self, change: MeetingChange) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_for_unit(self.vtable.update_meeting, self.handle_addr, &change).await
    }

    fn can_list_meetings(&self) -> bool {
        self.vtable.list_meetings.is_some()
    }

    async fn resolve_meeting(&self, join_url: &str) -> Result<Option<Meeting>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(
            self.vtable.resolve_meeting,
            self.handle_addr,
            &serde_json::json!({ "join_url": join_url }),
        )
        .await
    }

    async fn list_meetings(
        &self,
        start: chrono::DateTime<chrono::Utc>,
        end: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<Meeting>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(
            self.vtable.list_meetings,
            self.handle_addr,
            &serde_json::json!({ "start": start, "end": end }),
        )
        .await
    }
}
