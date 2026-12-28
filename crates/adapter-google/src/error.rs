//! Errors that bubble out of the Google adapter.
//!
//! Same pattern as the other adapters: a crate-local error enum with
//! a `From<reqwest::Error>` impl, mapped to `cal_core::Error` at the
//! trait boundary so the rest of Aperio doesn't have to learn
//! Google-specific failure modes.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum GoogleError {
    #[error("network error: {0}")]
    Network(String),

    /// A request that was not carried out: no connection could be made, so
    /// nothing reached Google, unlike [`GoogleError::Network`], where an
    /// answer was lost and the request may have been carried out. Also a
    /// request Google answered 401 whose sign-in could not be renewed for any
    /// reason but a refusal or a throttled token endpoint, or whose retry
    /// could not connect: it was sent, but not carried out.
    /// The core's `Error::unreached`.
    #[error("network error: {0}")]
    Unreached(String),

    /// A request that could not be built: it never left either, which a
    /// step run reads as nothing sent, but it would fail the same way again,
    /// so the core reads it as a plain network error, never as unreached
    /// (DESIGN-write-operations.md §4.3). Its words are
    /// [`Self::Unreached`]'s, as they were before the two were told apart.
    #[error("network error: {0}")]
    NotBuilt(String),

    /// Unexpected HTTP status from a Google API call. Carries the
    /// status code so the trait-impl mapping can route 401 to
    /// re-authentication and 404 to "calendar gone".
    #[error("Google API returned HTTP {status}: {message}")]
    Http { status: u16, message: String },

    /// Google turned the request away for throttling and did nothing: 429,
    /// or 403 for a rate limit (decision 270). `retry_after` is what it asked
    /// to wait, where it said; `reach` how far the throttle goes (G7): only
    /// the kind of data of the call for an API, this account for the token
    /// endpoint.
    #[error("google is busy ({}){}", detail.word(), wait_note(retry_after))]
    Busy {
        detail: cal_core::BusyDetail,
        retry_after: Option<std::time::Duration>,
        reach: cal_core::BusyReach,
    },

    /// Google turned the request away because a usage limit is used up for a
    /// while — 403 `quotaExceeded`, `dailyLimitExceeded`,
    /// `calendarUsageLimitsExceeded` (decision 275): no sign-in helps, and
    /// waiting seconds does not either. One whose answer says when it is filled again is
    /// [`Self::Busy`] until then (E5).
    #[error("google usage limit reached ({reason})")]
    UsageLimit { reason: String },

    /// JSON we didn't expect — usually means Google changed the
    /// response shape or returned an error envelope we don't recognise.
    #[error("malformed response: {0}")]
    Protocol(String),

    /// Google, or the adapter on its behalf, turned a write down for a
    /// reason the core names, and nothing was written: a kept UID the
    /// calendar holds already. It reaches the core as these facts, never as
    /// a text to read back (DESIGN-write-operations.md §9.5, stage 2-2c);
    /// `class` is the kind the shells read it as.
    #[error("refused ({}): {detail}", .refusal.token())]
    Refused {
        class: cal_core::ErrorClass,
        refusal: cal_core::WriteRefusal,
        detail: String,
    },

    /// OAuth flow failed at the consent screen (user clicked deny,
    /// closed the tab, etc.). The string is the `error` query
    /// parameter Google sent back, verbatim.
    #[error("authorisation denied: {0}")]
    AuthDenied(String),

    /// The auth flow timed out — typically 5 min — without a redirect
    /// hitting the localhost listener. User probably abandoned the
    /// browser tab.
    #[error("authorisation timed out")]
    AuthTimeout,

    /// CSRF protection check failed. The `state` parameter Google
    /// echoed back didn't match what we'd sent in the auth request.
    /// Either a CSRF attack or a duplicate / cached redirect.
    #[error("CSRF state mismatch in redirect")]
    Csrf,

    /// Local OS error while binding the redirect listener or opening
    /// the browser.
    #[error("local OS error: {0}")]
    Io(String),

    /// Anything related to the local config that's structurally
    /// invalid — empty client_id, malformed URL, etc.
    #[error("invalid configuration: {0}")]
    Config(String),

    /// A new series was created, its deleted and changed occurrences could not
    /// all be written (decisions 202, 203), and it was deleted again (`undone`) or
    /// could not be (`!undone`, it may stand). `why` is the step's reason,
    /// `invited` whether invitations may have gone out, `wait` what is left
    /// of the wait Google named that ends last, if any, and `answer` the
    /// busy answer that named it, so the account gate holds as far as it
    /// reached. Mapped to a refusal or a leftover, never to an error a
    /// caller reads as "never landed" when something may stand.
    #[error("the new series did not take its deleted or changed occurrences ({why})")]
    NotKept {
        undone: bool,
        why: String,
        invited: bool,
        wait: Option<std::time::Duration>,
        answer: Option<cal_core::Busy>,
    },

    /// A new series stands as far as its steps got, for the same creation to
    /// bring to its end ([`cal_core::Error::left_unfinished`]).
    #[error(transparent)]
    Unfinished(cal_core::Error),

    /// A save of several requests failed after an earlier one had landed
    /// (decision 277): the change stands in part. `step` names the request
    /// that failed, a word for the log; `cause` is why. Mapped to a leftover,
    /// never to a refusal, which would say nothing was changed.
    #[error("the change was saved in part, the {step} step failed: {cause}")]
    PartlySaved {
        step: &'static str,
        cause: Box<GoogleError>,
    },
}

pub type GoogleResult<T> = std::result::Result<T, GoogleError>;

impl GoogleError {
    /// This error, met by the `step` of a save after an earlier step landed.
    pub(crate) fn after_landed(self, step: &'static str) -> Self {
        GoogleError::PartlySaved {
            step,
            cause: Box::new(self),
        }
    }
}

impl From<reqwest::Error> for GoogleError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_connect() {
            GoogleError::Unreached(err.to_string())
        } else if err.is_builder() {
            GoogleError::NotBuilt(err.to_string())
        } else {
            GoogleError::Network(err.to_string())
        }
    }
}

impl From<std::io::Error> for GoogleError {
    fn from(err: std::io::Error) -> Self {
        GoogleError::Io(err.to_string())
    }
}

impl From<serde_json::Error> for GoogleError {
    fn from(err: serde_json::Error) -> Self {
        GoogleError::Protocol(format!("json: {err}"))
    }
}

/// What a busy answer asked to wait, for the log lines that show its error:
/// the sentences never say how long (decision 278), the log does.
fn wait_note(wait: &Option<std::time::Duration>) -> String {
    match wait {
        Some(wait) => format!("; it asks to wait {} s", wait.as_secs()),
        None => String::new(),
    }
}
