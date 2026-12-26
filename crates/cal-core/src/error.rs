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

    /// An error that says more than its kind and its text (stage 2-2c): a
    /// refusal, a leftover (a save that stands in part with its step and
    /// cause), a busy provider and the wait it named, a step-wise run's
    /// reason and its invitees; or a request never sent
    /// ([`crate::ErrorClass::Unreached`]), a kind no plain variant has, so it
    /// is always carried (stage 2-2d). Built only from its object
    /// ([`crate::WriteError`], through `From` and the constructors below),
    /// which renders its log text once. Its `Display` starts with
    /// its kind's words, as every other variant's does, so a log line and a
    /// stored row read as they always have.
    #[error("{0}")]
    Write(Carried),
}

/// The facts of [`Error::Write`] and the text rendered from them. Only
/// `From<crate::WriteError>` builds one, so the text never says other than
/// the facts.
#[derive(Debug)]
pub struct Carried {
    error: Box<crate::WriteError>,
    text: String,
}

impl Carried {
    /// What the error says, as its object.
    pub fn error(&self) -> &crate::WriteError {
        &self.error
    }
}

impl std::fmt::Display for Carried {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.error.class.prefix(), self.text)
    }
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
    /// the request wrote nothing (decision 270): a refusal,
    /// [`crate::WriteRefusal::ProviderBusy`], of the kind `forbidden` every
    /// surface reads as "never landed", with the provider's answer and how
    /// far it reaches (`reach`, G7: the adapter knows its provider's limits).
    /// Host code asks [`Self::is_provider_busy`] and never matches a variant.
    /// Only for a request that wrote nothing: an adapter wraps the error of a
    /// later request of a save with [`Self::after_landed`] before any refusal
    /// mapping, which turns a throttle there into a save that stands in part.
    pub fn provider_busy(detail: crate::BusyDetail, reach: crate::BusyReach) -> Self {
        Self::provider_busy_waiting(detail, reach, None)
    }

    /// [`Self::provider_busy`] with the wait the provider named, kept in
    /// whole seconds rounded up (§9.4.5a): a fact of the object the shells
    /// read (`wait_ms`), and the last word of the log text,
    /// `provider-busy: http-429 wait=600`.
    pub fn provider_busy_waiting(
        detail: crate::BusyDetail,
        reach: crate::BusyReach,
        wait: Option<std::time::Duration>,
    ) -> Self {
        Self::from(crate::WriteError {
            refusal: Some(crate::WriteRefusal::ProviderBusy),
            busy: Some(crate::Busy { detail, reach }),
            wait_ms: wait.and_then(crate::write_error::wait_ms_of),
            ..crate::WriteError::new(crate::ErrorClass::Forbidden, "")
        })
    }

    /// A write refused for `refusal`, which certainly changed nothing, as an
    /// error of `class`: the kind the path that met it has always given it
    /// (a CalDAV 409 for a taken UID is a conflict, a zone Exchange cannot
    /// read is a protocol error where it was read). `detail` is the
    /// provider's words behind the refusal: the surfaces may say them, and
    /// the log text writes them behind the token. A busy provider, a series
    /// whose deletions were not kept, a rewrite that would lose occurrences
    /// and a zone the calendar cannot store have constructors of their own,
    /// which carry what they say.
    pub fn refused(
        class: crate::ErrorClass,
        refusal: crate::WriteRefusal,
        detail: impl Into<String>,
    ) -> Self {
        debug_assert!(
            !matches!(
                refusal,
                crate::WriteRefusal::ProviderBusy
                    | crate::WriteRefusal::DeletionsNotKept
                    | crate::WriteRefusal::ExceptionsWouldBeLost
                    | crate::WriteRefusal::SeriesZoneNotStorable
            ),
            "{refusal:?} has a constructor of its own"
        );
        Self::from(crate::WriteError {
            refusal: Some(refusal),
            ..crate::WriteError::new(class, detail)
        })
    }

    /// The server's refusal, where the answer to a write turned it down whole
    /// with this HTTP status ([`crate::WriteRefusal::turned_down_by_status`]):
    /// [`crate::WriteRefusal::ServerRefused`], forbidden, with the status and
    /// the reason the `answer` gives, where it gives one. The one mapping every
    /// adapter's writes use. `None` for any other status, a busy one (429)
    /// among them, whose wait only the adapter knows: those keep the adapter's
    /// own error.
    pub fn turned_down(status: u16, answer: &str) -> Option<Self> {
        (crate::WriteRefusal::turned_down_by_status(status)
            == Some(crate::WriteRefusal::ServerRefused))
        .then(|| Self::server_refused(status, answer))
    }

    /// The refusal of [`Self::turned_down`] for a status that turns a write
    /// down whole at this one provider only (Vikunja's 412).
    pub fn server_refused(status: u16, answer: &str) -> Self {
        Self::refused(
            crate::ErrorClass::Forbidden,
            crate::WriteRefusal::ServerRefused,
            crate::write_refusal::turned_down_words(status, answer),
        )
    }

    /// An update refused because writing the series again would make the
    /// provider drop the occurrences `loss` counts, and the user has not
    /// agreed (decisions 245-253): [`crate::WriteRefusal::ExceptionsWouldBeLost`]
    /// as an error of `class`, the loss its fact, which the surfaces ask
    /// with. The log text writes the loss behind the token,
    /// `exceptions-would-be-lost: slot:2:1`.
    pub fn exceptions_would_be_lost(class: crate::ErrorClass, loss: crate::SeriesLoss) -> Self {
        Self::from(crate::WriteError {
            refusal: Some(crate::WriteRefusal::ExceptionsWouldBeLost),
            loss: Some(loss),
            ..crate::WriteError::new(class, "")
        })
    }

    /// A write refused because the calendar cannot store the series' zone
    /// `zone`, a canonical tzdata name, for the reason `word` names, a
    /// machine word for the log (decision 98a):
    /// [`crate::WriteRefusal::SeriesZoneNotStorable`] as an error of `class`.
    /// The surfaces read the zone out as its city; the log text writes both
    /// behind the token, `series-zone-not-storable: UTC not-on-server`.
    pub fn series_zone_not_storable(
        class: crate::ErrorClass,
        zone: impl Into<String>,
        word: impl Into<String>,
    ) -> Self {
        Self::from(crate::WriteError {
            refusal: Some(crate::WriteRefusal::SeriesZoneNotStorable),
            zone: Some(zone.into()),
            ..crate::WriteError::new(class, word)
        })
    }

    /// A read refused for `refusal`, as an error of `class`; `detail` names
    /// what the provider wanted, in its own words, or for a file too large to
    /// import ([`crate::ReadRefusal::ImportTooLarge`]) the file and its size,
    /// for the log only.
    pub fn read_refused(
        class: crate::ErrorClass,
        refusal: crate::ReadRefusal,
        detail: impl Into<String>,
    ) -> Self {
        Self::from(crate::WriteError {
            read_refusal: Some(refusal),
            ..crate::WriteError::new(class, detail)
        })
    }

    /// A new series written step by step whose deletions could not all be
    /// kept, and that was deleted again, so nothing stands (decisions
    /// 202-213): [`crate::WriteRefusal::DeletionsNotKept`], with the run's
    /// reason `why` ([`crate::step_write`]), whether its invitees may have
    /// heard of it, and what is left of the wait the provider named.
    pub fn deletions_not_kept(why: &str, invited: bool, wait: Option<std::time::Duration>) -> Self {
        Self::from(crate::WriteError {
            refusal: Some(crate::WriteRefusal::DeletionsNotKept),
            why: Some(why.to_owned()),
            invited,
            wait_ms: wait.and_then(crate::write_error::wait_ms_of),
            ..crate::WriteError::new(crate::ErrorClass::Forbidden, "")
        })
    }

    /// A new series that could neither be completed nor deleted again, so it
    /// may stand (decisions 203, 210), or that was left as far as it got
    /// because the host sends the creation again ([`crate::NewEvent::key`]):
    /// [`crate::WriteLeftover::CreatedMayStand`] as a network error, the one
    /// kind that says "this may have landed", with what
    /// [`Self::deletions_not_kept`] carries.
    pub fn created_may_stand(why: &str, invited: bool, wait: Option<std::time::Duration>) -> Self {
        Self::from(crate::WriteError {
            leftover: Some(crate::WriteLeftover::CreatedMayStand),
            why: Some(why.to_owned()),
            invited,
            wait_ms: wait.and_then(crate::write_error::wait_ms_of),
            ..crate::WriteError::new(crate::ErrorClass::Network, "")
        })
    }

    /// A series an earlier try left unfinished ([`crate::NewEvent::resumes`])
    /// and this one cannot finish either: the provider turned a step down for
    /// good. A save that stands in part, stopped by `cause`.
    pub fn left_unfinished(cause: Self) -> Self {
        cause.after_landed(crate::step_write::OCCURRENCES_STEP)
    }

    /// Why the last look at a new series that stands brought no answer
    /// ([`crate::Event::last_look_error`]): the busy provider where one named a
    /// wait that is not over (`answer`, `wait`), so that the account's gate
    /// holds for it, else what the run's log says (`why`).
    pub fn last_look_missed(
        why: &str,
        wait: Option<std::time::Duration>,
        answer: Option<crate::Busy>,
    ) -> Self {
        match (wait, answer) {
            (Some(wait), Some(busy)) => {
                Self::provider_busy_waiting(busy.detail, busy.reach, Some(wait))
            }
            _ => Self::Network(why.to_owned()),
        }
    }

    /// This error with the busy answer behind its wait, where it is a
    /// step-wise run's outcome that still names a wait
    /// ([`crate::WriteError::wait_busy`]): the account's gate then holds as
    /// far as that answer reached (G7). Any other error stays as it is.
    #[must_use]
    pub fn with_wait_busy(self, busy: Option<crate::Busy>) -> Self {
        match self {
            Self::Write(carried) => Self::from(crate::WriteError {
                wait_busy: busy,
                ..*carried.error
            }),
            other => other,
        }
    }

    /// The busy answer behind the wait of a step-wise run's outcome; `None`
    /// for any other error ([`Self::busy`] names a busy refusal's).
    pub fn wait_busy(&self) -> Option<crate::Busy> {
        self.facts().and_then(|facts| facts.wait_busy)
    }

    /// Whether a step-wise run stopped because its provider was busy or gave
    /// no answer, which is no failure of the run's own.
    pub fn waits_for_provider(&self) -> bool {
        self.facts().is_some_and(|facts| {
            let why = facts.why.as_deref();
            facts.wait_busy.is_some()
                || matches!(why, Some(crate::PROVIDER_BUSY | crate::NO_CONNECTION))
        })
    }

    /// What this error says beyond its kind and text, as its object; `None`
    /// for an error that says nothing more.
    pub fn facts(&self) -> Option<&crate::WriteError> {
        match self {
            Self::Write(carried) => Some(carried.error()),
            _ => None,
        }
    }

    /// Whether this error says anything beyond its kind and text: carried
    /// facts, or an OS refusal. True for a request never sent too, which is
    /// always carried; a reader that means "facts beyond a network error"
    /// sets it apart by its class, as `plugin_sdk::auth_error` does.
    pub fn has_facts(&self) -> bool {
        matches!(self, Self::Write(_) | Self::AccessNotGranted(_))
    }

    /// The refusal this error says, if it says one.
    pub fn refusal(&self) -> Option<crate::WriteRefusal> {
        match self {
            Self::Write(carried) => carried.error().refusal,
            Self::AccessNotGranted(_) => Some(crate::WriteRefusal::AccessNotGranted),
            _ => None,
        }
    }

    /// A busy provider's answer and how far it reaches, where this error is
    /// one ([`Self::provider_busy`]).
    pub fn busy(&self) -> Option<crate::Busy> {
        self.facts().and_then(|facts| facts.busy)
    }

    /// The wait the provider named with this error: with a busy refusal, a
    /// series whose deletions were not kept, or a create that may stand.
    /// `None` where it named none.
    pub fn provider_wait(&self) -> Option<std::time::Duration> {
        self.facts().and_then(crate::WriteError::wait)
    }

    /// The log text of this error without the wait the provider named, its
    /// own or its cause's: what a stored refresh failure keeps (stage 2-3g).
    /// A busy provider naming another wait each time is then the same
    /// failure, and no number of seconds reads as a status. Log lines keep
    /// the wait (`Display`). Words a plugin or a provider wrote themselves
    /// stay as they are, a spelled `wait=` too: only a fact is left out.
    pub fn text_without_wait(&self) -> String {
        match self.facts() {
            Some(facts) => {
                let waitless = without_waits(facts);
                if waitless == *facts {
                    self.to_string()
                } else {
                    Self::from(waitless).to_string()
                }
            }
            None => self.to_string(),
        }
    }

    /// Whether this error says the provider is busy (decision 270).
    pub fn is_provider_busy(&self) -> bool {
        self.refusal() == Some(crate::WriteRefusal::ProviderBusy)
    }

    /// A request that never reached the provider: no connection was made
    /// (DESIGN-write-operations.md §4.3), so nothing was changed
    /// ([`crate::Landed::Never`]). Its code is `network` and its `Display` a
    /// network error's; its kind, [`crate::ErrorClass::Unreached`], says it
    /// was never sent.
    pub fn unreached(detail: impl Into<String>) -> Self {
        Self::from(crate::WriteError::new(crate::ErrorClass::Unreached, detail))
    }

    /// What a host says when a moved event could not be read back at its new
    /// place: the move stands, so the save stands in part (decision 277), and
    /// the read's own error says why, as [`Self::after_landed`] reads it — a
    /// busy read as busy, any other with its code, so a surface says it in
    /// words (review rounds 2 and 3 of #309). `read_error` is
    /// [`crate::MovedEvent::read_error`], facts and all; its text is taken
    /// trimmed, as adapters fill it from a provider's raw answer.
    pub fn read_back_failed(read_error: Option<&crate::WriteError>) -> Self {
        let read = match read_error {
            Some(err) => Self::from(crate::WriteError {
                detail: err.detail.trim().to_owned(),
                ..err.clone()
            }),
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
        self.partly_saved_step()
            .is_some_and(|step| step != STATUS_STEP)
    }

    /// Whether this error says a save stands in part (decision 277),
    /// whichever kind carries it.
    pub fn is_partly_saved(&self) -> bool {
        self.landed() == crate::Landed::Partly
    }

    /// The step a save that stands in part stopped at, where this error is
    /// one: `""` where it names none.
    pub fn partly_saved_step(&self) -> Option<&str> {
        self.facts()
            .filter(|facts| facts.leftover == Some(crate::WriteLeftover::PartlySaved))
            .map(|facts| facts.step.as_deref().unwrap_or_default())
    }

    /// Whether the write this error answers changed anything at the
    /// provider ([`crate::WriteError::landed`]): an OS refusal changed
    /// nothing, an error that says nothing more as its kind says.
    pub fn landed(&self) -> crate::Landed {
        match self {
            Self::Write(carried) => carried.error().landed(),
            Self::AccessNotGranted(_) => crate::Landed::Never,
            other => other.class().landed(),
        }
    }

    /// What this error becomes when it met the `step` of a save after an
    /// earlier request of the same save had landed (decision 277): a save
    /// that stands in part ([`crate::WriteLeftover::PartlySaved`]), never an
    /// error a surface reads as "never landed" ([`Self::never_landed`]), so
    /// no surface keeps an editor open whose save would write it twice. Its
    /// `step` names the request that did not land, one word: a task's status
    /// request is [`STATUS_STEP`], which [`Self::status_landed`] reads; the
    /// surfaces name the part a step of [`PARTLY_SAVED_PARTS`] writes, and
    /// any other word is for the log. This error is its `cause`, whatever it
    /// was (Toni, 2026-12-16); its text says the cause's code and words
    /// behind the step (`partly-saved: assignees auth: …`), except for a busy
    /// provider, which the surfaces say as "try the rest later" and whose
    /// wait goes nowhere. What already says something stands (a leftover)
    /// stays as it is. A network error, because it keeps its code on both
    /// shells. An adapter wraps the later request's error with it before any
    /// refusal mapping.
    pub fn after_landed(self, step: &str) -> Self {
        self.leaving(crate::WriteLeftover::PartlySaved, Some(step))
    }

    /// What the lost answer to a request for an online meeting becomes: it may
    /// stand at its provider ([`crate::WriteLeftover::MeetingMayStand`]), and
    /// this error is why nobody knows.
    pub fn meeting_may_stand(self) -> Self {
        self.leaving(crate::WriteLeftover::MeetingMayStand, None)
    }

    /// `leftover` with this error as its cause. What already says something
    /// stands stays as it is, as a network error.
    fn leaving(self, leftover: crate::WriteLeftover, step: Option<&str>) -> Self {
        if let Some(facts) = self.facts().filter(|facts| facts.leftover.is_some()) {
            return Self::from(crate::WriteError {
                class: crate::ErrorClass::Network,
                ..facts.clone()
            });
        }
        Self::from(crate::WriteError {
            leftover: Some(leftover),
            step: step.map(str::to_owned),
            cause: Some(Box::new(self.to_write_error())),
            ..crate::WriteError::new(crate::ErrorClass::Network, "")
        })
    }

    /// [`Self::after_landed`] for a `step` that carries other items' writes (a
    /// moved task's subtasks): one of those items' own save made in part is
    /// said under this step, its cause kept. Its own step would read as where
    /// the whole action stopped (review rounds 2 and 3 of #309).
    pub fn after_others_landed(self, step: &str) -> Self {
        match self.facts() {
            Some(facts) if facts.leftover == Some(crate::WriteLeftover::PartlySaved) => {
                Self::from(crate::WriteError {
                    class: crate::ErrorClass::Network,
                    step: Some(step.to_owned()),
                    ..facts.clone()
                })
            }
            _ => self.after_landed(step),
        }
    }

    /// Whether this error says a write certainly changed nothing at the
    /// provider ([`Self::landed`]): a refusal among its facts, a refusing
    /// kind, or a request never sent — and never a leftover, which says
    /// something stands. A read refusal is decided by its kind, as the shells
    /// decide it. Anything else (a lost answer, an unreadable one, an internal
    /// failure) may have reached the provider. The rule `writeNeverLanded`
    /// (shared/eventWriteError.ts) reads on the shells; both read the `landed`
    /// rows of `writeOutcome.json`.
    pub fn never_landed(&self) -> bool {
        self.landed() == crate::Landed::Never
    }

    /// The kind of this error, as a host hands it on: a host reads it here
    /// and never names a variant. An OS refusal is `forbidden`, its refusal
    /// among its facts ([`Self::to_write_error`]).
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
            Self::Write(carried) => carried.error().class,
        }
    }

    /// The code a host hands this error to a shell under: the desktop's
    /// `CommandError` and the phone's coded errors use these words.
    pub fn code(&self) -> &'static str {
        self.class().code()
    }

    /// The message a host hands this error to a shell with, under
    /// [`Self::code`] (stage 2-3d, G10): its object
    /// ([`Self::to_write_error`]) as compact JSON, on the desktop
    /// (`CommandError`) and on the phone (`StoreError::Core`) alike. The
    /// shells read it with the core's rules ([`crate::shell_error`]), never
    /// its text: the class crosses even where Expo drops the code on iOS,
    /// and a detail that happens to be JSON sits inside `detail`, so it is
    /// never read as an error of its own. Compact JSON holds no raw new
    /// line, so Expo's `\n→ Caused by: ` before it is never inside it.
    pub fn shell_message(&self) -> String {
        // An object of strings, words, numbers and flags always serializes;
        // its log text stands in where it would not.
        serde_json::to_string(&self.to_write_error()).unwrap_or_else(|_| self.to_string())
    }

    /// This error as one object: what crosses the plugin boundary, and what
    /// `From` reads back into the same error. Carried facts as they are; an
    /// OS refusal as the refusal it is, with its detail; any other error as
    /// its kind and its text.
    pub fn to_write_error(&self) -> crate::WriteError {
        match self {
            Self::Write(carried) => carried.error().clone(),
            Self::AccessNotGranted(m) => crate::WriteError {
                refusal: Some(crate::WriteRefusal::AccessNotGranted),
                ..crate::WriteError::new(crate::ErrorClass::Forbidden, m.clone())
            },
            other => crate::WriteError::new(other.class(), other.message()),
        }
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
            Self::Write(carried) => &carried.text,
        }
    }
}

