//! The gate a provider's named wait closes on an account (stage 1b-1b,
//! `DESIGN-write-operations.md` §9.4.5a, Toni's G1-G15 in §10): while it
//! holds, Aperio asks the account nothing of its own accord (G1). What you
//! save or start yourself still goes out (G2, G5, G13, G14), and a success
//! at the provider lifts it (G3). How far it reaches is the provider's
//! answer's (G7): the whole account, or only the kind of data of the call
//! that met it.
//!
//! These are the rules; they read no clock. The host passes the time it
//! read, in milliseconds since the Unix epoch, and keeps the entries, one
//! per account and scope, on the device (`host_core::account_gate`).

use std::time::Duration;

use crate::{BusyDetail, BusyReach, Error};

/// The kind of data a provider call reads or writes: what a busy answer of
/// reach [`BusyReach::Family`] holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Calendars,
    Tasks,
    Contacts,
}

impl Family {
    /// Every family.
    pub const ALL: [Self; 3] = [Self::Calendars, Self::Tasks, Self::Contacts];

    /// The word a stored entry names it by.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Calendars => "calendars",
            Self::Tasks => "tasks",
            Self::Contacts => "contacts",
        }
    }
}

/// Which reads of an account a named wait holds: all of them, or one
/// family's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GateScope {
    Account,
    Family(Family),
}

impl GateScope {
    /// The word a stored entry names it by.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Family(family) => family.word(),
        }
    }

    /// The scope a stored word names; `None` for a word this build does not
    /// know.
    pub fn from_word(word: &str) -> Option<Self> {
        if word == Self::Account.word() {
            return Some(Self::Account);
        }
        Family::ALL
            .into_iter()
            .find(|family| family.word() == word)
            .map(Self::Family)
    }

    /// The scopes whose entries hold a read of `family`: the whole
    /// account's and the family's own.
    pub const fn holding(family: Family) -> [Self; 2] {
        [Self::Account, Self::Family(family)]
    }

    /// The scopes a success of a call of `call` lifts (G3): its family's
    /// and the whole account's, never another family's (G7). A call of no
    /// family (a meeting provider's) lifts the account's.
    pub fn lifted_by(call: Option<Family>) -> Vec<Self> {
        let mut scopes = vec![Self::Account];
        scopes.extend(call.map(Self::Family));
        scopes
    }

    /// The families whose reads an entry of this scope holds.
    pub fn families(self) -> Vec<Family> {
        match self {
            Self::Account => Family::ALL.to_vec(),
            Self::Family(family) => vec![family],
        }
    }

    /// The scopes a busy answer reaching `self` speaks for: every scope of
    /// the account where it reaches the whole account, else its family's
    /// and the whole account's. One that names no wait drops an entry of
    /// them whose wait has passed ([`unnamed_busy`]).
    pub fn reached(self) -> Vec<Self> {
        match self {
            Self::Account => std::iter::once(Self::Account)
                .chain(Family::ALL.map(Self::Family))
                .collect(),
            Self::Family(family) => Self::holding(family).to_vec(),
        }
    }
}

/// The longest a gate holds (G12, Toni 2026-12-20): one hour. A longer wait
/// (a broken `Retry-After` date) is cut to it, and the host's log names the
/// cut. Not that of a used-up quota ([`LONGEST_QUOTA`]).
pub const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);

/// The longest a gate holds for a used-up quota whose provider names when it is filled again
/// (E5): a month, the longest a quota usually counts over. A quota without a time is no busy
/// answer (decision 275) and sets no gate.
pub const LONGEST_QUOTA: Duration = Duration::from_secs(31 * 24 * 60 * 60);

/// The longest a gate holds for the answer `detail`.
fn longest(detail: Option<BusyDetail>) -> Duration {
    match detail {
        Some(BusyDetail::QuotaUsedUp) => LONGEST_QUOTA,
        _ => LONGEST_WAIT,
    }
}

/// What an error tells the gate: which reads its wait holds, and for how
/// long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateNote {
    pub scope: GateScope,
    /// The wait the provider named, at most the [`longest`].
    pub wait: Duration,
    /// Whether the provider named a longer wait, cut to that.
    pub cut: bool,
    /// What the provider answered, where the error says it: a busy refusal
    /// does, unless it came without an answer this build can read (none, or
    /// no object; a word it does not know reads as a busy server's), and so
    /// does the outcome of a run of steps, unless a plugin from before sent
    /// it.
    pub detail: Option<BusyDetail>,
}

