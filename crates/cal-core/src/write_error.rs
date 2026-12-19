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
/// ignored, so a later stage can add some without a new ABI.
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

    #[test]
    fn a_log_line_names_the_code_then_the_text() {
        assert_eq!(
            WriteError::new(ErrorClass::NotFound, "event gone").to_string(),
            "not_found: event gone"
        );
        assert_eq!(WriteError::new(ErrorClass::Io, "").to_string(), "io");
    }
}
