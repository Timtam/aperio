//! The whole engine behind one handle.
//!
//! [`Host`] opens the database and everything over it (accounts, their
//! adapters, the cache, the changes that wait, the sync) and does what a
//! frontend asks by name through [`Host::call`]. It knows no binding, no
//! window and no operating system. What only a frontend has, it hands over
//! when it opens the host ([`Setup`]): where secrets are kept, which adapters
//! are linked, who is told of a change.
//!
//! The rules themselves live in `cal_core`, the stores and flows in
//! `host_core`; this crate puts them together (DESIGN-core-frontends.md).

mod call;
mod calls;
mod error;
mod event;
mod failures;
mod host;
mod reminder_clock;
mod rounds;

#[cfg(test)]
mod tests;

pub use call::{lane_of, CallLane, HostAnswer};
pub use calls::invitations::{InvitationFile, InvitationToSend};
pub use calls::reminders::UpcomingReminder;
pub use error::{HostError, HostResult};
pub use event::{HostEvent, HostObserver, SyncNews};
pub use host::{Host, LogSink, Setup};
pub use reminder_clock::Bell;