/// The wait `err` names for a call of the family `call` (`None` for a
/// meeting provider's call), as the gate keeps it; `None` where it names
/// none. A busy answer holds as far as it reaches (G7), and one whose reach
/// this build cannot read reaches the whole account, as the core reads it
/// everywhere ([`crate::WriteError::normalized`]); a call of no family
/// reaches the whole account. A run of steps whose deletions were not kept,
/// or whose create may stand, holds as far as the busy answer behind its
/// wait reached ([`Error::wait_busy`], stage 1b-1b-3b); where it does not
/// say (a plugin from before), its wait holds the family of the call, and
/// another family meets the busy answer once itself. Partly saved, nothing
/// waits (stage 1b-1a): its error names no wait.
pub fn wait_of(err: &Error, call: Option<Family>) -> Option<GateNote> {
    let asked = err.provider_wait()?;
    let answer = err.busy().or(err.wait_busy());
    let reach = if err.is_provider_busy() {
        busy_reach(err)
    } else {
        answer.map_or(BusyReach::Family, |answer| answer.reach)
    };
    let detail = answer.map(|answer| answer.detail);
    Some(GateNote {
        scope: scope_of(reach, call),
        wait: asked.min(longest(detail)),
        cut: asked > longest(detail),
        detail,
    })
}

/// How far a busy answer to a call of `call` reaches, whether or not it
/// names a wait; `None` for an error that is no busy answer.
pub fn busy_scope(err: &Error, call: Option<Family>) -> Option<GateScope> {
    err.is_provider_busy()
        .then(|| scope_of(busy_reach(err), call))
}

/// How far a busy answer that names no wait reaches, for a call of the
/// family `call`; `None` for any other error. Such an answer drops an entry
/// of the scopes it reaches ([`GateScope::reached`]) whose wait has passed:
/// the provider is busy again without saying for how long, so decision
/// 271's busy pause governs the reads once more (stage 1b-1b-4). A wait
/// still running stays: it ends when the provider said.
pub fn unnamed_busy(err: &Error, call: Option<Family>) -> Option<GateScope> {
    if err.provider_wait().is_some() {
        return None;
    }
    busy_scope(err, call)
}

/// The busy answer that a round the gate held for `scope` counts with
/// (G15, Toni 2026-12-20): such a round counts like one that met the busy
/// provider, so the account says so from the second automatic round, as
/// ever. It carries the word the provider answered; where the gate kept
/// none (a plugin from before, a word this build does not know), it counts
/// as a busy server.
pub fn held_answer(scope: GateScope, entry: &GateEntry) -> Error {
    Error::provider_busy(
        entry.detail.unwrap_or(BusyDetail::ServerBusy),
        reach_of(scope),
    )
}

fn reach_of(scope: GateScope) -> BusyReach {
    match scope {
        GateScope::Account => BusyReach::Account,
        GateScope::Family(_) => BusyReach::Family,
    }
}

/// The answer to a call that was still to begin as `entry` came to hold `scope`:
/// it is not sent, and waits for as long as the provider said (stage 4-4).
pub fn answer_unasked(scope: GateScope, entry: &GateEntry, now_ms: i64) -> Error {
    let detail = entry.detail.unwrap_or(BusyDetail::ServerBusy);
    Error::provider_busy_waiting(detail, reach_of(scope), entry.left(now_ms))
}

/// What the busy answer `err` to a call of the family `call` holds.
pub fn held_by(err: &Error, call: Family) -> GateScope {
    scope_of(busy_reach(err), Some(call))
}

/// The reach of a busy refusal: its fact's, or the whole account's where
/// it carries none this build can read.
fn busy_reach(err: &Error) -> BusyReach {
    err.busy().map_or(BusyReach::Account, |busy| busy.reach)
}

fn scope_of(reach: BusyReach, call: Option<Family>) -> GateScope {
    match (reach, call) {
        (BusyReach::Family, Some(family)) => GateScope::Family(family),
        _ => GateScope::Account,
    }
}

/// How far behind an entry's anchor ([`GateEntry::anchored_at_ms`]) a clock
/// may read before the gate takes it as set back, in milliseconds: one
/// minute. A note or a success reads its clock before it waits for the
/// database, and another process on the same file may store a note
/// meanwhile: that note comes seconds after the clock, never a minute. A
/// clock set back by less is not told from that: its wait grows by the step
/// back.
pub const CLOCK_SLACK_MS: i64 = 60_000;

