//! Why a write was refused, in a word both surfaces can translate.
//!
//! A refusal is a fact of the error that says it ([`crate::WriteError`]'s
//! `refusal`, stage 2-2c): an adapter builds it as data
//! ([`crate::Error::refused`]) and the core reads it there
//! ([`crate::Error::refusal`]). A sentence written in the adapter would reach
//! a blind user in English, whatever language the app runs in, so the refusal
//! crosses to the shells as a fact of the error's object
//! ([`crate::Error::shell_message`], stage 2-3d), which they read through
//! [`crate::shell_error`], and the surfaces look the sentence up in their own
//! locale files. Its token starts only the log text the core writes
//! ([`crate::WriteError::text`]):
//!
//! ```text
//! reply-only-invitation: title
//! server-refused: need-privileges
//! identity-unknown
//! ```
//!
//! The refusal is the rule; its detail is a field name
//! ([`crate::event_diff::EventField::token`]) or whatever the server named, and
//! a surface that does not know the detail still has a sentence for the
//! refusal.

use serde::{Deserialize, Serialize};

/// The reason a write did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum WriteRefusal {
    /// The provider takes only the attendee's own changes to a meeting someone
    /// else organizes (RFC 6638 §3.2.2.1, decision 77a). The detail names the
    /// field that was changed, or the precondition the server named.
    ReplyOnlyInvitation,
    /// The server said no for a reason of its own; the detail is its
    /// `DAV:error` condition.
    ServerRefused,
    /// The account's own addresses on this server could not be read, so
    /// nothing can be decided about a meeting and nothing was written.
    IdentityUnknown,
    /// One occurrence could not be kept inside its series as an exception, so
    /// nothing was written (decision 79b). The detail is a machine token for
    /// the log — `no-master`, `not-recurring`, `already-skipped`,
    /// `ambiguous-local-time`, … — because to the user every one of them means
    /// the same thing: this occurrence could not be saved on its own. Carving
    /// it out instead is never done behind their back (decision 92).
    OccurrenceNotWritable,
    /// Aperio did not write, because the event could not be written without
    /// risking what else its resource holds: the resource cannot be read
    /// block by block, it holds no such event, or its components name
    /// different organizers. The detail is a machine token for the log, as
    /// for [`Self::OccurrenceNotWritable`].
    UnsafeToWrite,
    /// The operating system has not granted the device's own calendars or
    /// reminders ([`crate::Error::AccessNotGranted`]). Reads carry it too: it
    /// is the same sentence whichever way the account was touched. The
    /// detail names the store and its state for the log.
    AccessNotGranted,
    /// An all-day appointment's day could not be changed, because the provider
    /// stores it in a time zone Aperio cannot read, so its midnights are
    /// unknown (decision 237); or a timed series could not be cut, because the
    /// day it ends on is counted on that zone (decision 256). Its title and
    /// the rest still save. The detail is a machine token for the log:
    /// `no-zone` (no zone, or an id with no definition), `no-midnight` (the
    /// zone has no midnight that day), `no-wall` (the zone cannot place the
    /// series' time of day).
    DayZoneUnreadable,
    /// The provider's current copy of the item could not be read, and the
    /// write needs it, so nothing was sent: a retry may well work. The detail
    /// is the read's own error, for the log.
    CopyUnreadable,
    /// The write would make the provider drop occurrences of a series the user
    /// changed on their own — and deleted ones the adapter cannot delete again
    /// afterwards —, and the user has not agreed ([`crate::Event`]'s
    /// `accepts_exception_loss`), so nothing was sent (decisions 245-253).
    /// Exchange drops them whenever a series' start and end, the clock of its
    /// zone or its pattern are written again. What the update rewrites, and
    /// how many changed and how many deleted occurrences would be lost, is
    /// the error's `loss` ([`SeriesLoss`], built with
    /// [`crate::Error::exceptions_would_be_lost`]); the surfaces ask with it
    /// and send the write again with the consent.
    ExceptionsWouldBeLost,
    /// A new series was written, its deleted and changed occurrences could not
    /// all be written into it one by one, and it was deleted itself, so nothing
    /// stands and the old series is as it was (decisions 202, 203). Unlike the
    /// other refusals something was written for a moment: the provider deleted
    /// the series like any other, and where the error says so
    /// ([`crate::WriteError`]'s `invited`, shown as
    /// [`crate::step_write::INVITED`]) its invitees may have heard of it and
    /// got its cancellation too (212). Its reason (`why`) is a machine token
    /// — `no-occurrence` (no occurrence found where the provider's rule makes
    /// one, or none made where a changed one is to stand), `foreign-deletion`,
    /// `unreadable`,
    /// `control` and `after-control` (the series read before and after),
    /// [`crate::step_write::OUT_OF_TIME`], [`crate::step_write::PROVIDER_BUSY`]
    /// (the provider kept asking it to wait, decision 276),
    /// [`crate::step_write::INVITATION`], `network`, `http-<status>` or a code
    /// of the provider's own, `<provider>-<code>`. `time`, `busy` and
    /// `invitation` choose what the surfaces say (too slow; busy, try again
    /// later; inviting failed); the others are for the log. A wait the
    /// provider named and that has not passed is carried with it (`wait_ms`,
    /// shown as `wait=<seconds>`, [`crate::provider_wait`]).
    DeletionsNotKept,
    /// The provider turned the request away because it is throttling, and the
    /// request wrote nothing (decision 270): try again later. Reads carry it
    /// too, as for [`Self::AccessNotGranted`]. The detail is a
    /// [`BusyDetail`] word for the log: never a status or a word an older
    /// host's text heuristic takes for a sign-in failure. Where the provider
    /// named how long to wait, the wait is carried with it (`wait_ms`, shown
    /// as `wait=<seconds>` behind the word, [`crate::provider_wait`]); no
    /// surface says it (278); it travels with the refusal, for the account's gate to honour
    /// from stage 1b-1b on (DESIGN-write-operations.md §9.4.5a). A
    /// throttle after a request of the same save had landed is no refusal but
    /// [`crate::WriteLeftover::PartlySaved`] (277).
    ProviderBusy,
    /// The calendar already holds an appointment with the iCalendar UID the
    /// create asked to keep ([`crate::NewEvent`]'s `uid_to_keep`, a file
    /// import), so nothing was written: it is the same appointment. The
    /// surfaces mark such an appointment before anyone imports it; this is
    /// the server saying so where they could not see it. The detail is the
    /// UID, or what the server named.
    UidTaken,
    /// The series' time zone is one the calendar cannot store, so nothing was
    /// written (decision 98a): writing it without one would leave the series
    /// on UTC, where it slides by the zone's daylight saving. Exchange cannot
    /// store a zone CLDR names no Windows id for, or names one that runs
    /// another clock, and one server may not know an id at all. The zone's
    /// canonical tzdata name is the error's `zone`, which the surfaces read
    /// out as its city; the detail is a machine word for the log:
    /// `no-windows-zone`, `other-clock`, `not-on-server` (built with
    /// [`crate::Error::series_zone_not_storable`]).
    SeriesZoneNotStorable,
    /// The section (a kanban column) already holds as many tasks as the
    /// provider allows there, so the task was not filed in it; this request
    /// wrote nothing. The detail is a word for the log, `<provider>-<code>`
    /// (Vikunja's bucket limit, `vikunja-10004`).
    SectionFull,
    /// The calendar keeps no repeating appointments, and the write asked for
    /// one, so nothing was written (decision 138): saved without its rule it
    /// would be one appointment, and a move or a cut series would then delete
    /// the occurrences it stands for. The phone's own calendars, whose bridge
    /// has no rule. The detail is a word for the log, `<store>-no-rule`.
    SeriesNotStorable,
    /// The calendar has no pattern for this repeat rule, so nothing was
    /// written: Exchange and Microsoft 365 keep one of six patterns, and a
    /// rule written as the nearest one repeats on other days than asked for
    /// ("the fifth Sunday" as the last one). Or the list has no field for what
    /// the repeat of a task asks for: the iPhone's reminders count from no
    /// check-off. The detail is the part of the rule that has none, for the log
    /// (`BYDAY=5SU`).
    RuleNotStorable,
    /// The list keeps a repeat only beside a day, and the task has none, so nothing
    /// was written: the iPhone's reminders. The detail is a word for the log.
    RepeatNeedsDay,
    /// An earlier change of the item has not arrived at its provider yet, and this
    /// save cannot wait behind it, so it was not sent: it was made over what has not
    /// arrived (`DESIGN-write-operations.md` §9.4.10). Aperio's own word, no
    /// provider's. The detail says where the earlier one stands, for the log.
    EarlierChangeWaits,
    /// Below the original of a moved task stands a subtask that did not go along, and
    /// many a provider deletes that with it: Aperio does not do so by itself. Its own
    /// word, no provider's. The detail is a word for the log.
    SubtasksBelow,
    /// The service of a meeting cannot plan it as often as its event repeats: it would
    /// take the nearest rule it knows, and hold the meeting on other days. The detail is
    /// the rule, or the part of it the service has none for, for the log.
    MeetingRuleNotStorable,
    /// One occurrence was to go onto or past the one before or after it in its series, or
    /// into its time, and the provider keeps none there, so nothing was written: Exchange.
    /// Whoever is there is asked whether it is to leave its series instead
    /// ([`crate::failure_words::ask_leave`]). The detail is the provider's word, for the log.
    OccurrenceCrossesNeighbour,
}

