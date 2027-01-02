//! A core error as data (DESIGN-write-operations.md §9.5): its kind, which a
//! host reads instead of naming a variant (stage 2-2a), the one object that
//! carries it with its text between plugin and host (stage 2-2b), and what it
//! says beyond its kind (stage 2-2c): a refusal, a leftover, a busy provider
//! and the wait it named, a step-wise run's reason; and whether it landed
//! (stage 2-2d): a save that stands in part with its step and its cause, a
//! request never sent ([`ErrorClass::Unreached`]), read as [`Landed`]. The
//! shells read the object itself (stage 2-3d, [`crate::Error::shell_message`],
//! [`crate::shell_error`]); the one renderer of its log text lives here too
//! ([`WriteError::render`]).

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{BusyDetail, ReadRefusal, WriteLeftover, WriteRefusal};

/// The kind of an error, as a host hands it to a shell: the word
/// [`Self::code`] gives, which is also its name on the plugin wire and in
/// the object the shells read (but for [`Self::Unreached`], which crosses
/// the plugin wire and the shells' object as `unreached` and is handed to a
/// shell under the code `network`). The core's [`crate::Error`] says its own
/// with [`crate::Error::class`], so a host reads the kind without naming a
/// variant, and a new variant costs no host an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ErrorClass {
    /// The provider refused the login.
    Auth,
    /// The provider, or the operating system, refused the request.
    Forbidden,
    /// What the request named is not there.
    NotFound,
    /// The row changed underneath the request (an ETag or precondition).
    Conflict,
    /// The answer was lost on the way, or the request may still stand.
    Network,
    /// The request never reached the provider: no connection was made, so
    /// it changed nothing ([`Landed::Never`], DESIGN-write-operations.md
    /// §4.3). Its code and its log text are a network error's; the queue and
    /// the shells tell it apart by its kind. It has no plain variant in the
    /// core: only [`crate::Error::Write`] holds it
    /// ([`crate::Error::unreached`]).
    Unreached,
    /// The provider answered with something unreadable.
    Protocol,
    /// The request itself was not valid.
    InvalidInput,
    /// The adapter cannot do this.
    Unsupported,
    /// Anything else that went wrong on this side.
    Internal,
    /// A sync backend's local storage failed. Only a sync error is of this
    /// kind; [`crate::Error::class`] never says it, and a core error read
    /// from it is internal.
    Io,
}

impl ErrorClass {
    /// The word a host hands an error of this kind to a shell under: the
    /// desktop's `CommandError` code and the phone's coded errors.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::Network | Self::Unreached => "network",
            Self::Protocol => "protocol",
            Self::InvalidInput => "invalid_input",
            Self::Unsupported => "unsupported",
            Self::Internal => "internal",
            Self::Io => "io",
        }
    }

    /// The words a core error of this kind starts its `Display` with: a log
    /// line, and the text a failed refresh row keeps. One per kind, the same
    /// for an error that says more than its kind ([`crate::Error::Write`]).
    /// A sync backend's storage failure reads as an internal one.
    pub(crate) const fn prefix(self) -> &'static str {
        match self {
            Self::Auth => "authentication failed",
            Self::Forbidden => "access denied",
            Self::NotFound => "resource not found",
            Self::Conflict => "conflict (ETag / precondition failed)",
            Self::Network | Self::Unreached => "network error",
            Self::Protocol => "protocol error",
            Self::InvalidInput => "invalid input",
            Self::Unsupported => "operation not supported by adapter",
            Self::Internal | Self::Io => "internal error",
        }
    }

    /// Whether an error of this kind that says nothing more may have
    /// changed something at the provider: a lost or unreadable answer and an
    /// internal failure may have; every other kind turned the request away or
    /// was never sent.
    pub const fn landed(self) -> Landed {
        match self {
            Self::Network | Self::Protocol | Self::Internal | Self::Io => Landed::Maybe,
            Self::Unreached
            | Self::Auth
            | Self::Forbidden
            | Self::NotFound
            | Self::Conflict
            | Self::InvalidInput
            | Self::Unsupported => Landed::Never,
        }
    }
}

/// Whether a failed write changed anything at the provider, as the core
/// reads it from the error ([`WriteError::landed`], [`crate::Error::landed`]),
/// and as a shell reads it ([`crate::ShellError::landed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum Landed {
    /// It certainly changed nothing: a refusal, a kind that turned the
    /// request away, or a request never sent. The surfaces keep the editor
    /// open to save again.
    Never,
    /// It may have: a lost or unreadable answer, an internal failure, a
    /// series or a meeting that may stand.
    Maybe,
    /// An earlier request of the save landed and a later one did not: the
    /// change stands in part ([`WriteLeftover::PartlySaved`]), never sent
    /// again.
    Partly,
}

/// How far a busy provider's refusal reaches (G7): what else it turns away
/// for the wait it named. The adapter knows its provider's limits, so it
/// says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum BusyReach {
    /// The whole account: a provider that throttles per account or mailbox
    /// (Exchange, Microsoft Graph, a sign-in's token endpoint), and every
    /// adapter that serves one kind of data. What a refusal that names no
    /// reach reads as.
    #[default]
    Account,
    /// Only the kind of data of the call that met it (calendars, tasks or
    /// contacts): Google's APIs, whose kinds are limited apart, and CalDAV,
    /// whose address books may sit on a server of their own. CalDAV's
    /// calendars and task lists share one, so a busy answer for one of them
    /// is met again by the other's first call rather than held back for it.
    Family,
}

/// What a busy provider answered, and how far its refusal reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Busy {
    pub detail: BusyDetail,
    #[serde(default)]
    pub reach: BusyReach,
}

