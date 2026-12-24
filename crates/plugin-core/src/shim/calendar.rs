//! `FfiCalendarAdapter` — `cal_core::CalendarFeature` impl that
//! dispatches every method across the FFI boundary into a loaded
//! plugin's [`crate::vtables::CalendarVtable`].
//!
//! Canonical pattern for the other three shims (Tasks /
//! Contacts / Sync): hold the [`LoadedInstance`] Arc (which in
//! turn keeps the loaded plugin alive), cache the per-account
//! handle, and implement the trait by going through
//! `encode_args` → `call_method` → `decode_payload`.

use std::sync::Arc;

use async_trait::async_trait;
use cal_core::adapter::{CalendarFeature, ChangeSet, ItemRef};
use cal_core::error::{Error, Result};
use cal_core::types::{AttendeeStatus, Calendar, DateRange, Event, FreeBusy, NewEvent};
use serde::Serialize;
use tracing::warn;

use crate::manager::{InFlightGuard, LoadedInstance};
use crate::vtables::CalendarVtable;

use super::call::{cal_error, call_method, decode_payload, encode_args};

/// Holds a loaded calendar-adapter plugin instance + a snapshot
/// of the methods we expect on its vtable. The vtable pointer is
/// resolved once (in [`Self::new`]) so every method call avoids
/// the type-cast each time.
///
/// `Arc<LoadedInstance>` keeps both the per-account state in the
/// plugin AND the shared library alive across every
/// `spawn_blocking` we issue; once the shim itself drops + every
/// consumer Arc goes away, the instance's `close_instance`
/// fires and (when no more instances of the same plugin exist)
/// the manager can unload the library safely.
pub struct FfiCalendarAdapter {
    /// Keeps the loaded instance — and the loaded plugin Arc it
    /// transitively holds — alive. Don't dereference directly
    /// for vtable calls; use `instance_handle()` instead.
    _instance: Arc<LoadedInstance>,
    /// Cached opaque per-account handle. `*mut c_void` itself
    /// isn't `Send`/`Sync`, so we store the address as `usize`
    /// and cast at the call site (see `instance_handle`).
    handle_addr: usize,
    /// Cached copy of each method-pointer slot from the plugin's
    /// vtable. Copies (rather than holding a `&CalendarVtable`)
    /// because we hand individual fn pointers to `spawn_blocking`
    /// closures — those need `'static` so the borrow has to
    /// disappear before the closure runs.
    vtable: VtableSnapshot,
    /// In-flight counter handle shared with the
    /// [`crate::manager::LoadedPlugin`]. Every FFI-dispatching
    /// trait method brackets its body with an [`InFlightGuard`]
    /// derived from this Arc so the host's unload path can
    /// observe a deterministic "is anything in flight" gate.
    in_flight: Arc<std::sync::atomic::AtomicUsize>,
}

/// Owned snapshot of every fn-pointer slot. We copy these out
/// of the [`CalendarVtable`] at construction time so each
/// `spawn_blocking` closure can move its own copy without having
/// to hold a reference back into the manager.
#[derive(Clone, Copy)]
struct VtableSnapshot {
    list_calendars: Option<crate::vtables::VtableMethodFn>,
    get_events: Option<crate::vtables::VtableMethodFn>,
    create_event: Option<crate::vtables::VtableMethodFn>,
    update_event: Option<crate::vtables::VtableMethodFn>,
    delete_event: Option<crate::vtables::VtableMethodFn>,
    get_free_busy: Option<crate::vtables::VtableMethodFn>,
    add_event_exdate: Option<crate::vtables::VtableMethodFn>,
    rename_calendar: Option<crate::vtables::VtableMethodFn>,
    get_events_delta: Option<crate::vtables::VtableMethodFn>,
    current_user_email: Option<crate::vtables::VtableMethodFn>,
    respond_to_event: Option<crate::vtables::VtableMethodFn>,
    get_series_rows: Option<crate::vtables::VtableMethodFn>,
    move_event: Option<crate::vtables::VtableMethodFn>,
    record_guest_answer: Option<crate::vtables::VtableMethodFn>,
    respond_to_occurrence: Option<crate::vtables::VtableMethodFn>,
    created_event_id: Option<crate::vtables::VtableMethodFn>,
}

