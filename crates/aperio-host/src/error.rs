//! What went wrong, as every frontend hears it.

use host_core::account_host::AccountError;
use host_core::account_setup::AccountSetupError;
use host_core::accounts::AccountsError;
use host_core::conflicts::ConflictsError;
use host_core::event_groups::EventGroupsError;
use host_core::invitation_mail::InvitationError;
use host_core::overrides::OverridesError;
use host_core::registry::RegistryError;
use host_core::sound_assets::ImportSoundError;
use host_core::sync_target::Refusal;
use plugin_core::{DiscoverError, InteractiveAuthError};
use sync_core::SyncError;

/// A call that did not do what it was asked.
///
/// `code` is stable and names the kind of failure; a frontend acts on it.
/// `message` is a host's own words, in English, or for a core error its object
/// as JSON ([`cal_core::Error::shell_message`]). The frontends read both
/// through the shared readers (`errorMessage`, `writeErrorMessage` and the
/// others in `@aperio/shared`), never raw.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct HostError {
    pub code: &'static str,
    pub message: String,
}

pub type HostResult<T> = Result<T, HostError>;

impl HostError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { code, message }
    }

    /// Something the caller sent cannot be used.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message)
    }

    /// The database, the keychain or the disk of this device failed.
    pub fn internal(err: impl std::fmt::Display) -> Self {
        Self::new("internal", err.to_string())
    }
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for HostError {}

/// A core error crosses whole: its kind's code and its object, which the
/// frontends read with the core's rules (`shellErrorRead`).
impl From<cal_core::Error> for HostError {
    fn from(err: cal_core::Error) -> Self {
        Self::new(err.code(), err.shell_message())
    }
}

impl From<ConflictsError> for HostError {
    fn from(err: ConflictsError) -> Self {
        cal_core::Error::from(err).into()
    }
}

impl From<OverridesError> for HostError {
    fn from(err: OverridesError) -> Self {
        cal_core::Error::from(err).into()
    }
}

impl From<Refusal> for HostError {
    fn from(refusal: Refusal) -> Self {
        Self::new(refusal.code, refusal.message)
    }
}

impl From<SyncError> for HostError {
    fn from(err: SyncError) -> Self {
        Refusal::from(err).into()
    }
}

impl From<AccountsError> for HostError {
    fn from(err: AccountsError) -> Self {
        let code = match err {
            AccountsError::NotFound(_) => "not_found",
            AccountsError::DeleteLocalForbidden => "forbidden",
            AccountsError::Sqlite(_) | AccountsError::Waiting(_) => "internal",
            // The account screens lead to the account that is there before it
            // gets here; this is the backstop, and trying again would not
            // change it.
            AccountsError::KindTaken { .. } => "conflict",
        };
        Self::new(code, err.to_string())
    }
}

impl From<AccountSetupError> for HostError {
    fn from(err: AccountSetupError) -> Self {
        AccountError::from(err).into()
    }
}

impl From<AccountError> for HostError {
    fn from(err: AccountError) -> Self {
        let code = match err {
            AccountError::Row(err) => return err.into(),
            // The adapter's own error keeps its kind and its facts (a busy
            // provider, decision 273).
            AccountError::Probe(RegistryError::Probe(err)) => return err.into(),
            AccountError::Action(err) => return err.into(),
            AccountError::SignIn(err) => return err.into(),
            AccountError::Probe(_) => "probe_failed",
            // The one refusal a frontend answers: it asks for the secret and
            // signs in again.
            AccountError::Setup(AccountSetupError::ClientSecretRequired(_)) => {
                "client_secret_required"
            }
            AccountError::Setup(AccountSetupError::Secret(_)) | AccountError::Adapter(_) => {
                "internal"
            }
            AccountError::Setup(_) | AccountError::Needs { .. } => "invalid_input",
            AccountError::Cancelled | AccountError::NoCode => "auth",
            AccountError::Unserved(_) => "unsupported",
            AccountError::SyncTarget => "active_sync_conflict",
            AccountError::Protocol(_) => "protocol",
        };
        Self::new(code, err.to_string())
    }
}

impl From<InteractiveAuthError> for HostError {
    fn from(err: InteractiveAuthError) -> Self {
        let code = match err {
            InteractiveAuthError::Provider(err) => return err.into(),
            InteractiveAuthError::PluginMissing(_) => "plugin_missing",
            InteractiveAuthError::Unsupported(_) => "unsupported",
            // A sign-in the provider or the person turned down, in the
            // plugin's words.
            InteractiveAuthError::Plugin(_) => "auth",
        };
        Self::new(code, err.to_string())
    }
}

impl From<DiscoverError> for HostError {
    fn from(err: DiscoverError) -> Self {
        let code = match err {
            DiscoverError::Provider(err) => return err.into(),
            DiscoverError::PluginMissing(_) => "plugin_missing",
            DiscoverError::Unsupported(_) => "unsupported",
            // So the form can offer to enter the address by hand; the
            // plugin's words say what it asked and what came back.
            DiscoverError::Plugin(_) => "not_found",
        };
        Self::new(code, err.to_string())
    }
}

/// The two refusals a grouping can meet are answers, not failures, so each has
/// a code of its own.
impl From<EventGroupsError> for HostError {
    fn from(err: EventGroupsError) -> Self {
        let code = match err {
            EventGroupsError::TooFewMembers => "event_group_too_few",
            // Both events are grouped already, with different partners: only
            // the user can say what that should become.
            EventGroupsError::ConflictingGroups => "event_group_conflict",
            EventGroupsError::Sqlite(_) | EventGroupsError::Vanished => "internal",
        };
        Self::new(code, err.to_string())
    }
}

/// Why an event cannot go out as a file.
impl From<InvitationError> for HostError {
    fn from(err: InvitationError) -> Self {
        let code = match err {
            InvitationError::NoUid => "invitation_no_uid",
            InvitationError::NoAttendees => "invitation_no_attendees",
            InvitationError::NoOrganizer => "invitation_no_reply_address",
        };
        Self::new(code, err.to_string())
    }
}

impl From<ImportSoundError> for HostError {
    fn from(err: ImportSoundError) -> Self {
        let code = match err {
            ImportSoundError::UnsupportedFormat(_) | ImportSoundError::TooLarge { .. } => {
                "invalid_input"
            }
            ImportSoundError::Io(_) => "internal",
        };
        Self::new(code, err.to_string())
    }
}
