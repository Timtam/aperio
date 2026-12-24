//! `CalendarVtable` — mirrors `cal_core::CalendarFeature`.
//!
//! Every method takes JSON-encoded args (input pointer + length)
//! and returns a [`super::super::PluginCallResult`]. The shim
//! wrapper [`super::super::shim::FfiCalendarAdapter`] is the
//! canonical consumer: it serialises the typed arguments to JSON,
//! calls the FFI fn through `tokio::task::spawn_blocking`, frees
//! the returned payload, and deserialises the response — or maps
//! the non-zero status into a `cal_core::Error` variant.
//!
//! JSON shape per method
//! ─────────────────────
//! Args are encoded as a single JSON object whose keys mirror the
//! Rust parameter names. Empty-args methods take a JSON `null` or
//! an empty buffer (the plugin SHOULD accept either).
//!
//! Responses match what the trait method returns:
//!   - `list_calendars` → `Vec<Calendar>` as a JSON array.
//!   - `get_events` → `Vec<Event>`.
//!   - `create_event` / `update_event` → `Event`.
//!   - `delete_event` / `add_event_exdate` / `rename_calendar` →
//!     `null` (empty payload also accepted).
//!   - `get_free_busy` → `Vec<FreeBusy>`.
//!   - `get_series_rows` → `Vec<Event>`; args `{ "master": Event }`.
//!   - `move_event` → `MovedEvent`; args `{ "event_id",
//!     "from_calendar_id", "to_calendar_id" }`.
//!   - `record_guest_answer` → `bool`; args `{ "meeting": Event,
//!     "address", "status", "occurrence"? }`.
//!   - `respond_to_occurrence` → `null`; args `{ "series": ItemRef,
//!     "occurrence", "status", "send_response" }`.
//!   - `created_event_id` → `string | null`; args `{ "calendar_id",
//!     "event": NewEvent }`.
//!
//! See `crates/cal-core/src/adapter.rs` for the trait surface
//! these mirror.

use super::VtableMethodFn;

/// The calendar family of an `adapter` plugin's vtable, present when the
/// plugin declares `calendar` (DESIGN.md §20.3).
///
/// Capabilities matter here too: a plugin that only declares
/// `["calendar"]` in its manifest fills `list_calendars` and the
/// event/free-busy/rename methods but leaves the contact + task
/// slots `None`. (Those plugins ship a `TasksVtable` and/or
/// `ContactsVtable` instead — multi-capability adapters publish
/// multiple vtables in parallel via the SDK macros.)
///
/// Layout MUST stay binary-compatible across plugin-core 0.x patch
/// versions. New methods are APPENDED at the end, and no ABI bump
/// is needed for that: the host copies `struct_size` bytes and
/// finds `None` in a slot the plugin predates. Absence is never
/// inferred from `abi_version` — the host cannot and does not
/// distinguish "absent because old" from "absent because
/// unimplemented", and both mean the same thing to a caller.
#[repr(C)]
#[derive(Debug)]
pub struct CalendarVtable {
    /// Conventional bump indicator local to this vtable. Equals
    /// [`crate::ABI_VERSION`] for plugins built against the current
    /// header; we keep it here too so a partial header revision
    /// (new method appended to one vtable only) can be detected
    /// without touching the global ABI version.
    pub vtable_version: u32,
    /// Size of this struct as the plugin built it, in bytes.
    ///
    /// The field that makes appending a slot survivable. A host reads it,
    /// copies that many bytes into a zeroed struct of its own, and finds
    /// `None` in every slot the plugin did not have — instead of reading
    /// past the end of the plugin's struct and calling whatever followed.
    ///
    /// It sits where a lone `u32` would leave padding on every 64-bit
    /// target, so the slots start at offset 8 either way.
    pub struct_size: u32,