/// What a provider answered when it turned a request away for throttling, as
/// the detail of [`WriteRefusal::ProviderBusy`]: a closed set of neutral
/// words, so that none of them, on any host, reads as a sign-in failure.
/// Named on the wire ([`crate::Busy`]) by the word its text shows
/// ([`Self::word`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum BusyDetail {
    /// HTTP 429, too many requests.
    #[serde(rename = "http-429")]
    TooManyRequests,
    /// HTTP 503 with a wait to keep: a provider that throttles that way.
    #[serde(rename = "http-503")]
    Unavailable,
    /// The provider's own answer that a rate limit was reached.
    #[serde(rename = "rate-limit")]
    RateLimit,
    /// The provider's own answer that this user's rate limit was reached.
    #[serde(rename = "user-rate-limit")]
    UserRateLimit,
    /// The provider's own answer that its server is busy.
    #[serde(rename = "server-busy")]
    ServerBusy,
    /// A quota is used up, and the provider names when it is filled again (E5). One that does
    /// not refuses the write.
    #[serde(rename = "quota-used-up")]
    QuotaUsedUp,
}

impl BusyDetail {
    /// Every detail, for the tests that keep them neutral.
    pub const ALL: [Self; 6] = [
        Self::TooManyRequests,
        Self::Unavailable,
        Self::RateLimit,
        Self::UserRateLimit,
        Self::ServerBusy,
        Self::QuotaUsedUp,
    ];

