//! `FfiVcAdapter` — `vc_core::VcAdapter` impl that dispatches
//! across the FFI boundary into a loaded plugin's
//! [`crate::vtables::VcVtable`].
//!
//! Same shape as [`super::sync::FfiSyncAdapter`] — single
//! vtable (no multi-capability wrapper because videoconference
//! plugins are single-capability by design) + spawn_blocking
//! dispatch + status-to-error mapping targeting
//! `vc_core::VcError`.

use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use tracing::warn;
use vc_core::{
    Meeting, MeetingChange, MeetingId, MeetingRemoval, NewMeeting, VcAdapter, VcError, VcResult,
};

use crate::manager::{InFlightGuard, LoadedInstance};
use crate::vtables::VcVtable;

use super::call::{call_method, decode_payload, encode_args};
use cal_core::{ErrorClass, WriteError};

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

/// The meeting error a plugin failed with: one that says more than its kind
/// (a busy provider, a request never sent) as the core error it is, facts
/// and all (`VcError::Provider`); any other by its kind, each kind in the closest
/// `VcError` variant, the words in front of some saying what the host made
/// of it.
fn vc_error(err: WriteError) -> VcError {
    let err = err.normalized();
    if err.has_facts() {
        return VcError::Provider(cal_core::Error::from(err));
    }
    let WriteError { class, detail, .. } = err;
    match class {
        ErrorClass::Unsupported => VcError::Unsupported(format!("plugin missing method: {detail}")),
        ErrorClass::InvalidInput => {
            VcError::InvalidInput(format!("plugin rejected args: {detail}"))
        }
        ErrorClass::Auth => VcError::Authentication(detail),
        ErrorClass::Forbidden => VcError::Forbidden(detail),
        // An unreached error has facts, so it is carried above.
        ErrorClass::Network | ErrorClass::Unreached => VcError::Network(detail),
        ErrorClass::NotFound => VcError::NotFound(detail),
        ErrorClass::Protocol => VcError::Protocol(detail),
        ErrorClass::Conflict => VcError::Protocol(format!("conflict: {detail}")),
        ErrorClass::Io => VcError::Network(format!("io: {detail}")),
        ErrorClass::Internal => VcError::Internal(detail),
    }
}

async fn call_then_decode<T, A>(
    method: Option<crate::vtables::VtableMethodFn>,
    instance_addr: usize,
    args: &A,
) -> VcResult<T>
where
    T: serde::de::DeserializeOwned,
    A: Serialize,
{
    let bytes = encode_args(args).map_err(|e| VcError::Internal(format!("encode args: {e}")))?;
    let bytes = call_method(method, instance_addr, bytes)
        .await
        .map_err(|err| vc_error(*err))?;
    decode_payload(&bytes).map_err(|e| VcError::Protocol(format!("decode plugin response: {e}")))
}

async fn call_for_unit<A: Serialize>(
    method: Option<crate::vtables::VtableMethodFn>,
    instance_addr: usize,
    args: &A,
) -> VcResult<()> {
    let bytes = encode_args(args).map_err(|e| VcError::Internal(format!("encode args: {e}")))?;
    call_method(method, instance_addr, bytes)
        .await
        .map_err(|err| vc_error(*err))?;
    Ok(())
}

#[async_trait]
impl VcAdapter for FfiVcAdapter {
    async fn create_meeting(&self, spec: NewMeeting) -> VcResult<Meeting> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.create_meeting, self.handle_addr, &spec).await
    }

    async fn get_meeting(&self, id: &MeetingId) -> VcResult<Option<Meeting>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.get_meeting, self.handle_addr, id).await
    }

    async fn delete_meeting(&self, removal: MeetingRemoval) -> VcResult<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_for_unit(self.vtable.delete_meeting, self.handle_addr, &removal).await
    }

    async fn update_meeting(&self, change: MeetingChange) -> VcResult<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_for_unit(self.vtable.update_meeting, self.handle_addr, &change).await
    }

    fn can_list_meetings(&self) -> bool {
        self.vtable.list_meetings.is_some()
    }

    async fn resolve_meeting(&self, join_url: &str) -> VcResult<Option<Meeting>> {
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
    ) -> VcResult<Vec<Meeting>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(
            self.vtable.list_meetings,
            self.handle_addr,
            &serde_json::json!({ "start": start, "end": end }),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind a meeting plugin fails with lands in the closest meeting
    /// error, with the words the host has always put in front of some.
    #[test]
    fn a_meeting_plugin_error_is_the_meeting_error_of_its_kind() {
        for (class, expected) in [
            (ErrorClass::Auth, VcError::Authentication("t".into())),
            (ErrorClass::Forbidden, VcError::Forbidden("t".into())),
            (ErrorClass::NotFound, VcError::NotFound("t".into())),
            (
                ErrorClass::Conflict,
                VcError::Protocol("conflict: t".into()),
            ),
            (ErrorClass::Network, VcError::Network("t".into())),
            // Carried whole, so stage 4 can tell it from a lost answer.
            (
                ErrorClass::Unreached,
                VcError::Provider(cal_core::Error::unreached("t")),
            ),
            (ErrorClass::Protocol, VcError::Protocol("t".into())),
            (
                ErrorClass::InvalidInput,
                VcError::InvalidInput("plugin rejected args: t".into()),
            ),
            (
                ErrorClass::Unsupported,
                VcError::Unsupported("plugin missing method: t".into()),
            ),
            (ErrorClass::Internal, VcError::Internal("t".into())),
            (ErrorClass::Io, VcError::Network("io: t".into())),
        ] {
            assert_eq!(
                format!("{:?}", vc_error(WriteError::new(class, "t"))),
                format!("{expected:?}"),
                "{class:?}"
            );
        }
    }
}
