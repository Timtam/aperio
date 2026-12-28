//! What the host tells by itself, on its way to JavaScript. The native modules
//! hand their side over once the host is open; until then nobody hears it.

use std::sync::{Arc, RwLock};

use host_core::cache::{CacheObserver, CacheRefreshStatus, CacheUpdatedPayload};
use host_core::contact_sync::{ContactSyncObserver, ContactsSyncedPayload};

/// Hears how the refreshes go. The payloads are JSON, the shapes of the
/// desktop's `cache-updated` and `cache-refresh-status` events.
#[uniffi::export(with_foreign)]
pub trait CacheObserverBridge: Send + Sync {
    /// A container has fresh data, so its view reads again. `payload_json` is a
    /// `CacheUpdatedPayload`.
    fn cache_updated(&self, payload_json: String);
    /// A pass began or ended. `status_json` is a `CacheRefreshStatus`.
    fn refresh_status(&self, status_json: String);
    /// The list of the pending changes changed, and is read again.
    fn pending_changed(&self);
}

/// Hears that a pass over the contacts ended.
#[uniffi::export(with_foreign)]
pub trait ContactSyncObserverBridge: Send + Sync {
    /// `payload_json` is a `ContactsSyncedPayload`, as in the desktop's
    /// `contacts-synced` event.
    fn contacts_synced(&self, payload_json: String);
}

/// A foreign observer, once there is one.
pub(crate) struct Later<T: ?Sized>(RwLock<Option<Arc<T>>>);

impl<T: ?Sized> Later<T> {
    pub fn new() -> Self {
        Self(RwLock::new(None))
    }

    pub fn set(&self, observer: Arc<T>) {
        *self.0.write().expect("observer lock poisoned") = Some(observer);
    }

    fn get(&self) -> Option<Arc<T>> {
        self.0.read().expect("observer lock poisoned").clone()
    }

    fn tell(&self, payload: &impl serde::Serialize, tell: impl FnOnce(&T, String)) {
        if let (Some(observer), Ok(json)) = (self.get(), serde_json::to_string(payload)) {
            tell(&observer, json);
        }
    }
}

impl CacheObserver for Later<dyn CacheObserverBridge> {
    fn cache_updated(&self, payload: &CacheUpdatedPayload) {
        self.tell(payload, |observer, json| observer.cache_updated(json));
    }

    fn refresh_status(&self, status: &CacheRefreshStatus) {
        self.tell(status, |observer, json| observer.refresh_status(json));
    }

    fn pending_changed(&self) {
        if let Some(observer) = self.get() {
            observer.pending_changed();
        }
    }
}

impl ContactSyncObserver for Later<dyn ContactSyncObserverBridge> {
    fn contacts_synced(&self, payload: &ContactsSyncedPayload) {
        self.tell(payload, |observer, json| observer.contacts_synced(json));
    }
}
