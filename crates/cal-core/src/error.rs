//! Shared error types.

use thiserror::Error;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Top-level error type for adapter operations.
///
/// Adapters translate their internal errors (HTTP, XML, OAuth, …) into one
/// of these variants so the caller can handle them uniformly.
#[derive(Debug, Error)]
pub enum Error {
    #[error("authentication failed: {0}")]
    Authentication(String),

    #[error("access denied: {0}")]
    Forbidden(String),

    #[error("resource not found: {0}")]
    NotFound(String),

    #[error("conflict (ETag / precondition failed): {0}")]
    Conflict(String),

    #[error("network error: {0}")]
    Network(String),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("operation not supported by adapter: {0}")]
    Unsupported(String),

    #[error("internal error: {0}")]
    Internal(String),

    /// The operating system has not granted the app this data: the device's
    /// own calendars or reminders without full access. Not a login problem —
    /// no password helps — and not a store that is still loading: the user
    /// grants it in the system settings (decisions 166 and 171).
    #[error("access not granted by the operating system: {0}")]
    AccessNotGranted(String),
}

impl Error {
    pub fn authentication(msg: impl Into<String>) -> Self {
        Self::Authentication(msg.into())
    }

    pub fn invalid_input(msg: impl Into<String>) -> Self {
        Self::InvalidInput(msg.into())
    }

    pub fn access_not_granted(msg: impl Into<String>) -> Self {
        Self::AccessNotGranted(msg.into())
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::Internal(msg.into())
    }

    /// The provider turned the request away because it is throttling, and
    /// the request wrote nothing (decision 270). Carried as a refusal, with
    /// the token [`crate::WriteRefusal::ProviderBusy`]: a plugin's error
    /// crosses to the host as its kind and its text only (the error object of
    /// plugin ABI 6, [`crate::WriteError`]), and `forbidden` is the kind
    /// every surface reads as "never landed". So host code asks
    /// [`Self::is_provider_busy`] and never matches a variant. Only for a
    /// request that wrote nothing: an adapter wraps the error of a later
    /// request of a save with [`Self::after_landed`] before any refusal
    /// mapping, which turns a throttle there into [`Self::partly_saved`].
    pub fn provider_busy(detail: crate::BusyDetail) -> Self {
        Self::provider_busy_waiting(detail, None)
    }

    /// [`Self::provider_busy`] with the wait the provider named, carried as
    /// the last word of the detail (`provider-busy: http-429 wait=600`,
    /// [`crate::provider_wait`]): an older host reads the same refusal.
    pub fn provider_busy_waiting(
        detail: crate::BusyDetail,
        wait: Option<std::time::Duration>,
    ) -> Self {
        Self::Forbidden(crate::WriteRefusal::ProviderBusy.message(&detail.detail(wait)))
    }

    /// The wait the provider named with this error: behind a busy refusal,
    /// a series whose deletions were not kept, or a create that may stand
    /// ([`crate::provider_wait_in`]). `None` where it named none.
    pub fn provider_wait(&self) -> Option<std::time::Duration> {
        crate::provider_wait_in(self.message())
    }

    /// Whether this error says the provider is busy (decision 270), whichever
    /// error carries the token.
    pub fn is_provider_busy(&self) -> bool {
        matches!(
            crate::WriteRefusal::parse(self.message()),
            Some((crate::WriteRefusal::ProviderBusy, _))
        )
    }

    /// A save of several requests turned away by a busy provider after an
    /// earlier request of it had landed: the change stands in part (decision
    /// 277). Carried as a network error with the token
    /// [`crate::WriteLeftover::PartlySaved`] — a leftover, which every surface
    /// reads as "may have landed", never as a refusal. `step` names the
    /// request that was turned away, one word: a task's status request is
    /// [`STATUS_STEP`], which [`Self::status_landed`] reads; the surfaces name
    /// the part a step of [`PARTLY_SAVED_PARTS`] writes, and any other word is
    /// for the log. Built through [`Self::after_landed`].
    pub fn partly_saved(step: &str) -> Self {
        Self::Network(crate::WriteLeftover::PartlySaved.message(step))
    }

