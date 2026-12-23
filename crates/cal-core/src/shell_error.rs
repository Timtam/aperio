//! A core error as a shell reads it (stage 2-3d, G10): the rules both shells
//! ask through their binding (`shellErrorRead`, `shellAfterLanded`), never a
//! copy of them in TypeScript.
//!
//! A host hands every core error on under its code with its object as the
//! message ([`crate::Error::shell_message`]); a host's own error comes with
//! its own code and words. A shell hands either back here as it got it
//! ([`HandedError`]), after cutting the words Expo puts in front of it on the
//! phone, and reads what the error says ([`ShellError`]): its code, its
//! object, whether it landed. A save that sends several calls asks
//! [`after_landed`] what a later call's error becomes.

use serde::{Deserialize, Serialize};

use crate::{Error, ErrorClass, Landed, WriteError, WriteLeftover};

/// An error as a host handed it to a shell: the code it came with, where it
/// came with one (Expo drops it on iOS), and its message — a core error's
/// object as JSON, or a host's own words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct HandedError {
    #[serde(default)]
    pub code: Option<String>,
    pub message: String,
}

/// What a shell reads from an error a host handed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ShellError {
    /// The code to read it by: a core error's kind ([`ErrorClass::code`]),
    /// else the code it came with.
    pub code: Option<String>,
    /// A core error's object, as the core reads it ([`Error::to_write_error`]);
    /// `None` for a host's own error, which says only its code and words.
    pub error: Option<WriteError>,
    /// Whether the write it answers changed anything ([`Error::landed`]): a
    /// host's own error by the kind its code names, else it may have.
    pub landed: Landed,
    /// Whether a task's save stands in part with its status
    /// ([`Error::status_landed`]).
    pub status_landed: bool,
}

/// The question [`after_landed_json`] answers: the error a later call met,
/// as it was handed, the `step` it met it at, and whether that step carries
/// OTHER items' writes (a cascade, a parent's subtasks, the day-start
/// review's writes), whose own saves made in part are said under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AfterLandedQuestion {
    #[serde(default)]
    pub code: Option<String>,
    pub message: String,
    pub step: String,
    #[serde(default)]
    pub others: bool,
}

/// The core error a message carries, where it is one: the object a host
/// wrote ([`Error::shell_message`]), read as every object is read
/// (`From<WriteError>`), so its facts hold together. A message that is no
/// error object of a kind the core knows — a host's own words, which may
/// start with a brace or hold JSON as well — carries none: host and shell
/// are one build, so every object a host writes names a kind this reader
/// knows.
fn carried(message: &str) -> Option<Error> {
    if !message.trim_start().starts_with('{') {
        return None;
    }
    let value = serde_json::from_str::<serde_json::Value>(message).ok()?;
    match WriteError::parts_of(&value)? {
        (Some(_), object) => Some(Error::from(object)),
        (None, _) => None,
    }
}

/// The kind a code names, where it names one of the core's.
fn class_named(code: &str) -> Option<ErrorClass> {
    serde_json::from_value(serde_json::Value::String(code.to_owned())).ok()
}

/// What a shell reads from `handed`: a core error by its object, a host's
/// own error by its code alone, which says whether it landed as the kind it
/// names says, and that it may have where it names none of the core's.
pub fn read_shell_error(handed: &HandedError) -> ShellError {
    match carried(&handed.message) {
        Some(err) => ShellError {
            code: Some(err.code().to_owned()),
            error: Some(err.to_write_error()),
            landed: err.landed(),
            status_landed: err.status_landed(),
        },
        None => ShellError {
            code: handed.code.clone(),
            error: None,
            landed: handed
                .code
                .as_deref()
                .and_then(class_named)
                .map_or(Landed::Maybe, ErrorClass::landed),
            status_landed: false,
        },
    }
}

/// What the error `handed` a later call of a save met at `step` becomes when
/// an earlier call of it landed (decision 277): [`Error::after_landed`]. A
/// host's own error is its cause as the kind its code names, internal where
/// it names none of the core's. Where `others` says the step carries other
/// items' writes, one of those items' own save made in part is said under
/// this step, its cause kept: its own step would read as where the whole
/// action stopped (review rounds 2 and 3 of #309). Handed back as a host
/// hands a core error on.
pub fn after_landed(handed: &HandedError, step: &str, others: bool) -> HandedError {
    let err = carried(&handed.message).unwrap_or_else(|| {
        let class = handed
            .code
            .as_deref()
            .and_then(class_named)
            .unwrap_or(ErrorClass::Internal);
        Error::from(WriteError::new(class, handed.message.clone()))
    });
    let after = match err.facts() {
        Some(facts) if others && facts.leftover == Some(WriteLeftover::PartlySaved) => {
            Error::from(WriteError {
                class: ErrorClass::Network,
                step: Some(step.to_owned()),
                ..facts.clone()
            })
        }
        _ => err.after_landed(step),
    };
    HandedError {
        code: Some(after.code().to_owned()),
        message: after.shell_message(),
    }
}