impl FfiCalendarAdapter {
    /// Wrap a loaded calendar-adapter plugin instance so it can
    /// be handed to the rest of the host as
    /// `Arc<dyn CalendarFeature>`. Returns `None` when the
    /// plugin doesn't actually provide the calendar capability
    /// (its [`crate::vtables::AdapterVtable::calendar`] slot is null) or
    /// fails the minimum-surface check.
    ///
    /// Multi-capability plugins (e.g. CalDAV providing
    /// calendar + tasks + contacts) wrap the same loaded
    /// instance once per capability via the three FfiAdapter
    /// shims — they all share the same per-account handle.
    pub fn new(instance: Arc<LoadedInstance>) -> Option<Self> {
        let plugin = instance.plugin().clone();
        // Null pointer, or a layout this host cannot read — either way the
        // plugin is not callable. `adapter_vtable` reads `vtable_version` before
        // it trusts anything else in the struct.
        let Some(outer) = super::adapter_vtable(&plugin) else {
            warn!(
                plugin_id = %plugin.manifest.id,
                host_abi = crate::ABI_VERSION,
                "calendar plugin has no vtable this host can read; refusing to wrap",
            );
            return None;
        };
        if outer.calendar.is_null() {
            // Plugin didn't declare Capability::Calendar — not an
            // error, just means the registry should skip the
            // calendar slot for this plugin.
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
        let vtable = match unsafe { crate::vtables::read_vtable(outer.calendar) } {
            Ok(vtable) => vtable,
            // Named, not lumped: "wrong revision" and "you left
            // struct_size at zero" send a plugin author to different
            // fields, and this line is the only thing that tells them
            // which surface went missing and why.
            Err(why) => {
                warn!(
                    plugin_id = %plugin.manifest.id,
                    %why,
                    "refusing to wrap the calendar surface: its vtable is unreadable",
                );
                return None;
            }
        };
        let vtable_ref: &CalendarVtable = &vtable;
        if !vtable_ref.has_minimum_surface() {
            warn!(
                plugin_id = %plugin.manifest.id,
                "calendar plugin's vtable lacks list_calendars; refusing to wrap",
            );
            return None;
        }
        let snapshot = VtableSnapshot {
            list_calendars: vtable_ref.list_calendars,
            get_events: vtable_ref.get_events,
            create_event: vtable_ref.create_event,
            update_event: vtable_ref.update_event,
            delete_event: vtable_ref.delete_event,
            get_free_busy: vtable_ref.get_free_busy,
            add_event_exdate: vtable_ref.add_event_exdate,
            rename_calendar: vtable_ref.rename_calendar,
            get_events_delta: vtable_ref.get_events_delta,
            current_user_email: vtable_ref.current_user_email,
            respond_to_event: vtable_ref.respond_to_event,
            get_series_rows: vtable_ref.get_series_rows,
            move_event: vtable_ref.move_event,
            record_guest_answer: vtable_ref.record_guest_answer,
            respond_to_occurrence: vtable_ref.respond_to_occurrence,
            created_event_id: vtable_ref.created_event_id,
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

/// Helper to turn a call's outcome into either a typed value
/// (via `decode_payload`) or the `cal_core::Error` of the kind its
/// error object names (`cal_error`).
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

/// Same shape as [`call_then_decode`] but for trait methods that
/// return `()`: a success's payload is ignored (empty is fine), a
/// failure reads as there.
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

// JSON-shape helpers — one struct per method that carries multiple
// arguments. Single-arg methods reuse the typed arg directly.

#[derive(Serialize)]
struct GetEventsArgs<'a> {
    calendar_id: &'a str,
    range: DateRange,
}

#[derive(Serialize)]
struct GetEventsDeltaArgs<'a> {
    calendar_id: &'a str,
    range: DateRange,
    since_token: Option<&'a str>,
}

#[derive(Serialize)]
struct CreateEventArgs<'a> {
    calendar_id: &'a str,
    event: NewEvent,
}

#[derive(Serialize)]
struct CreatedEventIdArgs<'a> {
    calendar_id: &'a str,
    event: &'a NewEvent,
}

#[derive(Serialize)]
struct DeleteEventArgs<'a> {
    event: &'a ItemRef,
    send_cancellations: bool,
}

#[derive(Serialize)]
struct GetFreeBusyArgs<'a> {
    emails: Vec<&'a str>,
    range: DateRange,
}

