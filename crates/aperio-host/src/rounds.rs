//! The rounds of the sync: the one somebody asks for, and those the host starts
//! by itself ([`Host::run_by_itself`]).
//!
//! By itself it starts one shortly after it opened, one whenever the refresh
//! interval is over (`sync.intervalMinutes`, the one interval that also paces
//! the accounts, the contacts and the reminders), and one shortly after a change
//! of this device's own data. That is so while somebody has the app in front, as
//! a desktop's always is ([`host_core::front`]). A phone's app comes and goes: a
//! round begins each stay, what was changed is sent as it leaves
//! ([`Host::send_before_leaving`]), and away from the front only what is changed
//! there goes out.

use std::sync::Arc;
use std::time::{Duration, Instant};

use host_core::front::FrontWatch;
use host_core::sync::FailureStreak;
use host_core::sync_log::{SyncLogRepo, SyncTrigger};
use host_core::user_prefs;
use sync_core::{SyncError, SyncResult};
use sync_engine::{SyncOrchestrator, SyncRoundReport, SyncStatus};
use tokio::sync::Notify;

use crate::event::{HostEvent, SyncNews};
use crate::{Host, HostError, HostResult};

/// The first round leaves what is drawn first its time.
const START_DELAY: Duration = Duration::from_secs(2);

/// Changes that come this close together go in one round.
const SETTLE: Duration = Duration::from_secs(2);

/// What the wait after failed rounds grows to and no further: a place that is
/// back is found within that time.
const LONGEST_WAIT: Duration = Duration::from_secs(30 * 60);

pub(crate) struct Rounds {
    pub orchestrator: Arc<SyncOrchestrator>,
    /// How the last ones ended, whoever started them.
    streak: FailureStreak,
    /// The event log writes to this with every change of this device's own data.
    changed: Arc<Notify>,
    /// The interval is another: the wait is measured again, without a round.
    retimed: Notify,
}

impl Rounds {
    pub fn new(orchestrator: Arc<SyncOrchestrator>, changed: Arc<Notify>) -> Self {
        Self {
            orchestrator,
            streak: FailureStreak::default(),
            changed,
            retimed: Notify::new(),
        }
    }

    /// How the sync stands and how its last rounds ended.
    pub fn status(&self) -> SyncStatus {
        self.streak.told(self.orchestrator.status())
    }

    /// This device syncs through another place from now on: a round at once, and
    /// what the last ones met says nothing of it.
    pub fn another_target(&self) {
        self.streak.starts_anew();
        self.changed.notify_one();
    }
}

impl Host {
    /// Sync by itself, for as long as the app runs.
    pub(crate) async fn keep_syncing(&self) {
        let mut front = self.front.watch();
        if front.is() {
            tokio::time::sleep(START_DELAY).await;
        }
        let mut trigger = SyncTrigger::AppStart;
        loop {
            self.send_while_away(&mut front).await;
            self.round_by_itself(trigger).await;
            self.sync_in_front(&mut front).await;
            // The next stay is a return.
            trigger = SyncTrigger::Periodic;
        }
    }

    /// Until the app leaves the front.
    async fn sync_in_front(&self, front: &mut FrontWatch) {
        let rounds = &self.rounds;
        loop {
            let interval = longer(self.interval(), rounds.streak.failures());
            tokio::select! {
                () = front.until(false) => return,
                () = tokio::time::sleep(interval) => {
                    self.round_by_itself(SyncTrigger::Periodic).await;
                }
                // Whoever read the status meanwhile was told of a round, and
                // none ends to say otherwise.
                () = rounds.orchestrator.hold_ended() => self.tell_sync(None, None),
                () = rounds.retimed.notified() => {}
                () = rounds.changed.notified() => {
                    tokio::select! {
                        // It is sent as the app leaves, or right after.
                        () = front.until(false) => return rounds.changed.notify_one(),
                        () = tokio::time::sleep(SETTLE) => {}
                    }
                    self.round_by_itself(SyncTrigger::Kick).await;
                }
            }
        }
    }

    /// Until the app comes to the front: what is changed meanwhile, as the system lets it
    /// run for a widget, is sent, and nothing is fetched.
    async fn send_while_away(&self, front: &mut FrontWatch) {
        let rounds = &self.rounds;
        loop {
            tokio::select! {
                biased;
                () = front.until(true) => return,
                () = rounds.orchestrator.hold_ended() => self.tell_sync(None, None),
                () = rounds.changed.notified() => {
                    tokio::time::sleep(SETTLE).await;
                    self.send_what_is_new(SyncTrigger::Kick).await;
                }
            }
        }
    }

    /// Send what is new here before the app leaves the front, or ends: the others would see
    /// this device as it was days ago. What a round would fetch, nobody sees any more.
    pub async fn send_before_leaving(&self) {
        self.send_what_is_new(SyncTrigger::AppExit).await;
    }

    async fn send_what_is_new(&self, trigger: SyncTrigger) {
        if !self.may_begin(trigger).await || !self.rounds.orchestrator.has_unsent().await {
            return;
        }
        match self.push(trigger).await {
            Ok(files) => tracing::info!(files, ?trigger, "sent what was new"),
            Err(err) => tracing::warn!(%err, ?trigger, "what was new could not be sent"),
        }
    }

