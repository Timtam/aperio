//! EWS-adapter errors.
//!
//! Same pattern as the other adapters: a crate-local enum mapped at
//! the trait boundary into `cal_core::Error`. EWS-specific bits
//! that surface separately:
//!
//!   - `Soap` — the server returned a SOAP fault. Carries the fault
//!     code (`ErrorAccessDenied`, `ErrorInvalidCredentials`, …) so
//!     the mapper can route auth failures separately from generic
//!     protocol errors.
//!   - `Http` — non-200 transport-level failure before the SOAP
//!     envelope even gets parsed.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum EwsError {
    #[error("network error: {0}")]
    Network(String),

    /// The request never reached the server: the connection could not be
    /// made. Unlike [`Self::Network`], which may follow a request the server
    /// received, nothing was sent — a create whose answer is lost may stand,
    /// one that never left cannot. The core's `Error::unreached`.
    #[error("network error (not sent): {0}")]
    Unreached(String),

    /// A request that could not be built: nothing was sent either, which a
    /// step run reads as it reads [`Self::Unreached`], but it would fail the
    /// same way again, so the core reads it as a plain network error, never
    /// as unreached (DESIGN-write-operations.md §4.3). Its words are
    /// [`Self::Unreached`]'s, as they were before the two were told apart:
    /// the Autodiscover hook shows them.
    #[error("network error (not sent): {0}")]
    NotBuilt(String),

    #[error("EWS returned HTTP {status}: {message}")]
    Http { status: u16, message: String },

    /// SOAP-level fault. EWS encodes auth, permission, not-found and
    /// many other conditions in the fault body even though the HTTP
    /// status is 200 — so we surface the structured code separately.
    /// `back_off` is the `BackOffMilliseconds` an `ErrorServerBusy` names in
    /// its `MessageXml`, where it does: the wait that goes with the busy
    /// refusal (DESIGN-write-operations.md §9.4.5a), never into a sentence
    /// (decision 278).
    #[error("EWS SOAP fault {code}: {message}")]
    Soap {
        code: String,
        message: String,
        back_off: Option<std::time::Duration>,
    },

    /// HTTP 429: Exchange turned the request away for throttling and did
    /// nothing (decision 270). `wait` is what its `Retry-After` asked for,
    /// where it said ([`cal_core::retry_after`]).
    #[error("EWS returned HTTP 429: too many requests")]
    Busy { wait: Option<std::time::Duration> },

    #[error("malformed response: {0}")]
    Protocol(String),

    /// The item is not the one the user saw: somebody changed it since, and
    /// nothing was written ([`cal_core::Error::Conflict`]).
    #[error("changed since it was read: {0}")]
    Conflict(String),

    /// Exchange says that what was to be written is not there any more, in an answer that
    /// is no fault: an occurrence somebody deleted ([`cal_core::Error::NotFound`]).
    #[error("gone: {0}")]
    Gone(String),

    /// Aperio turned the write down before sending anything, for a reason
    /// the core names: an all-day day or a cut on a zone it cannot read, a
    /// copy it could not read. It reaches the core as these facts, never as
    /// a text to read back (DESIGN-write-operations.md §9.5, stage 2-2c).
    #[error("refused ({}): {detail}", .refusal.token())]
    Refused {
        refusal: cal_core::WriteRefusal,
        detail: String,
    },

    /// Aperio turned an update down before sending anything because it would
    /// make Exchange drop occurrences of the series the user changed or
    /// deleted on their own, and the user has not agreed (decisions
    /// 246-253): `loss` is what it rewrites and how many it would lose,
    /// counted from the copy just read (252). It reaches the core as that
    /// fact ([`cal_core::Error::exceptions_would_be_lost`], stage 2-3f).
    #[error("refused (exceptions-would-be-lost): {loss}")]
    ExceptionsWouldBeLost { loss: cal_core::SeriesLoss },

    /// Aperio turned a write of a series down before sending anything
    /// because Exchange cannot store its zone `zone`, a canonical tzdata
    /// name, for `reason` (decision 98a). It reaches the core as these facts
    /// ([`cal_core::Error::series_zone_not_storable`], stage 2-3f).
    #[error("refused (series-zone-not-storable): {zone} {}", .reason.token())]
    ZoneNotStorable {
        zone: String,
        reason: crate::windows_tz::NotStorable,
    },

    #[error("invalid configuration: {0}")]
    Config(String),

    /// Autodiscover finished every probe in the cascade without
    /// finding an EWS URL. Distinct from a plain `Network` error so
    /// the UI can suggest "enter the URL manually" rather than
    /// "check your internet connection".
    #[error("Autodiscover did not find an EWS endpoint for {0}")]
    DiscoveryFailed(String),

    /// A new series was created, its deleted and changed occurrences could
    /// not all be written (decisions 202, 203), and it was deleted again
    /// (`undone`) or could not be (`!undone`, it may stand). `why` is the
    /// step's reason, `invited` whether invitations may have gone out,
    /// `wait` what is left of the wait Exchange named that ends last, if
    /// any, and `answer` the busy answer that named it, so the account gate
    /// holds as far as it reached. Mapped to a refusal or a leftover, never
    /// to an error a caller reads as "never landed" when something may
    /// stand.
    #[error("the new series did not take its deleted or changed occurrences ({why})")]
    NotKept {
        undone: bool,
        why: String,
        invited: bool,
        wait: Option<std::time::Duration>,
        answer: Option<cal_core::Busy>,
    },

    /// A save of several requests failed after an earlier one had landed
    /// (decision 277): the change stands in part. `step` names the request
    /// that failed, a word for the log; `cause` is why. Mapped through
    /// [`cal_core::Error::after_landed`], never to a refusal, which would say
    /// nothing was changed.
    #[error("the change was saved in part, the {step} step failed: {cause}")]
    PartlySaved {
        step: &'static str,
        cause: Box<EwsError>,
    },

    /// A later step of a save failed, and what the earlier ones made was
    /// taken back (review round 19 of #128): nothing stands. `step` names the
    /// request that failed, `cause` is why. Mapped to a refusal — or, where
    /// Exchange was busy, to that, as trying again later may work.
    #[error("the {step} step failed, and the save was taken back: {cause}")]
    TakenBack {
        step: &'static str,
        cause: Box<EwsError>,
    },

    /// A series an earlier try had left unfinished, whose next step Exchange
    /// turned down for good: it stands without some of its deleted or changed
    /// occurrences, and sending it once more brings it no further.
    #[error("the series stands without all of its deleted or changed occurrences ({why})")]
    Unfinished { why: String },
}