    /// A save whose `step` failed for another cause than a busy provider
    /// after an earlier request of it had landed: it stands in part all the
    /// same (Toni, 2026-12-16), and the cause rides behind the step as its
    /// code and text — `partly-saved: assignees auth: …` — so a surface says
    /// why in words. In the text, because iOS loses an error's code on its
    /// way to JavaScript. The text a shell reads ([`Self::shell_text`]), so
    /// an OS refusal keeps its token. Built through [`Self::after_landed`].
    pub fn partly_saved_because(step: &str, cause: &Self) -> Self {
        Self::Network(crate::WriteLeftover::PartlySaved.message(&format!(
            "{step} {}: {}",
            cause.code(),
            cause.shell_text()
        )))
    }

    /// What a host says when a moved event could not be read back at its new
    /// place: the move stands, so the save stands in part (decision 277), and
    /// the read's own error says why, as [`Self::after_landed`] reads it — a
    /// busy read as busy, any other with its code, so a surface says it in
    /// words (review rounds 2 and 3 of #309). `read_error` is
    /// [`crate::MovedEvent::read_error`]; its text is taken trimmed, as
    /// adapters fill it from a provider's raw answer.
    pub fn read_back_failed(read_error: Option<&crate::WriteError>) -> Self {
        let read = match read_error {
            Some(err) => Self::from(crate::WriteError::new(err.class, err.detail.trim())),
            None => Self::Internal("the moved event could not be read back".into()),
        };
        read.after_landed(READ_BACK_STEP)
    }

    /// Whether a task's save stands in part WITH its status: partly saved
    /// (decision 277) at a step after the fields other than [`STATUS_STEP`].
    /// A check-off that ends so completed the task at the provider, and what
    /// follows a completion — the next turn of a recurring task — still has to
    /// happen.
    pub fn status_landed(&self) -> bool {
        matches!(
            crate::WriteLeftover::parse(self.message()),
            Some((crate::WriteLeftover::PartlySaved, detail))
                if partly_saved_step(detail) != STATUS_STEP
        )
    }

    /// Whether this error says a save stands in part (decision 277),
    /// whichever error carries the token.
    pub fn is_partly_saved(&self) -> bool {
        matches!(
            crate::WriteLeftover::parse(self.message()),
            Some((crate::WriteLeftover::PartlySaved, _))
        )
    }

    /// What this error becomes when it met the `step` of a save after an
    /// earlier request of the same save had landed (decision 277): never an
    /// error a surface reads as "never landed" ([`Self::never_landed`]). A
    /// busy provider leaves the change [`Self::partly_saved`]; any other
    /// cause — a lost answer, a refusal — leaves it partly saved with that
    /// cause ([`Self::partly_saved_because`], Toni 2026-12-16), so no surface
    /// keeps an editor open whose save would write it twice. What already
    /// says something stands (a leftover) stays as it is. A network error,
    /// because it keeps its code on both shells. An adapter wraps the later
    /// request's error with it before any refusal mapping.
    pub fn after_landed(self, step: &str) -> Self {
        if self.is_provider_busy() {
            return Self::partly_saved(step);
        }
        if crate::WriteLeftover::parse(self.message()).is_some() {
            return match self {
                stands @ Self::Network(_) => stands,
                other => Self::Network(other.message().to_string()),
            };
        }
        Self::partly_saved_because(step, &self)
    }

    /// Whether this error says a write certainly changed nothing at the
    /// provider: a refusal token, or a refusing kind — and never a leftover,
    /// which says something stands. Anything else (a lost answer, an
    /// unreadable one, an internal failure) may have reached the provider. The
    /// rule `writeNeverLanded` (shared/eventWriteError.ts) reads on the
    /// shells; both read the `landed` rows of `writeOutcome.json`.
    pub fn never_landed(&self) -> bool {
        if crate::WriteLeftover::parse(self.message()).is_some() {
            return false;
        }
        if crate::WriteRefusal::parse(self.message()).is_some() {
            return true;
        }
        !matches!(
            self,
            Self::Network(_) | Self::Protocol(_) | Self::Internal(_)
        )
    }

    /// The kind of this error, as a host hands it on: a host reads it here
    /// and never names a variant. An OS refusal is `forbidden`, its token in
    /// its text ([`Self::shell_text`]).
    pub fn class(&self) -> crate::ErrorClass {
        use crate::ErrorClass as C;
        match self {
            Self::Authentication(_) => C::Auth,
            Self::Forbidden(_) | Self::AccessNotGranted(_) => C::Forbidden,
            Self::NotFound(_) => C::NotFound,
            Self::Conflict(_) => C::Conflict,
            Self::Network(_) => C::Network,
            Self::Protocol(_) => C::Protocol,
            Self::InvalidInput(_) => C::InvalidInput,
            Self::Unsupported(_) => C::Unsupported,
            Self::Internal(_) => C::Internal,
        }
    }

