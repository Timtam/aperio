//! The wait a provider names when it turns a request away for throttling
//! (`DESIGN-write-operations.md` §9.4.5a, Toni 2026-12-17): "if Google says
//! it is full and asks for ten minutes, we wait ten minutes".
//!
//! Until the wait is data of its own (stage 2-2c), it travels in the text
//! an error crosses the plugin boundary with, the `detail` of its error
//! object (plugin ABI 6): one trailing word `wait=<whole seconds>` behind
//! the detail of [`crate::WriteRefusal::ProviderBusy`], of
//! [`crate::WriteRefusal::DeletionsNotKept`] and of
//! [`crate::WriteLeftover::CreatedMayStand`]. It is left out when the provider
//! named none, and never written behind
//! [`crate::WriteLeftover::PartlySaved`], whose detail the surfaces read as
//! the step that failed. An older plugin simply names no wait.
//!
//! This module reads no clock: an adapter passes the time it measured, and
//! the core only carries durations.

use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};

/// The key of the word that names the wait: `wait=600`.
pub const WAIT_KEY: &str = "wait";

/// The word that names `wait`, in whole seconds rounded up, or `None` for a
/// wait that rounds to nothing: then Aperio's own pause applies, as for a
/// provider that named none.
pub fn wait_token(wait: Duration) -> Option<String> {
    let secs = wait
        .as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0));
    (secs > 0).then(|| format!("{WAIT_KEY}={secs}"))
}

/// `detail` with the word that names `wait` behind it, when there is one.
pub fn with_wait(detail: &str, wait: Option<Duration>) -> String {
    let detail = detail.trim();
    match wait.and_then(wait_token) {
        Some(token) if detail.is_empty() => token,
        Some(token) => format!("{detail} {token}"),
        None => detail.to_string(),
    }
}

/// The seconds a word names when it is a wait word, `wait=` and digits only.
fn wait_secs(word: &str) -> Option<Option<u64>> {
    let digits = word.strip_prefix(WAIT_KEY)?.strip_prefix('=')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Too many digits for a number is still a wait word, one that names no
    // wait Aperio can keep.
    Some(digits.parse().ok())
}

/// Whether a word is the wait word of this grammar.
pub fn is_wait_word(word: &str) -> bool {
    wait_secs(word).is_some()
}

/// The wait the last word of a detail names, or `None` when it names none,
/// zero, or more seconds than a number holds.
pub fn named_wait(detail: &str) -> Option<Duration> {
    let secs = wait_secs(detail.split_whitespace().last()?)??;
    (secs > 0).then(|| Duration::from_secs(secs))
}

/// A detail without the wait word at its end: what it said before the wait
/// was added.
pub fn without_wait(detail: &str) -> &str {
    let detail = detail.trim_end();
    match detail.rsplit_once(char::is_whitespace) {
        Some((before, last)) if is_wait_word(last) => before.trim_end(),
        None if is_wait_word(detail) => "",
        _ => detail,
    }
}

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
/// stays with the adapter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NamedWait {
    /// When the kept wait ends, measured from the run's start.
    ends: Option<Duration>,
}

impl NamedWait {
    /// Keep the wait `asked`, named `now` into the run, unless the one kept
    /// ends later.
    pub fn note(&mut self, asked: Duration, now: Duration) {
        let ends = now.saturating_add(asked);
        if self.ends.is_none_or(|kept| ends >= kept) {
            self.ends = Some(ends);
        }
    }

    /// What is left of the kept wait `now` into the run: `None` once it has
    /// passed, or where none was named.
    pub fn left(&self, now: Duration) -> Option<Duration> {
        self.ends
            .map(|ends| ends.saturating_sub(now))
            .filter(|left| !left.is_zero())
    }
}