    /// The word the detail is written as.
    pub const fn word(self) -> &'static str {
        match self {
            Self::TooManyRequests => "http-429",
            Self::Unavailable => "http-503",
            Self::RateLimit => "rate-limit",
            Self::UserRateLimit => "user-rate-limit",
            Self::ServerBusy => "server-busy",
            Self::QuotaUsedUp => "quota-used-up",
        }
    }
}

/// What an update writes again that makes a provider drop a series' changed
/// and deleted occurrences (decisions 243-253): its start and end — a move, a
/// new length, all-day on or off —, only the clock its zone names (245), or
/// its pattern: its frequency, the days, the interval it repeats on (the
/// days and the interval measured in live round 6). Its range, how many times
/// or until when it runs, keeps them, also where it cuts occurrences off (the
/// zone-first live test, M5; round 8, U1-U3; round 9, V1, V2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SeriesRewrite {
    /// Start and end: a move, a new length, all-day on or off.
    Slot,
    /// Only the zone: the start's, whose clock is another than the stored
    /// one (a series repeats on it), or the end's where the provider stores
    /// the end in a form whose change was never measured.
    Zone,
    /// The pattern: its frequency, the days, the interval it repeats on.
    Pattern,
}

impl SeriesRewrite {
    /// Its name on the wire, and the first word of a loss in the log text.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Slot => "slot",
            Self::Zone => "zone",
            Self::Pattern => "pattern",
        }
    }
}

