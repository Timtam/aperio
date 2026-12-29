//! The cache of what the providers hold, and the changes that wait for them.

use std::collections::BTreeSet;
use std::time::Duration;

use cal_core::message::Message;
use host_core::cache::{AccountRefreshErrors, CacheRefreshStatus};
use host_core::operations::{Left, PendingChange, PendingChanges, PendingNews};
use host_core::waiting_words::SavedItem;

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

    /// The changes that wait for their provider: what goes by itself, what needs
    /// you, and what is over of late.
    Read pending_changes() -> PendingChanges = host.operations.list().map_err(HostError::internal);
    /// What is said beside a save where some of `saved` wait: that they are kept,
    /// and until when. Nothing where every one arrived. `many`: the action was on
    /// several.
    Read waiting_words(saved: Vec<SavedItem>, many: bool) -> Message =
        Ok::<_, HostError>(host.waiting().of_saved(&saved, many));
    /// What a deletion says where its item stands still, as `shown`.
    Read waiting_deletion_words(shown: SavedItem) -> Message =
        Ok::<_, HostError>(host.waiting().of_deletion(&shown));
    /// What is left of them now.
    Read pending_left() -> Left = host.pending_left();
    /// Send what waits, for at most `within_ms`, and say what is left: for an app
    /// that was just left, or woken for a moment.
    Send send_pending_within(within_ms: u32) -> Left =
        host.send_pending_within(Duration::from_millis(within_ms.into())).await;
    /// What is over, or needs you, since this was last asked: each change once.
    Short pending_news() -> Vec<PendingNews> = host.operations.news().map_err(HostError::internal);
    /// Send a change now, whatever holds it. The change as it stands then;
    /// `null` where it is not there any more.
    Send retry_pending_change(id: String) -> Option<PendingChange> =
        host.operations.retry(&id).await.map_err(HostError::internal);
    /// Drop a change. `false` where it is on its way or not there any more.
    Short discard_pending_change(id: String) -> bool =
        host.operations.discard(&id).map_err(HostError::internal);
    /// Decide about a change that needs you: yours, or what the provider has.
    /// `false` where it is no question any more, or yours cannot be kept.
    Short decide_pending_change(id: String, keep_mine: bool) -> bool =
        host.operations.decide(&id, keep_mine).map_err(HostError::internal);
    /// Stop sending the changes of an account, or go on.
    Short pause_pending_changes(account_id: String, paused: bool) -> () =
        host.operations.pause(&account_id, paused).map_err(HostError::internal);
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
