//! The tables of what a frontend asks for, one file per area, and what stands
//! behind the calls that take more than a line.

use crate::call::Call;

mod about;
pub(crate) mod accounts;
mod contacts;
mod containers;
pub(crate) mod day_start;
mod device;
pub(crate) mod event_editor;
mod event_groups;
mod events;
mod files;
pub(crate) mod invitations;
mod labels;
mod overview;
mod pending;
mod people;
mod refresh;
pub(crate) mod reminders;
mod settings;
mod sync;
mod tasks;
pub(crate) mod visibility;

pub(crate) const TABLES: &[&[Call]] = &[
    about::CALLS,
    accounts::CALLS,
    contacts::CALLS,
    containers::CALLS,
    day_start::CALLS,
    device::CALLS,
    event_editor::CALLS,
    event_groups::CALLS,
    events::CALLS,
    files::CALLS,
    invitations::CALLS,
    labels::CALLS,
    overview::CALLS,
    pending::CALLS,
    people::CALLS,
    refresh::CALLS,
    reminders::CALLS,
    settings::CALLS,
    sync::CALLS,
    tasks::CALLS,
    visibility::CALLS,
];

/// Every call a frontend can make, with what it takes and answers.
#[cfg(feature = "ts-export")]
#[derive(ts_rs::TS)]
#[ts(export)]
#[allow(dead_code)]
pub struct HostCalls {
    #[ts(flatten)]
    about: about::AboutCalls,
    #[ts(flatten)]
    accounts: accounts::AccountCalls,
    #[ts(flatten)]
    contacts: contacts::ContactCalls,
    #[ts(flatten)]
    containers: containers::ContainerCalls,
    #[ts(flatten)]
    day_start: day_start::DayStartCalls,
    #[ts(flatten)]
    device: device::DeviceCalls,
    #[ts(flatten)]
    event_editor: event_editor::EditorCalls,
    #[ts(flatten)]
    event_groups: event_groups::GroupCalls,
    #[ts(flatten)]
    events: events::EventCalls,
    #[ts(flatten)]
    files: files::FileCalls,
    #[ts(flatten)]
    invitations: invitations::InvitationCalls,
    #[ts(flatten)]
    labels: labels::LabelCalls,
    #[ts(flatten)]
    overview: overview::OverviewCalls,
    #[ts(flatten)]
    pending: pending::PendingCalls,
    #[ts(flatten)]
    people: people::PeopleCalls,
    #[ts(flatten)]
    refresh: refresh::RefreshCalls,
    #[ts(flatten)]
    reminders: reminders::ReminderCalls,
    #[ts(flatten)]
    settings: settings::SettingCalls,
    #[ts(flatten)]
    sync: sync::SyncCalls,
    #[ts(flatten)]
    tasks: tasks::TaskCalls,
    #[ts(flatten)]
    visibility: visibility::VisibilityCalls,
}