/// The wait an error's message names: the wait word behind the detail of a
/// busy refusal, of a series whose deletions were not kept, or of a create
/// that may stand. `None` for every other message, `partly-saved` too.
pub fn provider_wait_in(message: &str) -> Option<Duration> {
    use crate::{WriteLeftover, WriteRefusal};
    let detail = match WriteRefusal::parse(message) {
        Some((WriteRefusal::ProviderBusy | WriteRefusal::DeletionsNotKept, detail)) => detail,
        Some(_) => return None,
        None => match WriteLeftover::parse(message) {
            Some((WriteLeftover::CreatedMayStand, detail)) => detail,
            _ => return None,
        },
    };
    named_wait(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BusyDetail, BusyReach, Error, WriteLeftover, WriteRefusal};

    const fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_run_keeps_no_wait_until_one_is_named() {
        assert_eq!(NamedWait::default().left(secs(5)), None);
    }

    #[test]
    fn a_named_wait_is_left_for_its_rest() {
        let mut wait = NamedWait::default();
        wait.note(secs(60), secs(10));
        assert_eq!(wait.left(secs(10)), Some(secs(60)));
        assert_eq!(wait.left(secs(40)), Some(secs(30)));
        assert_eq!(wait.left(secs(70)), None);
        assert_eq!(wait.left(secs(90)), None);
    }

    #[test]
    fn a_shorter_wait_never_shortens_a_longer_one() {
        let mut wait = NamedWait::default();
        wait.note(secs(60), secs(0));
        // Ends at 25 s, before the kept one's 60 s.
        wait.note(secs(5), secs(20));
        assert_eq!(wait.left(secs(20)), Some(secs(40)));
    }

    #[test]
    fn a_wait_ending_later_replaces_the_kept_one() {
        let mut wait = NamedWait::default();
        wait.note(secs(5), secs(0));
        // Named while the first still runs, and ends later.
        wait.note(secs(30), secs(2));
        assert_eq!(wait.left(secs(2)), Some(secs(30)));
        // A wait named after the kept one passed replaces it too.
        let mut passed = NamedWait::default();
        passed.note(secs(5), secs(0));
        passed.note(secs(1), secs(10));
        assert_eq!(passed.left(secs(10)), Some(secs(1)));
    }

    #[test]
    fn a_wait_is_written_in_whole_seconds_rounded_up() {
        assert_eq!(
            wait_token(Duration::from_secs(600)).as_deref(),
            Some("wait=600")
        );
        assert_eq!(
            wait_token(Duration::from_millis(1500)).as_deref(),
            Some("wait=2")
        );
        assert_eq!(
            wait_token(Duration::from_millis(1)).as_deref(),
            Some("wait=1")
        );
        assert_eq!(wait_token(Duration::ZERO), None);
        assert_eq!(
            wait_token(Duration::MAX).as_deref(),
            Some(format!("wait={}", u64::MAX).as_str())
        );
    }

    #[test]
    fn a_detail_takes_the_wait_behind_it() {
        assert_eq!(
            with_wait("http-429", Some(Duration::from_secs(600))),
            "http-429 wait=600"
        );
        assert_eq!(with_wait(" http-429 ", None), "http-429");
        assert_eq!(with_wait("http-429", Some(Duration::ZERO)), "http-429");
        assert_eq!(with_wait("", Some(Duration::from_secs(5))), "wait=5");
    }

    #[test]
    fn only_the_last_word_names_the_wait() {
        assert_eq!(
            named_wait("http-429 wait=600"),
            Some(Duration::from_secs(600))
        );
        assert_eq!(named_wait("wait=42"), Some(Duration::from_secs(42)));
        assert_eq!(
            named_wait("invited busy wait=42 "),
            Some(Duration::from_secs(42))
        );
        assert_eq!(named_wait("http-429"), None);
        assert_eq!(named_wait(""), None);
        assert_eq!(named_wait("wait=600 http-429"), None);
        assert_eq!(named_wait("http-429 wait=0"), None);
        assert_eq!(named_wait("http-429 wait=x"), None);
        assert_eq!(named_wait("http-429 wait=+5"), None);
        assert_eq!(named_wait("http-429 wait=-5"), None);
        assert_eq!(named_wait("http-429 wait="), None);
        assert_eq!(named_wait("http-429 waits=5"), None);
        assert_eq!(named_wait("http-429 wait=99999999999999999999999"), None);
    }

    #[test]
    fn a_detail_reads_as_before_without_its_wait() {
        assert_eq!(without_wait("http-429 wait=600"), "http-429");
        assert_eq!(without_wait("invited busy wait=42"), "invited busy");
        assert_eq!(without_wait("wait=42"), "");
        assert_eq!(without_wait("http-429 wait=0"), "http-429");
        assert_eq!(without_wait("http-429"), "http-429");
        assert_eq!(without_wait("http-429 wait=x"), "http-429 wait=x");
        assert_eq!(without_wait(""), "");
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

    #[test]
    fn the_wait_is_read_from_busy_answers_and_step_outcomes_only() {
        let wait = Some(Duration::from_secs(600));
        let busy =
            Error::provider_busy_waiting(BusyDetail::TooManyRequests, BusyReach::Account, wait);
        assert_eq!(busy.message(), "provider-busy: http-429 wait=600");
        assert_eq!(provider_wait_in(busy.message()), wait);
        assert_eq!(busy.provider_wait(), wait);
        assert_eq!(
            provider_wait_in(&WriteRefusal::DeletionsNotKept.message("invited busy wait=42")),
            Some(Duration::from_secs(42))
        );
        assert_eq!(
            provider_wait_in(&WriteLeftover::CreatedMayStand.message("busy wait=30")),
            Some(Duration::from_secs(30))
        );
        assert_eq!(
            provider_wait_in(&WriteLeftover::PartlySaved.message("status wait=30")),
            None
        );
        assert_eq!(
            provider_wait_in(&WriteRefusal::ServerRefused.message("wait=30")),
            None
        );
        assert_eq!(provider_wait_in("HTTP 429 wait=30"), None);
        assert_eq!(
            Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account).provider_wait(),
            None
        );
    }

    #[test]
    fn a_wait_never_reaches_a_partly_saved_answer() {
        let busy = Error::provider_busy_waiting(
            BusyDetail::RateLimit,
            BusyReach::Family,
            Some(Duration::from_secs(60)),
        );
        let later = busy.after_landed("assignees");
        assert_eq!(
            later.message(),
            WriteLeftover::PartlySaved.message("assignees")
        );
        assert!(!later.never_landed());
        assert_eq!(later.provider_wait(), None);
    }
}
