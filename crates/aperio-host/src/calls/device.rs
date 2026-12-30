//! The device's own calendars and reminders, where the frontend handed them
//! over ([`Host::set_device_provider`]).
//!
//! Their account stays on this device: neither adding nor removing it is told
//! to the others, which could not open it.

use std::collections::BTreeSet;
use std::sync::Arc;

use adapter_device_calendar::{read_device_access, DeviceAdapter, DeviceCalendarProvider};
use cal_core::os_access::{ask_on_start, repair_for, AccessRepair, OsAccess, OsAccessReport};
use cal_core::{CalendarFeature, TasksFeature};
use host_core::account_actions::AccountDone;
use host_core::accounts::{Account, AccountsRepo, AdapterKind};
use host_core::builtin_adapters::device_calendar_kind;
use host_core::cache::SyncScope;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { DeviceCalls, host;
    /// Add the device's own calendars as an account. The permission is asked for
    /// before.
    Short add_device_calendar(display_name: String, lang: Option<String>) -> AccountDone =
        host.add_device_calendar(&display_name)
            .map(|added| host.account_actions(&host.db.shared(), lang.as_deref()).added(added));
    /// What the system allows, whether to ask for it now, what "Allow access…"
    /// does, and whether a permission that came needs a reload. Asks nobody.
    Short device_calendar_access() -> OsAccessReport =
        Ok::<_, HostError>(host.device_access());
    /// Have the system ask for the calendars, the reminders, or both. `true`
    /// where everything asked for is allowed. The caller reads the accounts again.
    Prompt request_device_calendar_access(events: bool, reminders: bool) -> bool =
        host.request_device_access(events, reminders);
}

impl Host {
    fn needed_device_provider(&self) -> HostResult<Arc<dyn DeviceCalendarProvider>> {
        self.device_provider()
            .ok_or_else(|| HostError::invalid("this device has no calendars of its own"))
    }

    fn add_device_calendar(&self, display_name: &str) -> HostResult<Account> {
        // Asked before the row is written: an account whose adapter can never
        // open is worse than a refusal.
        let provider = self.needed_device_provider()?;
        let shared = self.db.shared();
        let account = host_core::accounts::create_account(
            &self.plugin_manager,
            &AccountsRepo::new(&shared),
            AdapterKind::new(AdapterKind::DEVICE_CALENDAR),
            display_name.trim(),
            "{}",
        )?;
        self.register_device_adapter(&account.id, provider);
        self.refresh_accounts(BTreeSet::from([account.id.clone()]));
        Ok(account)
    }

    /// The accounts that show the device's calendars, as (id, name).
    pub(crate) fn device_accounts(&self) -> Vec<(String, String)> {
        let shared = self.db.shared();
        let accounts = AccountsRepo::new(&shared).list().unwrap_or_default();
        let kind = device_calendar_kind();
        let own = accounts.into_iter().filter(|a| a.adapter_kind == kind);
        own.map(|a| (a.id, a.display_name)).collect()
    }

    /// Open the account `account_id` on `provider`: calendars always, tasks
    /// where the device keeps reminders.
    pub(crate) fn register_device_adapter(
        &self,
        account_id: &str,
        provider: Arc<dyn DeviceCalendarProvider>,
    ) {
        let reminders = provider.supports_reminders();
        let adapter = Arc::new(DeviceAdapter::new(provider));
        let calendars: Arc<dyn CalendarFeature> = adapter.clone();
        let tasks = reminders.then_some(adapter as Arc<dyn TasksFeature>);
        self.registry
            .register_host_adapter(account_id, Some(calendars), tasks);
    }

    /// The rules are `cal_core::os_access`'s; this gathers what they go by, and
    /// writes one line to the log: after a move to another phone it is the
    /// first answer to whether the permission came along.
    fn device_access(&self) -> OsAccessReport {
        let accounts = self.device_accounts();
        let mut settled_by_grant = Vec::new();
        let report = match self.device_provider() {
            None => OsAccessReport {
                account_names: Vec::new(),
                calendar: OsAccess::Undetermined,
                tasks: None,
                ask_now: None,
                repair: AccessRepair::None,
                restorable: false,
            },
            Some(provider) => {
                let access = read_device_access(provider.as_ref());
                settled_by_grant = access.settled_by_grant();
                let (calendar, tasks) = (access.calendar, access.tasks);
                // Allowed now, but the cache still holds the calendars back:
                // the permission came from the system's settings while Aperio
                // waited, and nothing else reads the account again before the
                // next pass.
                let restorable = accounts.iter().any(|(id, _)| {
                    (calendar == OsAccess::Full
                        && self.cache.access_withheld(id, SyncScope::Calendars))
                        || (tasks == Some(OsAccess::Full)
                            && self.cache.access_withheld(id, SyncScope::TaskLists))
                });
                let any = !accounts.is_empty();
                OsAccessReport {
                    account_names: accounts.iter().map(|(_, name)| name.clone()).collect(),
                    calendar,
                    tasks,
                    ask_now: ask_on_start(calendar, tasks, any),
                    repair: if any {
                        repair_for(calendar, tasks)
                    } else {
                        AccessRepair::None
                    },
                    restorable,
                }
            }
        };
        tracing::info!(
            target: "aperio::device",
            calendar = ?report.calendar,
            tasks = ?report.tasks,
            accounts = accounts.len(),
            ask = ?report.ask_now,
            repair = ?report.repair,
            restorable = report.restorable,
            settled_by_grant = ?settled_by_grant,
            "device calendar access"
        );
        report
    }

    fn request_device_access(&self, events: bool, reminders: bool) -> HostResult<bool> {
        let provider = self.needed_device_provider()?;
        let before = access_words(provider.as_ref());
        let granted = provider.request_access(events, reminders);
        // Before and after in one line: what the prompt changed, not just what
        // was tapped.
        tracing::info!(
            target: "aperio::device",
            events,
            reminders,
            granted = ?granted.as_ref().ok(),
            "device calendar access requested: before {before}, after {}",
            access_words(provider.as_ref())
        );
        granted.map_err(HostError::internal)
    }
}

/// What the system allows right now, for the log. Names what it said "never
/// asked" for although it was allowed in this run (decision 187).
fn access_words(provider: &dyn DeviceCalendarProvider) -> String {
    let access = read_device_access(provider);
    let settled = access.settled_by_grant();
    let by_grant = if settled.is_empty() {
        String::new()
    } else {
        format!(
            " (stated never asked, granted this run: {})",
            settled.join(", ")
        )
    };
    format!(
        "calendar={:?} tasks={:?}{by_grant}",
        access.calendar, access.tasks
    )
}
