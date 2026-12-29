//! The cache of what the providers hold.

use std::collections::BTreeSet;

use host_core::cache::{AccountRefreshErrors, CacheRefreshStatus};

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { RefreshCalls, host;
    /// Read every account again, now, and say at once what failed. The views
    /// hear of what is new as it comes in.
    Short refresh_external_cache() -> () = Ok::<_, HostError>(
        // Queued: one asked for while a pass is under way would be lost.
        host.refresh(|refresher| async move { refresher.warm_all_queued(true).await }));
    /// Read every account again because the system woke the app for it. A
    /// failure is told once it happens twice (decision 271).
    Short refresh_external_cache_in_background() -> () = Ok::<_, HostError>(
        host.refresh(|refresher| async move { refresher.warm_periodic_queued().await }));
    /// Read these accounts again, and say at once what failed there; the others
    /// go along as in any round (decision 271). None, no pass. An account that
    /// was changed here is read again without it.
    Short refresh_accounts_cache(account_ids: Vec<String>) -> () =
        Ok::<_, HostError>(if !account_ids.is_empty() {
            host.refresh_accounts(account_ids.into_iter().collect());
        });
    /// The pass at the start of the app, over every address book too.
    Short warm_cache_on_foreground() -> () = Ok::<_, HostError>(
        host.refresh(|refresher| async move { refresher.warm_all(false).await }));
    /// The pass of the refresh interval, and of a return to the app. Address
    /// books that cannot be changed only where that is set.
    Short warm_cache_on_interval() -> () = Ok::<_, HostError>(
        host.refresh(|refresher| async move { refresher.warm_periodic().await }));
    /// Read an account from scratch: for one that says "nothing new" over events
    /// that are missing. What it shows stays until that is through.
    Short reset_account_sync(account_id: String) -> () = host.reset_account(account_id);
    /// Whether the accounts are being read now, and when they last were.
    Read get_cache_refresh_status() -> CacheRefreshStatus =
        Ok::<_, HostError>(host.cache_refresher.status());
    /// What cannot be read at the moment, by account.
    Read get_refresh_errors() -> Vec<AccountRefreshErrors> =
        host.cache.refresh_errors().map_err(HostError::internal);
}

impl Host {
    fn reset_account(&self, account_id: String) -> HostResult<()> {
        // A pass only visits accounts that are open: for any other this would
        // delete nothing, read nothing and report success.
        if !self.registry.has_adapter(&account_id) {
            return Err(HostError::new(
                "unsupported",
                "this account is not signed in on this device, so there is nothing to re-sync — \
                 reconnect it under Settings, Accounts",
            ));
        }
        self.cache
            .reset_account_sync(&account_id)
            .map_err(HostError::internal)?;
        self.refresh_accounts(BTreeSet::from([account_id]));
        Ok(())
    }
}
