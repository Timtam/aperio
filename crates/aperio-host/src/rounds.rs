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

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cal_core::message::{key, Message};
use cal_core::sync_failure::{sync_failure, NOT_SENT};
use host_core::front::FrontWatch;
use host_core::sync::FailureStreak;
use host_core::sync_log::{SyncLogRepo, SyncTrigger};
use host_core::sync_standing::{SyncStanding, SyncTone, SyncWaitsFor};
use host_core::sync_target::selected_account_id;
use host_core::user_prefs::{self, UserPrefsRepo};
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
    /// Which dataset the sync has open ([`host_core::sync_target::SyncHost::place`]).
    place: Mutex<Option<String>>,
    /// The account this device syncs through has other credentials than it was opened with:
    /// the next round opens it anew.
    pub outdated: AtomicBool,
    /// How the sync stood between the rounds, as was told last, and whether it then only
    /// fell short of sending everything.
    settled: Mutex<Option<(SyncTone, bool, Option<SyncWaitsFor>)>>,
}

impl Rounds {
    pub fn new(orchestrator: Arc<SyncOrchestrator>, changed: Arc<Notify>) -> Self {
        Self {
            orchestrator,
            streak: FailureStreak::default(),
            changed,
            retimed: Notify::new(),
            place: Mutex::default(),
            outdated: AtomicBool::default(),
            settled: Mutex::default(),
        }
    }

    /// Whether the sync stands otherwise than it last did for a while. Asked only while
    /// somebody has the app in front: what is met while nobody has is news still for whoever
    /// comes.
    fn is_news(&self, standing: &SyncStanding) -> bool {
        if standing.tone == SyncTone::Uploading {
            return false;
        }
        // What is said comes from the tone: a conflict that waits is none the newer for it.
        let falls_short = standing.tone == SyncTone::Error
            && standing.status.last_error_code.as_deref() == Some(NOT_SENT);
        let asks = standing.question.as_ref().map(|question| question.about);
        let mut settled = self.settled.lock().expect("settled tone poisoned");
        let before = settled.replace((standing.tone, falls_short, asks));
        let (tone, fell_short, asked) = before
            .map_or((None, false, None), |(tone, short, asked)| {
                (Some(tone), short, asked)
            });
        // One that is answered says so with what it leads to.
        let asks_anew = asks.is_some() && asks != asked;
        asks_anew || (tone, fell_short) != (Some(standing.tone), falls_short)
    }

    /// This device syncs through another place from now on, or with other credentials: a
    /// round at once, and what the last ones met says nothing of it.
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
                () = rounds.orchestrator.hold_ended() => self.tell_sync(),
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
                () = rounds.orchestrator.hold_ended() => self.tell_sync(),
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

    /// The place this device syncs through was opened just now.
    pub(crate) fn place_opened(&self) {
        let place = self.sync_target(&self.db.shared()).place();
        *self.rounds.place.lock().expect("place poisoned") = place;
    }

    /// An account was changed or signed in anew. If this device syncs through it, a round
    /// goes at once and opens it again: the sync would go on with the old password until the
    /// next start.
    pub(crate) fn synced_through_anew(&self, account_id: &str) {
        let shared = self.db.shared();
        let chosen = selected_account_id(&UserPrefsRepo::new(&shared));
        if chosen.as_deref() == Some(account_id) {
            self.rounds.outdated.store(true, Ordering::SeqCst);
            self.rounds.another_target();
            self.tell_sync();
        }
    }

    /// For other credentials alone. Settings that name another folder or server name another
    /// dataset, and wait for the next start: the other devices hear of the move where the
    /// sync is now, and would never follow it from there.
    fn open_anew_if_outdated(&self) {
        let rounds = &self.rounds;
        if !rounds.outdated.swap(false, Ordering::SeqCst) {
            return;
        }
        let shared = self.db.shared();
        let sync = self.sync_target(&shared);
        let is_open = rounds.orchestrator.adapter_handle().is_some();
        let now = sync.place();
        let mut place = rounds.place.lock().expect("place poisoned");
        if now.is_none() || is_open && *place != now {
            return;
        }
        match sync.open_anew() {
            Ok(()) => *place = now,
            Err(err) => {
                // What was open goes on, and the next round tries again.
                rounds.outdated.store(true, Ordering::SeqCst);
                if err.code != SyncError::AlreadyRunning.code() {
                    tracing::warn!(%err, "the sync goes on with the credentials it had");
                }
            }
        }
    }