    /// Whether a round nobody waits for can begin. Where one runs or they are held, it
    /// waits for the end: what it is for may have come too late for that one.
    async fn may_begin(&self, trigger: SyncTrigger) -> bool {
        let orchestrator = &self.rounds.orchestrator;
        let may = orchestrator.status().configured
            && orchestrator.round_over().await.is_ok()
            && orchestrator.status().configured;
        if !may {
            tracing::debug!(
                ?trigger,
                "no sync round now: no place, or one lasts too long"
            );
        }
        may
    }

    async fn round_by_itself(&self, trigger: SyncTrigger) {
        if !self.may_begin(trigger).await {
            return;
        }
        match self.round(trigger).await {
            Ok(_) => {}
            Err(SyncError::AlreadyRunning) => {
                tracing::debug!(?trigger, "a sync round is running already");
            }
            Err(err) => tracing::warn!(?err, ?trigger, "sync round failed"),
        }
    }

    /// One round: send what is new here, take over what is new elsewhere, and
    /// have everybody hear of it. How it ended is kept for the status and in the
    /// log, also where it failed. One that found another running did nothing, and
    /// that one reports for itself.
    pub(crate) async fn round(&self, trigger: SyncTrigger) -> SyncResult<SyncRoundReport> {
        let started = Instant::now();
        let interval_before = self.interval();
        let result = self.rounds.orchestrator.sync_now().await;
        if matches!(result, Err(SyncError::AlreadyRunning)) {
            return result;
        }
        self.rounds.streak.heard(&result);
        SyncLogRepo::new(&self.db.shared()).round(trigger, &result, started.elapsed());
        self.teller.tell(HostEvent::SyncLog);
        match &result {
            Ok(report) => {
                self.tell_sync(Some(report.clone()), None);
                self.tell_what_came(report);
                // By its value, not by its key: a round that takes over a whole
                // dataset writes settings its report does not name.
                if self.interval() != interval_before {
                    self.interval_changed();
                }
                self.register_synced_accounts();
            }
            Err(err) => self.tell_sync(None, Some(err.to_string())),
        }
        result
    }

    /// Only send what is new here. How many files that were.
    async fn push(&self, trigger: SyncTrigger) -> HostResult<usize> {
        let started = Instant::now();
        let result = self.rounds.orchestrator.push_now().await;
        if matches!(result, Err(SyncError::AlreadyRunning)) {
            return Ok(result?);
        }
        self.rounds.streak.heard(&result);
        SyncLogRepo::new(&self.db.shared()).push(trigger, &result, started.elapsed());
        self.teller.tell(HostEvent::SyncLog);
        self.tell_sync(None, result.as_ref().err().map(ToString::to_string));
        result.map_err(HostError::from)
    }

    /// What a round brought that somebody holds in memory.
    fn tell_what_came(&self, report: &SyncRoundReport) {
        if report.conflicts > 0 {
            self.teller.tell(HostEvent::SyncConflicts);
        }
        if report.took_dataset {
            self.dataset_came();
            return;
        }
        if !report.settings_keys.is_empty() {
            let keys = report.settings_keys.clone();
            self.teller.tell(HostEvent::Settings(keys));
            // A default reminder rings by what was read of the calendars, and
            // that was read under the old one.
            self.notice.reminders_changed();
        } else if report.applied > 0 {
            // An event, a task or a birthday that came may ring before what is planned.
            self.notice.changed();
        }
        if report.day_markers_touched {
            self.teller.tell(HostEvent::DayMarkers);
        }
    }

    pub(crate) fn tell_sync(&self, report: Option<SyncRoundReport>, error: Option<String>) {
        self.teller.tell(HostEvent::SyncStatus(SyncNews {
            status: self.rounds.status(),
            report,
            error,
        }));
    }

    fn interval(&self) -> Duration {
        user_prefs::sync_interval(&self.db.shared())
    }

    /// The refresh interval is another, here or on another device: everything it
    /// paces measures its wait again from now, the reminders by planning anew.
    pub(crate) fn interval_changed(&self) {
        self.rounds.retimed.notify_one();
        self.cache_refresher.interval_changed();
        self.notice.changed();
    }
}

/// Whether `key` is the refresh interval.
pub(crate) fn paces(key: &str) -> bool {
    key == cal_core::settings::REFRESH_MINUTES
}

/// The wait after `failures` rounds that failed one after another: twice as long
/// with each, up to [`LONGEST_WAIT`].
fn longer(interval: Duration, failures: u32) -> Duration {
    if failures == 0 {
        return interval;
    }
    interval
        .saturating_mul(1 << failures.min(5))
        .min(LONGEST_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_doubles_with_each_failure_up_to_half_an_hour() {
        let minutes = |n: u64| Duration::from_secs(n * 60);
        for (interval, failures, wait) in [
            (5, 0, 5),
            (5, 1, 10),
            (5, 2, 20),
            (5, 3, 30),
            (5, u32::MAX, 30),
            (1, 4, 16),
            (1, 5, 30),
        ] {
            let got = longer(minutes(interval), failures);
            assert_eq!(
                got,
                minutes(wait),
                "{interval} minutes, {failures} failures"
            );
        }
    }

    /// After a round that failed, a long interval is not waited out.
    #[test]
    fn a_long_interval_lasts_only_while_the_rounds_work() {
        let day = Duration::from_secs(24 * 60 * 60);
        assert_eq!(longer(day, 0), day);
        assert_eq!(longer(day, 1), LONGEST_WAIT);
    }
}
