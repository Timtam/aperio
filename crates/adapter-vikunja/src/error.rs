//! Vikunja-adapter errors.
//!
//! Mirrors the shape used by the other REST adapters (Google, Graph)
//! — a crate-local enum with a `From<reqwest::Error>` shortcut, mapped
//! at the trait boundary to `cal_core::Error`. Vikunja-specific bits:
//!
//!   - The REST API returns `{ "code": <int>, "message": "..." }` on
//!     error. Callers mostly need only the HTTP status to route auth /
//!     not-found / conflict, so the message goes verbatim into
//!     `Http.message`; the one code read apart is a full kanban bucket
//!     (10004), which is [`VikunjaError::BucketFull`].
//!   - There's no "SOAP fault" / "OAuth-denied" / "CSRF" cousin —
//!     auth is a single Bearer-token header. Failures show up as
//!     `Http { status: 401, ... }` and the mapper routes that to
//!     `cal_core::Error::Authentication`.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum VikunjaError {
    #[error("network error: {0}")]
    Network(String),

    /// A request that never left: no connection could be made, so nothing
    /// reached Vikunja, unlike [`VikunjaError::Network`], where an answer was
    /// lost and the request may have been carried out. The core's
    /// `Error::unreached` (DESIGN-write-operations.md §4.3).
    #[error("network error: {0}")]
    Unreached(String),

    #[error("Vikunja returned HTTP {status}: {message}")]
    Http { status: u16, message: String },

    /// Vikunja turned the request away for throttling: a 429, which did
    /// nothing (decisions 270, 274: busy on 429 only). `retry_after` is the
    /// wait it named (§9.4.5a, `crate::api::failure`), `None` where it named
    /// none Aperio can keep.
    #[error("vikunja is busy (http-429)")]
    Busy {
        retry_after: Option<std::time::Duration>,
    },

    #[error("malformed response: {0}")]
    Protocol(String),

    #[error("invalid configuration: {0}")]
    Config(String),

    /// The server refused a read the account may not make, for a reason the
    /// core names: what `detail` says was refused. It reaches the core as
    /// these facts, never as a text to read back
    /// (DESIGN-write-operations.md §9.5, stage 2-2c).
    #[error("refused ({}): {detail}", .refusal.token())]
    Refused {
        refusal: cal_core::ReadRefusal,
        detail: String,
    },

    /// Vikunja refused to file a task in a kanban bucket at its task limit
    /// (its code 10004): nothing was written. The text is Vikunja's, for the
    /// log.
    #[error("the bucket is full: {0}")]
    BucketFull(String),

    /// A 404 that is not Vikunja's own, which is an object: the proxy in front of
    /// a server that restarts. The request never got to Vikunja.
    #[error("nothing answers at this address (HTTP 404): {0}")]
    NoRoute(String),

    /// A save of several requests failed after an earlier one had landed
    /// (decision 277): the change stands in part. `step` names the request
    /// that failed, a word for the log; `cause` is why. Mapped through
    /// [`cal_core::Error::after_landed`], never to a refusal.
    #[error("the change was saved in part, the {step} step failed: {cause}")]
    PartlySaved {
        step: &'static str,
        cause: Box<VikunjaError>,
    },
}

pub type VikunjaResult<T> = std::result::Result<T, VikunjaError>;

impl VikunjaError {
    /// Whether this is no answer of Vikunja's at all: it was busy (decision
    /// 270), the connection failed, or a gateway stood in for it. Such a read
    /// must not pass for "there is none": tasks came back without their
    /// sections, the cache stored them so, and a save called itself complete
    /// with a step undone. Any other status is an answer, of an older server
    /// without the endpoint or a token that may not read it, and the optional
    /// reads go on without it.
    pub(crate) fn no_answer(&self) -> bool {
        matches!(
            self,
            VikunjaError::Busy { .. }
                | VikunjaError::Network(_)
                | VikunjaError::Unreached(_)
                | VikunjaError::NoRoute(_)
                | VikunjaError::Http {
                    status: 502..=504,
                    ..
                }
        )
    }

    /// This error, met by the `step` of a save after an earlier step landed.
    pub(crate) fn after_landed(self, step: &'static str) -> Self {
        VikunjaError::PartlySaved {
            step,
            cause: Box::new(self),
        }
    }
}

impl From<reqwest::Error> for VikunjaError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_connect() {
            VikunjaError::Unreached(err.to_string())
        } else {
            VikunjaError::Network(err.to_string())
        }
    }
}

impl From<url::ParseError> for VikunjaError {
    fn from(err: url::ParseError) -> Self {
        VikunjaError::Config(err.to_string())
    }
}

impl From<serde_json::Error> for VikunjaError {
    fn from(err: serde_json::Error) -> Self {
        VikunjaError::Protocol(format!("json: {err}"))
    }
}