    async fn send_what_is_new(&self, trigger: SyncTrigger) {
        let orchestrator = &self.rounds.orchestrator;
        // Asked first as well: where nothing is new, no round that hangs is waited for.
        if !orchestrator.status().configured
            || !orchestrator.has_unsent().await
            || !self.may_begin(trigger).await
            || !orchestrator.has_unsent().await
        {
            return;
        }
        match self.push(trigger).await {
            Ok(SyncRoundReport {
                pushed_logs: files,
                not_sent,
                ..
            }) => tracing::info!(files, ?not_sent, ?trigger, "sent what was new"),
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
        // First: an account that did not open is no place, and may be one now.
        self.open_anew_if_outdated();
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
    /// log, also where it failed. One that found another running did nothing: that
    /// is told where somebody asked for it, and logged nowhere.
    pub(crate) async fn round(&self, trigger: SyncTrigger) -> SyncResult<SyncRoundReport> {
        let started = Instant::now();
        let interval_before = self.interval();
        let is_asked_for = trigger == SyncTrigger::Manual;
        let front = self.front.watch();
        self.tell_begin(is_asked_for);
        self.open_anew_if_outdated();
        let result = self.rounds.orchestrator.sync_now().await;
        if matches!(result, Err(SyncError::AlreadyRunning)) {
            if is_asked_for {
                // What runs instead says nothing of this one.
                let why = sync_failure(Some("already_running"), "");
                self.tell_standing(self.sync_standing(), why, true, None);
            }
            return result;
        }
        self.rounds.streak.heard(&result);
        SyncLogRepo::new(&self.db.shared()).round(trigger, &result, started.elapsed());
        self.teller.tell(HostEvent::SyncLog);
        match &result {
            Ok(report) => {
                self.tell_end(&front, is_asked_for, Some(report.clone()));
                self.tell_what_came(report);
                // By its value, not by its key: a round that takes over a whole
                // dataset writes settings its report does not name.
                if self.interval() != interval_before {
                    self.interval_changed();
                }
                self.register_synced_accounts();
            }
            Err(_) => self.tell_end(&front, is_asked_for, None),
        }
        result
    }

    /// Only send what is new here.
    async fn push(&self, trigger: SyncTrigger) -> HostResult<SyncRoundReport> {
        let started = Instant::now();
        let front = self.front.watch();
        self.open_anew_if_outdated();
        let result = self.rounds.orchestrator.push_now().await;
        if matches!(result, Err(SyncError::AlreadyRunning)) {
            return Ok(result?);
        }
        self.rounds.streak.heard_sending(&result);
        SyncLogRepo::new(&self.db.shared()).push(trigger, &result, started.elapsed());
        self.teller.tell(HostEvent::SyncLog);
        self.tell_end(&front, false, None);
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
        }
        // A default reminder rings by what was read of the calendars, and that was read
        // under the old one; so does a reminder kept only in Aperio.
        if !report.settings_keys.is_empty() || report.reminders_touched {
            self.notice.reminders_changed();
        } else if report.applied > 0 {
            // An event, a task or a birthday that came may ring before what is planned.
            self.notice.changed();
        }
        if report.day_markers_touched {
            self.teller.tell(HostEvent::DayMarkers);
        }
    }

    /// How the sync stands, and how its last rounds ended.
    pub(crate) fn sync_standing(&self) -> SyncStanding {
        self.standing_while(self.rounds.orchestrator.status())
    }

    fn standing_while(&self, status: SyncStatus) -> SyncStanding {
        let (status, failure) = self.rounds.streak.told(status);
        let conflicts = self.conflicts(|repo| repo.unresolved_count());
        let conflicts = conflicts.unwrap_or_else(|err| {
            tracing::warn!(%err, "how many conflicts there are cannot be read");
            0
        });
        let conflicts = u32::try_from(conflicts).unwrap_or(u32::MAX);
        SyncStanding::new(status, conflicts, failure.as_deref())
    }

    /// A round begins. Shown always, and said where somebody asked for it.
    fn tell_begin(&self, is_asked_for: bool) {
        let running = SyncStatus {
            in_flight: true,
            ..self.rounds.orchestrator.status()
        };
        if !running.configured {
            return;
        }
        let said = match is_asked_for {
            true => key("syncStatus.announceUploading").into(),
            false => Message::default(),
        };
        self.tell_standing(self.standing_while(running), said, false, None);
    }

    /// A round is over, and `front` was watched since it began. Said where somebody asked
    /// for it, what it could not do before all else, and where it stands otherwise now than
    /// before. One that was cut off as the app was left is no news once it is back: that
    /// stay has a round of its own.
    pub(crate) fn tell_end(
        &self,
        front: &FrontWatch,
        is_asked_for: bool,
        report: Option<SyncRoundReport>,
    ) {
        let standing = self.sync_standing();
        let is_heard = match is_asked_for {
            true => self.front.is(),
            false => front.is(),
        };
        let is_news = is_heard && self.rounds.is_news(&standing);
        let said = match is_asked_for {
            true if standing.status.last_error_code.is_some() => standing.failure_said(),
            true => standing.announcement(),
            false if is_news => standing.announcement(),
            false => Message::default(),
        };
        let urgent = standing.needs_you && !said.0.is_empty();
        self.tell_standing(standing, said, urgent, report);
    }

    /// Something of it is another without a round. Nothing is said: somebody just did it.
    pub(crate) fn tell_sync(&self) {
        let standing = self.sync_standing();
        if self.front.is() {
            self.rounds.is_news(&standing);
        }
        self.tell_standing(standing, Message::default(), false, None);
    }

    fn tell_standing(
        &self,
        standing: SyncStanding,
        said: Message,
        urgent: bool,
        report: Option<SyncRoundReport>,
    ) {
        let news = SyncNews {
            standing,
            said,
            urgent,
            report,
        };
        self.teller.tell(HostEvent::SyncStatus(Box::new(news)));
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