/// An error as one object: its kind, its text, and what it says beyond them.
/// What a plugin answers a failed call with (plugin ABI 6), and what a moved
/// event's failed read back says ([`crate::MovedEvent::read_error`]). Built
/// from a core error with [`crate::Error::to_write_error`], read back into
/// one with `From`, which keeps every fact ([`crate::Error::Write`]).
///
/// On the wire: `{"class": "not_found", "detail": "event gone"}`,
/// `{"class": "forbidden", "refusal": "provider-busy", "busy": {"detail":
/// "http-429", "reach": "family"}, "wait_ms": 600000}`, or `{"class":
/// "network", "leftover": "partly-saved", "step": "assignees", "cause":
/// {"class": "auth", "detail": "token refused"}}`. A member that is empty
/// may be left out; members a reader does not know are ignored. What
/// crosses from a plugin is read with [`Self::parts_of`], which a later
/// revision's words do not fail; the derived reader is strict.
///
/// The facts hold together as [`Self::normalized`] says; `From` reads every
/// object through it, so a plugin cannot make an error say two things.
///
/// The same object crosses the hosts to the shells (stage 2-3d): the JSON of
/// it is the message of every core error a host hands on
/// ([`crate::Error::shell_message`]), and the shells read it with the core's
/// rules ([`crate::shell_error`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct WriteError {
    pub class: ErrorClass,
    /// The text that goes with it: an error's own words, what the provider
    /// said behind a refusal. An error that says nothing beyond its kind
    /// carries its whole text here ([`crate::Error::message`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Why a write was refused: it certainly changed nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<WriteRefusal>,
    /// What writing a series again would lose, which the surfaces ask with:
    /// only with [`WriteRefusal::ExceptionsWouldBeLost`] (stage 2-3f).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<crate::SeriesLoss>,
    /// The canonical tzdata name of a zone the calendar cannot store for a
    /// series, which the surfaces read out as its city: only with
    /// [`WriteRefusal::SeriesZoneNotStorable`], whose detail is a word for
    /// the log (stage 2-3f).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// Why a read was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_refusal: Option<ReadRefusal>,
    /// What a write left behind that it could not take back: a series that
    /// may stand ([`WriteLeftover::CreatedMayStand`]), an online meeting that
    /// may ([`WriteLeftover::MeetingMayStand`]) with its `cause`, or a save
    /// that stands in part ([`WriteLeftover::PartlySaved`]) with its `step`
    /// and `cause`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leftover: Option<WriteLeftover>,
    /// The request of a save that stands in part which did not land, one
    /// word: [`crate::STATUS_STEP`], a step of [`crate::PARTLY_SAVED_PARTS`],
    /// or one for the log. Only with [`WriteLeftover::PartlySaved`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Why that request did not land, or why nobody knows whether it did, as
    /// its own error object. Only with [`WriteLeftover::PartlySaved`] and
    /// [`WriteLeftover::MeetingMayStand`]; a busy provider's answer comes without
    /// its wait, as nothing waits once part of a change stands (stage 1b-1a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Box<WriteError>>,
    /// A busy provider's answer and how far it reaches, with the refusal
    /// [`WriteRefusal::ProviderBusy`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busy: Option<Busy>,
    /// The wait the provider named, in milliseconds: a whole number of
    /// seconds, rounded up from what it named, and never zero. Only a busy
    /// refusal, a series whose deletions were not kept and a create that may
    /// stand carry one (§9.4.5a). A number in TypeScript: no wait comes near
    /// what that holds exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<f64>"))]
    pub wait_ms: Option<u64>,
    /// The busy answer whose wait a step-wise run carries, and how far it
    /// reaches, so the account's gate holds as far as that answer did (G7,
    /// stage 1b-1b-3b). Only with `wait_ms`, on
    /// [`WriteRefusal::DeletionsNotKept`] or
    /// [`WriteLeftover::CreatedMayStand`]; a busy refusal says its answer in
    /// `busy`. Not in the log text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_busy: Option<Busy>,
    /// A step-wise run's reason, a machine word
    /// ([`crate::step_write::OUT_OF_TIME`],
    /// [`crate::step_write::PROVIDER_BUSY`],
    /// [`crate::step_write::INVITATION`], `no-occurrence`, …): only with
    /// [`WriteRefusal::DeletionsNotKept`] or
    /// [`WriteLeftover::CreatedMayStand`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Whether the invitees of a step-wise run may have heard of it
    /// ([`crate::step_write::INVITED`]): with the same two as `why`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub invited: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// A member of a plugin's error object, if this reader can read it.
fn member<T: DeserializeOwned>(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<T> {
    object.get(key).and_then(|value| T::deserialize(value).ok())
}

/// The milliseconds of a wait: whole seconds, rounded up (a provider's
/// `Retry-After` may name a fraction), `None` for a wait that rounds to
/// nothing. A wait past what milliseconds hold keeps the most they hold.
pub(crate) fn wait_ms_of(wait: Duration) -> Option<u64> {
    let secs = wait
        .as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0));
    whole_seconds(secs)
}

/// `secs` as milliseconds, `None` for zero.
fn whole_seconds(secs: u64) -> Option<u64> {
    (secs > 0).then(|| secs.checked_mul(1000).unwrap_or(u64::MAX / 1000 * 1000))
}

/// `token`, and `words` behind a colon where there are any.
fn marked(token: &str, words: &str) -> String {
    if words.is_empty() {
        token.to_owned()
    } else {
        format!("{token}: {words}")
    }
}

impl WriteError {
    pub fn new(class: ErrorClass, detail: impl Into<String>) -> Self {
        Self {
            class,
            detail: detail.into(),
            refusal: None,
            loss: None,
            zone: None,
            read_refusal: None,
            leftover: None,
            step: None,
            cause: None,
            busy: None,
            wait_ms: None,
            wait_busy: None,
            why: None,
            invited: false,
        }
    }

    /// The wait this error names, where it names one.
    pub fn wait(&self) -> Option<Duration> {
        self.wait_ms.map(Duration::from_millis)
    }

    /// Whether it says anything a plain variant of its kind cannot hold: a
    /// fact beyond its kind and text, or the kind [`ErrorClass::Unreached`],
    /// which has no plain variant.
    pub fn has_facts(&self) -> bool {
        self.class == ErrorClass::Unreached
            || self.refusal.is_some()
            || self.loss.is_some()
            || self.zone.is_some()
            || self.read_refusal.is_some()
            || self.leftover.is_some()
            || self.step.is_some()
            || self.cause.is_some()
            || self.busy.is_some()
            || self.wait_ms.is_some()
            || self.wait_busy.is_some()
            || self.why.is_some()
            || self.invited
    }

    /// The facts as they hold together, which is how every error object is
    /// read into a core error:
    /// - one marker: a leftover before a refusal, a refusal before a read
    ///   refusal, as one token started a text;
    /// - a busy answer is a busy refusal ([`WriteRefusal::ProviderBusy`]);
    ///   a busy refusal without one is busy all the same, its reach the
    ///   account's;
    /// - a loss only with [`WriteRefusal::ExceptionsWouldBeLost`], a zone
    ///   only with [`WriteRefusal::SeriesZoneNotStorable`], the zone trimmed
    ///   and left out where it is empty;
    /// - a wait only with a busy refusal, a series whose deletions were not
    ///   kept and a create that may stand, in whole seconds rounded up;
    /// - the busy answer behind a wait only with the last two, where they
    ///   still carry their wait;
    /// - a reason and its invitees only with the last two, the reason
    ///   trimmed and left out where it is empty;
    /// - a step and a cause only with a save that stands in part, which has
    ///   no text of its own: the step cut to its first word (one word, as
    ///   the log text writes it) and left out where there is none, the cause
    ///   read the same way, left out where it carries a leftover of its own,
    ///   a busy cause without its wait, and a sync backend's storage failure
    ///   as the internal one every core error reads it as.
    pub fn normalized(mut self) -> Self {
        if self.leftover.is_some() {
            self.refusal = None;
            self.read_refusal = None;
            self.busy = None;
        } else if self.busy.is_some() {
            self.refusal = Some(WriteRefusal::ProviderBusy);
        }
        if self.refusal.is_some() {
            self.read_refusal = None;
        }
        if self.refusal != Some(WriteRefusal::ExceptionsWouldBeLost) {
            self.loss = None;
        }
        let zone_refused = self.refusal == Some(WriteRefusal::SeriesZoneNotStorable);
        self.zone = self
            .zone
            .filter(|_| zone_refused)
            .map(|zone| zone.trim().to_owned())
            .filter(|zone| !zone.is_empty());
        let step_wise = self.refusal == Some(WriteRefusal::DeletionsNotKept)
            || self.leftover == Some(WriteLeftover::CreatedMayStand);
        if !step_wise && self.refusal != Some(WriteRefusal::ProviderBusy) {
            self.wait_ms = None;
        }
        self.wait_ms = self.wait_ms.and_then(|ms| whole_seconds(ms.div_ceil(1000)));
        if !step_wise || self.wait_ms.is_none() {
            self.wait_busy = None;
        }
        if step_wise {
            self.why = self
                .why
                .map(|why| why.trim().to_owned())
                .filter(|why| !why.is_empty());
        } else {
            self.why = None;
            self.invited = false;
        }
        if self.leftover.is_some_and(WriteLeftover::has_cause) {
            self.detail.clear();
            // A step is one word, as the log text writes it.
            self.step = self
                .step
                .filter(|_| self.leftover == Some(WriteLeftover::PartlySaved))
                .and_then(|step| step.split_whitespace().next().map(str::to_owned));
            self.cause = self
                .cause
                .map(|cause| cause.normalized())
                .filter(|cause| cause.leftover.is_none())
                .map(|mut cause| {
                    if cause.refusal == Some(WriteRefusal::ProviderBusy) {
                        cause.wait_ms = None;
                    }
                    if cause.class == ErrorClass::Io {
                        cause.class = ErrorClass::Internal;
                    }
                    Box::new(cause)
                });
        } else {
            self.step = None;
            self.cause = None;
        }
        self
    }

