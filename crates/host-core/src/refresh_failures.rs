//! What cannot be read of the accounts at the moment, as every frontend shows and says it.

use std::collections::HashMap;

use cal_core::message::{key, Message, Slot};
use cal_core::{compare_names, CollationLanguage};
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::cache::{AccountRefreshErrors, ContainerRefreshError, PassOutcome, RefreshCause};

/// More of what a provider said nobody listens to: it may hold a whole page.
const LONGEST_REASON: usize = 160;

/// What cannot be read at the moment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RefreshFailures {
    pub accounts: Vec<AccountFailure>,
    /// One sentence for all of them; nothing where none fails.
    pub banner: Message,
}

/// An account of which something cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountFailure {
    pub account_id: String,
    /// Decides what is offered beside it: to sign in again, or to allow the access.
    pub cause: RefreshCause,
    /// What the account's row says after its name.
    pub row: Message,
    pub heading: Message,
    /// What concerns the whole account: that its provider is busy, or what the system does
    /// not hand out. Mostly nothing.
    pub note: Message,
    /// What else cannot be read, one by one, and how old it is therefore.
    pub entries: Vec<FailureEntry>,
}

/// One thing of an account that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FailureEntry {
    /// Names it among the others of its account, as long as it fails.
    pub key: String,
    pub said: Message,
}

impl RefreshFailures {
    /// `names`: what the accounts are called. One without a name is gone.
    pub fn new(failing: &[AccountRefreshErrors], names: &HashMap<String, String>) -> Self {
        let accounts: Vec<_> = failing
            .iter()
            .filter_map(|account| {
                let name = names.get(&account.account_id)?;
                Some(AccountFailure::new(account, name))
            })
            .collect();
        let banner = match accounts.iter().map(|account| account.cause).max() {
            Some(cause) => by_cause("banner", cause),
            None => Message::default(),
        };
        Self { accounts, banner }
    }
}

impl AccountFailure {
    fn new(failing: &AccountRefreshErrors, name: &str) -> Self {
        let (withheld, others): (Vec<_>, Vec<_>) = failing
            .errors
            .iter()
            .partition(|error| error.cause == RefreshCause::Access);
        let note = match failing.cause {
            RefreshCause::Busy => key("refreshErrors.busyHint").into(),
            RefreshCause::Access => Message::from(
                key("refreshErrors.accessLine").with("what", withheld_families(&withheld)),
            )
            .then(last_success(oldest(&withheld))),
            RefreshCause::Auth | RefreshCause::Other => Message::default(),
        };
        Self {
            account_id: failing.account_id.clone(),
            cause: failing.cause,
            row: by_cause("row", failing.cause),
            heading: key("refreshErrors.heading").with("name", name).into(),
            note,
            entries: others.into_iter().map(entry).collect(),
        }
    }
}

/// The sentence that ends a pass: which accounts are not up to date, or that nothing could
/// be read. Where the outcome is unknown, or the failure not confirmed yet, only that it
/// ended.
pub fn pass_ended(outcome: Option<&PassOutcome>, language: CollationLanguage) -> Message {
    let said = match outcome {
        Some(pass) if pass.all_failed && !pass.failing.is_empty() => key("cacheRefresh.failed"),
        Some(pass) if !pass.all_failed && pass.failing.is_empty() => key("cacheRefresh.done"),
        Some(pass) if !pass.all_failed => {
            let mut names: Vec<_> = pass.failing.iter().map(|account| &account.name).collect();
            names.sort_by(|one, other| compare_names(one, other, language));
            let names: Vec<Slot> = names.into_iter().map(|name| name.as_str().into()).collect();
            key("cacheRefresh.doneExcept").with("names", names)
        }
        _ => key("cacheRefresh.ended"),
    };
    said.into()
}

/// Of which failing accounts was told, each with the worst that was told of it. One that can
/// be read again is forgotten: when it fails once more, that is news.
#[derive(Debug, Default)]
pub struct ToldFailures(HashMap<String, RefreshCause>);