/// What an update that writes a series again would lose
/// ([`WriteRefusal::ExceptionsWouldBeLost`], decision 252): what it rewrites,
/// and how many occurrences changed on their own and how many deleted ones it
/// would lose — a changed one takes the series' details again, a deleted one
/// comes back. A fact of the refusal's error (`WriteError`'s `loss`, stage
/// 2-3f), which the question before it is asked with ([`crate::failure_words`]); the
/// log text writes it as `slot:2:1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SeriesLoss {
    pub rewrite: SeriesRewrite,
    /// Occurrences changed on their own: they take the series' details again.
    pub changed: u32,
    /// Deleted occurrences the adapter cannot delete again: they come back.
    pub deleted: u32,
}

impl SeriesLoss {
    /// `rewrite`, losing `changed` changed and `deleted` deleted occurrences;
    /// a count past what a `u32` holds keeps the most it holds.
    pub fn new(rewrite: SeriesRewrite, changed: usize, deleted: usize) -> Self {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Self {
            rewrite,
            changed: count(changed),
            deleted: count(deleted),
        }
    }
}

/// The loss as the log text writes it: the rewrite's token and both counts,
/// `slot:2:1`.
impl std::fmt::Display for SeriesLoss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}:{}",
            self.rewrite.token(),
            self.changed,
            self.deleted
        )
    }
}

impl WriteRefusal {
    /// Every refusal.
    pub const ALL: [Self; 21] = [
        Self::ReplyOnlyInvitation,
        Self::ServerRefused,
        Self::IdentityUnknown,
        Self::OccurrenceNotWritable,
        Self::UnsafeToWrite,
        Self::AccessNotGranted,
        Self::DayZoneUnreadable,
        Self::CopyUnreadable,
        Self::ExceptionsWouldBeLost,
        Self::DeletionsNotKept,
        Self::ProviderBusy,
        Self::UidTaken,
        Self::SeriesZoneNotStorable,
        Self::SectionFull,
        Self::SeriesNotStorable,
        Self::RuleNotStorable,
        Self::RepeatNeedsDay,
        Self::EarlierChangeWaits,
        Self::SubtasksBelow,
        Self::MeetingRuleNotStorable,
        Self::OccurrenceCrossesNeighbour,
    ];

    /// The token that starts the message.
    pub const fn token(self) -> &'static str {
        match self {
            Self::ReplyOnlyInvitation => "reply-only-invitation",
            Self::ServerRefused => "server-refused",
            Self::IdentityUnknown => "identity-unknown",
            Self::OccurrenceNotWritable => "occurrence-not-writable",
            Self::UnsafeToWrite => "unsafe-to-write",
            Self::AccessNotGranted => "access-not-granted",
            Self::DayZoneUnreadable => "day-zone-unreadable",
            Self::CopyUnreadable => "copy-unreadable",
            Self::ExceptionsWouldBeLost => "exceptions-would-be-lost",
            Self::DeletionsNotKept => "deletions-not-kept",
            Self::ProviderBusy => "provider-busy",
            Self::UidTaken => "uid-taken",
            Self::SeriesZoneNotStorable => "series-zone-not-storable",
            Self::SectionFull => "section-full",
            Self::SeriesNotStorable => "series-not-storable",
            Self::RuleNotStorable => "rule-not-storable",
            Self::RepeatNeedsDay => "repeat-needs-day",
            Self::EarlierChangeWaits => "earlier-change-waits",
            Self::SubtasksBelow => "subtasks-below",
            Self::MeetingRuleNotStorable => "meeting-rule-not-storable",
            Self::OccurrenceCrossesNeighbour => "occurrence-crosses-neighbour",
        }
    }

    /// Whether a server that answered a write with this HTTP status turned the
    /// write down whole: it read the request and wrote nothing (bad request,
    /// not allowed, too large, wrong media type, unprocessable, too many
    /// requests, no storage). The statuses the adapters already name — 401,
    /// 404, 409, 412 — carry their own error; a 5xx may come after a part was
    /// written and says nothing either way.
    ///
    /// Where a write is refused this way, an adapter reports the refusal
    /// [`Self::turned_down_by_status`] names — a busy provider for 429,
    /// [`Self::ServerRefused`] for the rest ([`crate::Error::turned_down`]) —
    /// rather than a protocol error, so that a caller deciding whether the
    /// write may have landed (splitting a series undoes its new part only when
    /// the cut certainly did not, decision 144) is told the truth.
    pub const fn refused_status(status: u16) -> bool {
        Self::turned_down_by_status(status).is_some()
    }

    /// The refusal a write turned down whole with this HTTP status names: a
    /// busy provider for 429 (decision 270), the server's own refusal for the
    /// other statuses [`Self::refused_status`] knows, `None` otherwise. The one
    /// place that says which comes first, for every adapter.
    ///
    /// A 403 on a write is the server's refusal, not a sign-in that failed: it
    /// knows the account and does not let it change this, and signing in again
    /// changes nothing (F7, DESIGN-write-operations.md §10). A read answered
    /// 403 stays a sign-in failure, in the adapters' own mapping.
    pub const fn turned_down_by_status(status: u16) -> Option<Self> {
        match status {
            429 => Some(Self::ProviderBusy),
            400 | 403 | 413 | 415 | 422 | 507 => Some(Self::ServerRefused),
            _ => None,
        }
    }
}

