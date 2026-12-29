//! What cannot be read of the accounts, told to the frontend: once it lasts, and a warning
//! about each account once.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use cal_core::message::Message;
use cal_core::CollationLanguage;
use host_core::cache::{CacheRefreshStatus, PassOutcome};
use host_core::refresh_failures::{pass_ended, RefreshFailures, ToldFailures};
use serde::Serialize;
use tokio::sync::{watch, Notify};
use tracing::warn;

use crate::event::HostEvent;
use crate::{Host, HostError, HostResult};

/// Passes come in bursts, and the next one may read what the last could not.
const SETTLE: Duration = Duration::from_secs(5);

/// A list that is read again as somebody opens it is no pass, and no end tells of it.
const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// What is said as a pass ends.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PassEnd {
    pub ended: Message,
    /// The warning about an account the sentence does not name, or that fails for a worse
    /// cause now; mostly nothing.
    pub warning: Message,
}

pub(crate) struct Failures {
    /// Whether a pass runs.
    runs: watch::Sender<bool>,
    /// Somebody shows them. Before that nobody would hear a warning.
    shown: Notify,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    now: RefreshFailures,
    told: ToldFailures,
    /// What the last pass left undone, where that is known.
    left: Option<PassOutcome>,
}

impl Failures {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            runs: watch::Sender::new(false),
            shown: Notify::new(),
            known: Mutex::default(),
        })
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().expect("failures poisoned")
    }

    /// How a pass goes.
    pub fn pass(&self, status: &CacheRefreshStatus) {
        if !status.refreshing {
            self.known().left.clone_from(&status.outcome);
        }
        self.runs.send_if_modified(|runs| {
            let is_another = *runs != status.refreshing;
            *runs = status.refreshing;
            is_another
        });
    }

    /// What was told last, for somebody who shows it from now on.
    pub fn now(&self) -> RefreshFailures {
        self.shown.notify_one();
        self.known().now.clone()
    }
}

impl Host {
    /// Tell of what fails whenever no pass ran for a while, for as long as the app runs.
    pub(crate) async fn keep_telling_failures(&self) {
        let failures = &self.teller.failures;
        let mut runs = failures.runs.subscribe();
        failures.shown.notified().await;
        let mut wait = SETTLE;
        loop {
            let _ = runs.wait_for(|runs| !runs).await.is_ok();
            tokio::select! {
                _ = runs.changed() => wait = SETTLE,
                () = tokio::time::sleep(wait) => {
                    self.tell_failures();
                    wait = LOOK_AGAIN;
                }
            }
        }
    }

    /// Tell of what fails, where that is something else than was told.
    pub(crate) fn tell_failures(&self) {
        match self.look_at_failures() {
            Ok((is_another, warning)) if is_another || !warning.0.is_empty() => {
                self.teller.tell(HostEvent::RefreshFailures(warning));
            }
            Ok(_) => {}
            Err(err) => warn!(%err, "what fails at the accounts cannot be read"),
        }
    }

    /// Somebody is about to say that the pass ended. What fails shows from now on, with the
    /// sentence and not some seconds after it.
    pub(crate) fn pass_end(&self, language: &str) -> PassEnd {
        let failures = &self.teller.failures;
        let left = failures.known().left.clone();
        let mut warning = Message::default();
        if let Some(left) = &left {
            failures.known().told.named(left);
            match self.look_at_failures() {
                Ok((is_another, news)) => {
                    warning = news;
                    if is_another {
                        // Whoever says the end says the warning too.
                        self.teller
                            .tell(HostEvent::RefreshFailures(Message::default()));
                    }
                }
                Err(err) => warn!(%err, "what fails at the accounts cannot be read"),
            }
        }
        PassEnd {
            ended: pass_ended(left.as_ref(), CollationLanguage::from_tag(language)),
            warning,
        }
    }

    /// Whether something else fails than was told, and the warning about it.
    fn look_at_failures(&self) -> HostResult<(bool, Message)> {
        let failing = self.cache.refresh_errors().map_err(HostError::internal)?;
        let names = self.cache.account_names().map_err(HostError::internal)?;
        let now = RefreshFailures::new(&failing, &names);
        let mut known = self.teller.failures.known();
        let is_another = known.now != now;
        known.now = now;
        Ok((is_another, known.told.news(&failing)))
    }
}
