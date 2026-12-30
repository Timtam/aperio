//! What the host tells by itself, on its way to JavaScript. The native modules
//! hand their side over once the host is open; until then nobody hears it.

use std::sync::{Arc, RwLock};

use aperio_host::{HostEvent, HostObserver};

/// Hears that something is another now.
#[uniffi::export(with_foreign)]
pub trait HostObserverBridge: Send + Sync {
    /// `event_json` is a `HostEvent`. Called from a thread of the host, which
    /// waits for it to come back.
    fn told(&self, event_json: String);
}

/// The module that listens, once there is one.
#[derive(Default)]
pub(crate) struct Later(RwLock<Option<Arc<dyn HostObserverBridge>>>);

impl Later {
    pub fn set(&self, observer: Arc<dyn HostObserverBridge>) {
        *self.0.write().expect("observer lock poisoned") = Some(observer);
    }
}

impl HostObserver for Later {
    fn told(&self, event: HostEvent) {
        // Taken out of the lock before it is called: it may set another.
        let observer = self.0.read().expect("observer lock poisoned").clone();
        if let (Some(observer), Ok(json)) = (observer, serde_json::to_string(&event)) {
            observer.told(json);
        }
    }
}
