//! The desktop's side of the write paths both hosts share: what each needs,
//! from the app's own state. The reminder scheduler hears of every write and
//! scans again (`host_core::write_notice`).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use host_core::contact_save::ContactWriteHost;
use host_core::event_links::EventLinks;
use host_core::event_save::EventWriteHost;
use host_core::operations::Operations;
use host_core::task_write::TaskWriteHost;
use plugin_core::PluginManager;
use tauri::{AppHandle, Manager};

use super::cache_swr::TauriCacheObserver;
use crate::cache::{CacheStore, RefreshCoordinator};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::registry::AdapterRegistry;
use crate::reminders::SchedulerHandle;

/// For `host_core::task_write`.
pub(super) fn task_writes(app: &AppHandle) -> TaskWriteHost<'_> {
    TaskWriteHost {
        db: app.state::<DbHandle>().inner(),
        local: app.state::<LocalAdapter>().inner(),
        registry: app.state::<Arc<AdapterRegistry>>().inner(),
        cache: app.state::<Arc<CacheStore>>().inner(),
        event_log: app.state::<Arc<EventLogWriter>>().inner(),
        operations: app.state::<Arc<Operations>>().inner(),
        notice: &**app.state::<SchedulerHandle>().inner(),
    }
}

/// For `host_core::event_save`.
pub(super) fn event_writes(app: &AppHandle) -> EventWriteHost<'_> {
    EventWriteHost {
        local: app.state::<LocalAdapter>().inner(),
        registry: app.state::<Arc<AdapterRegistry>>().inner(),
        cache: app.state::<Arc<CacheStore>>().inner(),
        db: app.state::<DbHandle>().inner(),
        plugins: app.state::<Arc<PluginManager>>().inner(),
        event_log: app.state::<Arc<EventLogWriter>>().inner(),
        operations: app.state::<Arc<Operations>>().inner(),
        notice: &**app.state::<SchedulerHandle>().inner(),
    }
}

/// For `host_core::contact_save`.
pub(super) fn contact_writes(app: &AppHandle) -> ContactWriteHost<'_> {
    ContactWriteHost {
        local: app.state::<LocalAdapter>().inner(),
        registry: app.state::<Arc<AdapterRegistry>>().inner(),
        cache: app.state::<Arc<CacheStore>>().inner(),
        coord: app.state::<Arc<RefreshCoordinator>>().inner(),
        operations: app.state::<Arc<Operations>>().inner(),
        runtime: tauri::async_runtime::handle().inner().clone(),
        observer: Arc::new(TauriCacheObserver { app: app.clone() }),
        notice: &**app.state::<SchedulerHandle>().inner(),
    }
}

/// An event's group and private reminders (`host_core::event_links`).
pub(super) fn event_links(app: &AppHandle) -> EventLinks<'_> {
    EventLinks::new(
        app.state::<DbHandle>().inner(),
        app.state::<Arc<EventLogWriter>>().inner(),
    )
}