    /// The code a host hands this error to a shell under: the desktop's
    /// `CommandError` and the phone's coded errors use these words.
    pub fn code(&self) -> &'static str {
        self.class().code()
    }

    /// The text a host hands this error to a shell with, under
    /// [`Self::code`]: [`Self::message`], except that an OS refusal carries
    /// its token in front (`access-not-granted: …`). It crosses as
    /// `forbidden`, and both shells read it as never landed by the token
    /// (decision 273).
    pub fn shell_text(&self) -> String {
        match self {
            Self::AccessNotGranted(m) => crate::WriteRefusal::AccessNotGranted.message(m),
            other => other.message().to_string(),
        }
    }

    /// This error as one object, its kind and the text a shell reads
    /// ([`Self::shell_text`], so an OS refusal keeps its token): what crosses
    /// the plugin boundary. `From` reads it back.
    pub fn to_write_error(&self) -> crate::WriteError {
        crate::WriteError::new(self.class(), self.shell_text())
    }

    /// The text the error carries, without its kind.
    pub fn message(&self) -> &str {
        match self {
            Self::Authentication(m)
            | Self::Forbidden(m)
            | Self::NotFound(m)
            | Self::Conflict(m)
            | Self::Network(m)
            | Self::Protocol(m)
            | Self::InvalidInput(m)
            | Self::Unsupported(m)
            | Self::Internal(m)
            | Self::AccessNotGranted(m) => m,
        }
    }
}

