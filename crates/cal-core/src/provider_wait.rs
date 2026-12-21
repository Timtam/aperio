//! The wait a provider names when it turns a request away for throttling
//! (`DESIGN-write-operations.md` §9.4.5a, Toni 2026-12-17): "if Google says
//! it is full and asks for ten minutes, we wait ten minutes".
//!
//! The wait is a fact of the error that names it ([`crate::WriteError`]'s
//! `wait_ms`, stage 2-2c), carried with a busy refusal
//! ([`crate::WriteRefusal::ProviderBusy`]), a series whose deletions were not
//! kept ([`crate::WriteRefusal::DeletionsNotKept`]) and a create that may
//! stand ([`crate::WriteLeftover::CreatedMayStand`]); the core reads it there
//! ([`crate::Error::provider_wait`]); it reaches the shells in the object's
//! `wait_ms` (stage 2-3d), which no sentence says yet (E4). The log text
//! shows it as one
//! trailing word, `wait=<whole seconds>`, which the core's renderer alone
//! writes: left out when the provider named none, and never
//! as the wait of a [`crate::WriteLeftover::PartlySaved`]: once part of a
//! change stands, nothing waits, and a busy cause loses its wait (stage
//! 1b-1a). A cause from a step run (deletions not kept) keeps its own, in
//! its words. Nothing reads the word back: a stored refresh failure keeps
//! the text without it ([`crate::Error::text_without_wait`], stage 2-3g).
//!
//! This module reads no clock: an adapter passes the time it measured, and
//! the core only carries durations.

use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};

/// The key of the word that names the wait: `wait=600`.
pub(crate) const WAIT_KEY: &str = "wait";

/// The wait an HTTP `Retry-After` value names at `now`: delta-seconds, or an
/// HTTP date (RFC 9110 §10.2.3) in any of the three forms a recipient takes
/// (§5.6.7). `None` for zero, a time already past, or a value that reads as
/// neither. Generic HTTP, no provider's knowledge. A date is measured against
/// `now`, the device's clock as the adapter passes it.
pub fn retry_after(value: &str, now: DateTime<Utc>) -> Option<Duration> {
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        let secs: u64 = value.parse().ok()?;
        return (secs > 0).then(|| Duration::from_secs(secs));
    }
    let wait = (http_date(value)? - now).to_std().ok()?;
    (!wait.is_zero()).then_some(wait)
}

/// An HTTP date (RFC 9110 §5.6.7): the IMF-fixdate (read as RFC 2822, which
/// also takes a numeric zone), and the obsolete RFC 850 and asctime forms,
/// both in GMT.
fn http_date(value: &str) -> Option<DateTime<Utc>> {
    if let Ok(at) = DateTime::parse_from_rfc2822(value) {
        return Some(at.with_timezone(&Utc));
    }
    ["%A, %d-%b-%y %H:%M:%S GMT", "%a %b %e %H:%M:%S %Y"]
        .iter()
        .find_map(|form| NaiveDateTime::parse_from_str(value, form).ok())
        .map(|at| at.and_utc())
}

/// The wait a provider named during a run of steps, kept by the run
/// (§9.4.5a): a wait named later replaces it only where it ends no sooner, so
/// a shorter one never shortens it. What is left of it goes with the run's
/// outcome. The run passes in how long it has been going (`now`); its clock
/// stays with the adapter. The account gate keeps its waits by the same
/// rule ([`crate::account_gate`]). The busy answer that named the kept wait
/// goes with it, so the gate holds as far as that answer reached (G7); a
/// wait and its answer stay together, so the gate never holds a kind of
/// data longer, or another one at all, than an answer asked. An outcome
/// carries one wait, so the shorter one goes: where the whole account's
/// wait ends after the one a kind of data was asked, the account's is kept,
/// and a success of another kind lifts it (G3) before the dropped wait
/// would have ended; that kind of data then meets its busy answer once
/// itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NamedWait {
    /// When the kept wait ends, measured from the run's start.
    ends: Option<Duration>,
    /// The busy answer that named it.
    answer: Option<crate::Busy>,
}

