//! Aperio host-core — the Tauri-free half of the desktop backend.
//!
//! This crate holds the host logic that has no business knowing about
//! Tauri: the SQLite handle, portable data-path resolution, account +
//! secret persistence, the adapter registry, and the cache / sync
//! stores. The desktop `src-tauri` backend and the phone's host
//! (`aperio-host`) both build on top of it, so the two run literally the
//! same engine (DESIGN.md section 22).
//!
//! Modules are extracted from `src-tauri` one dependency-ordered layer
//! at a time, each a behaviour-preserving move. `src-tauri` re-exports
//! what it moved out so existing `crate::<mod>` references keep
//! resolving.

pub mod account_actions;
pub mod account_form;
pub mod account_gate;
pub mod account_host;
pub mod account_local;
pub mod account_setup;
pub mod account_traffic;
pub mod account_update;
pub mod accounts;
pub mod birthdays;
pub mod builtin_adapters;
pub mod cache;
pub mod calendar_facts;
pub mod calendar_settings;
pub mod conflicts;
pub mod contact_actions;
pub mod contact_books;
pub mod contact_save;
pub mod contact_sync;
mod contact_versions;
pub mod container_actions;
pub mod containers;
pub mod credential_sync;
pub mod day_start;
pub mod db;
pub mod device_names;
pub mod earlier;
pub mod event_actions;
pub mod event_anew;
pub mod event_answers;
pub mod event_carry;
pub mod event_drop;
pub mod event_edit;
pub mod event_groups;
pub mod event_import;
pub mod event_links;
pub mod event_log;
pub mod event_meetings;
pub mod event_reminders;
pub mod event_removal;
pub mod event_save;
mod event_versions;
pub mod event_write;
pub mod feedback;
pub mod file_import;
pub mod free_busy;
pub mod front;
pub mod gate_observer;
pub mod invitation_mail;
pub mod invitation_reply;
pub mod invitation_send;
pub mod logging;
pub mod meeting_groups;
mod meeting_plan;
mod meeting_successors;
pub mod meetings;
pub mod moves;
pub mod operations;
pub mod overrides;
pub mod paths;
pub mod pending_words;
pub mod plugin_channel;
pub mod reads;
pub mod refresh_failures;
pub mod registry;
pub mod reminders;
pub mod remote_plugins;
pub mod rsvp;
pub mod series_read;
pub mod settings_backfill;
pub mod sftp_host_keys;
pub mod sound;
pub mod sound_assets;
pub mod startup;
pub mod sync;
pub mod sync_actions;
pub mod sync_log;
pub mod sync_standing;
pub mod sync_target;
pub mod task_actions;
pub mod task_edit;
pub mod task_family;
pub mod task_status;
pub mod task_write;
pub mod user_prefs;
pub mod vc_calendar;
pub mod waiting_words;
pub mod wire;
#[cfg(test)]
mod write_fixture;
pub mod write_notice;

pub use db::{DbError, DbHandle, DbResult, SharedConn, CURRENT_SCHEMA_VERSION};
pub use paths::{resolve_data_dir, DataDirKind, DataDirResolution};