    // ── Calendar trait methods ─────────────────────────────────
    pub list_calendars: Option<VtableMethodFn>,
    pub get_events: Option<VtableMethodFn>,
    pub create_event: Option<VtableMethodFn>,
    pub update_event: Option<VtableMethodFn>,
    pub delete_event: Option<VtableMethodFn>,
    pub get_free_busy: Option<VtableMethodFn>,
    /// `add_event_exdate(event_id, occurrence)`. Default-
    /// `Unsupported` on most adapters — leave `None` and the
    /// shim returns `Error::Unsupported` automatically.
    pub add_event_exdate: Option<VtableMethodFn>,
    /// `rename_calendar(calendar_id, new_name)`. Same default-
    /// `Unsupported` story.
    pub rename_calendar: Option<VtableMethodFn>,
    /// `get_events_delta(calendar_id, range, since_token) ->
    /// ChangeSet<Event>` (CACHE-4). `None` ⇒ the shim inherits the
    /// trait default (`Unsupported`); the host falls back to a full
    /// `get_events`.
    pub get_events_delta: Option<VtableMethodFn>,
    /// `current_user_email() -> Option<String>` (RSVP identity gate).
    /// `None` ⇒ the shim treats it as `Ok(None)` ("identity unknown"),
    /// NOT an error — read-only adapters (iCal) simply leave it unset.
    pub current_user_email: Option<VtableMethodFn>,
    /// `respond_to_event(event_id, status, send_response)` (RSVP).
    /// `None` ⇒ the shim inherits the trait default (`Unsupported`).
    pub respond_to_event: Option<VtableMethodFn>,
    /// `get_series_rows(master) -> Vec<Event>`: every stored event of the
    /// series as the provider holds it now, head and changed and cancelled
    /// occurrences. `None` ⇒ the trait default (`Unsupported`), and the host
    /// refuses to move the series into another calendar, and, where its cache
    /// is not current, to copy it or to send it as a file.
    pub get_series_rows: Option<VtableMethodFn>,
    /// `move_event(event_id, from_calendar_id, to_calendar_id) -> MovedEvent`:
    /// into another calendar of the same account as the provider moves it,
    /// keeping the UID. `None` ⇒ the trait default (`Unsupported`), and the
    /// host creates at the target and deletes at the source.
    pub move_event: Option<VtableMethodFn>,
    /// `record_guest_answer(meeting, address, status, occurrence) -> bool`:
    /// a guest's answer from a reply file entered where the provider keeps
    /// it, silently. `None` ⇒ the trait default (`Unsupported`), and the host
    /// keeps the answer itself.
    pub record_guest_answer: Option<VtableMethodFn>,
    /// `respond_to_occurrence(series, occurrence, status, send_response)`:
    /// RSVP to one occurrence of a series, by its slot. `None` ⇒ the trait
    /// default (`Unsupported`): the answer is refused, never sent to the
    /// whole series.
    pub respond_to_occurrence: Option<VtableMethodFn>,
    /// `created_event_id(calendar_id, event) -> Option<String>`: the id an
    /// earlier `create_event` of `event` made, found by its `key`. `None` ⇒ the
    /// trait default (`Unsupported`): a create whose answer was lost is never
    /// sent again by itself.
    pub created_event_id: Option<VtableMethodFn>,
}

// SAFETY: `#[repr(C)]`, opens with `vtable_version` then `struct_size`, and
// holds nothing after them but `Option<VtableMethodFn>` slots — so an all-zero
// tail reads as `None`, which is what "the plugin does not implement this"
// already means everywhere else.
unsafe impl crate::vtables::ForeignVtable for CalendarVtable {}

impl CalendarVtable {
    /// Build an "all-None" vtable. Useful in tests + as a starting
    /// point for the SDK macro's code generator — the macro fills
    /// in only the slots the plugin actually implements, leaving
    /// the rest at their `None` defaults so the shim wrapper sees
    /// `Error::Unsupported` for the others.
    pub const fn empty() -> Self {
        Self {
            vtable_version: crate::ABI_VERSION,
            struct_size: std::mem::size_of::<Self>() as u32,
            list_calendars: None,
            get_events: None,
            create_event: None,
            update_event: None,
            delete_event: None,
            get_free_busy: None,
            add_event_exdate: None,
            rename_calendar: None,
            get_events_delta: None,
            current_user_email: None,
            respond_to_event: None,
            get_series_rows: None,
            move_event: None,
            record_guest_answer: None,
            respond_to_occurrence: None,
            created_event_id: None,
        }
    }

    /// Lightweight sanity check used by the manager at load time:
    /// a calendar-adapter that doesn't fill `list_calendars` is
    /// almost certainly a build mistake (the trait method has no
    /// default impl). Failing fast here gives a clear error
    /// instead of an `Error::Unsupported` deep in some later sync
    /// round.
    pub fn has_minimum_surface(&self) -> bool {
        self.list_calendars.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_vtable_has_no_methods() {
        let v = CalendarVtable::empty();
        assert!(v.list_calendars.is_none());
        assert!(v.get_events.is_none());
        assert!(v.create_event.is_none());
        assert!(v.update_event.is_none());
        assert!(v.delete_event.is_none());
        assert!(v.get_free_busy.is_none());
        assert!(v.add_event_exdate.is_none());
        assert!(v.rename_calendar.is_none());
        assert!(v.get_events_delta.is_none());
        assert!(v.current_user_email.is_none());
        assert!(v.respond_to_event.is_none());
        assert!(v.get_series_rows.is_none());
        assert!(v.move_event.is_none());
        assert!(v.record_guest_answer.is_none());
        assert!(v.respond_to_occurrence.is_none());
        assert!(v.created_event_id.is_none());
        assert_eq!(v.vtable_version, crate::ABI_VERSION);
    }

    #[test]
    fn minimum_surface_requires_list_calendars() {
        let v = CalendarVtable::empty();
        assert!(!v.has_minimum_surface());
    }
}
