//! Where this device syncs to: an account row, and a device-local pointer at it.
//!
//! [`connect`] writes a target from the connect form, [`select_account`]
//! points at an account the device already has, [`disconnect`] lets go of it,
//! and [`restore_sync_target`] opens it again at start-up. Both hosts call
//! these; neither keeps a copy of the rules.
//!
//! ## These names never sync
//!
//! Which target a device uses, and the credentials for it, are that device's
//! own business. One machine syncs to an SFTP host with a key at
//! `/home/anna/.ssh/id_ed25519`; another syncs to a folder on a NAS.
//! Propagating either would be wrong, and propagating a sync target through the
//! sync it configures is circular. The account rows travel; the pointer
//! ([`PREF_SELECTED_ACCOUNT`]) does not, and `from_account`'s
//! `the_choice_never_crosses_devices` test holds it to that.
//!
//! ## What the `sync.adapter.` prefix still holds
//!
//! Before August a device kept its target in twenty `sync.adapter.*`
//! preferences and seven keychain pseudo-accounts. Nothing reads those any
//! more, and they are left where they are. Three live values share the
//! prefix, and nothing may sweep it: the encryption key
//! ([`SECRET_ACCOUNT_E2E`]), its flag (`sync.adapter.e2eEnabled`), and the SFTP
//! host-key pins (`sync.adapter.sftp.knownHosts.*`).

mod build;
mod connect;
mod from_account;
mod host;
mod kinds;
mod plugins;
mod refusal;
mod restore;

pub use build::Unbuildable;

/// What the two hosts call when the user connects or disconnects: the account
/// row, its credentials and the pointer.
pub use connect::{connect, disconnect, preview_adapter, summary, ConnectError, SyncTargetSummary};

pub use from_account::{
    account_host_key_pin, build_selected, from_account, select_account, selected_account_id,
    HostKeyPinInfo, SyncPlugins, PREF_SELECTED_ACCOUNT,
};

/// What the user does with the target, in one order of steps for both hosts.
pub use host::{Described, HostKeyPreview, HostKeyPreviewStatus, Rewritten, SyncHost};
pub use plugins::LoadedPlugins;
pub use refusal::Refusal;

/// What both hosts call once at start-up: open whatever this device syncs
/// through, and say in the log what happened.
pub use restore::restore_sync_target;

/// The keychain id of the end-to-end encryption data key. Losing this means
/// losing the ability to rejoin an existing sync at all: a wiped install can
/// only start a new one.
pub const SECRET_ACCOUNT_E2E: &str = "sync.adapter.e2e";

/// The SFTP plugin, which both hosts ask for a server's host key before the
/// user trusts it.
pub const PLUGIN_ID_SFTP: &str = "com.aperio.sync-adapter-sftp";