/// [`read_shell_error`] over JSON: a [`HandedError`] in, a [`ShellError`]
/// out.
pub fn shell_error_json(handed_json: &str) -> Result<String, serde_json::Error> {
    let handed: HandedError = serde_json::from_str(handed_json)?;
    serde_json::to_string(&read_shell_error(&handed))
}

/// [`after_landed`] over JSON: an [`AfterLandedQuestion`] in, a
/// [`HandedError`] out.
pub fn after_landed_json(question_json: &str) -> Result<String, serde_json::Error> {
    let question: AfterLandedQuestion = serde_json::from_str(question_json)?;
    let handed = HandedError {
        code: question.code,
        message: question.message,
    };
    serde_json::to_string(&after_landed(&handed, &question.step, question.others))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BusyDetail, BusyReach, WriteRefusal};

    fn handed(err: &Error) -> HandedError {
        HandedError {
            code: Some(err.code().to_owned()),
            message: err.shell_message(),
        }
    }

    fn host(code: Option<&str>, message: &str) -> HandedError {
        HandedError {
            code: code.map(str::to_owned),
            message: message.to_owned(),
        }
    }

    /// A core error reads as the core reads it, with or without the code it
    /// came with (Expo drops it on iOS): its kind, its object, whether it
    /// landed.
    #[test]
    fn a_core_error_reads_by_its_object() {
        for err in [
            Error::Forbidden("no".into()),
            Error::Network("lost".into()),
            Error::AccessNotGranted("calendars".into()),
            Error::unreached("refused"),
            Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Family),
            Error::Internal("x".into()).after_landed(crate::STATUS_STEP),
            Error::Internal("x".into()).after_landed(crate::ASSIGNEES_STEP),
            Error::created_may_stand("out-of-time", true, None),
        ] {
            for code in [Some(err.code().to_owned()), None] {
                let read = read_shell_error(&HandedError {
                    code,
                    message: err.shell_message(),
                });
                assert_eq!(read.code.as_deref(), Some(err.code()), "{err:?}");
                assert_eq!(read.error.as_ref(), Some(&err.to_write_error()), "{err:?}");
                assert_eq!(read.landed, err.landed(), "{err:?}");
                assert_eq!(read.status_landed, err.status_landed(), "{err:?}");
            }
        }
    }

    /// A request never sent is handed over under a network error's code; its
    /// kind in the object says that nothing was changed.
    #[test]
    fn an_unreached_error_reads_as_nothing_changed() {
        let read = read_shell_error(&handed(&Error::unreached("refused")));
        assert_eq!(read.code.as_deref(), Some("network"));
        assert_eq!(read.error.unwrap().class, ErrorClass::Unreached);
        assert_eq!(read.landed, Landed::Never);
    }

    /// A host's own error says its code and words only: whether it landed
    /// as the kind its code names, that it may have where it names none of
    /// the core's; text that looks like JSON but is no error object stays
    /// words.
    #[test]
    fn a_host_error_reads_by_its_code() {
        for (code, message, landed) in [
            (Some("forbidden"), "no", Landed::Never),
            (Some("network"), "lost", Landed::Maybe),
            (Some("invitation_file"), "no file", Landed::Maybe),
            (None, "boom", Landed::Maybe),
            (
                Some("protocol"),
                "{\"error\":\"invalid_grant\"}",
                Landed::Maybe,
            ),
            (Some("conflict"), "{not json", Landed::Never),
            (Some("not_found"), "[1, 2]", Landed::Never),
            (Some("internal"), r#"{"class":"teleported"}"#, Landed::Maybe),
        ] {
            let read = read_shell_error(&host(code, message));
            assert_eq!(read.code.as_deref(), code, "{message}");
            assert_eq!(read.error, None, "{message}");
            assert_eq!(read.landed, landed, "{message}");
            assert!(!read.status_landed, "{message}");
        }
    }

    /// A later call's error becomes what `Error::after_landed` says, a host's
    /// own error by the kind its code names, internal where it names none.
    #[test]
    fn a_later_call_stands_in_part() {
        let after = |handed: HandedError, others: bool| {
            let out = after_landed(&handed, "subtasks", others);
            assert_eq!(out.code.as_deref(), Some("network"));
            read_shell_error(&out).error.unwrap()
        };
        let auth = Error::Authentication("expired".into());
        assert_eq!(
            after(handed(&auth), false),
            auth.after_landed("subtasks").to_write_error()
        );
        for (code, class) in [
            (Some("auth"), ErrorClass::Auth),
            (Some("invitation_file"), ErrorClass::Internal),
            (None, ErrorClass::Internal),
        ] {
            let facts = after(host(code, "words"), false);
            assert_eq!(facts.leftover, Some(WriteLeftover::PartlySaved));
            assert_eq!(facts.step.as_deref(), Some("subtasks"));
            assert_eq!(facts.cause.unwrap().class, class, "{code:?}");
        }
        // A busy provider is a busy cause, its wait gone.
        let busy = Error::provider_busy_waiting(
            BusyDetail::TooManyRequests,
            BusyReach::Account,
            Some(std::time::Duration::from_secs(600)),
        );
        let cause = after(handed(&busy), false).cause.unwrap();
        assert_eq!(cause.refusal, Some(WriteRefusal::ProviderBusy));
        assert_eq!(cause.wait_ms, None);
    }

    /// Another item's save made in part is said under the step that carries
    /// it, its cause kept; under any other step, and for any other leftover,
    /// it stays as it is, under `network`.
    #[test]
    fn another_items_part_is_said_under_its_carrier() {
        let part = Error::Authentication("expired".into()).after_landed(crate::ASSIGNEES_STEP);
        let under = |others: bool| {
            read_shell_error(&after_landed(&handed(&part), "subtasks", others))
                .error
                .unwrap()
        };
        let carried = under(true);
        assert_eq!(carried.step.as_deref(), Some("subtasks"));
        assert_eq!(carried.cause, part.to_write_error().cause);
        assert_eq!(under(false), part.to_write_error());
        let may_stand = Error::created_may_stand("out-of-time", false, None);
        let kept = read_shell_error(&after_landed(&handed(&may_stand), "subtasks", true));
        assert_eq!(
            kept.error.unwrap(),
            WriteError {
                class: ErrorClass::Network,
                ..may_stand.to_write_error()
            }
        );
    }

    /// A host's own error, as both shells read the same rows
    /// (`writeOutcome.json`, `host_errors`): by its code, and as the cause of
    /// a save that stands in part.
    #[test]
    fn the_shared_host_rows_read_by_their_code() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        let rows = fixture["host_errors"].as_array().unwrap();
        assert!(rows.len() >= 6, "the fixture lost its rows");
        for row in rows {
            let handed = host(row["code"].as_str(), row["message"].as_str().unwrap());
            let read = read_shell_error(&handed);
            let landed: Landed = serde_json::from_value(row["landed"].clone()).unwrap();
            assert_eq!(
                (read.code.as_deref(), read.error, read.landed),
                (handed.code.as_deref(), None, landed),
                "{handed:?}"
            );
            let after = after_landed(&handed, row["step"].as_str().unwrap(), false);
            let expected: WriteError = serde_json::from_value(row["after_error"].clone()).unwrap();
            assert_eq!(expected.text(), row["after_log"].as_str().unwrap());
            assert_eq!(read_shell_error(&after).error, Some(expected), "{handed:?}");
        }
    }

    /// The doors read and write JSON, and refuse what is no question.
    #[test]
    fn the_doors_speak_json() {
        let read: ShellError = serde_json::from_str(
            &shell_error_json(r#"{"code":"forbidden","message":"no"}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(read.landed, Landed::Never);
        let read: ShellError =
            serde_json::from_str(&shell_error_json(r#"{"message":"no"}"#).unwrap()).unwrap();
        assert_eq!(read.code, None);
        assert!(shell_error_json("{}").is_err());
        let out: HandedError = serde_json::from_str(
            &after_landed_json(r#"{"code":"auth","message":"x","step":"status"}"#).unwrap(),
        )
        .unwrap();
        assert!(read_shell_error(&out).landed == Landed::Partly);
        assert!(!read_shell_error(&out).status_landed);
        assert!(after_landed_json(r#"{"message":"x"}"#).is_err());
    }
}