/// Heuristic: does a provider error text look like an AUTH failure (as
/// opposed to a network blip)? Substring match over the usual suspects —
/// conservative on purpose: a false "auth" only makes the UI suggest
/// re-checking the password. The OAuth needles matter because a revoked
/// grant's text carries the TOKEN endpoint's body
/// (`{"error":"invalid_grant",...}`): most adapters report such a refused
/// refresh as an authentication error, but some adapters and messages passed
/// through verbatim carry it as "protocol error: … HTTP 400: …" — exactly the
/// case where re-authenticating is the fix. A busy provider's text never
/// matches (`BusyDetail` words, tested), and neither does the wait it named:
/// `wait=401` is seconds, not a status ([`crate::provider_wait`]).
pub fn is_auth_shaped(error: &str) -> bool {
    let lower = error
        .split_whitespace()
        .filter(|word| !crate::provider_wait::is_wait_word(word))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    [
        "401",
        "403",
        "unauthorized",
        "unauthorised",
        "forbidden",
        "authentication",
        "invalid credentials",
        "password",
        "invalid_grant",
        "invalid_client",
        "expired or revoked",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// The step a task save names when its status change is a request of its own
/// after the fields (Todoist's close and reopen), and for any request before
/// it that fails while that change is still due: partly saved at this step,
/// the status did not change; at any other step it went out with the fields
/// ([`Error::status_landed`]).
pub const STATUS_STEP: &str = "status";

/// The steps a surface names as where a save made in part stopped
/// (`PARTLY_SAVED_PART_KEYS` in shared/eventWriteError.ts reads the same
/// words): a task's people, section and parent, and a contact group's
/// members. Any other step reads as "partly saved" alone — [`STATUS_STEP`]
/// too, which stands for a request before the status as well while the
/// status is still due (Todoist's section move; review round 2 of #309).
pub const PARTLY_SAVED_PARTS: [&str; 4] = [ASSIGNEES_STEP, SECTION_STEP, PARENT_STEP, MEMBERS_STEP];

/// The step that writes a task's people after its fields.
pub const ASSIGNEES_STEP: &str = "assignees";
/// The step that files a task under its section after its fields, or takes
/// it out of one.
pub const SECTION_STEP: &str = "section";
/// The step that hangs a task under its parent after its fields, or takes it
/// from one.
pub const PARENT_STEP: &str = "parent";
/// The step a moved event's read back at its new place goes under
/// ([`Error::read_back_failed`]).
const READ_BACK_STEP: &str = "read-back";
/// The step that writes a contact group's members after the group.
pub const MEMBERS_STEP: &str = "members";

/// The step a partly saved error's detail names: its first word, before the
/// cause [`Error::partly_saved_because`] puts behind it.
pub fn partly_saved_step(detail: &str) -> &str {
    detail.split_whitespace().next().unwrap_or("")
}

/// The core error an error object names: the variant of its kind, with its
/// text. An OS refusal comes back as the refusal it crossed as, its token in
/// its text; a sync backend's storage failure as an internal error.
impl From<crate::WriteError> for Error {
    fn from(err: crate::WriteError) -> Self {
        use crate::ErrorClass as C;
        let crate::WriteError { class, detail } = err;
        match class {
            C::Auth => Self::Authentication(detail),
            C::Forbidden => Self::Forbidden(detail),
            C::NotFound => Self::NotFound(detail),
            C::Conflict => Self::Conflict(detail),
            C::Network => Self::Network(detail),
            C::Protocol => Self::Protocol(detail),
            C::InvalidInput => Self::InvalidInput(detail),
            C::Unsupported => Self::Unsupported(detail),
            C::Internal | C::Io => Self::Internal(detail),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BusyDetail, WriteRefusal};

    #[test]
    fn a_busy_provider_is_a_refusal_with_its_token() {
        let err = Error::provider_busy(BusyDetail::TooManyRequests);
        assert!(matches!(&err, Error::Forbidden(m) if m == "provider-busy: http-429"));
        assert!(err.is_provider_busy());
        assert_eq!(
            WriteRefusal::parse(err.message()),
            Some((WriteRefusal::ProviderBusy, "http-429"))
        );
    }

    #[test]
    fn the_busy_token_is_read_whatever_carries_it() {
        for err in [
            Error::Forbidden("provider-busy: rate-limit".into()),
            Error::Network("provider-busy: server-busy".into()),
            Error::Protocol("provider-busy".into()),
        ] {
            assert!(err.is_provider_busy(), "{err:?}");
        }
        for err in [
            Error::Authentication("rateLimitExceeded".into()),
            Error::Forbidden("server-refused: ErrorServerBusy".into()),
            Error::Protocol("Google HTTP 429: too many".into()),
            Error::Forbidden("provider-busy-elsewhere: x".into()),
        ] {
            assert!(!err.is_provider_busy(), "{err:?}");
        }
    }

    /// A request that failed after an earlier one of the same save landed
    /// never reads as "never landed" (decision 277): no refusing kind and no
    /// refusal token survive, and whatever the cause the change stands in
    /// part, the cause behind the step (Toni, 2026-12-16).
    #[test]
    fn a_request_after_a_landed_one_never_reads_as_never_landed() {
        for busy in [
            Error::provider_busy(BusyDetail::RateLimit),
            Error::Network("provider-busy: server-busy".into()),
        ] {
            let busy = busy.after_landed("move");
            assert!(
                matches!(&busy, Error::Network(m) if m == "partly-saved: move"),
                "{busy:?}"
            );
            assert!(busy.is_partly_saved());
        }
        // A token carried as a network error is no lost answer.
        let token = Error::Network("identity-unknown: you".into()).after_landed("move");
        assert!(!token.never_landed(), "{token:?}");
        assert_eq!(
            token.message(),
            "partly-saved: move network: identity-unknown: you"
        );
        // A leftover stays one, whatever kind carried it.
        let stands = Error::Network("created-may-stand: time".into()).after_landed("move");
        assert!(matches!(&stands, Error::Network(m) if m == "created-may-stand: time"));
        let partly = Error::Forbidden("partly-saved: members".into()).after_landed("move");
        assert!(matches!(&partly, Error::Network(m) if m == "partly-saved: members"));
        for err in [
            Error::Authentication("token refused".into()),
            Error::Forbidden("server-refused: x".into()),
            Error::AccessNotGranted("calendar".into()),
            Error::NotFound("gone".into()),
            Error::Conflict("etag".into()),
            Error::InvalidInput("bad".into()),
            Error::Unsupported("no".into()),
            Error::Internal("oops".into()),
            Error::Protocol("unreadable".into()),
            Error::Network("timed out".into()),
        ] {
            let was = format!("{} {}: {}", "move", err.code(), err.shell_text());
            let after = err.after_landed("move");
            assert!(matches!(&after, Error::Network(_)), "{was}: {after:?}");
            assert!(!after.never_landed(), "{was}");
            assert_eq!(WriteRefusal::parse(after.message()), None, "{was}");
            assert!(after.is_partly_saved(), "{was}");
            // The step, then the code and text of what went wrong.
            assert_eq!(
                crate::WriteLeftover::parse(after.message()),
                Some((crate::WriteLeftover::PartlySaved, was.as_str())),
            );
        }
    }

    /// An OS refusal met after a landed step keeps its token in the cause,
    /// as every host hands it on, so a shell says why in the refusal's own
    /// words (stage 2-2a).
    #[test]
    fn an_os_refusal_after_a_landed_step_keeps_its_token() {
        let after = Error::AccessNotGranted("calendar".into()).after_landed("move");
        assert_eq!(
            after.message(),
            "partly-saved: move forbidden: access-not-granted: calendar"
        );
    }

    /// A host hands every error on with its own text, an OS refusal with its
    /// token in front: its kind alone says `forbidden`.
    #[test]
    fn the_shell_text_is_the_message_but_for_an_os_refusal() {
        for err in [
            Error::Authentication("a".into()),
            Error::Forbidden("b".into()),
            Error::NotFound("c".into()),
            Error::Conflict("d".into()),
            Error::Network("e".into()),
            Error::Protocol("f".into()),
            Error::InvalidInput("g".into()),
            Error::Unsupported("h".into()),
            Error::Internal("i".into()),
        ] {
            assert_eq!(err.shell_text(), err.message(), "{err:?}");
            assert_eq!(err.class().code(), err.code(), "{err:?}");
        }
        let os = Error::AccessNotGranted("calendar".into());
        assert_eq!(os.class(), crate::ErrorClass::Forbidden);
        assert_eq!(os.shell_text(), "access-not-granted: calendar");
        assert_eq!(
            Error::AccessNotGranted(" ".into()).shell_text(),
            "access-not-granted"
        );
    }

    /// What every error reads as in a log and wherever a host shows it as a
    /// sentence: the words in front are its kind, the rest its text, tokens
    /// and all. Whatever carries an error between plugin and host, this text
    /// stays.
    #[test]
    fn every_error_reads_as_it_always_has() {
        for (err, text) in [
            (
                Error::Authentication("token refused".into()),
                "authentication failed: token refused",
            ),
            (
                Error::Forbidden("provider-busy: http-429 wait=120".into()),
                "access denied: provider-busy: http-429 wait=120",
            ),
            (
                Error::NotFound("event e-1".into()),
                "resource not found: event e-1",
            ),
            (
                Error::Conflict("etag".into()),
                "conflict (ETag / precondition failed): etag",
            ),
            (
                Error::Network("partly-saved: assignees auth: token refused".into()),
                "network error: partly-saved: assignees auth: token refused",
            ),
            (
                Error::Protocol("unreadable answer".into()),
                "protocol error: unreadable answer",
            ),
            (Error::InvalidInput("".into()), "invalid input: "),
            (
                Error::Unsupported("no tasks".into()),
                "operation not supported by adapter: no tasks",
            ),
            (Error::Internal("oops".into()), "internal error: oops"),
            (
                Error::AccessNotGranted("calendar".into()),
                "access not granted by the operating system: calendar",
            ),
        ] {
            assert_eq!(err.to_string(), text, "{err:?}");
        }
    }

    /// A moved event's failed read back says its own cause: busy as busy,
    /// any other with its code, never the adapter's text alone, never busy
    /// without a cause (review rounds 2 and 3 of #309).
    #[test]
    fn a_failed_read_back_says_its_own_cause() {
        let busy = Error::provider_busy(BusyDetail::RateLimit).to_write_error();
        assert_eq!(
            Error::read_back_failed(Some(&busy)).message(),
            "partly-saved: read-back"
        );
        let gone = Error::NotFound("event gone".into()).to_write_error();
        assert_eq!(
            Error::read_back_failed(Some(&gone)).message(),
            "partly-saved: read-back not_found: event gone"
        );
        // An OS refusal keeps its token on the way, as every host hands it on.
        let os = Error::AccessNotGranted("calendar".into()).to_write_error();
        assert_eq!(
            Error::read_back_failed(Some(&os)).message(),
            "partly-saved: read-back forbidden: access-not-granted: calendar"
        );
        // A provider's raw answer is taken trimmed.
        let raw = crate::WriteError::new(crate::ErrorClass::Auth, "\n <html>401</html>\r\n");
        assert_eq!(
            Error::read_back_failed(Some(&raw)).message(),
            "partly-saved: read-back auth: <html>401</html>"
        );
        // A storage failure is an internal one; no error at all says so.
        let io = crate::WriteError::new(crate::ErrorClass::Io, "disk full");
        assert_eq!(
            Error::read_back_failed(Some(&io)).message(),
            "partly-saved: read-back internal: disk full"
        );
        let unknown = Error::read_back_failed(None);
        assert!(unknown.is_partly_saved());
        assert_ne!(unknown.message(), "partly-saved: read-back");
    }

    /// Every error comes back from its object as it went: the same kind, the
    /// same text, an OS refusal as the refusal it crossed as.
    #[test]
    fn an_error_comes_back_from_its_object_as_it_went() {
        for err in [
            Error::Authentication("a".into()),
            Error::Forbidden("provider-busy: http-429 wait=30".into()),
            Error::NotFound("c".into()),
            Error::Conflict("d".into()),
            Error::Network("partly-saved: assignees auth: e".into()),
            Error::Protocol("f".into()),
            Error::InvalidInput("".into()),
            Error::Unsupported("h".into()),
            Error::Internal("i".into()),
        ] {
            let object = err.to_write_error();
            assert_eq!(object.class, err.class(), "{err:?}");
            assert_eq!(object.detail, err.message(), "{err:?}");
            assert_eq!(format!("{:?}", Error::from(object)), format!("{err:?}"));
        }
        let os = Error::AccessNotGranted("calendar".into());
        assert_eq!(
            format!("{:?}", Error::from(os.to_write_error())),
            format!(
                "{:?}",
                Error::Forbidden("access-not-granted: calendar".into())
            )
        );
    }

    /// A status lands with the fields whatever the cause of a later step,
    /// and never when the status step itself failed: the step is the first
    /// word of the detail.
    #[test]
    fn the_step_is_read_before_the_cause() {
        let busy = Error::provider_busy(BusyDetail::RateLimit);
        assert!(Error::Authentication("no".into())
            .after_landed(ASSIGNEES_STEP)
            .status_landed());
        assert!(!Error::Authentication("no".into())
            .after_landed(STATUS_STEP)
            .status_landed());
        assert!(!busy.after_landed(STATUS_STEP).status_landed());
        assert_eq!(partly_saved_step("status auth: no"), STATUS_STEP);
        assert_eq!(partly_saved_step("members"), MEMBERS_STEP);
        assert_eq!(partly_saved_step(""), "");
    }

    /// The error a host hands a shell as `code` and `message`, as this core
    /// holds it.
    fn from_code(code: &str, message: String) -> Error {
        match code {
            "auth" => Error::Authentication(message),
            "forbidden" => Error::Forbidden(message),
            "not_found" => Error::NotFound(message),
            "conflict" => Error::Conflict(message),
            "network" => Error::Network(message),
            "protocol" => Error::Protocol(message),
            "invalid_input" => Error::InvalidInput(message),
            "unsupported" => Error::Unsupported(message),
            "internal" => Error::Internal(message),
            other => panic!("unknown code {other}"),
        }
    }

    /// What a later request's error becomes after an earlier one of the save
    /// landed (decision 277), as both shells read the same rows
    /// (`writeOutcome.json`; `afterLanded` in `shared/eventWriteError.ts`).
    #[test]
    fn the_shared_rows_say_what_a_landed_save_leaves() {
        let rows: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        let rows = rows["after_landed"].as_array().unwrap();
        assert!(rows.len() >= 14, "the fixture lost its rows");
        for row in rows {
            let code = row["code"].as_str().unwrap();
            let message = row["message"].as_str().unwrap();
            let after = from_code(code, message.into()).after_landed(row["step"].as_str().unwrap());
            assert_eq!(
                (after.code(), after.message()),
                (
                    row["after"]["code"].as_str().unwrap(),
                    row["after"]["message"].as_str().unwrap()
                ),
                "{code}: {message}"
            );
            assert!(!after.never_landed(), "{code}: {message}");
        }
    }

    /// Whether a failed task save completed its status anyway, as both shells
    /// read the same rows (`writeOutcome.json`; `writeStatusLanded` in
    /// `shared/eventWriteError.ts`).
    #[test]
    fn the_shared_rows_say_when_a_status_landed() {
        let rows: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        let rows = rows["status_landed"].as_array().unwrap();
        assert!(rows.len() >= 7, "the fixture lost its rows");
        for row in rows {
            let code = row["code"].as_str().unwrap();
            let message = row["message"].as_str().unwrap();
            assert_eq!(
                from_code(code, message.into()).status_landed(),
                row["status_landed"].as_bool().unwrap(),
                "{code}: {message}"
            );
        }
        assert!(rows
            .iter()
            .any(|row| row["message"] == format!("partly-saved: {STATUS_STEP}")));
    }

    /// The steps whose part the surfaces name are the core's constants
    /// (`writeOutcome.json`; `src/state/eventWriteError.test.ts` renders
    /// each one): a renamed step fails here or there, never in silence.
    #[test]
    fn the_shared_rows_name_the_steps_a_surface_names() {
        let rows: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        let parts: Vec<&str> = rows["partly_saved_parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|part| part.as_str().unwrap())
            .collect();
        assert_eq!(parts, PARTLY_SAVED_PARTS);
    }

    /// The rows both surfaces decide "never landed" by (`writeOutcome.json`;
    /// `src/state/eventWriteError.test.ts` reads them too), each carried
    /// under the code a host gives it.
    #[test]
    fn the_shared_rows_say_what_never_landed() {
        let rows: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        let rows = rows["landed"].as_array().unwrap();
        assert!(rows.len() >= 12, "the fixture lost its rows");
        for row in rows {
            let code = row["code"].as_str().unwrap();
            let message = row["message"].as_str().unwrap().to_string();
            let err = from_code(code, message.clone());
            assert_eq!(err.code(), code);
            assert_eq!(
                err.never_landed(),
                row["never_landed"].as_bool().unwrap(),
                "{code}: {message}"
            );
        }
        // An OS refusal crosses as forbidden with its token: never landed.
        let os = Error::AccessNotGranted("calendars".into());
        assert_eq!(os.code(), "forbidden");
        assert!(os.never_landed());
    }

    #[test]
    fn a_busy_text_never_reads_as_a_login_problem() {
        for detail in BusyDetail::ALL {
            let err = Error::provider_busy(detail);
            assert!(!is_auth_shaped(&err.to_string()), "{err}");
            assert!(!is_auth_shaped(err.message()), "{err}");
            // The wait is seconds, never a status: not even 401 or 403.
            for secs in [401, 403, 1403, 4030, 4011] {
                let wait = Some(std::time::Duration::from_secs(secs));
                let err = Error::provider_busy_waiting(detail, wait);
                assert!(!is_auth_shaped(&err.to_string()), "{err}");
                assert!(!is_auth_shaped(err.message()), "{err}");
            }
        }
        for secs in ["401", "403"] {
            let outcome =
                crate::WriteRefusal::DeletionsNotKept.message(&format!("invited busy wait={secs}"));
            assert!(!is_auth_shaped(&outcome), "{outcome}");
        }
        assert!(is_auth_shaped("HTTP 401 Unauthorized"));
        assert!(is_auth_shaped("HTTP 403 wait=5"));
    }

    #[test]
    fn a_save_partly_made_is_a_network_error_with_its_token() {
        let err = Error::partly_saved("members");
        assert!(matches!(&err, Error::Network(m) if m == "partly-saved: members"));
        assert!(err.is_partly_saved());
        assert!(!err.is_provider_busy());
        assert!(!Error::Network("created-may-stand: x".into()).is_partly_saved());
    }

    /// A check-off partly saved after its fields completed the task; one
    /// whose own status request was turned away did not, and nothing else
    /// says either (§9.12, decision 277).
    #[test]
    fn a_status_lands_with_the_fields_unless_it_is_the_step_left() {
        assert!(Error::partly_saved("parent").status_landed());
        assert!(Error::partly_saved("assignees").status_landed());
        assert!(!Error::partly_saved(STATUS_STEP).status_landed());
        assert!(!Error::provider_busy(crate::BusyDetail::TooManyRequests).status_landed());
        assert!(!Error::Network("reset".into()).status_landed());
    }
}
