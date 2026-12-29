//! Who you are at an account, and who shares a task list with you.
//!
//! This device has neither users nor sharing: for a list of its own the reads
//! answer nothing, so the frontends show nothing, and a change is an error.

use std::collections::HashSet;
use std::sync::Arc;

use cal_core::{MemberRight, TaskListShare, TaskUser, TasksFeature};
use futures::future::join_all;
use host_core::cache::{own_address, own_person, Lookup};
use host_core::calendar_settings::{
    each_once, used_address_write, used_addresses, CalendarSettings,
};
use host_core::registry::LOCAL_ID;
use plugin_core::FALLBACK_LANG;
use serde::Serialize;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { PeopleCalls, host;
    /// Your address at the account of the calendar you opened, to tell whether
    /// you were invited or invite yourself; `null` where it has none.
    Lookup calendar_current_user_email(calendar_id: String) -> Option<String> =
        Ok::<_, HostError>(host.own_address(&calendar_id, Lookup::Asks).await);

    /// Where answers to a meeting of this calendar go.
    Lookup reply_address(calendar_id: String) -> ReplyAddress = host.reply_address(&calendar_id).await;
    /// The addresses to choose from: those of your accounts first, then those you used
    /// before, each once.
    Lookup known_reply_addresses() -> Vec<String> = host.known_reply_addresses().await;
    /// Answers go to this address now: it is offered first the next time.
    Short used_reply_address(address: String) -> () = host.used_reply_address(&address);

    /// The people a task of this list can be given to.
    Lookup task_list_members(list_id: String) -> Vec<TaskUser> = host.members(&list_id).await;
    /// Who you are at the account of this list. `opened` where you opened a task
    /// or changed one yourself: then it is asked even while the account is held.
    Lookup task_current_user(list_id: String, opened: bool) -> Option<TaskUser> =
        host.own_person(&list_id, Lookup::for_task_user(opened)).await;
    /// With whom this list is shared, and what they may do.
    Lookup task_list_shares(list_id: String) -> Vec<TaskListShare> = host.shares(&list_id).await;
    /// The people at the account of this list that match, to share it with. An
    /// account that knows none answers nothing.
    Lookup task_search_users(list_id: String, query: String) -> Vec<TaskUser> =
        host.search_people(&list_id, &query).await;
    /// Share a list. `member_ref` is what its provider knows a person by when
    /// one is added: a user name, or an address. `right` where it has rights.
    Send task_add_member(list_id: String, member_ref: String, right: Option<MemberRight>) -> () =
        host.shared_list(&list_id)?.add_task_list_member(&list_id, &member_ref, right).await;
    Send task_remove_member(list_id: String, member_ref: String) -> () =
        host.shared_list(&list_id)?.remove_task_list_member(&list_id, &member_ref).await;
    Send task_set_member_right(list_id: String, member_ref: String, right: MemberRight) -> () =
        host.shared_list(&list_id)?
            .set_task_list_member_right(&list_id, &member_ref, right)
            .await;
}

/// Where answers to a meeting go.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReplyAddress {
    /// The one to start with: that of the calendar, or your own; empty for none.
    pub first: String,
    /// Your own at the account of the calendar, where it has one.
    pub own: Option<String>,
}

impl Host {
    async fn reply_address(&self, calendar_id: &str) -> HostResult<ReplyAddress> {
        let set = CalendarSettings::read(&self.stored()?, calendar_id).reply_to;
        let own = self.own_address(calendar_id, Lookup::Asks).await;
        let own = own
            .map(|it| it.trim().to_owned())
            .filter(|it| !it.is_empty());
        Ok(ReplyAddress {
            first: set.or_else(|| own.clone()).unwrap_or_default(),
            own,
        })
    }

    async fn known_reply_addresses(&self) -> HostResult<Vec<String>> {
        let rows = self
            .reads()
            .calendars(&self.plugin_manager, FALLBACK_LANG)
            .await?;
        // One calendar of each account answers for its address.
        let mut accounts = HashSet::new();
        let one_each = rows.iter().filter(|row| accounts.insert(&row.account_id));
        let asked = one_each.map(|row| self.own_address(&row.inner.id, Lookup::WaitsUnlessUnknown));
        let own = join_all(asked).await;
        let used = used_addresses(&self.stored()?);
        let known = own.iter().flatten().chain(&used);
        Ok(each_once(known.map(String::as_str)))
    }

    fn used_reply_address(&self, address: &str) -> HostResult<()> {
        match used_address_write(&self.stored()?, address) {
            Some((key, text)) => self.set_pref(key, Some(text)),
            None => Ok(()),
        }
    }

    async fn own_address(&self, calendar_id: &str, lookup: Lookup) -> Option<String> {
        let adapter = self.route(calendar_id).ok().flatten()?;
        let account = self.registry.account_for_calendar(calendar_id)?;
        let address = own_address(&self.cache, adapter.as_ref(), &account, lookup).await;
        address.unwrap_or(None)
    }

    async fn members(&self, list_id: &str) -> HostResult<Vec<TaskUser>> {
        // An account that is not open is an error: an empty list would say
        // that nobody can be given the task (decision 130).
        match self.route_task_list(list_id)? {
            None => Ok(Vec::new()),
            Some(adapter) => Ok(adapter.list_task_list_members(list_id).await?),
        }
    }

    pub(super) async fn own_person(
        &self,
        list_id: &str,
        lookup: Lookup,
    ) -> HostResult<Option<TaskUser>> {
        let Some(adapter) = self.route_task_list(list_id).ok().flatten() else {
            return Ok(None);
        };
        let account = self
            .registry
            .account_for_task_list(list_id)
            .unwrap_or_else(|| LOCAL_ID.to_string());
        Ok(own_person(&self.cache, adapter.as_ref(), &account, lookup).await?)
    }

    async fn shares(&self, list_id: &str) -> HostResult<Vec<TaskListShare>> {
        match self.route_task_list(list_id).ok().flatten() {
            None => Ok(Vec::new()),
            Some(adapter) => Ok(adapter.list_task_list_shares(list_id).await?),
        }
    }

    async fn search_people(&self, list_id: &str, query: &str) -> HostResult<Vec<TaskUser>> {
        match self.route_task_list(list_id).ok().flatten() {
            None => Ok(Vec::new()),
            Some(adapter) => Ok(adapter.search_users(query).await?),
        }
    }

    /// The account of a list that can be shared at all.
    fn shared_list(&self, list_id: &str) -> HostResult<Arc<dyn TasksFeature>> {
        self.route_task_list(list_id)?.ok_or_else(|| {
            HostError::new("unsupported", "a list of this device is shared with nobody")
        })
    }
}
