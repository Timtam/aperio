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

    /// The server, or the adapter on its behalf, refused a write the account
    /// may not make: a scheduling precondition (RFC 6638 §3.2.2.1, e.g.
    /// `allowed-attendee-scheduling-object-change`) or a change only the
    /// organizer can make. Starts with a stable token
    /// (`reply-only-invitation:`, `server-refused:`), followed by the detail,
    /// so a frontend can tell the two refusals apart. The frontends do not
    /// translate it yet and show the message as it is (TODO).
    /// A 403 on a read or during discovery stays [`CaldavError::Http`]:
    /// there it means the credentials.
    #[error("refused: {0}")]
    Forbidden(String),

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
}

impl CaldavError {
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
        CaldavError::Network(err.to_string())
    }
}

impl From<url::ParseError> for CaldavError {
    fn from(err: url::ParseError) -> Self {
        CaldavError::Config(err.to_string())
    }
}

pub type CaldavResult<T> = std::result::Result<T, CaldavError>;