    /// Whether the write this error answers changed anything at the
    /// provider, read from its facts in the order [`Self::normalized`] keeps
    /// them: a leftover stands in part or may stand; a refusal or a busy
    /// answer changed nothing; anything else as its kind says
    /// ([`ErrorClass::landed`]), a read refusal too.
    pub fn landed(&self) -> Landed {
        match self.leftover {
            Some(WriteLeftover::PartlySaved) => Landed::Partly,
            Some(WriteLeftover::CreatedMayStand | WriteLeftover::MeetingMayStand) => Landed::Maybe,
            None if self.refusal.is_some() || self.busy.is_some() => Landed::Never,
            None => self.class.landed(),
        }
    }

    /// The words behind a leftover with a cause: its step where it has one,
    /// then, for any cause but a busy provider, the cause's code and its log
    /// text (`assignees auth: token refused`), the code alone where it has
    /// none.
    fn cause_words(&self) -> String {
        let step = self.step.as_deref().unwrap_or_default();
        match self.cause.as_deref() {
            Some(cause) if cause.refusal != Some(WriteRefusal::ProviderBusy) => {
                let to = format!("{step} {}", cause.class.code());
                marked(to.trim_start(), &cause.text())
            }
            _ => step.to_owned(),
        }
    }

    /// The log text of this object, its facts kept together first
    /// ([`Self::normalized`]): what the core error read from it says, for an
    /// object as a plugin sent it too.
    pub fn text(&self) -> String {
        self.clone().normalized().render()
    }

    /// The log text of this error, its facts written as words: a marker's
    /// token first, then its words behind a colon — a busy word, a step-wise
    /// run's [`crate::step_write::INVITED`] and reason, a refusal's loss or
    /// zone and its detail — and a wait last as `wait=<seconds>`. What a log
    /// line, a sync error and a hook's status text say, and a stored refresh
    /// row without the wait ([`crate::Error::text_without_wait`]); no surface
    /// reads it (stage 2-3d: they read the object). The one place in Rust
    /// that writes them; a core error renders once, when it is built
    /// ([`crate::Error::Write`]).
    pub(crate) fn render(&self) -> String {
        let wait = self
            .wait_ms
            .map(|ms| format!("{}={}", crate::provider_wait::WAIT_KEY, ms / 1000));
        let words = |first: &[&str]| {
            first
                .iter()
                .copied()
                .chain(wait.as_deref())
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let step_words = || {
            words(&[
                if self.invited {
                    crate::step_write::INVITED
                } else {
                    ""
                },
                self.why.as_deref().unwrap_or_default().trim(),
            ])
        };
        if let Some(leftover) = self.leftover {
            return match leftover {
                WriteLeftover::CreatedMayStand => marked(leftover.token(), &step_words()),
                WriteLeftover::PartlySaved | WriteLeftover::MeetingMayStand => {
                    marked(leftover.token(), &self.cause_words())
                }
            };
        }
        match self.refusal {
            Some(refusal @ WriteRefusal::ProviderBusy) => {
                let word = self
                    .busy
                    .map_or_else(|| self.detail.trim(), |busy| busy.detail.word());
                marked(refusal.token(), &words(&[word]))
            }
            Some(refusal @ WriteRefusal::DeletionsNotKept) => {
                marked(refusal.token(), &step_words())
            }
            // A loss and a zone go before the detail, as the adapters wrote
            // them into it until stage 2-3f: `slot:2:1`, `UTC not-on-server`.
            Some(refusal) => {
                let loss = self.loss.map(|loss| loss.to_string());
                let words = [
                    loss.as_deref(),
                    self.zone.as_deref(),
                    Some(self.detail.trim()),
                ]
                .into_iter()
                .flatten()
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
                marked(refusal.token(), &words)
            }
            None => match self.read_refusal {
                Some(read) => format!("{}: {}", read.token(), self.detail),
                None => self.detail.clone(),
            },
        }
    }

    /// An error object as every reader of a plugin's answer takes it, so a
    /// later revision's words never fail what carries them: the kind it
    /// names, if this reader knows that kind, and the object as far as this
    /// reader reads it — its text `""` where it is missing or no string, a
    /// fact it cannot read left out, a cause read the same way. A busy
    /// answer, in a refusal or behind a wait, is one rule: in a word this
    /// reader does not know it is a busy server's, as far as its reach says,
    /// and of a reach it does not know the whole account's. Its kind is
    /// internal where it names none this
    /// reader knows: what stands in is the caller's, a failed call's status,
    /// or internal for a moved event's read error
    /// ([`crate::MovedEvent::read_error`]). `None` for anything that is no
    /// error object: a value that is no JSON object, or one without a
    /// `class`.
    pub fn parts_of(value: &serde_json::Value) -> Option<(Option<ErrorClass>, Self)> {
        let object = value
            .as_object()
            .filter(|object| object.contains_key("class"))?;
        let class = member::<ErrorClass>(object, "class");
        // A busy answer in a word this build does not know is still one: a
        // busy server, as far as it says, the whole account where that
        // cannot be read either. Left out, a refusal would hold the whole
        // account whatever it said, and a wait only the family of the call.
        let busy_at = |key: &str| {
            object
                .get(key)
                .and_then(serde_json::Value::as_object)
                .map(|busy| Busy {
                    detail: member(busy, "detail").unwrap_or(BusyDetail::ServerBusy),
                    reach: member(busy, "reach").unwrap_or_default(),
                })
        };
        let text = |key: &str| object.get(key).and_then(serde_json::Value::as_str);
        let error = Self {
            class: class.unwrap_or(ErrorClass::Internal),
            detail: text("detail").unwrap_or_default().to_owned(),
            refusal: member(object, "refusal"),
            loss: member(object, "loss"),
            zone: text("zone").map(str::to_owned),
            read_refusal: member(object, "read_refusal"),
            leftover: member(object, "leftover"),
            step: text("step").map(str::to_owned),
            cause: object
                .get("cause")
                .and_then(Self::parts_of)
                .map(|(_, cause)| Box::new(cause)),
            busy: busy_at("busy"),
            wait_ms: object.get("wait_ms").and_then(serde_json::Value::as_u64),
            wait_busy: busy_at("wait_busy"),
            why: text("why").map(str::to_owned),
            invited: object
                .get("invited")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        };
        Some((class, error))
    }
}

/// [`crate::MovedEvent::read_error`] as [`WriteError::parts_of`] reads it:
/// a kind this reader does not know is internal, so a later revision's kind
/// never turns a move that landed into a failure. A value that is no error
/// object fails the answer, as the `code: text` string from before plugin
/// ABI 6 does.
pub(crate) fn read_error<'de, D>(deserializer: D) -> Result<Option<WriteError>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(value) = Option::<serde_json::Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let (_, error) = WriteError::parts_of(&value)
        .ok_or_else(|| serde::de::Error::custom("read_error is no error object"))?;
    Ok(Some(error))
}