pub type EwsResult<T> = std::result::Result<T, EwsError>;

impl EwsError {
    /// A write turned down for `refusal`, nothing sent: what `detail` names
    /// was refused.
    pub(crate) fn refused(refusal: cal_core::WriteRefusal, detail: impl Into<String>) -> Self {
        EwsError::Refused {
            refusal,
            detail: detail.into(),
        }
    }

    /// A write turned down because Exchange cannot store `zone` for `reason`
    /// (decision 98a).
    pub(crate) fn zone_not_storable(reason: crate::windows_tz::NotStorable, zone: &str) -> Self {
        EwsError::ZoneNotStorable {
            zone: zone.to_owned(),
            reason,
        }
    }

    /// This error, met by the `step` of a save after an earlier step landed.
    pub(crate) fn after_landed(self, step: &'static str) -> Self {
        EwsError::PartlySaved {
            step,
            cause: Box::new(self),
        }
    }
}

impl From<reqwest::Error> for EwsError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_connect() {
            EwsError::Unreached(err.to_string())
        } else if err.is_builder() {
            EwsError::NotBuilt(err.to_string())
        } else {
            EwsError::Network(err.to_string())
        }
    }
}

impl From<url::ParseError> for EwsError {
    fn from(err: url::ParseError) -> Self {
        EwsError::Config(err.to_string())
    }
}