/// The reason an error answer gives, trimmed and at most 160 characters, for
/// the sentence that says the server refused: "HTTP 400" alone tells the user
/// nothing they can act on. Read from the envelopes the providers use — an
/// `error` object with a `message` or an `error` text, or a `message` or
/// `detail` (RFC 9457) of the answer itself —, else the first line of a plain
/// answer. Markup, a proxy's page or a CalDAV body, says nothing to read out.
///
/// An adapter's error may keep only the first characters of the answer, so a
/// longer envelope arrives cut and is no JSON any more. The first `"message"`
/// string is then read as far as it goes: it is the error's own, before the
/// details and the request ids that make an envelope long. Without one, the
/// text under `"error"` or `"detail"` is.
fn reason_in(body: &str) -> Option<String> {
    let reason = match serde_json::from_str::<serde_json::Value>(body) {
        Ok(value) => {
            let error = value.get("error");
            error
                .and_then(|error| error.get("message"))
                .or(error.filter(|error| error.is_string()))
                .or_else(|| value.get("message"))
                .or_else(|| value.get("detail"))?
                .as_str()?
                .to_string()
        }
        Err(_) if !body.trim_start().starts_with(['{', '[']) => {
            let line = body.trim_start().lines().next()?;
            (!line.starts_with('<')).then(|| line.to_string())?
        }
        Err(_) => ["\"message\"", "\"error\"", "\"detail\""]
            .into_iter()
            .find_map(|key| cut_string(&body[body.find(key)? + key.len()..]))?,
    };
    // One line: the sentence goes on after it.
    let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    (!reason.is_empty()).then(|| reason.chars().take(160).collect())
}

/// The string `rest` holds after a member's name, as far as a cut answer goes;
/// `None` where its value is no string. An escape the cut went through is left
/// out.
fn cut_string(rest: &str) -> Option<String> {
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut escaped = false;
    let end = rest.find(|c| {
        let ends = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        ends
    });
    let mut text = &rest[..end.unwrap_or(rest.len())];
    loop {
        if let Ok(read) = serde_json::from_str::<String>(&format!("\"{text}\"")) {
            return Some(read);
        }
        text = &text[..text.rfind('\\')?];
    }
}