/// The end of a wait a read saw pass: before any clock, so a clock set back
/// later never makes it hold again.
const PASSED: i64 = i64::MIN;

/// A wait the gate keeps for one scope of an account. Times are
/// milliseconds since the Unix epoch, as the host read them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateEntry {
    /// The first moment the account may be asked again.
    pub not_before_ms: i64,
    /// When a wait was last named: a call that started before it says
    /// nothing about the answer after it, and its success lifts nothing.
    /// `None` once the clock went back behind the anchor: no call's start
    /// can be ordered against the note then, and any success lifts.
    pub noted_at_ms: Option<i64>,
    /// The moment the entry's times are read against: the newest note's,
    /// or the first read's after the clock went back behind it. A clock
    /// more than [`CLOCK_SLACK_MS`] behind it was set back.
    pub anchored_at_ms: i64,
    /// What the provider answered: the newest note's answer where it says
    /// one, else the one kept.
    pub detail: Option<BusyDetail>,
}

impl GateEntry {
    /// The entry after `note`, named at `now_ms`, joins `kept`, the scope's
    /// entry so far: the later end wins, so a shorter wait never shortens a
    /// longer one (the rule a run of steps keeps its waits by,
    /// [`crate::NamedWait`]). The time of the note and the anchor are the
    /// newest note's: the new one, or the kept one where another process
    /// stored it a moment later. The provider's answer is the new note's
    /// where it says one, else the kept one's: of two notes a moment apart,
    /// either may be the provider's later answer. A used-up quota that lasts longer
    /// stays the answer, as only that holds for so long.
    pub fn noted(kept: Option<Self>, note: &GateNote, now_ms: i64) -> Self {
        let kept = kept.map(|kept| kept.at(now_ms));
        let ends = now_ms.saturating_add(ms_of(note.wait));
        let lasts =
            |kept: &Self| kept.detail == Some(BusyDetail::QuotaUsedUp) && kept.not_before_ms > ends;
        let quota = kept.filter(lasts).and_then(|kept| kept.detail);
        let noted_at = kept
            .and_then(|kept| kept.noted_at_ms)
            .map_or(now_ms, |kept| kept.max(now_ms));
        Self {
            not_before_ms: kept.map_or(ends, |kept| kept.not_before_ms.max(ends)),
            noted_at_ms: Some(noted_at),
            anchored_at_ms: kept.map_or(now_ms, |kept| kept.anchored_at_ms.max(now_ms)),
            detail: quota.or(note.detail).or(kept.and_then(|kept| kept.detail)),
        }
    }

    /// The entry as it reads at `now_ms`. A wait seen passing stays passed:
    /// no clock set back later makes it hold again. A clock more than
    /// [`CLOCK_SLACK_MS`] behind the anchor was set back: what the wait held
    /// from the anchor runs again from `now_ms`, which becomes the anchor, so
    /// the gate holds at most that from the first read after, however often
    /// the clock goes back; and the note can no longer be ordered against a
    /// call's start. A clock set back by less, or to a moment after the
    /// anchor, cannot be told from time passing, and the wait grows by the
    /// step back. Either way no wait runs longer than the [`longest`] from
    /// the later of `now_ms` and the anchor. The host writes a changed entry
    /// back, so the wait runs on from there.
    #[must_use]
    pub fn at(self, now_ms: i64) -> Self {
        let mut entry = self;
        if set_back(now_ms, entry.anchored_at_ms) {
            let held = entry.not_before_ms.saturating_sub(entry.anchored_at_ms);
            entry.not_before_ms = if held > 0 {
                now_ms.saturating_add(held)
            } else {
                PASSED
            };
            entry.anchored_at_ms = now_ms;
            entry.noted_at_ms = None;
        } else if now_ms >= entry.not_before_ms {
            entry.not_before_ms = PASSED;
        }
        let from = now_ms.max(entry.anchored_at_ms);
        entry.not_before_ms = entry
            .not_before_ms
            .min(from.saturating_add(ms_of(longest(entry.detail))));
        entry
    }

    /// What is left of the wait at `now_ms`; `None` once it has passed.
    pub fn left(&self, now_ms: i64) -> Option<Duration> {
        let left = self.not_before_ms.saturating_sub(now_ms);
        u64::try_from(left)
            .ok()
            .filter(|ms| *ms > 0)
            .map(Duration::from_millis)
    }

    /// Whether the entry holds the account's reads at `now_ms`.
    pub fn holds(&self, now_ms: i64) -> bool {
        self.left(now_ms).is_some()
    }

