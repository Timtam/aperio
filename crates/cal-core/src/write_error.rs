//! The kind of a core error, as data a host reads instead of naming a
//! variant (DESIGN-write-operations.md §9.5, stage 2-2a); the text it hands
//! on with it comes from [`crate::Error::shell_text`].

/// The kind of an error, as a host hands it to a shell: the word
/// [`Self::code`] gives. The core's [`crate::Error`] says its own with
/// [`crate::Error::class`], so a host reads the kind without naming a
/// variant, and a new variant costs no host an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
        }
    }
}