impl NamedWait {
    /// Keep the wait `asked`, named `now` into the run by the busy answer
    /// `answer`, with that answer, unless the one kept ends later.
    pub fn note(&mut self, asked: Duration, now: Duration, answer: crate::Busy) {
        let ends = now.saturating_add(asked);
        if self.ends.is_none_or(|kept| ends >= kept) {
            self.ends = Some(ends);
            self.answer = Some(answer);
        }
    }

    /// The busy answer that named the kept wait; `None` where none was
    /// named.
    pub fn answer(&self) -> Option<crate::Busy> {
        self.answer
    }

    /// What is left of the kept wait `now` into the run: `None` once it has
    /// passed, or where none was named.
    pub fn left(&self, now: Duration) -> Option<Duration> {
        self.ends
            .map(|ends| ends.saturating_sub(now))
            .filter(|left| !left.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BusyDetail, BusyReach, Error, ErrorClass, WriteLeftover, WriteRefusal};

    const fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    const MAILBOX: crate::Busy = crate::Busy {
        detail: BusyDetail::ServerBusy,
        reach: BusyReach::Account,
    };
    const CALENDARS: crate::Busy = crate::Busy {
        detail: BusyDetail::RateLimit,
        reach: BusyReach::Family,
    };

    #[test]
    fn a_run_keeps_no_wait_until_one_is_named() {
        assert_eq!(NamedWait::default().left(secs(5)), None);
        assert_eq!(NamedWait::default().answer(), None);
    }

    #[test]
    fn a_named_wait_is_left_for_its_rest() {
        let mut wait = NamedWait::default();
        wait.note(secs(60), secs(10), MAILBOX);
        assert_eq!(wait.left(secs(10)), Some(secs(60)));
        assert_eq!(wait.left(secs(40)), Some(secs(30)));
        assert_eq!(wait.left(secs(70)), None);
        assert_eq!(wait.left(secs(90)), None);
    }

    #[test]
    fn a_shorter_wait_never_shortens_a_longer_one() {
        let mut wait = NamedWait::default();
        wait.note(secs(60), secs(0), MAILBOX);
        // Ends at 25 s, before the kept one's 60 s.
        wait.note(secs(5), secs(20), CALENDARS);
        assert_eq!(wait.left(secs(20)), Some(secs(40)));
        // The answer that named the kept wait stays with it.
        assert_eq!(wait.answer(), Some(MAILBOX));
    }

    #[test]
    fn a_wait_ending_later_replaces_the_kept_one() {
        let mut wait = NamedWait::default();
        wait.note(secs(5), secs(0), CALENDARS);
        // Named while the first still runs, and ends later.
        wait.note(secs(30), secs(2), MAILBOX);
        assert_eq!(wait.left(secs(2)), Some(secs(30)));
        assert_eq!(wait.answer(), Some(MAILBOX));
        // A wait named after the kept one passed replaces it too.
        let mut passed = NamedWait::default();
        passed.note(secs(5), secs(0), MAILBOX);
        passed.note(secs(1), secs(10), CALENDARS);
        assert_eq!(passed.left(secs(10)), Some(secs(1)));
        assert_eq!(passed.answer(), Some(CALENDARS));
    }

    #[test]
    fn the_kept_wait_keeps_the_answer_that_named_it() {
        // The calendars' wait named at 10 s ends later than the account's:
        // it is kept with its own answer, never widened to the account,
        // whose success elsewhere would lift it.
        let mut later = NamedWait::default();
        later.note(secs(30), secs(0), MAILBOX);
        later.note(secs(60), secs(10), CALENDARS);
        assert_eq!(later.left(secs(10)), Some(secs(60)));
        assert_eq!(later.answer(), Some(CALENDARS));
        // The account's wait ends sooner than the calendars' one: the
        // calendars' stays, and so does its answer.
        let mut sooner = NamedWait::default();
        sooner.note(secs(60), secs(0), CALENDARS);
        sooner.note(secs(5), secs(10), MAILBOX);
        assert_eq!(sooner.left(secs(10)), Some(secs(50)));
        assert_eq!(sooner.answer(), Some(CALENDARS));
        // The account's wait ending later is kept with its answer; the
        // calendars' goes, so a success of another kind of data, lifting the
        // account's, frees the calendars before their own wait ends.
        let mut wider = NamedWait::default();
        wider.note(secs(60), secs(0), CALENDARS);
        wider.note(secs(90), secs(10), MAILBOX);
        assert_eq!(wider.answer(), Some(MAILBOX));
    }

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn retry_after_reads_seconds_and_http_dates() {
        let now = at("2026-12-19T10:00:00Z");
        assert_eq!(retry_after("120", now), Some(Duration::from_secs(120)));
        assert_eq!(retry_after(" 120 ", now), Some(Duration::from_secs(120)));
        assert_eq!(retry_after("0", now), None);
        assert_eq!(retry_after("-5", now), None);
        assert_eq!(retry_after("1.5", now), None);
        assert_eq!(retry_after("", now), None);
        assert_eq!(retry_after("soon", now), None);
        assert_eq!(
            retry_after("Sat, 19 Dec 2026 10:10:00 GMT", now),
            Some(Duration::from_secs(600))
        );
        assert_eq!(
            retry_after("Sat, 19 Dec 2026 10:00:30 +0000", now),
            Some(Duration::from_secs(30))
        );
        assert_eq!(retry_after("Sat, 19 Dec 2026 09:59:00 GMT", now), None);
        assert_eq!(retry_after("Sat, 19 Dec 2026 10:00:00 GMT", now), None);
        // The obsolete RFC 850 and asctime forms, which a recipient still takes.
        assert_eq!(
            retry_after("Saturday, 19-Dec-26 10:10:00 GMT", now),
            Some(Duration::from_secs(600))
        );
        assert_eq!(
            retry_after("Sat Dec 19 10:00:45 2026", now),
            Some(Duration::from_secs(45))
        );
        assert_eq!(
            retry_after("Sat Dec  5 10:00:00 2026", at("2026-12-05T09:59:00Z")),
            Some(Duration::from_secs(60))
        );
        assert_eq!(retry_after("Saturday, 19-Dec-26 09:00:00 GMT", now), None);
    }

    /// The wait is read from the facts of a busy answer and of a step-wise
    /// outcome only; a text that merely spells one says nothing.
    #[test]
    fn the_wait_is_read_from_busy_answers_and_step_outcomes_only() {
        let wait = Some(Duration::from_secs(600));
        let busy =
            Error::provider_busy_waiting(BusyDetail::TooManyRequests, BusyReach::Account, wait);
        assert_eq!(busy.message(), "provider-busy: http-429 wait=600");
        assert_eq!(busy.provider_wait(), wait);
        assert_eq!(
            Error::deletions_not_kept(crate::PROVIDER_BUSY, true, Some(secs(42))).provider_wait(),
            Some(secs(42))
        );
        assert_eq!(
            Error::created_may_stand(crate::PROVIDER_BUSY, false, Some(secs(30))).provider_wait(),
            Some(secs(30))
        );
        assert_eq!(
            Error::provider_busy_waiting(BusyDetail::RateLimit, BusyReach::Account, wait)
                .after_landed("status")
                .provider_wait(),
            None
        );
        assert_eq!(
            Error::refused(
                ErrorClass::Forbidden,
                WriteRefusal::ServerRefused,
                "wait=30"
            )
            .provider_wait(),
            None
        );
        assert_eq!(
            Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account).provider_wait(),
            None
        );
        for text in [
            "provider-busy: http-429 wait=30",
            "deletions-not-kept: busy wait=30",
            "HTTP 429 wait=30",
        ] {
            assert_eq!(
                Error::Forbidden(text.into()).provider_wait(),
                None,
                "{text}"
            );
            assert_eq!(Error::Network(text.into()).provider_wait(), None, "{text}");
        }
    }

    #[test]
    fn a_wait_never_reaches_a_partly_saved_answer() {
        let busy = Error::provider_busy_waiting(
            BusyDetail::RateLimit,
            BusyReach::Family,
            Some(Duration::from_secs(60)),
        );
        let later = busy.after_landed("assignees");
        assert_eq!(later.message(), "partly-saved: assignees");
        assert!(!later.never_landed());
        assert_eq!(later.provider_wait(), None);
        // The busy cause stays, without its wait.
        let facts = later.facts().unwrap();
        assert_eq!(facts.leftover, Some(WriteLeftover::PartlySaved));
        let cause = facts.cause.as_deref().unwrap();
        assert_eq!(cause.refusal, Some(WriteRefusal::ProviderBusy));
        assert_eq!(cause.wait_ms, None);
    }
}