    /// Whether the wait has passed at `now_ms`, as [`Self::at`] reads it.
    pub fn passed(self, now_ms: i64) -> bool {
        !self.at(now_ms).holds(now_ms)
    }

    /// Whether a call that started at `started_ms` and succeeded at the
    /// provider at `now_ms` lifts this entry (G3): one that started no
    /// earlier than the note. Where the clock was set back behind the anchor
    /// since ([`Self::at`]), the order cannot be told, and the success lifts.
    pub fn lifted_by(&self, started_ms: i64, now_ms: i64) -> bool {
        match self.noted_at_ms {
            Some(noted) => started_ms >= noted || set_back(now_ms, self.anchored_at_ms),
            None => true,
        }
    }
}

/// Whether a clock reading `now_ms` was set back behind an anchor at
/// `anchored_ms`: by more than [`CLOCK_SLACK_MS`].
fn set_back(now_ms: i64, anchored_ms: i64) -> bool {
    now_ms < anchored_ms.saturating_sub(CLOCK_SLACK_MS)
}

/// Which of the entries holds a read longest at `now_ms`, with its scope;
/// `None` where none holds. The host passes the entries of
/// [`GateScope::holding`].
pub fn holding(
    entries: impl IntoIterator<Item = (GateScope, GateEntry)>,
    now_ms: i64,
) -> Option<(GateScope, GateEntry)> {
    entries
        .into_iter()
        .filter(|(_, entry)| entry.holds(now_ms))
        .max_by_key(|(_, entry)| entry.not_before_ms)
}

