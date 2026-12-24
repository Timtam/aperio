//! The desktop's side of the read path both hosts share
//! ([`host_core::reads`]).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use host_core::reads::ReadHost;
use tauri::{AppHandle, Manager};

use super::cache_swr::TauriCacheObserver;
use crate::cache::{CacheStore, RefreshCoordinator};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::registry::AdapterRegistry;

/// What the shared reads need, from the app's own state.
pub(super) fn read_host(app: &AppHandle) -> ReadHost<'_> {
    ReadHost {
        local: app.state::<LocalAdapter>().inner(),
        registry: app.state::<Arc<AdapterRegistry>>().inner(),
        cache: app.state::<Arc<CacheStore>>().inner(),
        coord: app.state::<Arc<RefreshCoordinator>>().inner(),
        db: app.state::<DbHandle>().inner(),
        event_log: app.state::<Arc<EventLogWriter>>().inner(),
        runtime: tauri::async_runtime::handle().inner().clone(),
        observer: Arc::new(TauriCacheObserver { app: app.clone() }),
    }
}
