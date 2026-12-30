//! The cache of what the providers hold.

use std::collections::BTreeSet;
use std::time::Duration;

use cal_core::message::key;
use cal_core::outcome::Outcome;
use host_core::accounts::AccountsRepo;
use host_core::cache::CacheRefreshStatus;
use host_core::refresh_failures::RefreshFailures;

use crate::call::host_calls;
use crate::failures::PassEnd;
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
    /// Until every account was read, for `within_ms` at most: with a pass of the refresh
    /// interval, or without (`reads`) only until those that were asked for are through.
    /// Whether they are.
    Send settle_cache(reads: bool, within_ms: u32) -> bool = Ok::<_, HostError>(
        host.cache_refresher.settled(reads, Duration::from_millis(within_ms.into())).await);
    /// Read an account from scratch: for one that says "nothing new" over events
    /// that are missing. What it shows stays until that is through.
    Short reset_account_sync(account_id: String) -> Outcome = host.reset_account(account_id);
    /// Whether the accounts are being read now, and when they last were.
    Read get_cache_refresh_status() -> CacheRefreshStatus =
        Ok::<_, HostError>(host.cache_refresher.status());
    /// What cannot be read of the accounts, as it was told last.
    Read refresh_failures() -> RefreshFailures = Ok::<_, HostError>(host.teller.failures.now());
    /// What to say as a pass ends, for whoever says it then.
    Read refresh_end(language: String) -> PassEnd = Ok::<_, HostError>(host.pass_end(&language));
}

impl Host {
    fn reset_account(&self, account_id: String) -> HostResult<Outcome> {
        // A pass only visits accounts that are open: for any other this would
        // delete nothing, read nothing and report success.
        if !self.registry.has_adapter(&account_id) {
            return Ok(Outcome::refused(key("dialogs.accounts.notSignedInHere")));
        }
        let account = AccountsRepo::new(&self.db.shared()).get(&account_id)?;
        let name = account.map_or_else(|| account_id.clone(), |it| it.display_name);
        self.cache
            .reset_account_sync(&account_id)
            .map_err(HostError::internal)?;
        self.refresh_accounts(BTreeSet::from([account_id]));
        let said = key("dialogs.accounts.resyncStarted").with("name", name);
        Ok(Outcome::whole(said))
    }
}
