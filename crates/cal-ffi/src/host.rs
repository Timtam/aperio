//! The phone's [`Host`]: `aperio_host`'s, on a runtime of its own, over the
//! adapters linked into this library.
//!
//! What the app asks of it goes through [`Host::call`], by name. Beside that
//! stands only what native code itself does with the host: open it, hand over
//! what the phone brings (its keychain, its calendars, somebody to tell), write
//! to the log, and send what waits while no JavaScript runs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use aperio_host::{CallLane, LogSink, Setup};
use plugin_core::PluginManager;

use crate::device_store::{BridgeDeviceProvider, DeviceEventStoreBridge};
use crate::keychain::{BridgeSecretStore, KeychainBridge};
use crate::observers::{CacheObserverBridge, ContactSyncObserverBridge, Later};
use crate::{logging, BridgeError};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The threads the runtime works on. A pass over the accounts reads several
/// containers at once, so that the next view opens from the cache.
const WORKERS: usize = 4;

#[derive(uniffi::Object)]
pub struct Host {
    host: Arc<aperio_host::Host>,
    runtime: tokio::runtime::Runtime,
    cache_observer: Arc<Later<dyn CacheObserverBridge>>,
    contacts_observer: Arc<Later<dyn ContactSyncObserverBridge>>,
}

/// The queue of a native module a call belongs on ([`CallLane`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HostLane {
    Read,
    Write,
    Send,
    Lookup,
    Slow,
    Reminders,
    Prompt,
    Short,
}

/// The queue the call `name` belongs on. Needs no host: the module asks before
/// it has one, so that nothing waits for it to open but the call itself.
#[uniffi::export]
pub fn host_lane(name: String) -> HostLane {
    match aperio_host::lane_of(&name) {
        CallLane::Read => HostLane::Read,
        CallLane::Write => HostLane::Write,
        CallLane::Send => HostLane::Send,
        CallLane::Lookup => HostLane::Lookup,
        CallLane::Slow => HostLane::Slow,
        CallLane::Reminders => HostLane::Reminders,
        CallLane::Prompt => HostLane::Prompt,
        CallLane::Short => HostLane::Short,
    }
}

/// The one log of this process ([`logging`]).
struct ProcessLog;

impl LogSink for ProcessLog {
    fn dir(&self) -> Option<PathBuf> {
        logging::logs_dir().map(Path::to_path_buf)
    }

    fn set_level(&self, level: &str) {
        logging::set_level(level);
    }
}

#[uniffi::export]
impl Host {
    /// Open the database at `db_path`, with every account in it.
    #[uniffi::constructor]
    pub fn open(
        db_path: String,
        keychain: Arc<dyn KeychainBridge>,
    ) -> Result<Arc<Self>, BridgeError> {
        let db_path = PathBuf::from(db_path);
        // Before anything else, for the log to say how the opening went.
        logging::init_mobile_logging(db_path.parent().unwrap_or(Path::new(".")));

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(WORKERS)
            .enable_all()
            .build()
            .map_err(BridgeError::open)?;
        let plugins = Arc::new(PluginManager::new(VERSION));
        host_plugins::register_all_static(&plugins).map_err(BridgeError::open)?;

        let cache_observer = Arc::new(Later::new());
        let contacts_observer = Arc::new(Later::new());
        let host = {
            let _inside = runtime.enter();
            aperio_host::Host::open(Setup {
                db_path,
                version: VERSION,
                secrets: Arc::new(BridgeSecretStore { bridge: keychain }),
                plugins,
                logs: Arc::new(ProcessLog),
                observer: Arc::clone(&cache_observer) as _,
                contacts_observer: Arc::clone(&contacts_observer) as _,
            })
            .map_err(|err| BridgeError::open(err.message))?
        };
        Ok(Arc::new(Self {
            host,
            runtime,
            cache_observer,
            contacts_observer,
        }))
    }

    /// Do what the call `name` asks (`aperio_host::Host::call`), and wait until
    /// it is done. The answer says also what went wrong.
    pub fn call(&self, name: String, arguments_json: String) -> String {
        self.runtime
            .block_on(self.host.call(&name, &arguments_json))
    }

    pub fn set_cache_observer(&self, observer: Arc<dyn CacheObserverBridge>) {
        self.cache_observer.set(observer);
    }

    pub fn set_contact_sync_observer(&self, observer: Arc<dyn ContactSyncObserverBridge>) {
        self.contacts_observer.set(observer);
    }

    /// Hand over the phone's calendars and reminders.
    pub fn set_device_event_store(&self, bridge: Arc<dyn DeviceEventStoreBridge>) {
        self.host
            .set_device_provider(Arc::new(BridgeDeviceProvider { bridge }));
    }

    /// Send the changes that wait for their provider, for as long as the app
    /// runs. Once, on the host the app keeps: one that is only opened to look at
    /// a database must send nothing.
    pub fn start_pending_changes(&self) {
        self.host.start_pending_changes();
    }

    /// Send the changes that wait, for at most `within_ms`. The milliseconds
    /// until there is something to do again; `None` where nothing is left that
    /// goes by itself.
    pub fn send_pending_within(&self, within_ms: u32) -> Result<Option<u64>, BridgeError> {
        let within = Duration::from_millis(within_ms.into());
        let left = self.runtime.block_on(self.host.send_pending_within(within));
        left.map(|left| millis(left.next_in))
            .map_err(BridgeError::storage)
    }

    /// The same without sending anything.
    pub fn next_pending_in(&self) -> Result<Option<u64>, BridgeError> {
        let left = self.host.pending_left();
        left.map(|left| millis(left.next_in))
            .map_err(BridgeError::storage)
    }

    /// Write a line to the log ([`aperio_host::Host::log_line`]).
    pub fn log_line(&self, level: String, message: String) {
        self.host.log_line(&level, &message);
    }
}

pub(crate) fn millis(next: Option<Duration>) -> Option<u64> {
    next.map(|next| u64::try_from(next.as_millis()).unwrap_or(u64::MAX))
}
