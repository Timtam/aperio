//! Microsoft Graph adapter errors.
//!
//! Mirrors the Google adapter's shape: a crate-local enum + a
//! `From<reqwest::Error>` impl, mapped at the trait boundary into
//! `cal_core::Error` so consumers see uniform variants regardless
//! of which vendor's REST hiccup actually fired.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum GraphError {
    #[error("network error: {0}")]
    Network(String),

    /// A request that was not carried out: no connection could be made, so
    /// nothing reached Graph, unlike [`GraphError::Network`], where an answer
    /// was lost and the request may have been carried out. Also a request
    /// Graph answered 401 whose sign-in could not be renewed for any reason
    /// but a refusal or a throttled token endpoint, or whose retry could not
    /// connect: it was sent, but not carried out. The core's
    /// `Error::unreached`, as Google's and Exchange's are.
    #[error("network error: {0}")]
    Unreached(String),

    /// A request that could not be built: it never left either, which a step
    /// run reads as nothing sent, but it would fail the same way again, so the
    /// core reads it as a plain network error, never as unreached
    /// (DESIGN-write-operations.md §4.3).
    #[error("network error: {0}")]
    NotBuilt(String),

    /// Graph returned an HTTP status we did not expect. Carries the
    /// numeric code so the trait-impl mapper can route 401 to
    /// re-auth, 404 to NotFound, etc.
    #[error("Graph API returned HTTP {status}: {message}")]
    Http { status: u16, message: String },

    /// JSON we didn't expect.
    #[error("malformed response: {0}")]
    Protocol(String),

    /// Aperio turned the write down before sending anything, for a reason
    /// the core names: a series cut on a wall clock it cannot read. It
    /// reaches the core as these facts, never as a text to read back
    /// (DESIGN-write-operations.md §9.5, stage 2-2c).
    #[error("refused ({}): {detail}", .refusal.token())]
    Refused {
        refusal: cal_core::WriteRefusal,
        detail: String,
    },

    /// OAuth consent screen returned an `error` query parameter
    /// (user denied access, app not approved by the tenant admin,
    /// etc.).
    #[error("authorisation denied: {0}")]
    AuthDenied(String),

    /// Five-minute ceiling on the consent dance elapsed without a
    /// redirect.
    #[error("authorisation timed out")]
    AuthTimeout,

    /// CSRF `state` mismatch on the redirect.
    #[error("CSRF state mismatch in redirect")]
    Csrf,

    /// Local OS error while binding the listener or opening the
    /// browser.
    #[error("local OS error: {0}")]
    Io(String),

    #[error("invalid configuration: {0}")]
    Config(String),

    /// Graph turned the request away for throttling and did nothing
    /// (decision 270): 429, or 503 with `Retry-After` on a request that
    /// writes nothing (`crate::api::answer_error`). `retry_after` is what it
    /// asked to wait, where it said: it goes with the busy refusal
    /// (DESIGN-write-operations.md §9.4.5a), never into a sentence (278).
    #[error("graph is busy ({})", detail.word())]
    Busy {
        detail: cal_core::BusyDetail,
        retry_after: Option<std::time::Duration>,
    },

    /// A new series was created, its deleted occurrences could not all be
    /// deleted or its invitees not be invited (decisions 202, 203, 225), and
    /// it was deleted again (`undone`) or could not be (`!undone`, it may
    /// stand). `why` is the step's reason, `invited` whether an invitation may
    /// have gone out, `wait` what is left of the wait Graph named that ends
    /// last, if any, and `answer` the busy answer that named it. Mapped to a
    /// refusal or a leftover, never to an error a caller reads as "never
    /// landed" when something may stand.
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
}

pub type GraphResult<T> = std::result::Result<T, GraphError>;

impl From<reqwest::Error> for GraphError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_connect() {
            GraphError::Unreached(err.to_string())
        } else if err.is_builder() {
            GraphError::NotBuilt(err.to_string())
        } else {
            GraphError::Network(err.to_string())
        }
    }
}

impl From<std::io::Error> for GraphError {
    fn from(err: std::io::Error) -> Self {
        GraphError::Io(err.to_string())
    }
}

impl From<serde_json::Error> for GraphError {
    fn from(err: serde_json::Error) -> Self {
        GraphError::Protocol(format!("json: {err}"))
    }
}
