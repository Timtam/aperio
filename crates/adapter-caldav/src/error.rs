//! CalDAV-specific errors.
//!
//! The adapter speaks CalDAV's two failure modes (transport / HTTP and
//! XML parsing) and one CalDAV-shaped semantic mode (the response
//! parsed fine but the resource we were after isn't there — no
//! principal URL, no calendar-home-set, …). We surface them as
//! distinct variants so callers can branch on the right hint to show
//! a user: "check the server URL" vs "check the credentials" vs
//! "this server is reachable but doesn't speak CalDAV".

use thiserror::Error;

#[derive(Debug, Clone, Error)]
pub enum CaldavError {
    #[error("network error: {0}")]
    Network(String),

    /// The server was never reached: the connection could not be made, so
    /// nothing of the request was sent (`cal_core::Error::unreached`). Only
    /// for a request that is the write's first ([`Self::after_a_sent_step`]).
    #[error("network error: {0}")]
    Unreached(String),

    /// The server returned an HTTP status we did not expect. Carries
    /// the status code so the UI can distinguish 401 (re-auth) from
    /// 404 (typo in the URL) from 5xx (server problem).
    #[error("unexpected HTTP status {status}: {message}")]
    Http { status: u16, message: String },

    /// We got a response but its body wasn't the CalDAV XML we
    /// needed — usually means the URL points at a generic web server
    /// rather than a CalDAV endpoint.
    #[error("malformed response: {0}")]
    Protocol(String),

    /// The CalDAV chain ran out of breadcrumbs before we could find
    /// what we needed (e.g. the principal URL was missing or the
    /// calendar-home-set returned no entries).
    #[error("discovery failed: {0}")]
    Discovery(String),

    #[error("invalid configuration: {0}")]
    Config(String),

    /// The server, or the adapter on its behalf, turned a write down for a
    /// reason the core names, and nothing was written: a scheduling
    /// precondition (RFC 6638 §3.2.2.1, e.g.
    /// `allowed-attendee-scheduling-object-change`), a change only the
    /// organizer can make, a resource Aperio cannot write safely, a kept UID
    /// the calendar holds already. It reaches the core as these facts, never
    /// as a text to read back (DESIGN-write-operations.md §9.5, stage 2-2c);
    /// `class` is the kind the shells read it as. A 403 on a read or during
    /// discovery stays [`CaldavError::Http`]: there it means the credentials.
    /// Its own text names the refusal as the core renders it, behind
    /// "refused:", as it read before 2-2c.
    #[error("refused: {}", refused_text(.class, .refusal, .detail))]
    Refused {
        class: cal_core::ErrorClass,
        refusal: cal_core::WriteRefusal,
        detail: String,
    },

    /// A request the server turned away for throttling (decision 270): a 429,
    /// which did nothing, and a read's 503 with `Retry-After`. Never a
    /// replayed write's answer, which may be about a first attempt that landed
    /// (`http::WriteAnswer::settled`), nor a write's 503 (P23).
    #[error("the server is busy ({})", .detail.word())]
    Busy {
        detail: cal_core::BusyDetail,
        /// The wait its `Retry-After` named (§9.4.5a): `None` where it named
        /// none Aperio can keep.
        retry_after: Option<std::time::Duration>,
    },

    /// A later request of a write failed after an earlier one landed, and what
    /// that one did could not be taken back (`cal_core::Error::after_landed`):
    /// whatever the later answer says, something stands.
    #[error("partly saved: {step}: {cause}")]
    PartlySaved {
        step: &'static str,
        cause: Box<CaldavError>,
    },
}

/// A refusal's text as the core renders it (`server-refused: <detail>`).
fn refused_text(
    class: &cal_core::ErrorClass,
    refusal: &cal_core::WriteRefusal,
    detail: &str,
) -> String {
    cal_core::WriteError {
        refusal: Some(*refusal),
        ..cal_core::WriteError::new(*class, detail)
    }
    .text()
}

impl CaldavError {
    /// A write turned down as forbidden, for `refusal`: what `detail` names
    /// was refused.
    pub(crate) fn refused(refusal: cal_core::WriteRefusal, detail: impl Into<String>) -> Self {
        CaldavError::Refused {
            class: cal_core::ErrorClass::Forbidden,
            refusal,
            detail: detail.into(),
        }
    }

    /// The failure of a request that followed another of the same write: that
    /// one was sent, so nothing says any more that nothing was.
    pub(crate) fn after_a_sent_step(self) -> Self {
        match self {
            CaldavError::Unreached(message) => CaldavError::Network(message),
            other => other,
        }
    }

    /// This error, met by a read a write waits for. The server did not turn
    /// the change down, which never got there: a 403 is a sign-in failure, as
    /// for every read, and is said as a 401, since a write's own 403 is the
    /// server's refusal (F7, DESIGN-write-operations.md §10). Any other status
    /// a write reads as one is an answer Aperio did not expect.
    pub(crate) fn of_a_read(self) -> Self {
        match self {
            CaldavError::Http {
                status: 403,
                message,
            } => CaldavError::Http {
                status: 401,
                message,
            },
            CaldavError::Http { status, message }
                if cal_core::WriteRefusal::turned_down_by_status(status).is_some() =>
            {
                CaldavError::Protocol(format!("HTTP {status}: {message}"))
            }
            other => other,
        }
    }

    /// This error, met by the request `step` after another of the same write
    /// landed and stands.
    pub(crate) fn after_landed(self, step: &'static str) -> Self {
        CaldavError::PartlySaved {
            step,
            cause: Box::new(self),
        }
    }

    /// How the server turned the request away for throttling, and the wait
    /// it named: `None` for every other error.
    pub(crate) fn busy(&self) -> Option<(cal_core::BusyDetail, Option<std::time::Duration>)> {
        match self {
            CaldavError::Busy {
                detail,
                retry_after,
            } => Some((*detail, *retry_after)),
            _ => None,
        }
    }
}

impl From<ical_mapping::IcalError> for CaldavError {
    fn from(err: ical_mapping::IcalError) -> Self {
        match err {
            ical_mapping::IcalError::Protocol(message) => CaldavError::Protocol(message),
        }
    }
}

impl From<reqwest::Error> for CaldavError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_connect() {
            CaldavError::Unreached(err.to_string())
        } else {
            CaldavError::Network(err.to_string())
        }
    }
}

impl From<url::ParseError> for CaldavError {
    fn from(err: url::ParseError) -> Self {
        CaldavError::Config(err.to_string())
    }
}

pub type CaldavResult<T> = std::result::Result<T, CaldavError>;