/// A duration in milliseconds, at most what an `i64` holds.
fn ms_of(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BusyReach, Error};

    const MIN: i64 = 60_000;

    fn busy(reach: BusyReach, wait: Option<Duration>) -> Error {
        Error::provider_busy_waiting(BusyDetail::TooManyRequests, reach, wait)
    }

    fn mins(n: u64) -> Duration {
        Duration::from_secs(n * 60)
    }

    fn note(scope: GateScope, wait: Duration) -> GateNote {
        GateNote {
            scope,
            wait,
            cut: false,
            detail: Some(BusyDetail::TooManyRequests),
        }
    }

    const NOW: i64 = 1_766_000_000_000;

    #[test]
    fn a_busy_answer_holds_as_far_as_it_reaches() {
        let account = wait_of(
            &busy(BusyReach::Account, Some(mins(10))),
            Some(Family::Tasks),
        );
        assert_eq!(account.map(|n| n.scope), Some(GateScope::Account));
        let family = wait_of(
            &busy(BusyReach::Family, Some(mins(10))),
            Some(Family::Tasks),
        );
        assert_eq!(
            family.map(|n| n.scope),
            Some(GateScope::Family(Family::Tasks))
        );
        assert_eq!(family.map(|n| n.wait), Some(mins(10)));
        assert_eq!(
            family.and_then(|n| n.detail),
            Some(BusyDetail::TooManyRequests)
        );
        // A meeting provider's call has no family: its answer holds the
        // whole account.
        let meeting = wait_of(&busy(BusyReach::Family, Some(mins(10))), None);
        assert_eq!(meeting.map(|n| n.scope), Some(GateScope::Account));
    }

    #[test]
    fn a_busy_answer_whose_reach_cannot_be_read_holds_the_whole_account() {
        // A busy refusal whose answer cannot be read (none sent, or no
        // object): the refusal and the wait stay, and busy reads as the
        // account's. An answer in a word this build does not know is read
        // as a busy server's ([`crate::WriteError::parts_of`]).
        let err = Error::from(crate::WriteError {
            refusal: Some(crate::WriteRefusal::ProviderBusy),
            wait_ms: Some(600_000),
            ..crate::WriteError::new(crate::ErrorClass::Forbidden, "x")
        });
        assert!(err.is_provider_busy());
        assert_eq!(err.busy(), None);
        let note = wait_of(&err, Some(Family::Tasks)).expect("a wait");
        assert_eq!(note.scope, GateScope::Account);
        assert_eq!(note.detail, None);
        assert_eq!(
            busy_scope(&err, Some(Family::Tasks)),
            Some(GateScope::Account)
        );
    }

    #[test]
    fn a_run_of_steps_holds_as_far_as_the_answer_behind_its_wait() {
        let mailbox = crate::Busy {
            detail: BusyDetail::ServerBusy,
            reach: BusyReach::Account,
        };
        for err in [
            Error::deletions_not_kept("busy", false, Some(mins(5))),
            Error::created_may_stand("busy", false, Some(mins(5))),
        ] {
            let err = err.with_wait_busy(Some(mailbox));
            assert_eq!(err.wait_busy(), Some(mailbox));
            let note = wait_of(&err, Some(Family::Calendars)).expect("a wait");
            assert_eq!(note.scope, GateScope::Account);
            assert_eq!(note.detail, Some(BusyDetail::ServerBusy));
            // Still no busy answer of its own.
            assert!(!err.is_provider_busy());
            assert_eq!(busy_scope(&err, Some(Family::Calendars)), None);
        }
        let family = crate::Busy {
            detail: BusyDetail::RateLimit,
            reach: BusyReach::Family,
        };
        let err =
            Error::deletions_not_kept("busy", false, Some(mins(5))).with_wait_busy(Some(family));
        let note = wait_of(&err, Some(Family::Calendars)).expect("a wait");
        assert_eq!(note.scope, GateScope::Family(Family::Calendars));
        assert_eq!(note.detail, Some(BusyDetail::RateLimit));
    }

    #[test]
    fn a_run_of_steps_holds_the_family_of_its_call() {
        // A plugin from before says no answer behind the wait.
        for err in [
            Error::deletions_not_kept("busy", false, Some(mins(5))),
            Error::created_may_stand("busy", false, Some(mins(5))),
        ] {
            let note = wait_of(&err, Some(Family::Calendars)).expect("a wait");
            assert_eq!(note.scope, GateScope::Family(Family::Calendars));
            assert_eq!(note.wait, mins(5));
            assert_eq!(note.detail, None);
            // It is no busy answer of its own.
            assert_eq!(busy_scope(&err, Some(Family::Calendars)), None);
        }
    }

    #[test]
    fn an_error_without_a_wait_tells_the_gate_nothing() {
        let unnamed = busy(BusyReach::Account, None);
        assert_eq!(wait_of(&unnamed, Some(Family::Calendars)), None);
        // It still says how far it reaches.
        assert_eq!(
            busy_scope(&unnamed, Some(Family::Calendars)),
            Some(GateScope::Account)
        );
        let partly = busy(BusyReach::Family, Some(mins(10))).after_landed("event");
        assert_eq!(wait_of(&partly, Some(Family::Calendars)), None);
        assert_eq!(busy_scope(&partly, Some(Family::Calendars)), None);
        let network = Error::Network("down".into());
        assert_eq!(wait_of(&network, Some(Family::Tasks)), None);
        assert_eq!(busy_scope(&network, Some(Family::Tasks)), None);
    }

    #[test]
    fn a_wait_over_an_hour_is_cut_to_one() {
        let note = wait_of(
            &busy(BusyReach::Account, Some(Duration::from_secs(86_400))),
            Some(Family::Tasks),
        )
        .expect("a wait");
        assert_eq!((note.wait, note.cut), (LONGEST_WAIT, true));
        let hour = wait_of(&busy(BusyReach::Account, Some(LONGEST_WAIT)), None).expect("a wait");
        assert_eq!((hour.wait, hour.cut), (LONGEST_WAIT, false));
        // The most a wait can say neither panics nor wraps.
        let most = wait_of(&busy(BusyReach::Account, Some(Duration::MAX)), None).expect("a wait");
        let entry = GateEntry::noted(None, &most, i64::MAX - 1);
        assert_eq!(entry.not_before_ms, i64::MAX);
        assert!(entry.holds(i64::MAX - 1));
    }

    #[test]
    fn a_used_up_quota_is_waited_out() {
        let quota = |wait| {
            let err =
                Error::provider_busy_waiting(BusyDetail::QuotaUsedUp, BusyReach::Family, wait);
            wait_of(&err, Some(Family::Calendars)).expect("a wait")
        };
        let hours = Duration::from_secs(9 * 60 * 60);
        let note = quota(Some(hours));
        assert_eq!((note.wait, note.cut), (hours, false));
        let entry = GateEntry::noted(None, &note, NOW);
        assert_eq!(entry.left(NOW), Some(hours));
        assert_eq!(entry.at(NOW + MIN).left(NOW), Some(hours));
        // A shorter wait named meanwhile does not shorten it, nor does its answer.
        let busy = wait_of(
            &busy(BusyReach::Family, Some(mins(5))),
            Some(Family::Calendars),
        );
        let both = GateEntry::noted(Some(entry), &busy.expect("a wait"), NOW + MIN);
        assert_eq!(both.at(NOW + 2 * MIN).left(NOW), Some(hours));
        assert_eq!(both.detail, Some(BusyDetail::QuotaUsedUp));
        // A broken date does not hold for ever.
        let year = quota(Some(Duration::from_secs(365 * 24 * 60 * 60)));
        assert_eq!((year.wait, year.cut), (LONGEST_QUOTA, true));
    }

    #[test]
    fn the_later_end_wins() {
        let scope = GateScope::Account;
        let first = GateEntry::noted(None, &note(scope, mins(10)), NOW);
        assert_eq!(first.not_before_ms, NOW + 10 * MIN);
        assert_eq!(first.noted_at_ms, Some(NOW));
        // A shorter wait named later never shortens it, but its time is the
        // note's.
        let shorter = GateEntry::noted(Some(first), &note(scope, mins(2)), NOW + MIN);
        assert_eq!(shorter.not_before_ms, NOW + 10 * MIN);
        assert_eq!(shorter.noted_at_ms, Some(NOW + MIN));
        // A longer one moves the end.
        let longer = GateEntry::noted(Some(shorter), &note(scope, mins(30)), NOW + 2 * MIN);
        assert_eq!(longer.not_before_ms, NOW + 32 * MIN);
        // The provider's newest answer is the one kept.
        let server = GateNote {
            detail: Some(BusyDetail::ServerBusy),
            ..note(scope, mins(1))
        };
        let answered = GateEntry::noted(Some(longer), &server, NOW + 3 * MIN);
        assert_eq!(answered.detail, Some(BusyDetail::ServerBusy));
    }

    #[test]
    fn a_time_before_the_epoch_holds_the_named_wait() {
        // A clock before 1970 (a broken real-time clock) still waits the
        // wait named, no more.
        let before = -86_400_000;
        let entry = GateEntry::noted(None, &note(GateScope::Account, mins(10)), before);
        assert_eq!(entry.not_before_ms, before + 10 * MIN);
        let next = GateEntry::noted(
            Some(entry),
            &note(GateScope::Account, mins(1)),
            before + MIN,
        );
        assert_eq!(next.not_before_ms, before + 10 * MIN);
    }

    #[test]
    fn a_note_without_an_answer_keeps_the_last_one() {
        let first = GateEntry::noted(None, &note(GateScope::Account, mins(10)), NOW);
        let step_run = GateNote {
            detail: None,
            ..note(GateScope::Account, mins(1))
        };
        let next = GateEntry::noted(Some(first), &step_run, NOW + MIN);
        assert_eq!(next.detail, Some(BusyDetail::TooManyRequests));
    }

    #[test]
    fn it_holds_until_its_end_and_not_after() {
        let entry = GateEntry::noted(None, &note(GateScope::Account, mins(10)), NOW);
        assert!(entry.holds(NOW));
        assert_eq!(entry.left(NOW + 4 * MIN), Some(mins(6)));
        assert!(entry.holds(NOW + 10 * MIN - 1));
        assert!(!entry.holds(NOW + 10 * MIN));
        assert_eq!(entry.left(NOW + 11 * MIN), None);
    }

    #[test]
    fn the_entry_that_holds_longest_answers() {
        let account = (
            GateScope::Account,
            GateEntry::noted(None, &note(GateScope::Account, mins(5)), NOW),
        );
        let tasks = GateScope::Family(Family::Tasks);
        let family = (tasks, GateEntry::noted(None, &note(tasks, mins(20)), NOW));
        assert_eq!(holding([account, family], NOW), Some(family));
        // Once the longer one has passed, the other no longer holds either.
        assert_eq!(holding([account, family], NOW + 20 * MIN), None);
        // The family's has passed: the account's still holds.
        let short = (tasks, GateEntry::noted(None, &note(tasks, mins(1)), NOW));
        assert_eq!(holding([account, short], NOW + 2 * MIN), Some(account));
        assert_eq!(holding([], NOW), None);
    }

    #[test]
    fn a_call_that_started_before_the_note_lifts_nothing() {
        let entry = GateEntry::noted(None, &note(GateScope::Account, mins(10)), NOW);
        assert!(!entry.lifted_by(NOW - 1, NOW + MIN));
        assert!(entry.lifted_by(NOW, NOW + MIN));
        assert!(entry.lifted_by(NOW + MIN, NOW + 2 * MIN));
        // A clock read a moment before a note stored meanwhile was not set
        // back: the call started before the note and lifts nothing.
        assert!(!entry.lifted_by(NOW - 2_000, NOW - 1_000));
        assert!(!entry.lifted_by(NOW - 2_000, NOW - CLOCK_SLACK_MS));
        // The clock went back behind the note: any success lifts.
        assert!(entry.lifted_by(NOW - 3 * MIN, NOW - 2 * MIN));
    }

    #[test]
    fn a_clock_read_a_moment_before_the_note_is_no_clock_set_back() {
        // A read whose clock came before a note stored meanwhile, or another
        // process's note: the entry reads as it is, and stays the same, also
        // where the wait is the longest the gate keeps.
        for wait in [mins(10), LONGEST_WAIT] {
            let entry = GateEntry::noted(None, &note(GateScope::Account, wait), NOW);
            assert_eq!(entry.at(NOW - 5_000), entry);
            assert_eq!(entry.at(NOW - CLOCK_SLACK_MS), entry);
            // A note whose clock came a moment before the kept one keeps the
            // later end, the newest note's time and the anchor.
            let early =
                GateEntry::noted(Some(entry), &note(GateScope::Account, mins(1)), NOW - 5_000);
            assert_eq!(early.not_before_ms, entry.not_before_ms);
            assert_eq!(early.noted_at_ms, Some(NOW));
            assert_eq!(early.anchored_at_ms, NOW);
        }
    }

    #[test]
    fn a_clock_set_back_holds_at_most_the_named_wait() {
        let entry = GateEntry::noted(None, &note(GateScope::Account, mins(10)), NOW);
        // The clock goes back an hour behind the note: the wait the
        // provider named runs again from there, no longer.
        let back = NOW - 60 * MIN;
        let anchored = entry.at(back);
        assert_eq!(anchored.not_before_ms, back + 10 * MIN);
        assert_eq!(anchored.detail, entry.detail);
        // No call's start can be ordered against the note any more: any
        // success lifts, also one that started before this read.
        assert_eq!(anchored.noted_at_ms, None);
        assert!(anchored.lifted_by(back - MIN, back + MIN));
        // Read on from there, it stays where it is, and then passes.
        assert_eq!(anchored.at(back + MIN), anchored);
        assert!(!anchored.at(back + 10 * MIN).holds(back + 10 * MIN));
        // A note joins the anchored entry, not the one the clock left, and
        // its time is known again.
        let next = GateEntry::noted(Some(entry), &note(GateScope::Account, mins(1)), back);
        assert_eq!(next.not_before_ms, back + 10 * MIN);
        assert_eq!(next.noted_at_ms, Some(back));
        assert_eq!(next.anchored_at_ms, back);
        // Read forward, nothing changes.
        assert_eq!(entry.at(NOW + MIN), entry);
    }

    #[test]
    fn a_clock_set_back_again_holds_no_longer() {
        let entry = GateEntry::noted(None, &note(GateScope::Account, mins(10)), NOW);
        let back = NOW - 60 * MIN;
        let anchored = entry.at(back);
        assert_eq!(anchored.anchored_at_ms, back);
        // The clock goes back again before any read caught up: the wait
        // still holds what it held from the anchor, no more.
        let again = back - 50 * MIN;
        let twice = anchored.at(again);
        assert_eq!(twice.not_before_ms, again + 10 * MIN);
        assert_eq!(twice.left(again), Some(mins(10)));
        assert_eq!(twice.anchored_at_ms, again);
        // Read at the same moment again, it stays.
        assert_eq!(twice.at(again), twice);
    }

    #[test]
    fn a_wait_seen_passing_stays_passed() {
        let entry = GateEntry::noted(None, &note(GateScope::Account, mins(10)), NOW);
        // Read once it has passed, it ends before any clock.
        let passed = entry.at(NOW + 2 * 60 * MIN);
        assert_eq!(passed.not_before_ms, PASSED);
        assert_eq!(passed.noted_at_ms, Some(NOW));
        assert_eq!(passed.at(NOW + 3 * 60 * MIN), passed);
        // The clock then goes back behind the note: nothing holds again,
        // and the entry stays passed however often the clock goes back.
        let back = NOW - 60 * MIN;
        let once = passed.at(back);
        assert!(!once.holds(back));
        assert_eq!(once.not_before_ms, PASSED);
        assert_eq!(once.at(back), once);
        let again = back - 30 * MIN;
        let twice = once.at(again);
        assert!(!twice.holds(again));
        assert_eq!(twice.not_before_ms, PASSED);
        // A short note then holds its own wait, not the old one, and it
        // still holds at the next read.
        let next = GateEntry::noted(Some(passed), &note(GateScope::Account, mins(1)), back);
        assert_eq!(next.not_before_ms, back + MIN);
        assert!(next.at(back + 1_000).holds(back + 1_000));
    }

    #[test]
    fn no_entry_runs_longer_than_an_hour_from_now() {
        let stored = GateEntry {
            not_before_ms: NOW + 5 * 60 * MIN,
            noted_at_ms: Some(NOW),
            anchored_at_ms: NOW,
            detail: None,
        };
        assert_eq!(stored.at(NOW).not_before_ms, NOW + 60 * MIN);
        assert_eq!(stored.at(NOW + MIN).not_before_ms, NOW + 61 * MIN);
    }

    #[test]
    fn scopes_read_back_from_their_words() {
        let scopes = [
            GateScope::Account,
            GateScope::Family(Family::Calendars),
            GateScope::Family(Family::Tasks),
            GateScope::Family(Family::Contacts),
        ];
        for scope in scopes {
            assert_eq!(GateScope::from_word(scope.word()), Some(scope));
        }
        assert_eq!(GateScope::from_word("sections"), None);
        assert_eq!(
            GateScope::holding(Family::Contacts),
            [GateScope::Account, GateScope::Family(Family::Contacts)]
        );
        assert_eq!(
            GateScope::lifted_by(Some(Family::Tasks)),
            vec![GateScope::Account, GateScope::Family(Family::Tasks)]
        );
        assert_eq!(GateScope::lifted_by(None), vec![GateScope::Account]);
        let calendars = GateScope::Family(Family::Calendars);
        assert_eq!(calendars.families(), vec![Family::Calendars]);
        assert_eq!(GateScope::Account.families(), Family::ALL.to_vec());
        assert_eq!(calendars.reached(), vec![GateScope::Account, calendars]);
        assert_eq!(
            GateScope::Account.reached(),
            vec![
                GateScope::Account,
                calendars,
                GateScope::Family(Family::Tasks),
                GateScope::Family(Family::Contacts),
            ]
        );
    }

    #[test]
    fn a_busy_answer_without_a_wait_reaches_as_far_as_it_says() {
        let tasks = Some(Family::Tasks);
        assert_eq!(
            unnamed_busy(&busy(BusyReach::Family, None), tasks),
            Some(GateScope::Family(Family::Tasks))
        );
        assert_eq!(
            unnamed_busy(&busy(BusyReach::Account, None), tasks),
            Some(GateScope::Account)
        );
        assert_eq!(
            unnamed_busy(&busy(BusyReach::Family, None), None),
            Some(GateScope::Account)
        );
        // One that names a wait is noted, and drops nothing.
        assert_eq!(
            unnamed_busy(&busy(BusyReach::Family, Some(mins(5))), tasks),
            None
        );
        assert_eq!(unnamed_busy(&Error::Network("down".into()), tasks), None);
    }

    #[test]
    fn a_held_round_counts_with_the_providers_word() {
        let entry = |detail| GateEntry {
            not_before_ms: NOW + MIN,
            noted_at_ms: Some(NOW),
            anchored_at_ms: NOW,
            detail,
        };
        let calendars = GateScope::Family(Family::Calendars);
        let held = held_answer(calendars, &entry(Some(BusyDetail::RateLimit)));
        assert!(held.is_provider_busy());
        assert_eq!(held.provider_wait(), None);
        assert_eq!(
            held.busy(),
            Some(crate::Busy {
                detail: BusyDetail::RateLimit,
                reach: BusyReach::Family,
            })
        );
        // Without a word: a busy server, as far as the entry holds.
        assert_eq!(
            held_answer(GateScope::Account, &entry(None)).busy(),
            Some(crate::Busy {
                detail: BusyDetail::ServerBusy,
                reach: BusyReach::Account,
            })
        );
    }

    #[test]
    fn a_wait_has_passed_as_its_entry_reads() {
        let entry = GateEntry {
            not_before_ms: NOW + MIN,
            noted_at_ms: Some(NOW),
            anchored_at_ms: NOW,
            detail: None,
        };
        assert!(!entry.passed(NOW));
        assert!(entry.passed(NOW + MIN));
        // Seen passing, it stays passed, even with the clock set back.
        let seen = entry.at(NOW + MIN);
        assert!(seen.passed(NOW - 10 * MIN));
    }
}
