//! Desktop wiring for the shared stale-while-revalidate cache machinery.
//!
//! The reads (`host_core::reads`), their refreshes and the periodic
//! [`host_core::cache::CacheRefresher`] live in `host-core` behind a
//! [`CacheObserver`] seam. This module supplies the desktop implementation of
//! that seam — [`TauriCacheObserver`] forwards refresh notifications to the
//! existing Tauri events — and re-exports the helpers the commands still call
//! themselves.

use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::cache::{CacheObserver, CacheRefreshStatus, CacheUpdatedPayload};

pub use crate::cache::{refresh_contacts, sections_unless_held, spawn_item_refresh};

/// Desktop [`CacheObserver`]: forwards cache-refresh notifications to the
/// Tauri `cache-updated` / `cache-refresh-status` events the frontend
/// listens on (`CacheSyncListener.tsx` / `useCacheRefresh.ts`), and to
/// `pending-changes` for the list of the pending changes.
pub struct TauriCacheObserver<R: Runtime> {
    pub app: AppHandle<R>,
}

impl<R: Runtime> CacheObserver for TauriCacheObserver<R> {
    fn cache_updated(&self, payload: &CacheUpdatedPayload) {
        if let Err(err) = self.app.emit("cache-updated", payload) {
            tracing::warn!(target: "aperio::cache", ?err, "failed to emit cache-updated");
        }
        // What changed at the provider rings as it now stands: the reminder
        // scheduler reads that container again, rather than only when its own
        // cache runs out while it happens to be awake.
        if let Some(scheduler) = self.app.try_state::<crate::reminders::SchedulerHandle>() {
            scheduler.external_container_changed(&payload.scope, &payload.container_id);
        }
    }

    fn refresh_status(&self, status: &CacheRefreshStatus) {
        let _ = self.app.emit("cache-refresh-status", status);
    }

    fn pending_changed(&self) {
        let _ = self.app.emit("pending-changes", ());
    }
}