/// [`crate::Event::last_look_error`]: as [`read_error`], but a value that is no
/// error object is an internal error with its text, never a failed answer —
/// the event it came with stands, and the hint must not be lost.
pub(crate) fn any_error<'de, D>(deserializer: D) -> Result<Option<WriteError>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.map(|value| match WriteError::parts_of(&value) {
        Some((_, error)) => error,
        None => crate::Error::Internal(value.to_string()).to_write_error(),
    }))
}

/// `code: text`, or the code alone where there is no text: how a log line
/// names the error, its facts written as its log text
/// ([`WriteError::render`]).
impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self.text();
        if text.is_empty() {
            f.write_str(self.class.code())
        } else {
            write!(f, "{}: {text}", self.class.code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [ErrorClass; 11] = [
        ErrorClass::Auth,
        ErrorClass::Forbidden,
        ErrorClass::NotFound,
        ErrorClass::Conflict,
        ErrorClass::Network,
        ErrorClass::Unreached,
        ErrorClass::Protocol,
        ErrorClass::InvalidInput,
        ErrorClass::Unsupported,
        ErrorClass::Internal,
        ErrorClass::Io,
    ];

    /// Every kind is named on the wire by the code a shell reads it under,
    /// but a request never sent: it crosses as itself and reaches the shells
    /// under a network error's code.
    #[test]
    fn a_class_is_named_on_the_wire_by_its_code() {
        for class in CLASSES {
            let name = match class {
                ErrorClass::Unreached => "unreached",
                other => other.code(),
            };
            assert_eq!(
                serde_json::to_value(class).unwrap(),
                serde_json::json!(name),
                "{class:?}"
            );
            let back: ErrorClass = serde_json::from_value(serde_json::json!(name)).unwrap();
            assert_eq!(back, class);
        }
        assert_eq!(ErrorClass::Unreached.code(), "network");
    }

    /// Every kind with every text comes back as it went: an empty text is
    /// left out, and texts with quotes, lines and tokens stay byte for byte.
    #[test]
    fn an_error_comes_back_from_the_wire_as_it_went() {
        for class in CLASSES {
            for detail in [
                "",
                "provider-busy: http-429 wait=120",
                "partly-saved: assignees auth: token refused",
                r#"quoted "text" with \ backslash"#,
                "two\nlines",
                "Kalender „Büro“",
            ] {
                let err = WriteError::new(class, detail);
                let wire = serde_json::to_string(&err).unwrap();
                assert_eq!(serde_json::from_str::<WriteError>(&wire).unwrap(), err);
                assert_eq!(wire.contains("detail"), !detail.is_empty(), "{wire}");
            }
        }
    }

    /// What a reader needs is the kind: a missing text is empty, members it
    /// does not know are ignored, and an object without a known kind is no
    /// error object.
    #[test]
    fn a_reader_needs_the_kind_and_nothing_else() {
        let read = |text: &str| serde_json::from_str::<WriteError>(text);
        assert_eq!(
            read(r#"{"class":"conflict"}"#).unwrap(),
            WriteError::new(ErrorClass::Conflict, "")
        );
        assert_eq!(
            read(r#"{"class":"auth","detail":"no","later":{"x":1}}"#).unwrap(),
            WriteError::new(ErrorClass::Auth, "no")
        );
        assert!(read(r#"{"detail":"no"}"#).is_err());
        assert!(read(r#"{"class":"busy","detail":"no"}"#).is_err());
        assert!(read(r#"{"error":"invalid_grant"}"#).is_err());
        assert!(read("invalid_grant").is_err());
    }

    /// A reader of a plugin's answer takes what it can: a kind it does not
    /// know is no kind (internal, for the caller to replace), a text that is
    /// no string is empty, and only an object with a `class` is an error
    /// object.
    #[test]
    fn a_plugin_s_object_is_read_for_what_it_can_say() {
        let parts = |text: &str| WriteError::parts_of(&serde_json::from_str(text).unwrap());
        assert_eq!(
            parts(r#"{"class":"not_found","detail":"gone","later":1}"#),
            Some((
                Some(ErrorClass::NotFound),
                WriteError::new(ErrorClass::NotFound, "gone")
            ))
        );
        assert_eq!(
            parts(r#"{"class":"postponed","detail":"queued"}"#),
            Some((None, WriteError::new(ErrorClass::Internal, "queued")))
        );
        for text in [
            r#"{"class":"auth"}"#,
            r#"{"class":"auth","detail":null}"#,
            r#"{"class":"auth","detail":5}"#,
        ] {
            assert_eq!(
                parts(text),
                Some((
                    Some(ErrorClass::Auth),
                    WriteError::new(ErrorClass::Auth, "")
                )),
                "{text}"
            );
        }
        assert_eq!(
            parts(r#"{"class":7,"detail":"x"}"#),
            Some((None, WriteError::new(ErrorClass::Internal, "x")))
        );
        // A cause is read as any object is; a step is text or nothing.
        let partly = |step: serde_json::Value, cause: serde_json::Value| {
            let object = serde_json::json!({
                "class": "network",
                "leftover": "partly-saved",
                "step": step,
                "cause": cause,
            });
            WriteError::parts_of(&object).unwrap().1
        };
        let later = partly(
            "members".into(),
            serde_json::json!({"class": "postponed", "detail": "q"}),
        );
        assert_eq!(later.step.as_deref(), Some("members"));
        assert_eq!(
            later.cause.as_deref(),
            Some(&WriteError::new(ErrorClass::Internal, "q"))
        );
        for cause in [
            serde_json::json!({"detail": "no kind"}),
            serde_json::json!("auth: text"),
            serde_json::Value::Null,
        ] {
            let read = partly("members".into(), cause.clone());
            assert_eq!(read.step.as_deref(), Some("members"), "{cause}");
            assert_eq!(read.cause, None, "{cause}");
        }
        let read = partly(5.into(), serde_json::json!({"class": "auth"}));
        assert_eq!(read.step, None);
        assert_eq!(read.leftover, Some(WriteLeftover::PartlySaved));
        for text in [
            r#"{"detail":"no kind"}"#,
            r#"["auth","an array"]"#,
            r#""auth: text""#,
            "null",
        ] {
            assert_eq!(parts(text), None, "{text}");
        }
    }

    /// A moved event's read error: any error object, one of a kind this
    /// reader does not know as internal with its text; no read error is
    /// none; anything that is no error object (a string from before plugin
    /// ABI 6, an object without a kind, an array) fails the answer.
    #[test]
    fn a_read_error_takes_any_error_object_and_nothing_else() {
        let moved = |read_error: &str| {
            serde_json::from_str::<crate::MovedEvent>(&format!(
                r#"{{"id":"e","calendar_id":"c"{read_error}}}"#
            ))
        };
        assert_eq!(moved("").unwrap().read_error, None);
        assert_eq!(moved(r#","read_error":null"#).unwrap().read_error, None);
        assert_eq!(
            moved(r#","read_error":{"class":"not_found","detail":"gone"}"#)
                .unwrap()
                .read_error,
            Some(WriteError::new(ErrorClass::NotFound, "gone"))
        );
        assert_eq!(
            moved(r#","read_error":{"class":"postponed","detail":"queued"}"#)
                .unwrap()
                .read_error,
            Some(WriteError::new(ErrorClass::Internal, "queued"))
        );
        assert_eq!(
            moved(r#","read_error":{"class":"auth","detail":null}"#)
                .unwrap()
                .read_error,
            Some(WriteError::new(ErrorClass::Auth, ""))
        );
        for not_an_object in [
            r#","read_error":"not_found: gone""#,
            r#","read_error":{"detail":"gone"}"#,
            r#","read_error":["not_found","gone"]"#,
        ] {
            assert!(moved(not_an_object).is_err(), "{not_an_object}");
        }
        let event = crate::MovedEvent {
            id: "e".into(),
            calendar_id: "c".into(),
            event: None,
            read_error: Some(WriteError::new(
                ErrorClass::Forbidden,
                "provider-busy: http-429",
            )),
        };
        let wire = serde_json::to_string(&event).unwrap();
        assert_eq!(
            serde_json::from_str::<crate::MovedEvent>(&wire).unwrap(),
            event
        );
    }

    #[test]
    fn a_log_line_names_the_code_then_the_text() {
        assert_eq!(
            WriteError::new(ErrorClass::NotFound, "event gone").to_string(),
            "not_found: event gone"
        );
        assert_eq!(WriteError::new(ErrorClass::Io, "").to_string(), "io");
        let busy = WriteError {
            refusal: Some(WriteRefusal::ProviderBusy),
            busy: Some(Busy {
                detail: BusyDetail::TooManyRequests,
                reach: BusyReach::Family,
            }),
            wait_ms: Some(600_000),
            ..WriteError::new(ErrorClass::Forbidden, "")
        };
        assert_eq!(
            busy.to_string(),
            "forbidden: provider-busy: http-429 wait=600"
        );
    }

    /// The facts on the wire: each by its own name, an empty one left out,
    /// and every one back as it went.
    #[test]
    fn the_facts_come_back_from_the_wire_as_they_went() {
        let busy = WriteError {
            refusal: Some(WriteRefusal::ProviderBusy),
            busy: Some(Busy {
                detail: BusyDetail::RateLimit,
                reach: BusyReach::Family,
            }),
            wait_ms: Some(600_000),
            ..WriteError::new(ErrorClass::Forbidden, "")
        };
        let wire = serde_json::to_value(&busy).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({
                "class": "forbidden",
                "refusal": "provider-busy",
                "busy": {"detail": "rate-limit", "reach": "family"},
                "wait_ms": 600_000,
            })
        );
        let not_kept = WriteError {
            refusal: Some(WriteRefusal::DeletionsNotKept),
            why: Some("busy".into()),
            invited: true,
            wait_ms: Some(42_000),
            wait_busy: Some(Busy {
                detail: BusyDetail::ServerBusy,
                reach: BusyReach::Family,
            }),
            ..WriteError::new(ErrorClass::Forbidden, "")
        };
        let read = WriteError {
            read_refusal: Some(ReadRefusal::TokenRefused),
            ..WriteError::new(ErrorClass::Forbidden, "users search (projects)")
        };
        let stands = WriteError {
            leftover: Some(WriteLeftover::CreatedMayStand),
            why: Some("time".into()),
            ..WriteError::new(ErrorClass::Network, "")
        };
        let lost = WriteError {
            refusal: Some(WriteRefusal::ExceptionsWouldBeLost),
            loss: Some(crate::SeriesLoss::new(crate::SeriesRewrite::Slot, 2, 1)),
            ..WriteError::new(ErrorClass::Forbidden, "")
        };
        assert_eq!(
            serde_json::to_value(&lost).unwrap(),
            serde_json::json!({
                "class": "forbidden",
                "refusal": "exceptions-would-be-lost",
                "loss": {"rewrite": "slot", "changed": 2, "deleted": 1},
            })
        );
        let zone = WriteError {
            refusal: Some(WriteRefusal::SeriesZoneNotStorable),
            zone: Some("America/Vancouver".into()),
            ..WriteError::new(ErrorClass::Protocol, "not-on-server")
        };
        for err in [busy, not_kept, read, stands, lost, zone] {
            let wire = serde_json::to_string(&err).unwrap();
            assert_eq!(serde_json::from_str::<WriteError>(&wire).unwrap(), err);
            assert_eq!(
                WriteError::parts_of(&serde_json::from_str(&wire).unwrap()),
                Some((Some(err.class), err.clone())),
                "{wire}"
            );
            assert!(!wire.contains("null") && !wire.contains("false"), "{wire}");
        }
        // A busy answer that names no reach is the account's.
        let account: Busy = serde_json::from_str(r#"{"detail":"http-503"}"#).unwrap();
        assert_eq!(account.reach, BusyReach::Account);
    }

    /// A later revision's facts never fail what carries them: a fact this
    /// reader cannot read is left out, and a busy answer, in a refusal or
    /// behind a wait, of an unknown reach is the account's and of an unknown
    /// word a busy server's, as far as it says.
    #[test]
    fn a_fact_this_reader_cannot_read_is_left_out() {
        let read = |text: &str| {
            WriteError::parts_of(&serde_json::from_str(text).unwrap())
                .unwrap()
                .1
        };
        let later = read(
            r#"{"class":"forbidden","detail":"x","refusal":"later-refusal","read_refusal":7,
                "leftover":"later-leftover","wait_ms":"soon","why":3,"invited":"yes",
                "loss":{"rewrite":"later","changed":1,"deleted":0},"zone":5}"#,
        );
        assert_eq!(later, WriteError::new(ErrorClass::Forbidden, "x"));
        let reach = read(
            r#"{"class":"forbidden","refusal":"provider-busy",
                "busy":{"detail":"http-429","reach":"planet"}}"#,
        );
        assert_eq!(
            reach.busy,
            Some(Busy {
                detail: BusyDetail::TooManyRequests,
                reach: BusyReach::Account
            })
        );
        let behind = read(
            r#"{"class":"forbidden","refusal":"deletions-not-kept","wait_ms":5000,
                "wait_busy":{"detail":"server-busy","reach":"account"}}"#,
        );
        assert_eq!(
            behind.wait_busy,
            Some(Busy {
                detail: BusyDetail::ServerBusy,
                reach: BusyReach::Account
            })
        );
        for (reach, held) in [
            ("", BusyReach::Account),
            (r#","reach":"account""#, BusyReach::Account),
            (r#","reach":"family""#, BusyReach::Family),
        ] {
            let read_as = Some(Busy {
                detail: BusyDetail::ServerBusy,
                reach: held,
            });
            let refused = read(&format!(
                r#"{{"class":"forbidden","refusal":"provider-busy",
                    "busy":{{"detail":"http-418"{reach}}}}}"#
            ));
            assert_eq!(refused.refusal, Some(WriteRefusal::ProviderBusy), "{reach}");
            assert_eq!(refused.busy, read_as, "{reach}");
            let behind = read(&format!(
                r#"{{"class":"forbidden","refusal":"deletions-not-kept","wait_ms":5000,
                    "wait_busy":{{"detail":"http-418"{reach}}}}}"#
            ));
            assert_eq!(behind.wait_busy, read_as, "{reach}");
        }
    }

    /// How the facts hold together, whatever a plugin sent.
    #[test]
    fn the_facts_hold_together() {
        let busy = Busy {
            detail: BusyDetail::TooManyRequests,
            reach: BusyReach::Family,
        };
        // A busy answer is a busy refusal, over any other refusal.
        let forced = WriteError {
            refusal: Some(WriteRefusal::ServerRefused),
            busy: Some(busy),
            ..WriteError::new(ErrorClass::Forbidden, "")
        }
        .normalized();
        assert_eq!(forced.refusal, Some(WriteRefusal::ProviderBusy));
        // One marker: a leftover before a refusal, a refusal before a read
        // refusal.
        let stands = WriteError {
            leftover: Some(WriteLeftover::CreatedMayStand),
            refusal: Some(WriteRefusal::ProviderBusy),
            read_refusal: Some(ReadRefusal::TokenRefused),
            busy: Some(busy),
            ..WriteError::new(ErrorClass::Network, "")
        }
        .normalized();
        assert_eq!(
            (
                stands.leftover,
                stands.refusal,
                stands.read_refusal,
                stands.busy
            ),
            (Some(WriteLeftover::CreatedMayStand), None, None, None)
        );
        let refused = WriteError {
            refusal: Some(WriteRefusal::UidTaken),
            read_refusal: Some(ReadRefusal::TokenRefused),
            ..WriteError::new(ErrorClass::Conflict, "")
        }
        .normalized();
        assert_eq!(refused.read_refusal, None);
        // A wait only where one is carried, rounded up to whole seconds,
        // never zero.
        let waits = |refusal, wait_ms| {
            WriteError {
                refusal,
                wait_ms,
                ..WriteError::new(ErrorClass::Forbidden, "")
            }
            .normalized()
            .wait_ms
        };
        let busy_refusal = Some(WriteRefusal::ProviderBusy);
        assert_eq!(waits(busy_refusal, Some(1)), Some(1000));
        assert_eq!(waits(busy_refusal, Some(1000)), Some(1000));
        assert_eq!(waits(busy_refusal, Some(1001)), Some(2000));
        assert_eq!(waits(busy_refusal, Some(0)), None);
        assert_eq!(
            waits(busy_refusal, Some(u64::MAX)),
            Some(u64::MAX / 1000 * 1000)
        );
        assert_eq!(
            waits(Some(WriteRefusal::DeletionsNotKept), Some(41_500)),
            Some(42_000)
        );
        assert_eq!(waits(Some(WriteRefusal::ServerRefused), Some(30_000)), None);
        assert_eq!(waits(None, Some(30_000)), None);
        // A reason and its invitees only with a step-wise run's outcome.
        let step = |refusal, leftover| {
            let err = WriteError {
                refusal,
                leftover,
                why: Some(" busy ".into()),
                invited: true,
                ..WriteError::new(ErrorClass::Forbidden, "")
            }
            .normalized();
            (err.why, err.invited)
        };
        assert_eq!(
            step(Some(WriteRefusal::DeletionsNotKept), None),
            (Some("busy".into()), true)
        );
        assert_eq!(
            step(None, Some(WriteLeftover::CreatedMayStand)),
            (Some("busy".into()), true)
        );
        assert_eq!(step(Some(WriteRefusal::ProviderBusy), None), (None, false));
        assert_eq!(step(None, None), (None, false));
        // The answer behind a wait only with a step-wise run's outcome that
        // still names one, and never as a busy refusal.
        let behind = |refusal, leftover, wait_ms| {
            let err = WriteError {
                refusal,
                leftover,
                wait_ms,
                wait_busy: Some(busy),
                ..WriteError::new(ErrorClass::Forbidden, "")
            }
            .normalized();
            (err.refusal, err.busy, err.wait_busy)
        };
        let kept = Some(WriteRefusal::DeletionsNotKept);
        assert_eq!(behind(kept, None, Some(5_000)), (kept, None, Some(busy)));
        assert_eq!(
            behind(None, Some(WriteLeftover::CreatedMayStand), Some(5_000)),
            (None, None, Some(busy))
        );
        assert_eq!(behind(kept, None, None), (kept, None, None));
        assert_eq!(behind(kept, None, Some(0)), (kept, None, None));
        let refused = Some(WriteRefusal::ProviderBusy);
        assert_eq!(behind(refused, None, Some(5_000)), (refused, None, None));
        let empty = WriteError {
            refusal: Some(WriteRefusal::DeletionsNotKept),
            why: Some("  ".into()),
            ..WriteError::new(ErrorClass::Forbidden, "")
        }
        .normalized();
        assert_eq!(empty.why, None);
        // A loss and a zone only beside their own refusal, the zone trimmed.
        let beside = |refusal| {
            let err = WriteError {
                refusal,
                loss: Some(crate::SeriesLoss::new(crate::SeriesRewrite::Pattern, 1, 0)),
                zone: Some(" UTC ".into()),
                ..WriteError::new(ErrorClass::Forbidden, "")
            }
            .normalized();
            (err.loss.is_some(), err.zone)
        };
        assert_eq!(
            beside(Some(WriteRefusal::ExceptionsWouldBeLost)),
            (true, None)
        );
        assert_eq!(
            beside(Some(WriteRefusal::SeriesZoneNotStorable)),
            (false, Some("UTC".into()))
        );
        assert_eq!(beside(Some(WriteRefusal::ServerRefused)), (false, None));
        assert_eq!(beside(None), (false, None));
        let blank = WriteError {
            refusal: Some(WriteRefusal::SeriesZoneNotStorable),
            zone: Some("  ".into()),
            ..WriteError::new(ErrorClass::Protocol, "")
        }
        .normalized();
        assert_eq!(blank.zone, None);
        // Normalizing twice changes nothing more.
        assert_eq!(forced.clone().normalized(), forced);
        assert_eq!(stands.clone().normalized(), stands);
    }

    /// A meeting whose create answer was lost says why, and nothing of a save in part.
    #[test]
    fn a_meeting_that_may_stand_keeps_its_cause() {
        let lost = crate::Error::Network("reset".into()).meeting_may_stand();
        assert_eq!(
            (lost.code(), lost.message(), lost.landed()),
            (
                "network",
                "meeting-may-stand: network: reset",
                Landed::Maybe
            )
        );
        let facts = lost.to_write_error();
        assert_eq!(facts.leftover, Some(WriteLeftover::MeetingMayStand));
        assert_eq!(facts.step, None);
        let odd = WriteError {
            step: Some("status".into()),
            why: Some("time".into()),
            invited: true,
            ..facts.clone()
        };
        assert_eq!(odd.normalized(), facts);
        assert!(!lost.status_landed());
        // What already says something stands stays as it is.
        let partly = || crate::Error::Network("x".into()).after_landed("members");
        assert_eq!(
            partly().meeting_may_stand().to_write_error(),
            partly().to_write_error()
        );
        assert_eq!(
            crate::Error::Network("x".into())
                .meeting_may_stand()
                .after_landed("members")
                .to_write_error()
                .leftover,
            Some(WriteLeftover::MeetingMayStand)
        );
    }

    /// A save that stands in part, as a plugin may send it, holds together
    /// as the core builds one: no wait, reason or text of its own; a step of
    /// one word, as the log text writes it; a busy cause without its wait, a
    /// step run's cause with its own; never a cause that stands in part
    /// itself. A step or a cause without the leftover says nothing.
    #[test]
    fn a_save_in_part_holds_together() {
        let partly = |step: &str, cause: WriteError| WriteError {
            leftover: Some(WriteLeftover::PartlySaved),
            step: Some(step.into()),
            cause: Some(Box::new(cause)),
            wait_ms: Some(30_000),
            why: Some("time".into()),
            invited: true,
            ..WriteError::new(ErrorClass::Network, "said twice")
        };
        let busy = WriteError {
            busy: Some(Busy {
                detail: BusyDetail::TooManyRequests,
                reach: BusyReach::Account,
            }),
            wait_ms: Some(60_000),
            ..WriteError::new(ErrorClass::Forbidden, "")
        };
        let held = partly(" status later ", busy).normalized();
        assert_eq!(held.detail, "");
        assert_eq!(
            (held.wait_ms, held.why.as_deref(), held.invited),
            (None, None, false)
        );
        assert_eq!(held.step.as_deref(), Some("status"));
        let cause = held.cause.as_deref().unwrap();
        assert_eq!(cause.refusal, Some(WriteRefusal::ProviderBusy));
        assert_eq!(cause.wait_ms, None);
        assert_eq!(held.render(), "partly-saved: status");
        let not_kept = WriteError {
            refusal: Some(WriteRefusal::DeletionsNotKept),
            why: Some("busy".into()),
            wait_ms: Some(30_000),
            ..WriteError::new(ErrorClass::Forbidden, "")
        };
        let held = partly("event", not_kept).normalized();
        assert_eq!(held.cause.as_deref().unwrap().wait_ms, Some(30_000));
        assert_eq!(
            held.render(),
            "partly-saved: event forbidden: deletions-not-kept: busy wait=30"
        );
        let nested = partly(
            "parent",
            partly("members", WriteError::new(ErrorClass::Auth, "no")),
        );
        let held = nested.normalized();
        assert_eq!(held.cause, None);
        assert_eq!(held.render(), "partly-saved: parent");
        let blank = partly("  ", WriteError::new(ErrorClass::Auth, "no")).normalized();
        assert_eq!(blank.step, None);
        assert_eq!(blank.render(), "partly-saved: auth: no");
        let stray = WriteError {
            step: Some("members".into()),
            cause: Some(Box::new(WriteError::new(ErrorClass::Auth, "no"))),
            ..WriteError::new(ErrorClass::Network, "x")
        }
        .normalized();
        assert_eq!(stray, WriteError::new(ErrorClass::Network, "x"));
        assert!(!stray.has_facts());
    }

    /// A wait longer than milliseconds hold is kept as the longest they hold,
    /// in whole seconds: some 584 million years, where the text builders
    /// wrote the seconds themselves. No surface says a wait.
    #[test]
    fn the_longest_wait_is_the_longest_milliseconds_hold() {
        let busy = crate::Error::provider_busy_waiting(
            BusyDetail::TooManyRequests,
            BusyReach::Account,
            Some(std::time::Duration::MAX),
        );
        assert_eq!(
            busy.message(),
            "provider-busy: http-429 wait=18446744073709551"
        );
        assert_eq!(
            busy.provider_wait(),
            Some(std::time::Duration::from_secs(u64::MAX / 1000))
        );
    }

    /// The text of an object as a plugin sent it is the text of the error
    /// read from it, its facts kept together first.
    #[test]
    fn an_object_as_sent_reads_as_the_error_read_from_it() {
        let sent: WriteError = serde_json::from_value(serde_json::json!({
            "class": "forbidden",
            "busy": { "detail": "http-429" },
            "wait_ms": 1500
        }))
        .unwrap();
        assert_eq!(sent.text(), "provider-busy: http-429 wait=2");
        assert_eq!(
            sent.to_string(),
            "forbidden: provider-busy: http-429 wait=2"
        );
        assert_eq!(sent.text(), crate::Error::from(sent.clone()).message());
    }

    /// The rows both shells read core errors by (`writeOutcome.json`;
    /// `shared/eventWriteError.test.ts` hands each `wire` to the core's
    /// reader): each error object reads into the error whose log text is
    /// `log`, and crosses as `wire` under `code` — the object as the core
    /// reads it, on one line, whatever its detail holds.
    #[test]
    fn the_shared_rows_cross_as_their_object() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        let rows = fixture["rows"].as_array().unwrap();
        assert!(rows.len() >= 30, "the fixture lost its rows");
        for row in rows {
            let log = row["log"].as_str().unwrap();
            let object: WriteError = serde_json::from_value(row["error"].clone()).unwrap();
            let err = crate::Error::from(object);
            assert_eq!(err.to_write_error().text(), log);
            assert_eq!(err.code(), row["code"].as_str().unwrap(), "{log}");
            let wire = row["wire"].as_str().unwrap();
            assert_eq!(err.shell_message(), wire, "{log}");
            assert!(!wire.contains('\n'), "{log}");
            let read: WriteError = serde_json::from_str(wire).unwrap();
            assert_eq!(read, err.to_write_error(), "{log}");
        }
        // Two busy answers that differ only in their reach log alike, and
        // cross with their reach.
        let reaches: Vec<_> = rows
            .iter()
            .filter(|row| row["error"]["busy"]["detail"] == "rate-limit")
            .map(|row| {
                let wire: WriteError = serde_json::from_str(row["wire"].as_str().unwrap()).unwrap();
                (row["log"].as_str().unwrap(), wire.busy.unwrap().reach)
            })
            .collect();
        assert_eq!(
            reaches,
            [
                ("provider-busy: rate-limit wait=120", BusyReach::Account),
                ("provider-busy: rate-limit wait=120", BusyReach::Family)
            ]
        );
    }

    /// What the renderer writes, frozen from the text builders it replaced
    /// in stage 2-2c, byte for byte: every busy word with every wait, every
    /// reason with and without its invitees and a wait, every other refusal
    /// with and without a detail, and a read refusal. Logs and stored rows
    /// have said these texts all along, and the shells read them until stage
    /// 2-3d.
    #[test]
    fn the_renderer_writes_what_the_shells_have_always_read() {
        use std::time::Duration;
        // A wait, the word it renders, and the whole seconds it reads back as.
        let waits = [
            (None, "", None),
            (Some(Duration::from_nanos(1)), " wait=1", Some(1)),
            (Some(Duration::from_millis(999)), " wait=1", Some(1)),
            (Some(Duration::from_secs(1)), " wait=1", Some(1)),
            (Some(Duration::new(1, 500)), " wait=2", Some(2)),
            (Some(Duration::from_secs(401)), " wait=401", Some(401)),
            (Some(Duration::from_secs(403)), " wait=403", Some(403)),
            (Some(Duration::from_secs(600)), " wait=600", Some(600)),
        ];
        let words = [
            (BusyDetail::TooManyRequests, "http-429"),
            (BusyDetail::Unavailable, "http-503"),
            (BusyDetail::RateLimit, "rate-limit"),
            (BusyDetail::UserRateLimit, "user-rate-limit"),
            (BusyDetail::ServerBusy, "server-busy"),
            (BusyDetail::QuotaUsedUp, "quota-used-up"),
        ];
        assert_eq!(words.len(), BusyDetail::ALL.len());
        for (detail, word) in words {
            for reach in [BusyReach::Account, BusyReach::Family] {
                for (wait, said, secs) in waits {
                    let busy = crate::Error::provider_busy_waiting(detail, reach, wait);
                    assert_eq!(busy.message(), format!("provider-busy: {word}{said}"));
                    assert_eq!(busy.provider_wait(), secs.map(Duration::from_secs));
                }
            }
        }
        // A step-wise outcome's reason, its invitees and its wait, and what
        // follows its token.
        let steps = [
            ("", false, None, ""),
            ("", false, Some(Duration::from_nanos(1)), ": wait=1"),
            ("", false, Some(Duration::from_secs(42)), ": wait=42"),
            ("", true, None, ": invited"),
            ("", true, Some(Duration::from_nanos(1)), ": invited wait=1"),
            ("", true, Some(Duration::from_secs(42)), ": invited wait=42"),
            ("time", false, None, ": time"),
            (
                "time",
                false,
                Some(Duration::from_nanos(1)),
                ": time wait=1",
            ),
            (
                "time",
                false,
                Some(Duration::from_secs(42)),
                ": time wait=42",
            ),
            ("time", true, None, ": invited time"),
            (
                "time",
                true,
                Some(Duration::from_nanos(1)),
                ": invited time wait=1",
            ),
            (
                "time",
                true,
                Some(Duration::from_secs(42)),
                ": invited time wait=42",
            ),
            ("busy", false, None, ": busy"),
            (
                "busy",
                false,
                Some(Duration::from_nanos(1)),
                ": busy wait=1",
            ),
            (
                "busy",
                false,
                Some(Duration::from_secs(42)),
                ": busy wait=42",
            ),
            ("busy", true, None, ": invited busy"),
            (
                "busy",
                true,
                Some(Duration::from_nanos(1)),
                ": invited busy wait=1",
            ),
            (
                "busy",
                true,
                Some(Duration::from_secs(42)),
                ": invited busy wait=42",
            ),
            (" no-occurrence ", false, None, ": no-occurrence"),
            (
                " no-occurrence ",
                false,
                Some(Duration::from_nanos(1)),
                ": no-occurrence wait=1",
            ),
            (
                " no-occurrence ",
                false,
                Some(Duration::from_secs(42)),
                ": no-occurrence wait=42",
            ),
            (" no-occurrence ", true, None, ": invited no-occurrence"),
            (
                " no-occurrence ",
                true,
                Some(Duration::from_nanos(1)),
                ": invited no-occurrence wait=1",
            ),
            (
                " no-occurrence ",
                true,
                Some(Duration::from_secs(42)),
                ": invited no-occurrence wait=42",
            ),
            ("after-control", false, None, ": after-control"),
            (
                "after-control",
                false,
                Some(Duration::from_nanos(1)),
                ": after-control wait=1",
            ),
            (
                "after-control",
                false,
                Some(Duration::from_secs(42)),
                ": after-control wait=42",
            ),
            ("after-control", true, None, ": invited after-control"),
            (
                "after-control",
                true,
                Some(Duration::from_nanos(1)),
                ": invited after-control wait=1",
            ),
            (
                "after-control",
                true,
                Some(Duration::from_secs(42)),
                ": invited after-control wait=42",
            ),
        ];
        for (why, invited, wait, said) in steps {
            assert_eq!(
                crate::Error::deletions_not_kept(why, invited, wait).message(),
                format!("deletions-not-kept{said}"),
            );
            assert_eq!(
                crate::Error::created_may_stand(why, invited, wait).message(),
                format!("created-may-stand{said}"),
            );
        }
        let tokens = [
            (WriteRefusal::ReplyOnlyInvitation, "reply-only-invitation"),
            (WriteRefusal::ServerRefused, "server-refused"),
            (WriteRefusal::IdentityUnknown, "identity-unknown"),
            (
                WriteRefusal::OccurrenceNotWritable,
                "occurrence-not-writable",
            ),
            (WriteRefusal::UnsafeToWrite, "unsafe-to-write"),
            (WriteRefusal::AccessNotGranted, "access-not-granted"),
            (WriteRefusal::DayZoneUnreadable, "day-zone-unreadable"),
            (WriteRefusal::CopyUnreadable, "copy-unreadable"),
            (WriteRefusal::UidTaken, "uid-taken"),
            (WriteRefusal::SectionFull, "section-full"),
            (WriteRefusal::SeriesNotStorable, "series-not-storable"),
            (WriteRefusal::RuleNotStorable, "rule-not-storable"),
            (WriteRefusal::RepeatNeedsDay, "repeat-needs-day"),
            (WriteRefusal::EarlierChangeWaits, "earlier-change-waits"),
            (WriteRefusal::SubtasksBelow, "subtasks-below"),
            (
                WriteRefusal::MeetingRuleNotStorable,
                "meeting-rule-not-storable",
            ),
            (
                WriteRefusal::OccurrenceCrossesNeighbour,
                "occurrence-crosses-neighbour",
            ),
        ];
        assert_eq!(tokens.len() + 4, WriteRefusal::ALL.len());
        // A loss and a zone, which the adapters wrote into the detail until
        // stage 2-3f, in the words the detail said.
        for class in [ErrorClass::Forbidden, ErrorClass::Protocol] {
            assert_eq!(
                crate::Error::exceptions_would_be_lost(
                    class,
                    crate::SeriesLoss::new(crate::SeriesRewrite::Slot, 2, 1)
                )
                .message(),
                "exceptions-would-be-lost: slot:2:1"
            );
            assert_eq!(
                crate::Error::series_zone_not_storable(class, "UTC", "not-on-server").message(),
                "series-zone-not-storable: UTC not-on-server"
            );
        }
        let details = [
            ("", ""),
            ("detail", ": detail"),
            (" padded ", ": padded"),
            ("HTTP 400: bad", ": HTTP 400: bad"),
        ];
        for (refusal, token) in tokens {
            for (detail, said) in details {
                for class in [ErrorClass::Forbidden, ErrorClass::Protocol] {
                    assert_eq!(
                        crate::Error::refused(class, refusal, detail)
                            .to_write_error()
                            .text(),
                        format!("{token}{said}"),
                        "{refusal:?} {detail:?}"
                    );
                }
            }
        }
        // A plugin built before stage 2-3f writes the loss or the zone into
        // the detail and sends neither field: its log text says the detail,
        // as it always did.
        let older_details = details.into_iter().chain([
            ("slot:2:1", ": slot:2:1"),
            ("UTC not-on-server", ": UTC not-on-server"),
        ]);
        for (detail, said) in older_details {
            for (refusal, token) in [
                (
                    WriteRefusal::ExceptionsWouldBeLost,
                    "exceptions-would-be-lost",
                ),
                (
                    WriteRefusal::SeriesZoneNotStorable,
                    "series-zone-not-storable",
                ),
            ] {
                for class in [ErrorClass::Forbidden, ErrorClass::Protocol] {
                    let older = WriteError {
                        refusal: Some(refusal),
                        ..WriteError::new(class, detail)
                    };
                    assert_eq!(
                        crate::Error::from(older).to_write_error().text(),
                        format!("{token}{said}"),
                        "{refusal:?} {detail:?}"
                    );
                }
            }
        }
        for (detail, said) in [
            (
                "users search (projects)",
                "token-refused: users search (projects)",
            ),
            ("", "token-refused: "),
            (" x ", "token-refused:  x "),
        ] {
            assert_eq!(
                crate::Error::read_refused(
                    ErrorClass::Forbidden,
                    ReadRefusal::TokenRefused,
                    detail
                )
                .message(),
                said
            );
        }
    }
}
