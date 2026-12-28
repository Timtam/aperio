//! The desktop's side of the write paths both hosts share: what each needs,
//! from the app's own state. The reminder scheduler hears of every write and
//! scans again (`host_core::write_notice`).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use host_core::account_host::AccountHost;
use host_core::contact_save::ContactWriteHost;
use host_core::containers::ContainerHost;
use host_core::event_links::EventLinks;
use host_core::event_save::EventWriteHost;
use host_core::operations::Operations;
use host_core::sync_target::SyncHost;
use host_core::task_write::TaskWriteHost;
use plugin_core::PluginManager;
use tauri::{AppHandle, Manager};

use super::cache_swr::TauriCacheObserver;
use crate::cache::{CacheStore, RefreshCoordinator};
use crate::db::{DbHandle, SharedConn};
use crate::event_log::{EventLogWriter, OnboardingService, SyncOrchestrator};
use crate::registry::AdapterRegistry;
use crate::reminders::SchedulerHandle;
use crate::secrets::KeyringSecretStore;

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

/// For `host_core::containers`.
pub(super) fn containers(app: &AppHandle) -> ContainerHost<'_> {
    ContainerHost {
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

/// For `host_core::account_host`. Takes the database's shared handle, which it borrows.
pub(super) fn accounts<'a>(app: &'a AppHandle, db: &'a SharedConn) -> AccountHost<'a> {
    AccountHost {
        db,
        secrets: &KeyringSecretStore,
        plugins: app.state::<Arc<PluginManager>>().inner(),
        registry: app.state::<Arc<AdapterRegistry>>().inner(),
        event_log: app.state::<Arc<EventLogWriter>>().inner(),
    }
}

/// For `host_core::sync_target`. Takes the database's shared handle, which it borrows.
pub(super) fn sync_target<'a>(app: &'a AppHandle, db: &'a SharedConn) -> SyncHost<'a> {
    SyncHost {
        db,
        secrets: &KeyringSecretStore,
        plugins: app.state::<Arc<PluginManager>>().inner(),
        orchestrator: app.state::<Arc<SyncOrchestrator>>().inner(),
        onboarding: app.state::<Arc<OnboardingService>>().inner(),
        event_log: app.state::<Arc<EventLogWriter>>().inner(),
    }
}