impl ToldFailures {
    /// Somebody hears [`pass_ended`]. It names accounts and not why they fail, so of one that
    /// was told of before, a worse cause is still to be told.
    pub fn named(&mut self, pass: &PassOutcome) {
        if pass.all_failed {
            return;
        }
        for account in &pass.failing {
            self.0
                .entry(account.account_id.clone())
                .or_insert(account.cause);
        }
    }

    /// The warning about what is new in `failing`: an account that fails now, or for a worse
    /// cause than was told. Nothing where that is old news.
    pub fn news(&mut self, failing: &[AccountRefreshErrors]) -> Message {
        let told = |account: &AccountRefreshErrors| self.0.get(&account.account_id).copied();
        let worst = failing
            .iter()
            .filter(|account| told(account).is_none_or(|told| told < account.cause))
            .map(|account| account.cause)
            .max();
        self.0 = failing
            .iter()
            .map(|account| {
                let worst = told(account).map_or(account.cause, |told| told.max(account.cause));
                (account.account_id.clone(), worst)
            })
            .collect();
        worst.map_or_else(Message::default, |cause| by_cause("announce", cause))
    }
}

/// `what` in the words for `cause`.
fn by_cause(what: &str, cause: RefreshCause) -> Message {
    let cause = match cause {
        RefreshCause::Other => "",
        RefreshCause::Busy => "Busy",
        RefreshCause::Auth => "Auth",
        RefreshCause::Access => "Access",
    };
    key(format!("refreshErrors.{what}{cause}")).into()
}

/// What the system withholds. Only the calendars and reminders of the device are ever
/// withheld, so task lists are called reminders.
fn withheld_families(withheld: &[&ContainerRefreshError]) -> Slot {
    let families: Vec<Slot> = ["calendars", "task_lists", "contact_lists"]
        .into_iter()
        .filter(|family| withheld.iter().any(|error| error.scope == *family))
        .map(|family| key(format!("refreshErrors.accessWhat.{family}")).into())
        .collect();
    if families.is_empty() {
        key("refreshErrors.accessWhat.data").into()
    } else {
        families.into()
    }
}

/// How old the oldest of it is; `None` where some of it was never read.
fn oldest(errors: &[&ContainerRefreshError]) -> Option<DateTime<Utc>> {
    let read: Option<Vec<_>> = errors.iter().map(|error| read_at(error)).collect();
    read?.into_iter().min()
}

fn read_at(error: &ContainerRefreshError) -> Option<DateTime<Utc>> {
    error.last_success_at.as_deref()?.parse().ok()
}

fn last_success(at: Option<DateTime<Utc>>) -> Message {
    match at {
        Some(at) => key("refreshErrors.lastSuccess").with("time", at),
        None => key("refreshErrors.neverSucceeded"),
    }
    .into()
}

fn entry(error: &ContainerRefreshError) -> FailureEntry {
    let container: Slot = match &error.container_name {
        Some(name) => name.as_str().into(),
        None => key(format!("refreshErrors.scope.{}", error.scope)).into(),
    };
    let reason: Slot = match error.cause {
        RefreshCause::Busy => key("refreshErrors.busyEntry").into(),
        _ => in_short(&error.error).into(),
    };
    let entry = key("refreshErrors.entry")
        .with("container", container)
        .with("error", reason);
    FailureEntry {
        key: format!("{}:{}", error.scope, error.container_id),
        said: Message::from(entry).then(last_success(read_at(error))),
    }
}

fn in_short(reason: &str) -> String {
    let words: Vec<_> = reason.split_whitespace().collect();
    let reason = words.join(" ");
    if reason.chars().count() <= LONGEST_REASON {
        return reason;
    }
    let short: String = reason.chars().take(LONGEST_REASON - 1).collect();
    format!("{short}…")
}

#[cfg(test)]
#[path = "refresh_failures_tests.rs"]
mod tests;