#[derive(Serialize)]
struct AddExdateArgs<'a> {
    series: &'a ItemRef,
    occurrence: chrono::DateTime<chrono::Utc>,
    send_cancellations: bool,
}

#[derive(Serialize)]
struct RenameCalendarArgs<'a> {
    calendar_id: &'a str,
    new_name: &'a str,
}

#[derive(Serialize)]
struct RespondToEventArgs<'a> {
    event: &'a ItemRef,
    status: AttendeeStatus,
    send_response: bool,
}

#[derive(Serialize)]
struct RespondToOccurrenceArgs<'a> {
    series: &'a ItemRef,
    occurrence: chrono::DateTime<chrono::Utc>,
    status: AttendeeStatus,
    send_response: bool,
}

#[derive(Serialize)]
struct GetSeriesRowsArgs<'a> {
    master: &'a Event,
}

#[derive(Serialize)]
struct MoveEventArgs<'a> {
    event_id: &'a str,
    from_calendar_id: &'a str,
    to_calendar_id: &'a str,
}

#[derive(Serialize)]
struct RecordGuestAnswerArgs<'a> {
    meeting: &'a Event,
    address: &'a str,
    status: AttendeeStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    occurrence: Option<chrono::DateTime<chrono::Utc>>,
}

#[async_trait]
impl CalendarFeature for FfiCalendarAdapter {
    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.list_calendars, self.handle_addr, &()).await
    }

    async fn get_events(&self, calendar_id: &str, range: DateRange) -> Result<Vec<Event>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = GetEventsArgs { calendar_id, range };
        call_then_decode(self.vtable.get_events, self.handle_addr, &args).await
    }

    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> Result<Event> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = CreateEventArgs { calendar_id, event };
        call_then_decode(self.vtable.create_event, self.handle_addr, &args).await
    }

    async fn update_event(&self, event: Event) -> Result<Event> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        call_then_decode(self.vtable.update_event, self.handle_addr, &event).await
    }

    async fn delete_event(&self, event: &ItemRef, send_cancellations: bool) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = DeleteEventArgs {
            event,
            send_cancellations,
        };
        call_for_unit(self.vtable.delete_event, self.handle_addr, &args).await
    }

    async fn get_free_busy(&self, emails: &[&str], range: DateRange) -> Result<Vec<FreeBusy>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = GetFreeBusyArgs {
            emails: emails.to_vec(),
            range,
        };
        call_then_decode(self.vtable.get_free_busy, self.handle_addr, &args).await
    }

    async fn add_event_exdate(
        &self,
        series: &ItemRef,
        occurrence: chrono::DateTime<chrono::Utc>,
        send_cancellations: bool,
    ) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = AddExdateArgs {
            series,
            occurrence,
            send_cancellations,
        };
        call_for_unit(self.vtable.add_event_exdate, self.handle_addr, &args).await
    }

    async fn rename_calendar(&self, calendar_id: &str, new_name: &str) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = RenameCalendarArgs {
            calendar_id,
            new_name,
        };
        call_for_unit(self.vtable.rename_calendar, self.handle_addr, &args).await
    }

    fn offers_changes(&self) -> bool {
        self.vtable.get_events_delta.is_some()
    }

    async fn get_events_delta(
        &self,
        calendar_id: &str,
        range: DateRange,
        since_token: Option<&str>,
    ) -> Result<ChangeSet<Event>> {
        // Null slot → Unsupported via `call_method`; the host falls
        // back to a full `get_events`.
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = GetEventsDeltaArgs {
            calendar_id,
            range,
            since_token,
        };
        call_then_decode(self.vtable.get_events_delta, self.handle_addr, &args).await
    }

    async fn current_user_email(&self) -> Result<Option<String>> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        // A null slot (read-only adapters that have no identity) maps to
        // `Unsupported`; for *this* method that means "identity unknown",
        // which is `Ok(None)`, not an error — the host just hides RSVP.
        match call_then_decode::<Option<String>, _>(
            self.vtable.current_user_email,
            self.handle_addr,
            &(),
        )
        .await
        {
            Ok(v) => Ok(v),
            Err(Error::Unsupported(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn respond_to_event(
        &self,
        event: &ItemRef,
        status: AttendeeStatus,
        send_response: bool,
    ) -> Result<()> {
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = RespondToEventArgs {
            event,
            status,
            send_response,
        };
        call_for_unit(self.vtable.respond_to_event, self.handle_addr, &args).await
    }

    async fn get_series_rows(&self, master: &Event) -> Result<Vec<Event>> {
        // Null slot → Unsupported via `call_method`; the host then refuses to
        // send a series it cannot read.
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = GetSeriesRowsArgs { master };
        call_then_decode(self.vtable.get_series_rows, self.handle_addr, &args).await
    }

    fn moves_events(&self) -> bool {
        self.vtable.move_event.is_some()
    }

    async fn move_event(
        &self,
        event_id: &str,
        from_calendar_id: &str,
        to_calendar_id: &str,
    ) -> Result<cal_core::MovedEvent> {
        // Null slot → Unsupported via `call_method`; the host creates at the
        // target and deletes at the source.
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = MoveEventArgs {
            event_id,
            from_calendar_id,
            to_calendar_id,
        };
        call_then_decode(self.vtable.move_event, self.handle_addr, &args).await
    }

    async fn record_guest_answer(
        &self,
        meeting: &Event,
        address: &str,
        status: AttendeeStatus,
        occurrence: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<bool> {
        // Null slot → Unsupported via `call_method`; the host keeps the
        // answer itself.
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = RecordGuestAnswerArgs {
            meeting,
            address,
            status,
            occurrence,
        };
        call_then_decode(self.vtable.record_guest_answer, self.handle_addr, &args).await
    }

    async fn respond_to_occurrence(
        &self,
        series: &ItemRef,
        occurrence: chrono::DateTime<chrono::Utc>,
        status: AttendeeStatus,
        send_response: bool,
    ) -> Result<()> {
        // Null slot → Unsupported via `call_method`: refused, never sent to
        // the whole series.
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = RespondToOccurrenceArgs {
            series,
            occurrence,
            status,
            send_response,
        };
        call_for_unit(self.vtable.respond_to_occurrence, self.handle_addr, &args).await
    }

    async fn created_event_id(
        &self,
        calendar_id: &str,
        event: &NewEvent,
    ) -> Result<Option<String>> {
        // Null slot → Unsupported via `call_method`: whether the event stands
        // stays open, and it is not sent again by itself.
        let _guard = InFlightGuard::enter(Arc::clone(&self.in_flight));
        let args = CreatedEventIdArgs { calendar_id, event };
        call_then_decode(self.vtable.created_event_id, self.handle_addr, &args).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::*;
    use crate::manifest::PluginManifest;
    use crate::vtables::CalendarVtable;
    use std::os::raw::c_void;
    use std::sync::Mutex;

    // For `list_calendars` we'll return a fixed 2-cal JSON. The
    // test reads them back through the shim + asserts.
    static LIST_CALENDARS_CALLED: Mutex<usize> = Mutex::new(0);

    extern "C" fn fake_list_calendars(
        _instance: *mut c_void,
        _args_ptr: *const u8,
        _args_len: usize,
    ) -> PluginCallResult {
        *LIST_CALENDARS_CALLED.lock().unwrap() += 1;
        let cals = vec![
            Calendar {
                color_label: None,
                supports_scheduling: false,
                supports_event_color: false,
                always_notifies_attendees: false,
                invitations_reply_only: false,
                stores_occurrence_exceptions: false,
                notifier_name: None,
                invites_by_file: false,
                id: "cal-1".into(),
                name: "Calendar One".into(),
                color: None,
                read_only: false,
                default_sound: None,
                invitation_import: Default::default(),
                keeps_uid: false,
                time_zones: cal_core::CalendarZones::Every,
                end_zone: true,
                occurrence_zone: false,
                clears_zone: true,
            },
            Calendar {
                color_label: None,
                supports_scheduling: false,
                supports_event_color: false,
                always_notifies_attendees: false,
                invitations_reply_only: false,
                stores_occurrence_exceptions: false,
                notifier_name: None,
                invites_by_file: false,
                id: "cal-2".into(),
                name: "Calendar Two".into(),
                color: None,
                read_only: true,
                default_sound: None,
                invitation_import: Default::default(),
                keeps_uid: false,
                time_zones: cal_core::CalendarZones::Every,
                end_zone: true,
                occurrence_zone: false,
                clears_zone: true,
            },
        ];
        let json = serde_json::to_vec(&cals).expect("serialise");
        // We deliberately leak the boxed buffer so the lifetime
        // story matches what a real plugin would do (the bytes
        // outlive the call until the host frees them).
        let mut boxed = json.into_boxed_slice();
        let data = boxed.as_mut_ptr();
        let len = boxed.len();
        std::mem::forget(boxed);
        unsafe extern "C" fn free_boxed(data: *mut u8, len: usize) {
            if !data.is_null() {
                let _ = Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len));
            }
        }
        PluginCallResult {
            status: PLUGIN_CALL_OK,
            payload: PluginBytes {
                data,
                len,
                free: Some(free_boxed),
            },
        }
    }

    // For an error-path test: a `list_calendars` that answers with an
    // auth error and a custom message, which the shim translates into
    // Error::Authentication.
    extern "C" fn fake_auth_error(
        _instance: *mut c_void,
        _args_ptr: *const u8,
        _args_len: usize,
    ) -> PluginCallResult {
        let msg = b"creds rejected".to_vec();
        let mut boxed = msg.into_boxed_slice();
        let data = boxed.as_mut_ptr();
        let len = boxed.len();
        std::mem::forget(boxed);
        unsafe extern "C" fn free_boxed(data: *mut u8, len: usize) {
            if !data.is_null() {
                let _ = Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len));
            }
        }
        PluginCallResult {
            status: PLUGIN_CALL_ERR_AUTH,
            payload: PluginBytes {
                data,
                len,
                free: Some(free_boxed),
            },
        }
    }

    // Echoes the series' master back as its one row: the args travel as
    // `{ "master": Event }` and the answer decodes as `Vec<Event>`.
    extern "C" fn fake_get_series_rows(
        _instance: *mut c_void,
        args_ptr: *const u8,
        args_len: usize,
    ) -> PluginCallResult {
        // SAFETY: the shim hands over its own JSON buffer for the call.
        let args = unsafe { std::slice::from_raw_parts(args_ptr, args_len) };
        let value: serde_json::Value = serde_json::from_slice(args).expect("args are JSON");
        let json = serde_json::to_vec(&vec![value["master"].clone()]).expect("serialise");
        let mut boxed = json.into_boxed_slice();
        let data = boxed.as_mut_ptr();
        let len = boxed.len();
        std::mem::forget(boxed);
        unsafe extern "C" fn free_boxed(data: *mut u8, len: usize) {
            if !data.is_null() {
                let _ = Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len));
            }
        }
        PluginCallResult {
            status: PLUGIN_CALL_OK,
            payload: PluginBytes {
                data,
                len,
                free: Some(free_boxed),
            },
        }
    }

    // Answers a move with an event at the target, named after the args: the
    // three ids travel as JSON and the answer decodes as `Event`.
    extern "C" fn fake_move_event(
        _instance: *mut c_void,
        args_ptr: *const u8,
        args_len: usize,
    ) -> PluginCallResult {
        // SAFETY: the shim hands over its own JSON buffer for the call.
        let args = unsafe { std::slice::from_raw_parts(args_ptr, args_len) };
        let value: serde_json::Value = serde_json::from_slice(args).expect("args are JSON");
        let id = format!(
            "{}@{}",
            value["event_id"].as_str().unwrap(),
            value["from_calendar_id"].as_str().unwrap()
        );
        let moved = serde_json::json!({
            "id": id,
            "calendar_id": value["to_calendar_id"],
            "event": {
                "id": id,
                "calendar_id": value["to_calendar_id"],
                "title": "Jour fixe",
                "start": "2026-06-01T07:00:00Z",
                "end": "2026-06-01T08:00:00Z",
                "all_day": false,
                "reminders": [],
                "attendees": [],
                "created_at": "2026-01-01T00:00:00Z",
                "updated_at": "2026-01-01T00:00:00Z"
            }
        });
        let json = serde_json::to_vec(&moved).expect("serialise");
        let mut boxed = json.into_boxed_slice();
        let data = boxed.as_mut_ptr();
        let len = boxed.len();
        std::mem::forget(boxed);
        unsafe extern "C" fn free_boxed(data: *mut u8, len: usize) {
            if !data.is_null() {
                let _ = Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len));
            }
        }
        PluginCallResult {
            status: PLUGIN_CALL_OK,
            payload: PluginBytes {
                data,
                len,
                free: Some(free_boxed),
            },
        }
    }

    // Answers only one occurrence of one series with one status, so each of
    // the four args has to arrive as JSON; anything else is an error.
    extern "C" fn fake_respond_to_occurrence(
        _instance: *mut c_void,
        args_ptr: *const u8,
        args_len: usize,
    ) -> PluginCallResult {
        // SAFETY: the shim hands over its own JSON buffer for the call.
        let args = unsafe { std::slice::from_raw_parts(args_ptr, args_len) };
        let value: serde_json::Value = serde_json::from_slice(args).expect("args are JSON");
        let ours = value["series"]["id"] == "series-1"
            && value["series"]["container_id"] == "primary"
            && value["occurrence"] == "2026-06-08T07:00:00Z"
            && value["status"] == "declined"
            && value["send_response"] == true;
        if !ours {
            return PluginCallResult {
                status: PLUGIN_CALL_ERR_INVALID,
                payload: PluginBytes::empty(),
            };
        }
        PluginCallResult::ok_empty()
    }

    // Finds an event by calendar and key, so both have to arrive as JSON for
    // it to be there.
    extern "C" fn fake_created_event_id(
        _instance: *mut c_void,
        args_ptr: *const u8,
        args_len: usize,
    ) -> PluginCallResult {
        // SAFETY: the shim hands over its own JSON buffer for the call.
        let args = unsafe { std::slice::from_raw_parts(args_ptr, args_len) };
        let value: serde_json::Value = serde_json::from_slice(args).expect("args are JSON");
        let is_there = value["calendar_id"] == "primary" && value["event"]["key"] == "key-1";
        let json = serde_json::to_vec(&is_there.then_some("ev-1")).expect("serialise");
        let mut boxed = json.into_boxed_slice();
        let data = boxed.as_mut_ptr();
        let len = boxed.len();
        std::mem::forget(boxed);
        unsafe extern "C" fn free_boxed(data: *mut u8, len: usize) {
            if !data.is_null() {
                let _ = Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len));
            }
        }
        PluginCallResult {
            status: PLUGIN_CALL_OK,
            payload: PluginBytes {
                data,
                len,
                free: Some(free_boxed),
            },
        }
    }

    // Keeps the answer only for one guest, one occurrence and one status, so
    // each of the four args has to arrive as JSON for the answer to be true.
    extern "C" fn fake_record_guest_answer(
        _instance: *mut c_void,
        args_ptr: *const u8,
        args_len: usize,
    ) -> PluginCallResult {
        // SAFETY: the shim hands over its own JSON buffer for the call.
        let args = unsafe { std::slice::from_raw_parts(args_ptr, args_len) };
        let value: serde_json::Value = serde_json::from_slice(args).expect("args are JSON");
        let kept = value["meeting"]["title"] == "Jour fixe"
            && value["address"] == "lea@example.org"
            && value["status"] == "tentative"
            && value["occurrence"] == "2026-06-08T07:00:00Z";
        let json = serde_json::to_vec(&kept).expect("serialise");
        let mut boxed = json.into_boxed_slice();
        let data = boxed.as_mut_ptr();
        let len = boxed.len();
        std::mem::forget(boxed);
        unsafe extern "C" fn free_boxed(data: *mut u8, len: usize) {
            if !data.is_null() {
                let _ = Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len));
            }
        }
        PluginCallResult {
            status: PLUGIN_CALL_OK,
            payload: PluginBytes {
                data,
                len,
                free: Some(free_boxed),
            },
        }
    }

    // Synthetic LoadedInstance + FfiCalendarAdapter for tests.
    fn make_fake_adapter(
        list_calendars: Option<crate::vtables::VtableMethodFn>,
    ) -> FfiCalendarAdapter {
        make_adapter_from(CalendarVtable {
            list_calendars,
            ..CalendarVtable::empty()
        })
    }

    fn make_adapter_from(cal_vtable: CalendarVtable) -> FfiCalendarAdapter {
        let cal_vtable = Box::new(cal_vtable);
        let cal_ptr: *const CalendarVtable = Box::into_raw(cal_vtable);
        let outer = Box::new(crate::vtables::AdapterVtable {
            calendar: cal_ptr,
            ..crate::vtables::AdapterVtable::empty()
        });
        let vtable_ptr = Box::into_raw(outer) as *mut c_void;

        let id_cstr = std::ffi::CString::new("test.calendar").unwrap();
        let name_cstr = std::ffi::CString::new("Test Calendar").unwrap();
        let version_cstr = std::ffi::CString::new("0.1.0").unwrap();
        let type_cstr = std::ffi::CString::new("adapter").unwrap();
        let descriptor = Box::new(crate::abi::AperioPlugin {
            abi_version: crate::ABI_VERSION,
            id: id_cstr.into_raw(),
            name: name_cstr.into_raw(),
            version: version_cstr.into_raw(),
            plugin_type: type_cstr.into_raw(),
            open_instance: None,
            close_instance: None,
            vtable: vtable_ptr,
        });
        let descriptor_ptr = Box::into_raw(descriptor);

        unsafe extern "C" fn noop_destroy(_: *mut crate::abi::AperioPlugin) {}
        let loaded = crate::manager::test_support::loaded_plugin_for_tests(
            PluginManifest {
                id: "test.calendar".to_string(),
                name: "Test".to_string(),
                version: "0.1.0".to_string(),
                plugin_type: crate::PluginType::Adapter,
                capabilities: vec![crate::Capability::Calendar],
                abi_version: crate::ABI_VERSION,
                min_app_version: "0.1.0".to_string(),
                author: None,
                description: None,
                signed: false,
                recurrence: Default::default(),
                reminders: Default::default(),
                tasks: Default::default(),
                account: None,
                adapter_kind: None,
                single_instance: false,
                min_call_gap_ms: 0,
                adopts_adapter_kinds: Vec::new(),
                kind_names: Default::default(),
                file_imports: Vec::new(),
                strings: Default::default(),
            },
            descriptor_ptr,
            noop_destroy,
        );
        let plugin = Arc::new(loaded);
        let instance =
            crate::manager::test_support::loaded_instance_for_tests(plugin, std::ptr::null_mut());
        FfiCalendarAdapter::new(instance).expect("vtable has minimum surface")
    }

    #[tokio::test]
    async fn list_calendars_round_trips_through_ffi() {
        *LIST_CALENDARS_CALLED.lock().unwrap() = 0;
        let adapter = make_fake_adapter(Some(fake_list_calendars));
        let cals = adapter.list_calendars().await.expect("ok");
        assert_eq!(cals.len(), 2);
        assert_eq!(cals[0].id, "cal-1");
        assert_eq!(cals[1].id, "cal-2");
        assert_eq!(*LIST_CALENDARS_CALLED.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn auth_error_maps_to_cal_core_authentication() {
        let adapter = make_fake_adapter(Some(fake_auth_error));
        let err = adapter.list_calendars().await.unwrap_err();
        match err {
            Error::Authentication(msg) => assert_eq!(msg, "creds rejected"),
            other => panic!("expected Authentication, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn missing_method_yields_unsupported() {
        let adapter = make_fake_adapter(Some(fake_list_calendars));
        let err = adapter
            .delete_event(&ItemRef::new("cal", "ignored"), false)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)));
    }

    /// A series' rows cross the plugin boundary both ways; a plugin without
    /// the slot answers `Unsupported`, so the host keeps its cache's rows.
    #[tokio::test]
    async fn series_rows_round_trip_through_ffi() {
        let master: Event = serde_json::from_value(serde_json::json!({
            "id": "m1",
            "calendar_id": "primary",
            "title": "Jour fixe",
            "start": "2026-06-01T07:00:00Z",
            "end": "2026-06-01T08:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": [],
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        }))
        .expect("a minimal event");
        let adapter = make_adapter_from(CalendarVtable {
            list_calendars: Some(fake_list_calendars),
            get_series_rows: Some(fake_get_series_rows),
            ..CalendarVtable::empty()
        });
        let rows = adapter.get_series_rows(&master).await.expect("ok");
        assert_eq!(rows, vec![master.clone()]);
        let without = make_fake_adapter(Some(fake_list_calendars));
        let err = without.get_series_rows(&master).await.unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    }

    /// A move crosses the plugin boundary both ways; a plugin without the
    /// slot answers `Unsupported`, so the host creates and deletes instead.
    #[tokio::test]
    async fn a_move_round_trips_through_ffi() {
        let adapter = make_adapter_from(CalendarVtable {
            list_calendars: Some(fake_list_calendars),
            move_event: Some(fake_move_event),
            ..CalendarVtable::empty()
        });
        let moved = adapter
            .move_event("ev-1", "cal-a", "cal-b")
            .await
            .expect("ok");
        assert_eq!(moved.id, "ev-1@cal-a");
        assert_eq!(moved.calendar_id, "cal-b");
        assert_eq!(moved.event.expect("read back").title, "Jour fixe");
        assert!(adapter.moves_events());
        let without = make_fake_adapter(Some(fake_list_calendars));
        assert!(!without.moves_events());
        let err = without
            .move_event("ev-1", "cal-a", "cal-b")
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    }

    /// A guest's answer crosses the plugin boundary with all four args; a
    /// plugin without the slot answers `Unsupported`, so the host keeps the
    /// answer itself.
    #[tokio::test]
    async fn a_guest_answer_round_trips_through_ffi() {
        let meeting: Event = serde_json::from_value(serde_json::json!({
            "id": "series-1",
            "calendar_id": "primary",
            "title": "Jour fixe",
            "start": "2026-06-01T07:00:00Z",
            "end": "2026-06-01T08:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": [],
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        }))
        .expect("a minimal event");
        let slot = "2026-06-08T07:00:00Z".parse().unwrap();
        let adapter = make_adapter_from(CalendarVtable {
            list_calendars: Some(fake_list_calendars),
            record_guest_answer: Some(fake_record_guest_answer),
            ..CalendarVtable::empty()
        });
        let kept = adapter
            .record_guest_answer(
                &meeting,
                "lea@example.org",
                AttendeeStatus::Tentative,
                Some(slot),
            )
            .await
            .expect("ok");
        assert!(kept);
        let whole = adapter
            .record_guest_answer(&meeting, "lea@example.org", AttendeeStatus::Tentative, None)
            .await
            .expect("ok");
        assert!(!whole, "no occurrence travels as none");
        let without = make_fake_adapter(Some(fake_list_calendars));
        let err = without
            .record_guest_answer(&meeting, "lea@example.org", AttendeeStatus::Accepted, None)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    }

    /// An answer to one occurrence crosses the plugin boundary with its
    /// slot; a plugin without the slot refuses it rather than answer the
    /// series (Toni, 2026-11-30).
    #[tokio::test]
    async fn an_answer_to_one_occurrence_round_trips_through_ffi() {
        let slot = "2026-06-08T07:00:00Z".parse().unwrap();
        let series = ItemRef::new("primary", "series-1");
        let adapter = make_adapter_from(CalendarVtable {
            list_calendars: Some(fake_list_calendars),
            respond_to_occurrence: Some(fake_respond_to_occurrence),
            ..CalendarVtable::empty()
        });
        adapter
            .respond_to_occurrence(&series, slot, AttendeeStatus::Declined, true)
            .await
            .expect("ok");
        let other = "2026-06-15T07:00:00Z".parse().unwrap();
        assert!(adapter
            .respond_to_occurrence(&series, other, AttendeeStatus::Declined, true)
            .await
            .is_err());
        let without = make_fake_adapter(Some(fake_list_calendars));
        let err = without
            .respond_to_occurrence(&series, slot, AttendeeStatus::Declined, true)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    }

    /// Whether a new event stands crosses the plugin boundary by calendar and
    /// key; a plugin without the slot answers `Unsupported`, never "not there".
    #[tokio::test]
    async fn what_became_of_a_new_event_round_trips_through_ffi() {
        let new = |key: &str| -> NewEvent {
            serde_json::from_value(serde_json::json!({
                "title": "Jour fixe",
                "start": "2026-06-01T07:00:00Z",
                "end": "2026-06-01T08:00:00Z",
                "all_day": false,
                "reminders": [],
                "attendees": [],
                "key": key
            }))
            .expect("a minimal new event")
        };
        let adapter = make_adapter_from(CalendarVtable {
            list_calendars: Some(fake_list_calendars),
            created_event_id: Some(fake_created_event_id),
            ..CalendarVtable::empty()
        });
        let is = |id: &str| Some(id.to_owned());
        let found = adapter.created_event_id("primary", &new("key-1")).await;
        assert_eq!(found.expect("ok"), is("ev-1"));
        let other = adapter.created_event_id("primary", &new("key-2")).await;
        assert_eq!(other.expect("ok"), None);
        let without = make_fake_adapter(Some(fake_list_calendars));
        let err = without
            .created_event_id("primary", &new("key-1"))
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    }
}
