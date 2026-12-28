//! The phone's own calendars and reminders, which only its native side reaches.

use std::sync::Arc;

use adapter_device_calendar::DeviceCalendarProvider;

/// Error from the native device calendar / reminder store, surfaced across the
/// foreign boundary. Mirrors `KeychainError`'s shape; the engine maps it to a
/// [`cal_core::Error`] so a device failure reads like any other adapter's.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum DeviceCalError {
    /// The OS permission prompt was denied (or access was revoked).
    #[error("device calendar permission denied")]
    PermissionDenied,
    /// No device calendar/reminder store on this platform (e.g. Android has no
    /// system reminders app) or the store is otherwise unavailable.
    #[error("device calendar/reminders unavailable")]
    Unavailable,
    /// The native store call failed.
    #[error("device store error: {detail}")]
    Backend { detail: String },
}

/// Foreign-side bridge to the native device calendar + reminders store (iOS
/// EventKit `EKEvent`/`EKReminder`; Android `CalendarContract`, events only).
/// The mobile native modules implement it (Swift `IosDeviceEventStore`, Kotlin
/// `AndroidDeviceCalendar`) and install
/// it via `Host::set_device_event_store`. Containers + items cross as JSON in
/// the `cal_core` wire shape — the native side maps `EKEvent`/`EKReminder` →
/// `Event`/`Task`, so the Rust adapter only parses. Mirrors `KeychainBridge`;
/// the boundary is synchronous (the native side handles EventKit's async
/// internally before returning).
#[uniffi::export(with_foreign)]
pub trait DeviceEventStoreBridge: Send + Sync {
    /// Run the OS permission prompt for the selected entity types; `true` iff
    /// access was granted. Drives the add-account "grant access" step.
    fn request_access(&self, events: bool, reminders: bool) -> Result<bool, DeviceCalError>;
    /// Whether this platform exposes a reminders/tasks store (iOS yes, Android
    /// no) — gates the Tasks capability on the device adapter.
    fn supports_reminders(&self) -> bool;
    /// JSON `Vec<Calendar>`.
    fn list_calendars(&self) -> Result<String, DeviceCalError>;
    /// JSON `Vec<Event>` for `calendar_id` within `[start, end]` (RFC 3339).
    fn get_events(
        &self,
        calendar_id: String,
        start: String,
        end: String,
    ) -> Result<String, DeviceCalError>;
    /// `event_json` is a `NewEvent`; returns the created `Event` JSON.
    fn create_event(
        &self,
        calendar_id: String,
        event_json: String,
    ) -> Result<String, DeviceCalError>;
    /// `event_json` is an `Event`; returns the updated `Event` JSON.
    fn update_event(&self, event_json: String) -> Result<String, DeviceCalError>;
    fn delete_event(&self, event_id: String) -> Result<(), DeviceCalError>;
    /// JSON `Vec<TaskList>` (the device's reminder lists).
    fn list_reminder_lists(&self) -> Result<String, DeviceCalError>;
    /// JSON `Vec<Task>` for one reminder list.
    fn get_reminders(&self, list_id: String) -> Result<String, DeviceCalError>;
    /// `task_json` is a `NewTask`; returns the created `Task` JSON.
    fn create_reminder(&self, list_id: String, task_json: String)
        -> Result<String, DeviceCalError>;
    /// `task_json` is a `Task`; returns the updated `Task` JSON.
    fn update_reminder(&self, task_json: String) -> Result<String, DeviceCalError>;
    fn delete_reminder(&self, task_id: String) -> Result<(), DeviceCalError>;
    /// The OS's access state right now, asking nobody: JSON
    /// `{"events": token, "reminders": token | null}`. iOS tokens:
    /// `not_determined`, `restricted`, `denied`, `full_access`, `write_only`;
    /// Android: `granted`, `not_determined` (Aperio never asked on this
    /// device), `not_granted`. Anything else reads as undetermined. iOS adds
    /// `"granted_this_run": {"events": bool, "reminders": bool}`, the
    /// entities a request answered "granted" in this run (decision 187). The
    /// shapes are pinned in `shared/contracts/deviceAccessStatus.json`.
    fn access_status(&self) -> String;
}

/// Adapts a foreign [`DeviceEventStoreBridge`] to the engine-side
/// [`DeviceCalendarProvider`] the device adapter delegates to. Mirrors
/// `BridgeSecretStore`.
pub(crate) struct BridgeDeviceProvider {
    pub bridge: Arc<dyn DeviceEventStoreBridge>,
}

fn to_core_dev_err(e: DeviceCalError) -> cal_core::Error {
    match e {
        // Not "unsupported": that reads as "no delta" in the cache and as
        // "read-only" elsewhere. The OS withheld the data.
        DeviceCalError::PermissionDenied => {
            cal_core::Error::access_not_granted("device calendar permission denied")
        }
        DeviceCalError::Unavailable => {
            cal_core::Error::Unsupported("device calendar/reminders unavailable".into())
        }
        DeviceCalError::Backend { detail } => cal_core::Error::internal(detail),
    }
}

impl DeviceCalendarProvider for BridgeDeviceProvider {
    fn request_access(&self, events: bool, reminders: bool) -> cal_core::Result<bool> {
        self.bridge
            .request_access(events, reminders)
            .map_err(to_core_dev_err)
    }

    fn supports_reminders(&self) -> bool {
        self.bridge.supports_reminders()
    }

    fn access_status(&self) -> String {
        self.bridge.access_status()
    }

    fn list_calendars(&self) -> cal_core::Result<String> {
        self.bridge.list_calendars().map_err(to_core_dev_err)
    }

    fn get_events(&self, calendar_id: &str, start: &str, end: &str) -> cal_core::Result<String> {
        self.bridge
            .get_events(calendar_id.to_string(), start.to_string(), end.to_string())
            .map_err(to_core_dev_err)
    }

    fn create_event(&self, calendar_id: &str, event_json: &str) -> cal_core::Result<String> {
        self.bridge
            .create_event(calendar_id.to_string(), event_json.to_string())
            .map_err(to_core_dev_err)
    }

    fn update_event(&self, event_json: &str) -> cal_core::Result<String> {
        self.bridge
            .update_event(event_json.to_string())
            .map_err(to_core_dev_err)
    }

    fn delete_event(&self, event_id: &str) -> cal_core::Result<()> {
        self.bridge
            .delete_event(event_id.to_string())
            .map_err(to_core_dev_err)
    }

    fn list_reminder_lists(&self) -> cal_core::Result<String> {
        self.bridge.list_reminder_lists().map_err(to_core_dev_err)
    }

    fn get_reminders(&self, list_id: &str) -> cal_core::Result<String> {
        self.bridge
            .get_reminders(list_id.to_string())
            .map_err(to_core_dev_err)
    }

    fn create_reminder(&self, list_id: &str, task_json: &str) -> cal_core::Result<String> {
        self.bridge
            .create_reminder(list_id.to_string(), task_json.to_string())
            .map_err(to_core_dev_err)
    }

    fn update_reminder(&self, task_json: &str) -> cal_core::Result<String> {
        self.bridge
            .update_reminder(task_json.to_string())
            .map_err(to_core_dev_err)
    }

    fn delete_reminder(&self, task_id: &str) -> cal_core::Result<()> {
        self.bridge
            .delete_reminder(task_id.to_string())
            .map_err(to_core_dev_err)
    }
}
