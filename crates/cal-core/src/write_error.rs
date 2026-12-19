//! A core error as data (DESIGN-write-operations.md §9.5): its kind, which a
//! host reads instead of naming a variant (stage 2-2a), and the one object
//! that carries it with its text between plugin and host (stage 2-2b).

use serde::{Deserialize, Serialize};

/// The kind of an error, as a host hands it to a shell: the word
/// [`Self::code`] gives, which is also its name on the plugin wire. The
/// core's [`crate::Error`] says its own with [`crate::Error::class`], so a
/// host reads the kind without naming a variant, and a new variant costs no
/// host an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
            Self::Network => "network",
            Self::Protocol => "protocol",
            Self::InvalidInput => "invalid_input",
            Self::Unsupported => "unsupported",
            Self::Internal => "internal",
            Self::Io => "io",
        }
    }
}

/// An error as one object: its kind and its text. What a plugin answers a
/// failed call with (plugin ABI 6), and what a moved event's failed read back
/// says ([`crate::MovedEvent::read_error`]). Built from a core error with
/// [`crate::Error::to_write_error`], read back into one with `From`.
///
/// On the wire: `{"class": "not_found", "detail": "event gone"}`. `detail`
/// may be left out when it is empty; members a reader does not know are
/// ignored, so a later stage can add some without a new ABI. What crosses
/// from a plugin is read with [`Self::parts_of`], which a later revision's
/// kind does not fail; the derived reader is strict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteError {
    pub class: ErrorClass,
    /// The text that goes with it, tokens and all: what
    /// [`crate::Error::shell_text`] gives.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

impl WriteError {
    pub fn new(class: ErrorClass, detail: impl Into<String>) -> Self {
        Self {
            class,
            detail: detail.into(),
        }
    }

    /// An error object as every reader of a plugin's answer takes it, so a
    /// later revision's words never fail what carries them: the kind it
    /// names, if this reader knows that kind, and its text (`""` where the
    /// text is missing or no string). `None` for anything that is no error
    /// object: a value that is no JSON object, or one without a `class`.
    /// What stands in for a kind it does not know is the caller's: a failed
    /// call's status, or internal for a moved event's read error
    /// ([`crate::MovedEvent::read_error`]).
    pub fn parts_of(value: &serde_json::Value) -> Option<(Option<ErrorClass>, String)> {
        let object = value
            .as_object()
            .filter(|object| object.contains_key("class"))?;
        let class = object
            .get("class")
            .and_then(|class| ErrorClass::deserialize(class).ok());
        let detail = object
            .get("detail")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Some((class, detail))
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
    let (class, detail) = WriteError::parts_of(&value)
        .ok_or_else(|| serde::de::Error::custom("read_error is no error object"))?;
    Ok(Some(WriteError::new(
        class.unwrap_or(ErrorClass::Internal),
        detail,
    )))
}

/// `code: detail`, or the code alone where there is no detail: how a log
/// line names the error.
impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.detail.is_empty() {
            f.write_str(self.class.code())
        } else {
            write!(f, "{}: {}", self.class.code(), self.detail)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [ErrorClass; 10] = [
        ErrorClass::Auth,
        ErrorClass::Forbidden,
        ErrorClass::NotFound,
        ErrorClass::Conflict,
        ErrorClass::Network,
        ErrorClass::Protocol,
        ErrorClass::InvalidInput,
        ErrorClass::Unsupported,
        ErrorClass::Internal,
        ErrorClass::Io,
    ];

    /// Every kind is named on the wire by the code a shell reads it under.
    #[test]
    fn a_class_is_named_on_the_wire_by_its_code() {
        for class in CLASSES {
            assert_eq!(
                serde_json::to_value(class).unwrap(),
                serde_json::json!(class.code()),
                "{class:?}"
            );
            let back: ErrorClass = serde_json::from_value(serde_json::json!(class.code())).unwrap();
            assert_eq!(back, class);
        }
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
    /// know is no kind, a text that is no string is empty, and only an object
    /// with a `class` is an error object.
    #[test]
    fn a_plugin_s_object_is_read_for_what_it_can_say() {
        let parts = |text: &str| WriteError::parts_of(&serde_json::from_str(text).unwrap());
        assert_eq!(
            parts(r#"{"class":"not_found","detail":"gone","later":1}"#),
            Some((Some(ErrorClass::NotFound), "gone".into()))
        );
        assert_eq!(
            parts(r#"{"class":"unreached","detail":"queued"}"#),
            Some((None, "queued".into()))
        );
        for text in [
            r#"{"class":"auth"}"#,
            r#"{"class":"auth","detail":null}"#,
            r#"{"class":"auth","detail":5}"#,
        ] {
            assert_eq!(
                parts(text),
                Some((Some(ErrorClass::Auth), String::new())),
                "{text}"
            );
        }
        assert_eq!(
            parts(r#"{"class":7,"detail":"x"}"#),
            Some((None, "x".into()))
        );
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
            moved(r#","read_error":{"class":"unreached","detail":"queued"}"#)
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
    }
}