/// An error object with no wait left in it, its cause's neither
/// ([`Error::text_without_wait`]).
fn without_waits(error: &crate::WriteError) -> crate::WriteError {
    crate::WriteError {
        wait_ms: None,
        cause: error
            .cause
            .as_deref()
            .map(|cause| Box::new(without_waits(cause))),
        ..error.clone()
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
/// matches (`BusyDetail` words, tested), and a stored row never carries the
/// wait it named ([`Error::text_without_wait`]), whose seconds could read as
/// a status (`wait=401`). A wait a plugin only spells in its words is read
/// as any other text: a spelled marker says nothing (stage 2-2c).
pub fn is_auth_shaped(error: &str) -> bool {
    let lower = error.to_lowercase();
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
/// words): a task's people, section and parent, a contact group's members, and
/// a contact's photo. Any other step reads as "partly saved" alone — [`STATUS_STEP`]
/// too, which stands for a request before the status as well while the
/// status is still due (Todoist's section move; review round 2 of #309).
pub const PARTLY_SAVED_PARTS: [&str; 5] = [
    ASSIGNEES_STEP,
    SECTION_STEP,
    PARENT_STEP,
    MEMBERS_STEP,
    PHOTO_STEP,
];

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
/// The step that hangs its picture on a new contact.
pub const PHOTO_STEP: &str = "photo";

/// The core error an error object names, read through
/// [`crate::WriteError::normalized`]: one that says nothing beyond its kind
/// is the plain variant of its kind with its text, so every fallback that
/// matches a variant (an adapter's `Unsupported`) keeps matching — except a
/// request never sent, which no plain variant holds, so it is
/// [`Error::Write`] and never matches `Error::Network`; a
/// forbidden OS refusal is [`Error::AccessNotGranted`]; any other fact, an
/// OS refusal under another kind included, makes it [`Error::Write`], its
/// text rendered once. A sync backend's storage failure is an internal
/// error.
impl From<crate::WriteError> for Error {
    fn from(err: crate::WriteError) -> Self {
        use crate::ErrorClass as C;
        let mut err = err.normalized();
        if err.class == C::Io {
            err.class = C::Internal;
        }
        if err.class == C::Forbidden && err.refusal == Some(crate::WriteRefusal::AccessNotGranted) {
            return Self::AccessNotGranted(err.detail);
        }
        if err.has_facts() {
            let text = err.render();
            return Self::Write(Carried {
                error: Box::new(err),
                text,
            });
        }
        let detail = err.detail;
        match err.class {
            C::Auth => Self::Authentication(detail),
            C::Forbidden => Self::Forbidden(detail),
            C::NotFound => Self::NotFound(detail),
            C::Conflict => Self::Conflict(detail),
            // An unreached error has facts, so it is carried above.
            C::Network | C::Unreached => Self::Network(detail),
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
    use crate::{BusyDetail, BusyReach, ErrorClass, ReadRefusal, WriteError, WriteRefusal};

    #[test]
    fn a_run_waits_for_a_busy_or_silent_provider_only() {
        let stopped = |why: &str| Error::created_may_stand(why, false, None);
        for why in [crate::PROVIDER_BUSY, crate::NO_CONNECTION] {
            assert!(stopped(why).waits_for_provider(), "{why}");
        }
        for why in [crate::OUT_OF_TIME, crate::INVITATION, "http-500"] {
            assert!(!stopped(why).waits_for_provider(), "{why}");
        }
        assert!(!Error::Network("reset".into()).waits_for_provider());
    }

    /// A busy provider is a refusal by its facts: busy, never landed, how
    /// far it reaches, its log text.
    #[test]
    fn a_busy_provider_is_a_refusal_by_its_facts() {
        let err = Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Family);
        assert!(matches!(&err, Error::Write(_)), "{err:?}");
        assert_eq!(err.class(), ErrorClass::Forbidden);
        assert_eq!(err.message(), "provider-busy: http-429");
        assert!(err.is_provider_busy());
        assert!(err.never_landed());
        assert_eq!(err.refusal(), Some(WriteRefusal::ProviderBusy));
        assert_eq!(
            err.busy(),
            Some(crate::Busy {
                detail: BusyDetail::TooManyRequests,
                reach: BusyReach::Family
            })
        );
        assert_eq!(err.provider_wait(), None);
        let waiting = Error::provider_busy_waiting(
            BusyDetail::RateLimit,
            BusyReach::Account,
            Some(std::time::Duration::from_millis(119_001)),
        );
        assert_eq!(waiting.message(), "provider-busy: rate-limit wait=120");
        assert_eq!(
            waiting.provider_wait(),
            Some(std::time::Duration::from_secs(120))
        );
    }

    /// An error says what it is by its facts or not at all: one that says
    /// nothing beyond its kind is its kind's plain variant, so every
    /// fallback that matches a variant keeps matching; an OS refusal is
    /// the refusal it is; any fact makes it carried.
    #[test]
    fn an_error_without_facts_is_its_plain_variant() {
        for (class, plain) in [
            (ErrorClass::Auth, "Authentication(\"x\")"),
            (ErrorClass::Forbidden, "Forbidden(\"x\")"),
            (ErrorClass::NotFound, "NotFound(\"x\")"),
            (ErrorClass::Conflict, "Conflict(\"x\")"),
            (ErrorClass::Network, "Network(\"x\")"),
            (ErrorClass::Protocol, "Protocol(\"x\")"),
            (ErrorClass::InvalidInput, "InvalidInput(\"x\")"),
            (ErrorClass::Unsupported, "Unsupported(\"x\")"),
            (ErrorClass::Internal, "Internal(\"x\")"),
            (ErrorClass::Io, "Internal(\"x\")"),
        ] {
            let err = Error::from(WriteError::new(class, "x"));
            assert_eq!(format!("{err:?}"), plain);
            assert!(!err.has_facts());
            // Facts that do not hold without a marker leave it plain too.
            let stray = Error::from(WriteError {
                wait_ms: Some(5000),
                why: Some("time".into()),
                invited: true,
                ..WriteError::new(class, "x")
            });
            assert_eq!(format!("{stray:?}"), plain);
        }
        let os = Error::from(WriteError {
            refusal: Some(WriteRefusal::AccessNotGranted),
            ..WriteError::new(ErrorClass::Forbidden, "calendar")
        });
        assert!(
            matches!(&os, Error::AccessNotGranted(m) if m == "calendar"),
            "{os:?}"
        );
        let carried = Error::refused(ErrorClass::Protocol, WriteRefusal::AccessNotGranted, "x");
        assert!(matches!(&carried, Error::Write(_)), "{carried:?}");
        assert_eq!(carried.message(), "access-not-granted: x");
    }

    /// Every error comes back from its object as the same error: a plain
    /// one as its variant, an OS refusal as the refusal, a carried one with
    /// the same facts and text.
    #[test]
    fn every_error_comes_back_from_its_object_as_the_same_error() {
        let wait = Some(std::time::Duration::from_secs(30));
        for err in [
            Error::Authentication("a".into()),
            Error::Forbidden("b".into()),
            Error::NotFound("c".into()),
            Error::Conflict("d".into()),
            Error::Network("e".into()),
            Error::Protocol("f".into()),
            Error::InvalidInput("".into()),
            Error::Unsupported("h".into()),
            Error::Internal("i".into()),
            Error::AccessNotGranted("calendar".into()),
            Error::Authentication("e".into()).after_landed("assignees"),
            Error::unreached("j"),
            Error::provider_busy_waiting(BusyDetail::ServerBusy, BusyReach::Account, wait),
            Error::refused(ErrorClass::Conflict, WriteRefusal::UidTaken, "uid-1"),
            Error::read_refused(ErrorClass::Auth, ReadRefusal::TokenRefused, "users"),
            Error::deletions_not_kept("busy", true, wait),
            Error::created_may_stand("time", false, None),
            Error::last_look_missed("time", None, None),
            Error::last_look_missed(
                "busy",
                wait,
                Some(crate::Busy {
                    detail: BusyDetail::ServerBusy,
                    reach: BusyReach::Account,
                }),
            ),
        ] {
            let back = Error::from(err.to_write_error());
            assert_eq!(format!("{back:?}"), format!("{err:?}"));
            assert_eq!(back.to_string(), err.to_string());
        }
    }

    /// A carried error reads in a log and a stored row as the same text
    /// with its kind's words in front, the words every plain error of that
    /// kind has.
    #[test]
    fn a_carried_error_reads_as_its_kind_always_has() {
        for class in [
            ErrorClass::Auth,
            ErrorClass::Forbidden,
            ErrorClass::NotFound,
            ErrorClass::Conflict,
            ErrorClass::Network,
            ErrorClass::Protocol,
            ErrorClass::InvalidInput,
            ErrorClass::Unsupported,
            ErrorClass::Internal,
        ] {
            let plain = Error::from(WriteError::new(class, "x"));
            let carried = Error::refused(class, WriteRefusal::ServerRefused, "x");
            assert_eq!(plain.to_string(), format!("{}: x", class.prefix()));
            assert_eq!(
                carried.to_string(),
                format!("{}: server-refused: x", class.prefix())
            );
        }
        let busy = Error::provider_busy_waiting(
            BusyDetail::TooManyRequests,
            BusyReach::Family,
            Some(std::time::Duration::from_secs(600)),
        );
        assert_eq!(
            busy.to_string(),
            "access denied: provider-busy: http-429 wait=600"
        );
        assert_eq!(
            Error::created_may_stand("busy", true, Some(std::time::Duration::from_secs(30)))
                .to_string(),
            "network error: created-may-stand: invited busy wait=30"
        );
    }

    /// A step-wise run's outcome: a refusal or a leftover by its facts, its
    /// reason, its invitees and its wait.
    #[test]
    fn a_step_wise_outcome_says_its_reason_by_its_facts() {
        let wait = Some(std::time::Duration::from_millis(41_001));
        let not_kept = Error::deletions_not_kept(crate::PROVIDER_BUSY, true, wait);
        assert_eq!(not_kept.class(), ErrorClass::Forbidden);
        assert!(not_kept.never_landed());
        assert_eq!(
            not_kept.message(),
            "deletions-not-kept: invited busy wait=42"
        );
        let facts = not_kept.facts().unwrap();
        assert_eq!(
            (
                facts.why.as_deref(),
                facts.invited,
                not_kept.provider_wait()
            ),
            (
                Some(crate::PROVIDER_BUSY),
                true,
                Some(std::time::Duration::from_secs(42))
            )
        );
        let stands = Error::created_may_stand("create-answer-lost", false, None);
        assert_eq!(stands.class(), ErrorClass::Network);
        assert!(!stands.never_landed());
        assert_eq!(stands.message(), "created-may-stand: create-answer-lost");
        assert_eq!(
            stands.facts().unwrap().leftover,
            Some(crate::WriteLeftover::CreatedMayStand)
        );
    }

    /// A read refusal says nothing landed only where its kind refuses, as
    /// the shells read it; a text that spells a leftover is no leftover.
    #[test]
    fn a_read_refusal_and_a_spelled_leftover_are_read_by_their_kind() {
        use crate::ReadRefusal;
        let forbidden = Error::read_refused(ErrorClass::Forbidden, ReadRefusal::TokenRefused, "x");
        assert!(forbidden.never_landed());
        let network = Error::read_refused(ErrorClass::Network, ReadRefusal::TokenRefused, "x");
        assert!(!network.never_landed());
        let spelled = Error::Forbidden("created-may-stand: time".into());
        assert!(spelled.never_landed());
        assert_eq!(
            spelled.after_landed("move").message(),
            "partly-saved: move forbidden: created-may-stand: time"
        );
    }

    /// A busy provider is said by the facts, whichever kind carries them,
    /// and never by a text that merely spells its token.
    #[test]
    fn only_the_facts_say_the_provider_is_busy() {
        let busy = Error::provider_busy(BusyDetail::RateLimit, BusyReach::Account);
        for class in [
            ErrorClass::Forbidden,
            ErrorClass::Network,
            ErrorClass::Protocol,
        ] {
            let err = Error::from(WriteError {
                class,
                ..busy.to_write_error()
            });
            assert!(err.is_provider_busy(), "{err:?}");
        }
        for err in [
            Error::Authentication("rateLimitExceeded".into()),
            Error::refused(
                ErrorClass::Forbidden,
                WriteRefusal::ServerRefused,
                "ErrorServerBusy",
            ),
            Error::Protocol("Google HTTP 429: too many".into()),
            Error::Forbidden("provider-busy: rate-limit".into()),
            Error::Network("provider-busy: server-busy".into()),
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
            Error::provider_busy(BusyDetail::RateLimit, BusyReach::Family),
            Error::provider_busy(BusyDetail::ServerBusy, BusyReach::Account),
        ] {
            let busy = busy.after_landed("move");
            assert_eq!(busy.class(), ErrorClass::Network, "{busy:?}");
            assert_eq!(busy.message(), "partly-saved: move", "{busy:?}");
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
        let stands = Error::created_may_stand("time", false, None).after_landed("move");
        assert_eq!(
            (stands.class(), stands.message()),
            (ErrorClass::Network, "created-may-stand: time")
        );
        assert!(stands.facts().is_some_and(|facts| facts.leftover.is_some()));
        let forbidden = Error::from(WriteError {
            class: ErrorClass::Forbidden,
            ..Error::created_may_stand("time", true, None).to_write_error()
        })
        .after_landed("move");
        assert_eq!(
            (forbidden.class(), forbidden.message()),
            (ErrorClass::Network, "created-may-stand: invited time")
        );
        // So does a save that stands in part, its step and cause kept.
        let first = Error::Authentication("no".into()).after_landed(MEMBERS_STEP);
        let partly = Error::from(WriteError {
            class: ErrorClass::Forbidden,
            ..first.to_write_error()
        })
        .after_landed("move");
        assert_eq!(partly.class(), ErrorClass::Network);
        assert_eq!(partly.message(), "partly-saved: members auth: no");
        assert_eq!(partly.partly_saved_step(), Some(MEMBERS_STEP));
        // A text that merely spells one is a cause like any other.
        let spelled = Error::Forbidden("partly-saved: members".into()).after_landed("move");
        assert_eq!(
            spelled.message(),
            "partly-saved: move forbidden: partly-saved: members"
        );
        assert_eq!(spelled.partly_saved_step(), Some("move"));
        for err in [
            Error::Authentication("token refused".into()),
            Error::refused(ErrorClass::Forbidden, WriteRefusal::ServerRefused, "x"),
            Error::AccessNotGranted("calendar".into()),
            Error::NotFound("gone".into()),
            Error::Conflict("etag".into()),
            Error::InvalidInput("bad".into()),
            Error::Unsupported("no".into()),
            Error::Internal("oops".into()),
            Error::Protocol("unreadable".into()),
            Error::Network("timed out".into()),
        ] {
            let was = format!("{} {}: {}", "move", err.code(), err.to_write_error().text());
            let cause = err.to_write_error();
            let after = err.after_landed("move");
            assert_eq!(after.class(), ErrorClass::Network, "{was}: {after:?}");
            assert!(!after.never_landed(), "{was}");
            assert_eq!(after.landed(), crate::Landed::Partly, "{was}");
            assert_eq!(after.refusal(), None, "{was}");
            assert!(after.is_partly_saved(), "{was}");
            assert_eq!(after.partly_saved_step(), Some("move"), "{was}");
            // The cause is what went wrong, and the text says its code and
            // words behind the step.
            assert_eq!(
                after.facts().and_then(|facts| facts.cause.as_deref()),
                Some(&cause),
                "{was}"
            );
            assert_eq!(after.message(), format!("partly-saved: {was}"));
        }
    }

    /// An OS refusal met after a landed step keeps its refusal in the cause,
    /// as every host hands it on, so a shell says why in the refusal's own
    /// words (stage 2-2a); the log text names it by its token.
    #[test]
    fn an_os_refusal_after_a_landed_step_keeps_its_refusal() {
        let after = Error::AccessNotGranted("calendar".into()).after_landed("move");
        assert_eq!(
            after
                .facts()
                .and_then(|facts| facts.cause.as_deref())
                .and_then(|cause| cause.refusal),
            Some(WriteRefusal::AccessNotGranted)
        );
        assert_eq!(
            after.message(),
            "partly-saved: move forbidden: access-not-granted: calendar"
        );
    }

    /// A host hands every error on as its object, in compact JSON: a plain
    /// one as its kind and its own text, an OS refusal as the refusal it is
    /// under `forbidden`, one without text without a detail. Text that is
    /// JSON itself, quotes, a new line and Expo's own words stay inside the
    /// detail, and the message holds no raw new line.
    #[test]
    fn the_shell_message_is_the_object() {
        for (err, message) in [
            (
                Error::Authentication("a".into()),
                r#"{"class":"auth","detail":"a"}"#,
            ),
            (
                Error::Forbidden("b".into()),
                r#"{"class":"forbidden","detail":"b"}"#,
            ),
            (Error::NotFound(String::new()), r#"{"class":"not_found"}"#),
            (
                Error::Conflict("d".into()),
                r#"{"class":"conflict","detail":"d"}"#,
            ),
            (
                Error::Network("e".into()),
                r#"{"class":"network","detail":"e"}"#,
            ),
            (
                Error::Protocol("f".into()),
                r#"{"class":"protocol","detail":"f"}"#,
            ),
            (
                Error::InvalidInput("g".into()),
                r#"{"class":"invalid_input","detail":"g"}"#,
            ),
            (
                Error::Unsupported("h".into()),
                r#"{"class":"unsupported","detail":"h"}"#,
            ),
            (
                Error::Internal("i".into()),
                r#"{"class":"internal","detail":"i"}"#,
            ),
            (
                Error::AccessNotGranted("calendar".into()),
                r#"{"class":"forbidden","detail":"calendar","refusal":"access-not-granted"}"#,
            ),
            (
                Error::unreached("connection refused"),
                r#"{"class":"unreached","detail":"connection refused"}"#,
            ),
            (
                Error::Protocol("HTTP 400: {\"error\":\"invalid_grant\"}".into()),
                r#"{"class":"protocol","detail":"HTTP 400: {\"error\":\"invalid_grant\"}"}"#,
            ),
            (
                Error::Internal("two\nlines → Caused by: Büro".into()),
                r#"{"class":"internal","detail":"two\nlines → Caused by: Büro"}"#,
            ),
        ] {
            assert_eq!(err.shell_message(), message, "{err:?}");
            assert!(!err.shell_message().contains('\n'), "{err:?}");
            assert_eq!(err.class().code(), err.code(), "{err:?}");
            let object: crate::WriteError = serde_json::from_str(&err.shell_message()).unwrap();
            assert_eq!(object, err.to_write_error(), "{err:?}");
        }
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
                Error::Authentication("token refused".into()).after_landed("assignees"),
                "network error: partly-saved: assignees auth: token refused",
            ),
            (Error::unreached("refused"), "network error: refused"),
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
        let busy = Error::provider_busy(BusyDetail::RateLimit, BusyReach::Family).to_write_error();
        assert_eq!(
            Error::read_back_failed(Some(&busy)).message(),
            "partly-saved: read-back"
        );
        let gone = Error::NotFound("event gone".into()).to_write_error();
        assert_eq!(
            Error::read_back_failed(Some(&gone)).message(),
            "partly-saved: read-back not_found: event gone"
        );
        // An OS refusal keeps its refusal in the cause, as every host hands
        // it on; the log text names it by its token.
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
            Error::Forbidden("b".into()),
            Error::NotFound("c".into()),
            Error::Conflict("d".into()),
            Error::Network("e".into()),
            Error::Protocol("f".into()),
            Error::InvalidInput("".into()),
            Error::Unsupported("h".into()),
            Error::Internal("i".into()),
        ] {
            let object = err.to_write_error();
            assert_eq!(object.class, err.class(), "{err:?}");
            assert_eq!(object.detail, err.message(), "{err:?}");
            assert!(!object.has_facts(), "{err:?}");
            assert_eq!(format!("{:?}", Error::from(object)), format!("{err:?}"));
        }
        let os = Error::AccessNotGranted("calendar".into()).to_write_error();
        assert_eq!(
            (os.class, os.refusal, os.detail.as_str()),
            (
                ErrorClass::Forbidden,
                Some(WriteRefusal::AccessNotGranted),
                "calendar"
            )
        );
    }

    /// A status lands with the fields whatever the cause of a later step,
    /// and never when the status step itself failed: the step is its own
    /// fact, never a word of the text.
    #[test]
    fn the_step_is_read_before_the_cause() {
        let busy = Error::provider_busy(BusyDetail::RateLimit, BusyReach::Account);
        assert!(Error::Authentication("no".into())
            .after_landed(ASSIGNEES_STEP)
            .status_landed());
        assert!(!Error::Authentication("no".into())
            .after_landed(STATUS_STEP)
            .status_landed());
        assert!(!busy.after_landed(STATUS_STEP).status_landed());
        let status = Error::Authentication("no".into()).after_landed(STATUS_STEP);
        assert_eq!(status.message(), "partly-saved: status auth: no");
        assert_eq!(status.partly_saved_step(), Some(STATUS_STEP));
        // A save that names no step stands in part at an unnamed one, which
        // is not the status.
        let unnamed = Error::from(WriteError {
            leftover: Some(crate::WriteLeftover::PartlySaved),
            ..WriteError::new(ErrorClass::Network, "status")
        });
        assert_eq!(unnamed.message(), "partly-saved");
        assert_eq!(unnamed.partly_saved_step(), Some(""));
        assert!(unnamed.status_landed());
    }

    /// The error a row's input is: its error object, which must log as the
    /// row's `log` and cross as its `wire` under its `code`. Every row of
    /// these sections has one.
    fn row_error(row: &serde_json::Value) -> Error {
        let log = row["log"].as_str().unwrap();
        let object = serde_json::from_value::<WriteError>(row["error"].clone())
            .unwrap_or_else(|err| panic!("{log} carries no error object: {err}"));
        let err = Error::from(object);
        assert_eq!(
            (
                err.code(),
                err.to_write_error().text().as_str(),
                err.shell_message().as_str()
            ),
            (
                row["code"].as_str().unwrap(),
                log,
                row["wire"].as_str().unwrap()
            )
        );
        err
    }

    /// A row's error as a host hands it to a shell.
    fn handed(row: &serde_json::Value) -> crate::HandedError {
        crate::HandedError {
            code: row["code"].as_str().map(str::to_owned),
            message: row["wire"].as_str().unwrap().to_owned(),
        }
    }

    /// The rows of `section` of `writeOutcome.json`.
    fn shared_rows(section: &str) -> Vec<serde_json::Value> {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        fixture[section].as_array().unwrap().clone()
    }

    /// What a later request's error becomes after an earlier one of the save
    /// landed (decision 277), as both shells ask it through the core's door
    /// (`writeOutcome.json`; `afterLanded` in `shared/eventWriteError.ts`):
    /// the rule itself where the step carries no other items' writes.
    #[test]
    fn the_shared_rows_say_what_a_landed_save_leaves() {
        let rows = shared_rows("after_landed");
        assert!(rows.len() >= 27, "the fixture lost its rows");
        for row in &rows {
            let log = row["log"].as_str().unwrap();
            let step = row["step"].as_str().unwrap();
            let others = row["others"].as_bool().unwrap();
            let err = row_error(row);
            let expected: WriteError = serde_json::from_value(row["after_error"].clone()).unwrap();
            assert_eq!(expected.text(), row["after_log"].as_str().unwrap(), "{log}");
            let after = crate::shell_error::after_landed(&handed(row), step, others);
            assert_eq!(after.code.as_deref(), Some("network"), "{log}");
            let read = crate::read_shell_error(&after);
            assert_eq!(read.error.as_ref(), Some(&expected), "{log}");
            assert_ne!(read.landed, crate::Landed::Never, "{log}");
            if !others {
                let after = err.after_landed(step);
                assert_eq!(after.to_write_error(), expected, "{log}");
                assert!(!after.never_landed(), "{log}");
            }
        }
        assert!(rows.iter().any(|row| row["others"] == true));
    }

    /// Whether a failed task save completed its status anyway, as both shells
    /// read the same rows through the core's door (`writeOutcome.json`;
    /// `writeStatusLanded` in `shared/eventWriteError.ts`).
    #[test]
    fn the_shared_rows_say_when_a_status_landed() {
        let rows = shared_rows("status_landed");
        assert!(rows.len() >= 10, "the fixture lost its rows");
        for row in &rows {
            let log = row["log"].as_str().unwrap();
            let landed = row["status_landed"].as_bool().unwrap();
            assert_eq!(row_error(row).status_landed(), landed, "{log}");
            assert_eq!(
                crate::read_shell_error(&handed(row)).status_landed,
                landed,
                "{log}"
            );
        }
        assert!(rows
            .iter()
            .any(|row| row["log"] == format!("partly-saved: {STATUS_STEP}")));
    }

    /// The steps whose part the surfaces name are the core's constants
    /// (`writeOutcome.json`; `src/state/eventWriteError.test.ts` renders
    /// each one): a renamed step fails here or there, never in silence.
    #[test]
    fn the_shared_rows_name_the_steps_a_surface_names() {
        let parts: Vec<String> = shared_rows("partly_saved_parts")
            .iter()
            .map(|part| part.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(parts, PARTLY_SAVED_PARTS);
    }

    /// The rows both shells decide whether a write landed by
    /// (`writeOutcome.json`; `src/state/eventWriteError.test.ts` reads them
    /// too), each carried under the code a host gives it and read through
    /// the core's door.
    #[test]
    fn the_shared_rows_say_what_landed() {
        let rows = shared_rows("landed");
        assert!(rows.len() >= 25, "the fixture lost its rows");
        for row in &rows {
            let log = row["log"].as_str().unwrap();
            let landed: crate::Landed = serde_json::from_value(row["landed"].clone()).unwrap();
            let err = row_error(row);
            assert_eq!(err.landed(), landed, "{log}");
            assert_eq!(err.never_landed(), landed == crate::Landed::Never, "{log}");
            assert_eq!(
                crate::read_shell_error(&handed(row)).landed,
                landed,
                "{log}"
            );
        }
        // An OS refusal crosses as forbidden with its refusal: never landed.
        let os = Error::AccessNotGranted("calendars".into());
        assert_eq!(os.code(), "forbidden");
        assert!(os.never_landed());
    }

    #[test]
    fn a_busy_text_never_reads_as_a_login_problem() {
        for detail in BusyDetail::ALL {
            let err = Error::provider_busy(detail, BusyReach::Account);
            assert!(!is_auth_shaped(&err.to_string()), "{err}");
            assert!(!is_auth_shaped(err.message()), "{err}");
            // A row keeps no wait, so its seconds never read as a status:
            // not even 401 or 403.
            for secs in [401, 403, 1403, 4030, 4011] {
                let wait = Some(std::time::Duration::from_secs(secs));
                let err = Error::provider_busy_waiting(detail, BusyReach::Account, wait);
                let stored = err.text_without_wait();
                assert!(!is_auth_shaped(&stored), "{stored}");
            }
        }
        for secs in [401, 403] {
            let wait = Some(std::time::Duration::from_secs(secs));
            let outcome = Error::deletions_not_kept(crate::PROVIDER_BUSY, true, wait);
            let stored = outcome.text_without_wait();
            assert!(!is_auth_shaped(&stored), "{stored}");
        }
        assert!(is_auth_shaped("HTTP 401 Unauthorized"));
        assert!(is_auth_shaped("HTTP 403 wait=5"));
        // A wait a plugin only spells is read as any other text (2-2c): only
        // the wait the core carries as a fact stays out of a stored row.
        assert!(is_auth_shaped("network error: timeout wait=401"));
    }

    #[test]
    fn a_stored_text_is_the_log_text_without_its_wait() {
        let busy = |secs: Option<u64>| {
            Error::provider_busy_waiting(
                BusyDetail::ServerBusy,
                BusyReach::Account,
                secs.map(std::time::Duration::from_secs),
            )
        };
        assert!(busy(Some(30)).to_string().ends_with(" wait=30"));
        assert_eq!(busy(Some(30)).text_without_wait(), busy(None).to_string());
        assert_eq!(
            busy(Some(30)).text_without_wait(),
            busy(Some(25)).text_without_wait()
        );
        // The facts keep the wait; only the stored words leave it out.
        assert_eq!(
            busy(Some(30)).provider_wait(),
            Some(std::time::Duration::from_secs(30))
        );
        let wait = Some(std::time::Duration::from_secs(42));
        let kept = |wait| Error::deletions_not_kept(crate::PROVIDER_BUSY, true, wait);
        assert_eq!(kept(wait).text_without_wait(), kept(None).to_string());
        let stands = |wait| Error::created_may_stand(crate::PROVIDER_BUSY, false, wait);
        assert_eq!(stands(wait).text_without_wait(), stands(None).to_string());
        // A save that stands in part keeps its cause's wait as a fact: the
        // stored text leaves that out too.
        let partly = |wait| kept(wait).after_landed("event");
        assert!(
            partly(wait).to_string().ends_with(" wait=42"),
            "{}",
            partly(wait)
        );
        assert_eq!(partly(wait).text_without_wait(), partly(None).to_string());
        // An error without a wait is its log text as it is.
        for err in [
            busy(None),
            Error::AccessNotGranted("calendars".into()),
            Error::Network("down wait=5".into()),
        ] {
            assert_eq!(err.text_without_wait(), err.to_string());
        }
    }

    #[test]
    fn a_save_partly_made_is_a_network_error_with_its_token() {
        let err = Error::provider_busy(BusyDetail::RateLimit, BusyReach::Account)
            .after_landed(MEMBERS_STEP);
        assert_eq!(err.class(), ErrorClass::Network);
        assert_eq!(err.message(), "partly-saved: members");
        assert_eq!(err.to_string(), "network error: partly-saved: members");
        assert!(err.is_partly_saved());
        assert!(!err.is_provider_busy());
        assert!(!Error::created_may_stand("x", false, None).is_partly_saved());
    }

    /// A request never sent has a network error's code and words, and its
    /// own kind, which says that nothing was changed.
    #[test]
    fn a_request_never_sent_is_a_network_error_that_changed_nothing() {
        let err = Error::unreached("connection refused");
        assert!(matches!(&err, Error::Write(_)), "{err:?}");
        assert_eq!(err.class(), ErrorClass::Unreached);
        assert_eq!(err.code(), "network");
        assert_eq!(err.message(), "connection refused");
        assert_eq!(
            err.shell_message(),
            r#"{"class":"unreached","detail":"connection refused"}"#
        );
        assert_eq!(err.to_string(), "network error: connection refused");
        assert_eq!(err.landed(), crate::Landed::Never);
        assert!(err.never_landed());
        assert!(err.has_facts());
        assert_eq!(err.refusal(), None);
        // Its object comes back as itself, never folded into a plain network
        // error.
        let back = Error::from(err.to_write_error());
        assert_eq!(back.class(), ErrorClass::Unreached);
        // Met after a landed step, it is the cause of a save made in part.
        let after = err.after_landed("parent");
        assert_eq!(after.landed(), crate::Landed::Partly);
        assert_eq!(
            after.message(),
            "partly-saved: parent network: connection refused"
        );
    }

    /// A check-off partly saved after its fields completed the task; one
    /// whose own status request was turned away did not, and nothing else
    /// says either (§9.12, decision 277).
    #[test]
    fn a_status_lands_with_the_fields_unless_it_is_the_step_left() {
        let busy = || Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account);
        assert!(busy().after_landed(PARENT_STEP).status_landed());
        assert!(busy().after_landed(ASSIGNEES_STEP).status_landed());
        assert!(!busy().after_landed(STATUS_STEP).status_landed());
        assert!(
            !Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account).status_landed()
        );
        assert!(!Error::Network("reset".into()).status_landed());
    }
}