/// What the surfaces say of a write turned down with `status`: the status, and
/// the reason the `answer` gives where it gives one ([`reason_in`]).
pub(crate) fn turned_down_words(status: u16, answer: &str) -> String {
    match reason_in(answer) {
        Some(reason) => format!("HTTP {status}: {reason}"),
        None => format!("HTTP {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BusyReach, Error, ErrorClass};

    #[test]
    fn a_busy_refusal_is_said_by_its_facts() {
        let busy = Error::provider_busy(BusyDetail::RateLimit, BusyReach::Account);
        assert_eq!(busy.message(), "provider-busy: rate-limit");
        assert_eq!(busy.refusal(), Some(WriteRefusal::ProviderBusy));
        assert!(busy.is_provider_busy());
        assert_eq!(
            serde_json::to_value(WriteRefusal::ProviderBusy).unwrap(),
            serde_json::json!("provider-busy")
        );
    }

    #[test]
    fn a_status_turned_down_whole_names_busy_first() {
        assert_eq!(
            WriteRefusal::turned_down_by_status(429),
            Some(WriteRefusal::ProviderBusy)
        );
        for status in [400, 403, 413, 415, 422, 507] {
            assert_eq!(
                WriteRefusal::turned_down_by_status(status),
                Some(WriteRefusal::ServerRefused),
                "{status}"
            );
        }
        for status in [200, 401, 404, 409, 412, 500, 502, 503] {
            assert_eq!(
                WriteRefusal::turned_down_by_status(status),
                None,
                "{status}"
            );
        }
        // The statuses turned down whole, exactly.
        let refused: Vec<u16> = (0..1000u16)
            .filter(|&status| WriteRefusal::refused_status(status))
            .collect();
        assert_eq!(refused, [400, 403, 413, 415, 422, 429, 507]);
    }

    /// The one mapping of a write's refused status every adapter uses: the
    /// status, and the reason a JSON answer gives. A busy answer and any
    /// status that turned nothing down keep the adapter's own error.
    #[test]
    fn a_write_turned_down_is_the_servers_refusal_with_its_reason() {
        let said = |status, answer| {
            let err = Error::turned_down(status, answer).expect("a refusal");
            assert_eq!(err.class(), ErrorClass::Forbidden, "{err:?}");
            assert_eq!(err.refusal(), Some(WriteRefusal::ServerRefused), "{err:?}");
            assert!(err.never_landed(), "{err:?}");
            err.message().to_string()
        };
        assert_eq!(said(403, ""), "server-refused: HTTP 403");
        assert_eq!(said(400, "<html>no</html>"), "server-refused: HTTP 400");
        // Google and Graph; a cut answer is read as far as it goes.
        for body in [
            r#"{"error":{"code":403,"message":"You need writer access."}}"#,
            r#"{"error": {"code": 403, "message" : "You need writer access.", "errors": [{"mess"#,
        ] {
            assert_eq!(
                said(403, body),
                "server-refused: HTTP 403: You need writer access."
            );
        }
        // Vikunja's envelope, its v2 problem, Todoist's.
        for body in [
            r#"{"code":4001,"message":"no"}"#,
            r#"{"title":"Forbidden","status":403,"detail":"no"}"#,
            r#"{"error":"no","error_code":32,"http_code":403}"#,
        ] {
            assert_eq!(said(403, body), "server-refused: HTTP 403: no");
        }
        assert_eq!(said(422, r#"{"message":" "}"#), "server-refused: HTTP 422");
        for status in [401, 404, 409, 412, 429, 500, 503] {
            assert!(Error::turned_down(status, "").is_none(), "{status}");
        }
    }

    /// An error keeps only the first 300 characters of an answer, so a
    /// realistic envelope of Google's or Graph's arrives cut: its reason is
    /// still read, itself cut where the answer is.
    #[test]
    fn the_reason_is_read_from_a_cut_answer() {
        let long = "The recurrence rule does not generate an occurrence on the start date \
                    of the event, so the event cannot be saved as it is.";
        let body = format!(
            r#"{{"error":{{"code":400,"message":"{long}","errors":[{{"domain":"global","reason":"invalid","message":"{long}"}}],"innerError":{{"date":"2026-09-26T10:00:00","request-id":"0f6c1d2e-9a8b-4c3d-8e7f-6a5b4c3d2e1f"}}}}}}"#
        );
        let cut: String = body.chars().take(300).collect();
        assert!(serde_json::from_str::<serde_json::Value>(&cut).is_err());
        assert_eq!(reason_in(&cut).as_deref(), Some(long));
        let cut_early: String = body.chars().take(60).collect();
        assert!(reason_in(&cut_early).is_some_and(|r| long.starts_with(&r)));
    }

    #[test]
    fn a_servers_reason_is_cut_at_160_characters_and_unescaped() {
        let long = "ä".repeat(200);
        assert_eq!(
            reason_in(&format!(r#"{{"message":"{long}"}}"#)).unwrap(),
            "ä".repeat(160)
        );
        // Cut before the closing quote, with an escaped quote inside.
        assert_eq!(
            reason_in(r#"{"error":{"message":"say \"no\" to"#).unwrap(),
            r#"say "no" to"#
        );
        // Escapes are read in a cut answer too, one the cut went through is
        // left out, and Todoist's reason stands under "error".
        for (cut, reason) in [
            (r#"{"message":"don\u0027t\nmove","ext"#, "don't move"),
            (r#"{"message":"don\u0027t\u00"#, "don't"),
            (r#"{"message":"a path C:\\"#, r"a path C:\"),
            (
                r#"{"error":"Invalid argument","error_ext"#,
                "Invalid argument",
            ),
            (r#"{"status":403,"detail":"no rights","ext"#, "no rights"),
        ] {
            assert_eq!(reason_in(cut).as_deref(), Some(reason), "{cut}");
        }
        // An envelope without a reason, whole and cut, and markup say none; a
        // plain answer says its first line.
        for silent in [
            r#"{"error":{}}"#,
            r#"{"error":{"co"#,
            "\n<?xml version='1.0'?>",
            " ",
        ] {
            assert_eq!(reason_in(silent), None, "{silent:?}");
        }
        assert_eq!(reason_in(" not yours \nat all").unwrap(), "not yours");
    }

    /// The name a busy word goes under on the wire is the word its text
    /// shows, so a log and an error object say the same.
    #[test]
    fn a_busy_word_is_named_on_the_wire_as_its_text_shows_it() {
        for detail in BusyDetail::ALL {
            assert_eq!(
                serde_json::to_value(detail).unwrap(),
                serde_json::json!(detail.word())
            );
            let back: BusyDetail =
                serde_json::from_value(serde_json::json!(detail.word())).unwrap();
            assert_eq!(back, detail);
        }
    }

    #[test]
    fn a_busy_detail_never_looks_like_a_sign_in_failure() {
        // The heuristic the refresh surfaces read a login problem by.
        for detail in BusyDetail::ALL {
            // As a row stores it: without the wait, whose 401 seconds are
            // no status.
            for wait in [None, Some(std::time::Duration::from_secs(401))] {
                let msg = Error::provider_busy_waiting(detail, BusyReach::Account, wait)
                    .text_without_wait();
                assert!(!crate::is_auth_shaped(&msg), "{msg}");
            }
        }
    }

    #[test]
    fn the_access_refusal_is_said_by_its_kind() {
        let os = Error::AccessNotGranted("calendars: Denied".into());
        assert_eq!(
            os.to_write_error().text(),
            "access-not-granted: calendars: Denied"
        );
        assert_eq!(os.refusal(), Some(WriteRefusal::AccessNotGranted));
    }

    #[test]
    fn a_refusal_is_said_by_its_facts_and_shown_by_its_token() {
        let reply = Error::refused(
            ErrorClass::Forbidden,
            WriteRefusal::ReplyOnlyInvitation,
            "title",
        );
        assert_eq!(reply.message(), "reply-only-invitation: title");
        assert_eq!(reply.refusal(), Some(WriteRefusal::ReplyOnlyInvitation));
        let identity = Error::refused(ErrorClass::Network, WriteRefusal::IdentityUnknown, "");
        assert_eq!(identity.message(), "identity-unknown");
        assert!(identity.never_landed());
        // A text that merely spells a token says no refusal.
        let text = Error::Forbidden("server-refused: need-privileges".into());
        assert_eq!(text.refusal(), None);
    }

    #[test]
    fn every_refusal_is_listed_once_and_named_on_the_wire_by_its_token() {
        let mut tokens: Vec<_> = WriteRefusal::ALL.iter().map(|r| r.token()).collect();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), WriteRefusal::ALL.len());
        for refusal in WriteRefusal::ALL {
            // The token is the serialized name the surfaces look up.
            assert_eq!(
                serde_json::to_value(refusal).unwrap(),
                serde_json::json!(refusal.token()),
            );
        }
    }

    /// Every variant serde knows for `T`, from its answer to a name it does
    /// not know ("expected one of `a`, `b`"): the derive lists them all.
    fn serde_names<T: serde::de::DeserializeOwned + std::fmt::Debug>() -> Vec<String> {
        let err = serde_json::from_str::<T>("\"-\"").unwrap_err().to_string();
        let (_, expected) = err
            .split_once("expected")
            .unwrap_or_else(|| panic!("{err}"));
        let mut names: Vec<String> = expected
            .split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        assert!(!names.is_empty(), "{err}");
        names.sort_unstable();
        names
    }

    /// The names a hand-kept list says on the wire, sorted.
    fn listed<T: Serialize>(all: &[T]) -> Vec<String> {
        let mut names: Vec<String> = all
            .iter()
            .map(|value| {
                serde_json::to_value(value)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        names.sort_unstable();
        names
    }

    /// The `ALL` lists are kept by hand, and the guard against marker text
    /// and the renderer's frozen table read them: a variant missing there
    /// fails here, since serde's derive names every one.
    #[test]
    fn every_list_names_each_variant_once() {
        assert_eq!(listed(&WriteRefusal::ALL), serde_names::<WriteRefusal>());
        assert_eq!(listed(&BusyDetail::ALL), serde_names::<BusyDetail>());
        assert_eq!(
            listed(&crate::ReadRefusal::ALL),
            serde_names::<crate::ReadRefusal>()
        );
        assert_eq!(
            listed(&crate::WriteLeftover::ALL),
            serde_names::<crate::WriteLeftover>()
        );
    }

    #[test]
    fn a_refusing_status_is_one_that_wrote_nothing() {
        for status in [400, 403, 413, 415, 422, 429, 507] {
            assert!(WriteRefusal::refused_status(status), "{status}");
        }
        // Named elsewhere (401, 404, 409, 412), or unknown either way.
        for status in [200, 401, 404, 409, 412, 500, 502, 503, 504] {
            assert!(!WriteRefusal::refused_status(status), "{status}");
        }
    }

    /// A loss names the rewrite and both counts: as an object to the
    /// surfaces, and as `slot:2:1` in the log text, as the detail said it until stage 2-3f.
    #[test]
    fn a_series_loss_names_the_rewrite_and_both_counts() {
        for rewrite in [
            SeriesRewrite::Slot,
            SeriesRewrite::Zone,
            SeriesRewrite::Pattern,
        ] {
            let loss = SeriesLoss::new(rewrite, 2, 1);
            assert_eq!(loss.to_string(), format!("{}:2:1", rewrite.token()));
            // The token is the serialized name the surfaces read.
            assert_eq!(
                serde_json::to_value(loss).unwrap(),
                serde_json::json!({"rewrite": rewrite.token(), "changed": 2, "deleted": 1}),
            );
        }
        let loss = SeriesLoss::new(SeriesRewrite::Zone, 1, 0);
        let err = Error::exceptions_would_be_lost(ErrorClass::Forbidden, loss);
        assert_eq!(err.message(), "exceptions-would-be-lost: zone:1:0");
        assert_eq!(err.refusal(), Some(WriteRefusal::ExceptionsWouldBeLost));
        assert_eq!(err.facts().and_then(|facts| facts.loss), Some(loss));
        assert_eq!(err.facts().map(|facts| facts.detail.as_str()), Some(""));
        // A count past what the wire holds keeps the most it holds.
        let many = SeriesLoss::new(SeriesRewrite::Slot, usize::MAX, 0);
        assert_eq!((many.changed, many.deleted), (u32::MAX, 0));
    }

    /// A zone the calendar cannot store is a fact of its own, read out as its
    /// city; its detail is the log's word, behind the zone in the log text,
    /// as the detail said both until stage 2-3f.
    #[test]
    fn a_zone_not_storable_names_the_zone_apart_from_its_word() {
        let err = Error::series_zone_not_storable(
            ErrorClass::Protocol,
            "America/Vancouver",
            "not-on-server",
        );
        assert_eq!(
            err.message(),
            "series-zone-not-storable: America/Vancouver not-on-server"
        );
        assert_eq!(err.code(), "protocol");
        assert_eq!(err.refusal(), Some(WriteRefusal::SeriesZoneNotStorable));
        let facts = err.facts().unwrap();
        assert_eq!(
            (facts.zone.as_deref(), facts.detail.as_str()),
            (Some("America/Vancouver"), "not-on-server")
        );
    }
}
