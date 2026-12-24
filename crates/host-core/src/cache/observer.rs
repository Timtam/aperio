//! The seam that decouples the cache-refresh machinery from how a host
//! surfaces refresh progress to its UI.
//!
//! The desktop forwards these notifications to Tauri events
//! (`cache-updated` / `cache-refresh-status`); the mobile UniFFI host
//! forwards them across the FFI bridge. The SWR helpers
//! ([`super::swr`]) and the periodic [`super::refresh::CacheRefresher`]
//! both call into a `dyn CacheObserver` instead of talking to any
//! particular UI layer.

use serde::Serialize;

use super::{CacheStore, CacheUpdatedPayload, RefreshCause, SyncScope};

/// Host-supplied sink for cache-refresh notifications.
///
/// One container's snapshot just changed → `cache_updated`; a warm pass
/// started or finished → `refresh_status`. Implementations must be
/// cheap and non-blocking (the desktop one just emits a Tauri event).
pub trait CacheObserver: Send + Sync {
    /// A background refresh (or warm pass) wrote fresh data for one
    /// container, so the UI should invalidate the matching view.
    fn cache_updated(&self, payload: &CacheUpdatedPayload);

    /// A warm pass changed its running/last-completed state.
    fn refresh_status(&self, status: &CacheRefreshStatus);

    /// The list of the pending changes, or something in it, is another one
    /// now ([`crate::operations::Operations::list`]).
    fn pending_changed(&self);
}

/// Tell that a refresh wrote something else for one container. The list of the
/// pending changes shows the provider's copy beside a change you decide about, so
/// it is another one too where such an item is in the container, or may be in a list
/// that is not there any more.
pub(crate) fn tell_refreshed(
    observer: &dyn CacheObserver,
    cache: &CacheStore,
    scope: SyncScope,
    account: &str,
    container: &str,
) {
    observer.cache_updated(&CacheUpdatedPayload {
        scope: scope.as_str().to_owned(),
        account_id: account.to_owned(),
        container_id: container.to_owned(),
    });
    let asks = match scope {
        SyncScope::Tasks => cache.asks_about(account, Some(container)),
        SyncScope::Contacts => cache.asks_about(account, Some(container)),
        SyncScope::TaskLists | SyncScope::ContactLists => cache.asks_about(account, None),
        _ => false,
    };
    if asks {
        observer.pending_changed();
    }
}

/// A warm pass's state, for the indicators and for the sentence that ends a
/// pass.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CacheRefreshStatus {
    /// True while a warm pass is running.
    pub refreshing: bool,
    /// RFC3339 of the last completed pass, if any (survives restarts).
    pub last_refreshed_at: Option<String>,
    /// Containers the RUNNING pass will refresh (`None` outside a pass / before
    /// enumeration). Lets the UI show "fetched X of N" external-refresh progress.
    pub total_targets: Option<u32>,
    /// Containers refreshed so far in the running pass (`None` outside a pass).
    pub fetched_targets: Option<u32>,
    /// What the passes that just ended left undone: set only on the status
    /// that ends them (`refreshing` false), `None` on every other status and
    /// in a point-in-time query. `None` there too when it could not be read;
    /// a surface then says that the refresh ended, claiming neither that
    /// everything was updated nor that something failed.
    pub outcome: Option<PassOutcome>,
}

/// The accounts a pass could not update, for the sentence that ends it
/// ("updated, except: …", decision 180).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PassOutcome {
    /// The same set the error surface shows (`CacheStore::refresh_errors`):
    /// confirmed failures only, so what is said is what is shown. Includes
    /// an account the pass could not try (its plugin is missing) whose
    /// error is still recorded: its data is not current either.
    pub failing: Vec<FailingAccount>,
    /// The pass tried at least one account and read nothing at all — no
    /// listing, no container: nothing was updated, and "updated, except: …"
    /// would not be true. One failing container among readable ones is not
    /// this.
    pub all_failed: bool,
}

/// One account a pass could not update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FailingAccount {
    pub account_id: String,
    /// Its display name, as every surface shows it.
    pub name: String,
    pub cause: RefreshCause,
    /// `cause`'s severity, for comparing (see `AccountRefreshErrors::rank`).
    pub rank: u8,
}
