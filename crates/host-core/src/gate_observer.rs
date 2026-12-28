//! Every provider call at the registry tells the account gate what it met
//! (stage 1b-1b-3, `DESIGN-write-operations.md` §9.4.5a): an error that
//! names a wait sets it, as far as the provider's answer reaches (G7); a
//! success that reached the provider lifts it (G3). An observer never holds
//! a call back (G2): the reads that wait ask the gate themselves (1b-1b-4).
//! Because it sees each answer before any host code, a busy answer a host
//! swallows (the original kept after a move, a contact search that drops a
//! busy source) is noted all the same; one a plugin swallows inside itself
//! never reaches it.
//!
//! Before it goes out, every call takes its turn ([`crate::account_traffic`],
//! stage 4-4): the calls of an account begin no closer together than its
//! adapter declares, a write first. A call of the queue or of a refresh that
//! had to wait for its turn looks at the gate once more: a wait named
//! meanwhile holds it, and it answers as the provider did, unasked. Your own
//! calls go on asking (G2).
//!
//! Only a call that always asks the provider lifts the gate: the reads of
//! events, tasks and changes and the meetings listed (`Answer::Provider`),
//! and the writes (`Answer::Write`). An iCal feed's body, which its plugin
//! keeps for half a minute, counts: it is never kept past a busy answer. A
//! call that may answer from memory or from nothing (`Answer::Maybe`)
//! says nothing about the provider when it succeeds: the listings of
//! calendars, task lists and contact lists and a list's contacts (Exchange
//! keeps its directory for half an hour, an iCal feed its body, Google's
//! contact lists are fixed, a CalDAV account without calendars or address
//! books has nothing to ask), the own address, the own person, a search, members, shares, sections, a photo,
//! dropping the contacts cache (it asks nothing), the free/busy times, and
//! a meeting looked up by its link (an empty one asks nothing). The rows of
//! a series and a meeting read by its id always ask, but are rare enough
//! that they only set the gate. Each method names its own;
//! `tests/gate_observer.rs` in `host-plugins` checks that every method of
//! the four traits is forwarded here, to the same method, with its trait's
//! family and with the answer its table there names. Checking an account's
//! settings before saving (`AdapterRegistry::probe_account`) goes past the
//! gate: it asks with the form's values, which may name another server
//! than the account's.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use cal_core::account_gate::{answer_unasked, Family};
use cal_core::{
    AttendeeStatus, Calendar, CalendarFeature, ChangeSet, Contact, ContactList, ContactPhoto,
    ContactsFeature, DateRange, Event, FreeBusy, ItemRef, MemberRight, MovedEvent, NewContact,
    NewEvent, NewTask, Result, Section, Task, TaskList, TaskListShare, TaskUser, TasksFeature,
};
use chrono::{DateTime, Utc};
use vc_core::{
    Meeting, MeetingChange, MeetingId, MeetingRemoval, NewMeeting, VcAdapter, VcError, VcResult,
};

use crate::account_gate::{now_ms, AccountGates};
use crate::account_traffic::{AccountTraffic, Rank, Turn};
use crate::operations::Waits;

/// Whether a success says the provider answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The call always asks the provider: its success lifts the gate.
    Provider,
    /// Such a call that changes something there: where you wait for it, it goes
    /// before what is only read.
    Write,
    /// The call may answer without asking (from memory, a default, or a
    /// slot the plugin left empty), or is left out as rare: its success
    /// lifts nothing.
    Maybe,
}

impl Answer {
    fn is_the_providers(self) -> bool {
        matches!(self, Self::Provider | Self::Write)
    }

    fn rank(self) -> Rank {
        match self {
            Self::Write => Rank::Save,
            Self::Provider | Self::Maybe => Rank::Look,
        }
    }
}

/// One account's watch on its provider calls.
#[derive(Clone)]
struct Watch {
    account: String,
    gates: AccountGates,
    traffic: Arc<AccountTraffic>,
}

impl Watch {
    fn new(account: &str, gates: AccountGates) -> Self {
        Self {
            account: account.to_owned(),
            traffic: gates.traffic(account),
            gates,
        }
    }

    /// Wait until a call may begin. The error is its answer where a wait named
    /// meanwhile holds it.
    async fn turn(&self, family: Option<Family>, answer: Answer) -> Result<Turn> {
        let turn = self.traffic.turn(answer.rank()).await;
        if turn.look_at_the_gate {
            match self.gates.held_call(&self.account, family) {
                Ok(None) => {}
                Ok(Some((scope, entry))) => return Err(answer_unasked(scope, &entry, now_ms())),
                Err(db) => {
                    tracing::warn!(account = %self.account, error = %db, "the account gate could not be read");
                }
            }
        }
        Ok(turn)
    }

    /// Ask `call` and tell the gate what it met.
    async fn ask<T>(
        &self,
        family: Option<Family>,
        answer: Answer,
        call: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let (read, _) = self.ask_at(family, answer, call).await?;
        Ok(read)
    }

    /// [`Self::ask`], with when the call began.
    async fn ask_at<T>(
        &self,
        family: Option<Family>,
        answer: Answer,
        call: impl Future<Output = Result<T>>,
    ) -> Result<(T, i64)> {
        let turn = self.turn(family, answer).await?;
        let started = now_ms();
        let result = call.await;
        match &result {
            Ok(_) if answer.is_the_providers() => self.lift(family, started, turn.began_ms),
            Ok(_) => {}
            Err(err) => self.note(family, err, Some(turn.began_ms)),
        }
        result.map(|read| (read, started))
    }

    /// [`Self::ask`] for a read of the items `T` of `list`: what waits there for a
    /// sign-in goes on. It does too where the adapter answered from what it kept: the
    /// next try finds out.
    async fn ask_list<T: Waits, R>(
        &self,
        family: Option<Family>,
        answer: Answer,
        list: &str,
        call: impl Future<Output = Result<R>>,
    ) -> Result<R> {
        let (read, started) = self.ask_at(family, answer, call).await?;
        let gates = &self.gates;
        if let Err(db) = gates.list_was_read::<T>(&self.account, list, started) {
            tracing::warn!(account = %self.account, error = %db, "the changes of a list still stand back");
        }
        Ok(read)
    }

    /// [`Self::ask`] for a meeting provider's call: it has no family, so its
    /// wait holds the whole account.
    async fn ask_vc<T>(
        &self,
        answer: Answer,
        call: impl Future<Output = VcResult<T>>,
    ) -> VcResult<T> {
        let turn = self.turn(None, answer).await.map_err(VcError::from_core)?;
        let started = now_ms();
        let result = call.await;
        match &result {
            Ok(_) if answer.is_the_providers() => self.lift(None, started, turn.began_ms),
            Ok(_) => {}
            // Only a carried core error can name a wait.
            Err(VcError::Provider(err)) => self.note(None, err, Some(turn.began_ms)),
            Err(_) => {}
        }
        result
    }

    /// A wait the error names is kept; a busy answer that names none drops
    /// a passed one where it reaches (stage 1b-1b-4). `began_ms` is when the call
    /// began; `None` for an answer that a call which arrived brought along.
    fn note(&self, family: Option<Family>, err: &cal_core::Error, began_ms: Option<u64>) {
        if err.is_provider_busy() {
            self.traffic.turned_away(began_ms);
        }
        if let Err(db) = self.gates.note(&self.account, family, err) {
            tracing::warn!(account = %self.account, error = %db, "the account gate could not keep a wait");
        }
        if let Err(db) = self.gates.unnamed(&self.account, family, err) {
            tracing::warn!(account = %self.account, error = %db, "the account gate could not drop a passed wait");
        }
    }

    fn lift(&self, family: Option<Family>, started_ms: i64, began_ms: u64) {
        self.traffic.answered(began_ms);
        if let Err(db) = self.gates.succeeded(&self.account, family, started_ms) {
            tracing::warn!(account = %self.account, error = %db, "the account gate could not be lifted");
        }
        if family.is_some() {
            if let Err(db) = self.gates.reached(&self.account, started_ms) {
                tracing::warn!(account = %self.account, error = %db, "the changes that wait still stand back");
            }
        }
    }
}

const CALENDARS: Option<Family> = Some(Family::Calendars);
const TASKS: Option<Family> = Some(Family::Tasks);
const CONTACTS: Option<Family> = Some(Family::Contacts);

/// A calendar adapter whose every call the gate watches.
pub(crate) struct ObservedCalendar {
    inner: Arc<dyn CalendarFeature>,
    watch: Watch,
}

impl ObservedCalendar {
    pub(crate) fn new(account: &str, gates: AccountGates, inner: Arc<dyn CalendarFeature>) -> Self {
        Self {
            inner,
            watch: Watch::new(account, gates),
        }
    }
}

#[async_trait]
impl CalendarFeature for ObservedCalendar {
    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        let call = self.inner.list_calendars();
        self.watch.ask(CALENDARS, Answer::Maybe, call).await
    }

    async fn get_events(&self, calendar_id: &str, range: DateRange) -> Result<Vec<Event>> {
        let call = self.inner.get_events(calendar_id, range);
        let watch = &self.watch;
        watch
            .ask_list::<Event, _>(CALENDARS, Answer::Provider, calendar_id, call)
            .await
    }

    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> Result<Event> {
        let call = self.inner.create_event(calendar_id, event);
        let created = self.watch.ask(CALENDARS, Answer::Write, call).await?;
        // The series stands, and lifted the gate; the last look at it may
        // still have met a busy provider, whose wait holds from now.
        if let Some(missed) = &created.last_look_error {
            self.watch
                .note(CALENDARS, &cal_core::Error::from(missed.clone()), None);
        }
        Ok(created)
    }

    async fn update_event(&self, event: Event) -> Result<Event> {
        let call = self.inner.update_event(event);
        self.watch.ask(CALENDARS, Answer::Write, call).await
    }

    async fn delete_event(&self, event: &ItemRef, send_cancellations: bool) -> Result<()> {
        let call = self.inner.delete_event(event, send_cancellations);
        self.watch.ask(CALENDARS, Answer::Write, call).await
    }

    async fn get_free_busy(&self, emails: &[&str], range: DateRange) -> Result<Vec<FreeBusy>> {
        let call = self.inner.get_free_busy(emails, range);
        self.watch.ask(CALENDARS, Answer::Maybe, call).await
    }

    async fn add_event_exdate(
        &self,
        series: &ItemRef,
        occurrence: DateTime<Utc>,
        send_cancellations: bool,
    ) -> Result<()> {
        let call = self
            .inner
            .add_event_exdate(series, occurrence, send_cancellations);
        self.watch.ask(CALENDARS, Answer::Write, call).await
    }

    async fn rename_calendar(&self, calendar_id: &str, new_name: &str) -> Result<()> {
        let call = self.inner.rename_calendar(calendar_id, new_name);
        self.watch.ask(CALENDARS, Answer::Write, call).await
    }

    fn offers_changes(&self) -> bool {
        self.inner.offers_changes()
    }

    async fn get_events_delta(
        &self,
        calendar_id: &str,
        range: DateRange,
        since_token: Option<&str>,
    ) -> Result<ChangeSet<Event>> {
        let call = self.inner.get_events_delta(calendar_id, range, since_token);
        let watch = &self.watch;
        watch
            .ask_list::<Event, _>(CALENDARS, Answer::Provider, calendar_id, call)
            .await
    }

    async fn current_user_email(&self) -> Result<Option<String>> {
        let call = self.inner.current_user_email();
        self.watch.ask(CALENDARS, Answer::Maybe, call).await
    }

    async fn respond_to_event(
        &self,
        event: &ItemRef,
        status: AttendeeStatus,
        send_response: bool,
    ) -> Result<()> {
        let call = self.inner.respond_to_event(event, status, send_response);
        self.watch.ask(CALENDARS, Answer::Write, call).await
    }

    async fn respond_to_occurrence(
        &self,
        series: &ItemRef,
        occurrence: DateTime<Utc>,
        status: AttendeeStatus,
        send_response: bool,
    ) -> Result<()> {
        let call = self
            .inner
            .respond_to_occurrence(series, occurrence, status, send_response);
        self.watch.ask(CALENDARS, Answer::Write, call).await
    }

    async fn get_series_rows(&self, master: &Event) -> Result<Vec<Event>> {
        let call = self.inner.get_series_rows(master);
        self.watch.ask(CALENDARS, Answer::Maybe, call).await
    }

    fn moves_events(&self) -> bool {
        self.inner.moves_events()
    }

    async fn move_event(
        &self,
        event_id: &str,
        from_calendar_id: &str,
        to_calendar_id: &str,
    ) -> Result<MovedEvent> {
        let call = self
            .inner
            .move_event(event_id, from_calendar_id, to_calendar_id);
        let moved = self.watch.ask(CALENDARS, Answer::Write, call).await?;
        // The move landed, and lifted the gate; reading it back afterwards
        // may still have met a busy provider, whose wait holds from now.
        if let Some(read) = &moved.read_error {
            self.watch
                .note(CALENDARS, &cal_core::Error::from(read.clone()), None);
        }
        Ok(moved)
    }

    async fn record_guest_answer(
        &self,
        meeting: &Event,
        address: &str,
        status: AttendeeStatus,
        occurrence: Option<DateTime<Utc>>,
    ) -> Result<bool> {
        let call = self
            .inner
            .record_guest_answer(meeting, address, status, occurrence);
        self.watch.ask(CALENDARS, Answer::Write, call).await
    }

    async fn created_event_id(
        &self,
        calendar_id: &str,
        event: &NewEvent,
    ) -> Result<Option<String>> {
        let call = self.inner.created_event_id(calendar_id, event);
        self.watch.ask(CALENDARS, Answer::Provider, call).await
    }
}

/// A task adapter whose every call the gate watches.
pub(crate) struct ObservedTasks {
    inner: Arc<dyn TasksFeature>,
    watch: Watch,
}

impl ObservedTasks {
    pub(crate) fn new(account: &str, gates: AccountGates, inner: Arc<dyn TasksFeature>) -> Self {
        Self {
            inner,
            watch: Watch::new(account, gates),
        }
    }
}

#[async_trait]
impl TasksFeature for ObservedTasks {
    async fn list_task_lists(&self) -> Result<Vec<TaskList>> {
        let call = self.inner.list_task_lists();
        self.watch.ask(TASKS, Answer::Maybe, call).await
    }

    async fn get_tasks(&self, list_id: &str) -> Result<Vec<Task>> {
        let call = self.inner.get_tasks(list_id);
        self.watch
            .ask_list::<Task, _>(TASKS, Answer::Provider, list_id, call)
            .await
    }

    async fn create_task(&self, list_id: &str, task: NewTask) -> Result<Task> {
        let call = self.inner.create_task(list_id, task);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn update_task(&self, task: Task) -> Result<Task> {
        let call = self.inner.update_task(task);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn delete_task(&self, task: &ItemRef) -> Result<()> {
        let call = self.inner.delete_task(task);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    fn offers_sections(&self) -> bool {
        self.inner.offers_sections()
    }

    async fn list_sections(&self, list_id: &str) -> Result<Vec<Section>> {
        let call = self.inner.list_sections(list_id);
        self.watch.ask(TASKS, Answer::Maybe, call).await
    }

    async fn rename_task_list(&self, list_id: &str, new_name: &str) -> Result<()> {
        let call = self.inner.rename_task_list(list_id, new_name);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn create_task_list(&self, name: &str, parent_id: Option<&str>) -> Result<TaskList> {
        let call = self.inner.create_task_list(name, parent_id);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn delete_task_list(&self, list_id: &str) -> Result<()> {
        let call = self.inner.delete_task_list(list_id);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn create_section(&self, list_id: &str, name: &str) -> Result<Section> {
        let call = self.inner.create_section(list_id, name);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn update_section(
        &self,
        list_id: &str,
        section_id: &str,
        new_name: &str,
    ) -> Result<Section> {
        let call = self.inner.update_section(list_id, section_id, new_name);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn delete_section(&self, list_id: &str, section_id: &str) -> Result<()> {
        let call = self.inner.delete_section(list_id, section_id);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn created_task_id(&self, list_id: &str, key: &str) -> Result<Option<String>> {
        let call = self.inner.created_task_id(list_id, key);
        self.watch.ask(TASKS, Answer::Provider, call).await
    }

    fn offers_changes(&self) -> bool {
        self.inner.offers_changes()
    }

    async fn get_tasks_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> Result<ChangeSet<Task>> {
        let call = self.inner.get_tasks_delta(list_id, since_token);
        self.watch
            .ask_list::<Task, _>(TASKS, Answer::Provider, list_id, call)
            .await
    }

    async fn list_task_list_members(&self, list_id: &str) -> Result<Vec<TaskUser>> {
        let call = self.inner.list_task_list_members(list_id);
        self.watch.ask(TASKS, Answer::Maybe, call).await
    }

    fn offers_current_user(&self) -> bool {
        self.inner.offers_current_user()
    }

    async fn current_user(&self) -> Result<Option<TaskUser>> {
        let call = self.inner.current_user();
        self.watch.ask(TASKS, Answer::Maybe, call).await
    }

    async fn list_task_list_shares(&self, list_id: &str) -> Result<Vec<TaskListShare>> {
        let call = self.inner.list_task_list_shares(list_id);
        self.watch.ask(TASKS, Answer::Maybe, call).await
    }

    async fn search_users(&self, query: &str) -> Result<Vec<TaskUser>> {
        let call = self.inner.search_users(query);
        self.watch.ask(TASKS, Answer::Maybe, call).await
    }

    async fn add_task_list_member(
        &self,
        list_id: &str,
        member_ref: &str,
        right: Option<MemberRight>,
    ) -> Result<()> {
        let call = self.inner.add_task_list_member(list_id, member_ref, right);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn remove_task_list_member(&self, list_id: &str, member_ref: &str) -> Result<()> {
        let call = self.inner.remove_task_list_member(list_id, member_ref);
        self.watch.ask(TASKS, Answer::Write, call).await
    }

    async fn set_task_list_member_right(
        &self,
        list_id: &str,
        member_ref: &str,
        right: MemberRight,
    ) -> Result<()> {
        let call = self
            .inner
            .set_task_list_member_right(list_id, member_ref, right);
        self.watch.ask(TASKS, Answer::Write, call).await
    }
}

/// A contacts adapter whose every call the gate watches.
pub(crate) struct ObservedContacts {
    inner: Arc<dyn ContactsFeature>,
    watch: Watch,
}

impl ObservedContacts {
    pub(crate) fn new(account: &str, gates: AccountGates, inner: Arc<dyn ContactsFeature>) -> Self {
        Self {
            inner,
            watch: Watch::new(account, gates),
        }
    }
}

#[async_trait]
impl ContactsFeature for ObservedContacts {
    async fn list_contact_lists(&self) -> Result<Vec<ContactList>> {
        let call = self.inner.list_contact_lists();
        self.watch.ask(CONTACTS, Answer::Maybe, call).await
    }

    async fn get_contacts(&self, list_id: &str) -> Result<Vec<Contact>> {
        let call = self.inner.get_contacts(list_id);
        self.watch
            .ask_list::<Contact, _>(CONTACTS, Answer::Maybe, list_id, call)
            .await
    }

    async fn search_contacts(&self, query: &str) -> Result<Vec<Contact>> {
        let call = self.inner.search_contacts(query);
        self.watch.ask(CONTACTS, Answer::Maybe, call).await
    }

    async fn create_contact(&self, list_id: &str, contact: NewContact) -> Result<Contact> {
        let call = self.inner.create_contact(list_id, contact);
        self.watch.ask(CONTACTS, Answer::Write, call).await
    }

    async fn update_contact(&self, contact: Contact) -> Result<Contact> {
        let call = self.inner.update_contact(contact);
        self.watch.ask(CONTACTS, Answer::Write, call).await
    }

    async fn delete_contact(&self, contact: &ItemRef) -> Result<()> {
        let call = self.inner.delete_contact(contact);
        self.watch.ask(CONTACTS, Answer::Write, call).await
    }

    async fn rename_contact_list(&self, list_id: &str, new_name: &str) -> Result<()> {
        let call = self.inner.rename_contact_list(list_id, new_name);
        self.watch.ask(CONTACTS, Answer::Write, call).await
    }

    fn offers_changes(&self) -> bool {
        self.inner.offers_changes()
    }

    async fn get_contacts_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> Result<ChangeSet<Contact>> {
        let call = self.inner.get_contacts_delta(list_id, since_token);
        self.watch
            .ask_list::<Contact, _>(CONTACTS, Answer::Provider, list_id, call)
            .await
    }

    async fn get_contact_photo(&self, contact_id: &str) -> Result<Option<ContactPhoto>> {
        let call = self.inner.get_contact_photo(contact_id);
        self.watch.ask(CONTACTS, Answer::Maybe, call).await
    }

    async fn created_contact_id(&self, list_id: &str, key: &str) -> Result<Option<String>> {
        let call = self.inner.created_contact_id(list_id, key);
        self.watch.ask(CONTACTS, Answer::Provider, call).await
    }

    async fn whole_contact(&self, contact: &Contact) -> Result<Option<Contact>> {
        let call = self.inner.whole_contact(contact);
        self.watch.ask(CONTACTS, Answer::Maybe, call).await
    }

    async fn set_contact_photo(&self, contact: &ItemRef, photo: ContactPhoto) -> Result<()> {
        let call = self.inner.set_contact_photo(contact, photo);
        self.watch.ask(CONTACTS, Answer::Write, call).await
    }

    async fn delete_contact_photo(&self, contact: &ItemRef) -> Result<()> {
        let call = self.inner.delete_contact_photo(contact);
        self.watch.ask(CONTACTS, Answer::Write, call).await
    }

    async fn invalidate_contacts_cache(&self) -> Result<()> {
        let call = self.inner.invalidate_contacts_cache();
        self.watch.ask(CONTACTS, Answer::Maybe, call).await
    }
}

/// A meeting provider whose every call the gate watches.
pub(crate) struct ObservedVc {
    inner: Arc<dyn VcAdapter>,
    watch: Watch,
}

impl ObservedVc {
    pub(crate) fn new(account: &str, gates: AccountGates, inner: Arc<dyn VcAdapter>) -> Self {
        Self {
            inner,
            watch: Watch::new(account, gates),
        }
    }
}

#[async_trait]
impl VcAdapter for ObservedVc {
    async fn create_meeting(&self, spec: NewMeeting) -> VcResult<Meeting> {
        let call = self.inner.create_meeting(spec);
        self.watch.ask_vc(Answer::Write, call).await
    }

    async fn get_meeting(&self, id: &MeetingId) -> VcResult<Option<Meeting>> {
        let call = self.inner.get_meeting(id);
        self.watch.ask_vc(Answer::Maybe, call).await
    }

    async fn delete_meeting(&self, removal: MeetingRemoval) -> VcResult<()> {
        let call = self.inner.delete_meeting(removal);
        self.watch.ask_vc(Answer::Write, call).await
    }

    async fn update_meeting(&self, change: MeetingChange) -> VcResult<()> {
        let call = self.inner.update_meeting(change);
        self.watch.ask_vc(Answer::Write, call).await
    }

    async fn resolve_meeting(&self, join_url: &str) -> VcResult<Option<Meeting>> {
        let call = self.inner.resolve_meeting(join_url);
        self.watch.ask_vc(Answer::Maybe, call).await
    }

    fn can_list_meetings(&self) -> bool {
        self.inner.can_list_meetings()
    }

    async fn list_meetings(
        &self,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> VcResult<Vec<Meeting>> {
        let call = self.inner.list_meetings(start, end);
        self.watch.ask_vc(Answer::Provider, call).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use cal_core::{BusyDetail, BusyReach, Error, WriteError};

    use super::*;
    use crate::account_traffic::{for_a_refresh, for_a_view, for_the_queue};
    use crate::cache::{
        spawn_read_refresh, CacheObserver, CacheRefreshStatus, CacheStore, CacheUpdatedPayload,
        ReadRefresh, RefreshCoordinator, SyncScope,
    };
    use crate::db::DbHandle;

    const TEN_MINUTES: Duration = Duration::from_secs(600);

    fn busy(reach: BusyReach) -> WriteError {
        Error::provider_busy_waiting(BusyDetail::TooManyRequests, reach, Some(TEN_MINUTES))
            .to_write_error()
    }

    /// One provider behind all four traits: every call is noted, and answers
    /// the error set, or an empty success.
    #[derive(Default)]
    struct Provider {
        fails: Mutex<Option<WriteError>>,
        asked: Mutex<Vec<&'static str>>,
        /// Runs inside `get_events`, while the call is in flight.
        meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl Provider {
        fn fail(&self, err: WriteError) {
            *self.fails.lock().unwrap() = Some(err);
        }

        fn succeed(&self) {
            *self.fails.lock().unwrap() = None;
        }

        fn asked(&self) -> Vec<&'static str> {
            self.asked.lock().unwrap().clone()
        }

        fn answer<T: Default>(&self, call: &'static str) -> Result<T> {
            self.asked.lock().unwrap().push(call);
            match self.fails.lock().unwrap().clone() {
                Some(err) => Err(Error::from(err)),
                None => Ok(T::default()),
            }
        }

        fn unused<T>(&self) -> Result<T> {
            Err(Error::Unsupported("not in these tests".into()))
        }
    }

    #[async_trait]
    impl CalendarFeature for Provider {
        async fn list_calendars(&self) -> Result<Vec<Calendar>> {
            self.answer("list_calendars")
        }
        async fn get_events(&self, _: &str, _: DateRange) -> Result<Vec<Event>> {
            let meanwhile = self.meanwhile.lock().unwrap().take();
            if let Some(meanwhile) = meanwhile {
                meanwhile();
            }
            self.answer("get_events")
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> Result<Event> {
            self.asked.lock().unwrap().push("create_event");
            Ok(Event {
                last_look_error: self.fails.lock().unwrap().clone(),
                ..master()
            })
        }
        async fn update_event(&self, _: Event) -> Result<Event> {
            self.unused()
        }
        async fn delete_event(&self, _: &ItemRef, _: bool) -> Result<()> {
            self.answer("delete_event")
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> Result<Vec<FreeBusy>> {
            self.answer("get_free_busy")
        }
        async fn current_user_email(&self) -> Result<Option<String>> {
            self.answer("current_user_email")
        }
        async fn get_series_rows(&self, _: &Event) -> Result<Vec<Event>> {
            self.answer("get_series_rows")
        }
        async fn move_event(&self, event_id: &str, _: &str, to: &str) -> Result<MovedEvent> {
            self.asked.lock().unwrap().push("move_event");
            Ok(MovedEvent {
                id: event_id.to_owned(),
                calendar_id: to.to_owned(),
                event: None,
                read_error: self.fails.lock().unwrap().clone(),
            })
        }
    }

    #[async_trait]
    impl TasksFeature for Provider {
        async fn list_task_lists(&self) -> Result<Vec<TaskList>> {
            self.answer("list_task_lists")
        }
        async fn get_tasks(&self, _: &str) -> Result<Vec<Task>> {
            self.answer("get_tasks")
        }
        async fn create_task(&self, _: &str, _: NewTask) -> Result<Task> {
            self.unused()
        }
        async fn update_task(&self, _: Task) -> Result<Task> {
            self.unused()
        }
        async fn delete_task(&self, _: &cal_core::ItemRef) -> Result<()> {
            self.answer("delete_task")
        }
        async fn list_sections(&self, _: &str) -> Result<Vec<Section>> {
            self.answer("list_sections")
        }
        async fn current_user(&self) -> Result<Option<TaskUser>> {
            self.answer("current_user")
        }
        async fn list_task_list_members(&self, _: &str) -> Result<Vec<TaskUser>> {
            self.answer("list_task_list_members")
        }
        async fn list_task_list_shares(&self, _: &str) -> Result<Vec<TaskListShare>> {
            self.answer("list_task_list_shares")
        }
        async fn search_users(&self, _: &str) -> Result<Vec<TaskUser>> {
            self.answer("search_users")
        }
    }

    #[async_trait]
    impl ContactsFeature for Provider {
        async fn list_contact_lists(&self) -> Result<Vec<ContactList>> {
            self.answer("list_contact_lists")
        }
        async fn get_contacts(&self, _: &str) -> Result<Vec<Contact>> {
            self.answer("get_contacts")
        }
        async fn search_contacts(&self, _: &str) -> Result<Vec<Contact>> {
            self.answer("search_contacts")
        }
        async fn create_contact(&self, _: &str, _: NewContact) -> Result<Contact> {
            self.unused()
        }
        async fn update_contact(&self, _: Contact) -> Result<Contact> {
            self.unused()
        }
        async fn delete_contact(&self, _: &ItemRef) -> Result<()> {
            self.answer("delete_contact")
        }
        async fn get_contact_photo(&self, _: &str) -> Result<Option<ContactPhoto>> {
            self.answer("get_contact_photo")
        }
        async fn get_contacts_delta(&self, _: &str, _: Option<&str>) -> Result<ChangeSet<Contact>> {
            self.answer("get_contacts_delta")
        }
    }

    #[async_trait]
    impl VcAdapter for Provider {
        async fn create_meeting(&self, _: NewMeeting) -> VcResult<Meeting> {
            self.unused().map_err(VcError::from_core)
        }
        async fn get_meeting(&self, _: &MeetingId) -> VcResult<Option<Meeting>> {
            self.answer("get_meeting").map_err(VcError::from_core)
        }
        async fn delete_meeting(&self, _: MeetingRemoval) -> VcResult<()> {
            self.answer("delete_meeting").map_err(VcError::from_core)
        }
        async fn update_meeting(&self, _: MeetingChange) -> VcResult<()> {
            self.answer("update_meeting").map_err(VcError::from_core)
        }
        async fn resolve_meeting(&self, _: &str) -> VcResult<Option<Meeting>> {
            self.answer("resolve_meeting").map_err(VcError::from_core)
        }
        fn can_list_meetings(&self) -> bool {
            true
        }
        async fn list_meetings(
            &self,
            _: DateTime<Utc>,
            _: DateTime<Utc>,
        ) -> VcResult<Vec<Meeting>> {
            self.answer("list_meetings").map_err(VcError::from_core)
        }
    }

    struct Account {
        db: DbHandle,
        provider: Arc<Provider>,
        gates: AccountGates,
        calendar: ObservedCalendar,
        tasks: ObservedTasks,
        contacts: ObservedContacts,
        vc: ObservedVc,
    }

    fn account() -> Account {
        let db = DbHandle::open_in_memory().expect("db");
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json,
                                       created_at, updated_at)
                 VALUES ('acc', 'google', 'Work', '{}', '2026-12-20', '2026-12-20')",
                [],
            )
        })
        .expect("account");
        let gates = AccountGates::new(db.clone());
        let provider = Arc::new(Provider::default());
        Account {
            db,
            calendar: ObservedCalendar::new("acc", gates.clone(), provider.clone()),
            tasks: ObservedTasks::new("acc", gates.clone(), provider.clone()),
            contacts: ObservedContacts::new("acc", gates.clone(), provider.clone()),
            vc: ObservedVc::new("acc", gates.clone(), provider.clone()),
            provider,
            gates,
        }
    }

    impl Account {
        fn holds(&self, family: Family) -> bool {
            self.gates.held("acc", family).expect("held").is_some()
        }
    }

    fn range() -> DateRange {
        let start = DateTime::parse_from_rfc3339("2026-12-21T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        DateRange {
            start,
            end: start + chrono::Duration::days(7),
        }
    }

    #[tokio::test]
    async fn a_named_wait_holds_as_far_as_the_provider_says() {
        let a = account();
        a.provider.fail(busy(BusyReach::Family));
        assert!(a.tasks.get_tasks("list").await.is_err());
        assert!(a.holds(Family::Tasks));
        assert!(!a.holds(Family::Calendars));
        assert!(!a.holds(Family::Contacts));

        let b = account();
        b.provider.fail(busy(BusyReach::Account));
        assert!(b.calendar.get_events("cal", range()).await.is_err());
        for family in Family::ALL {
            assert!(b.holds(family), "{family:?}");
        }
    }

    #[tokio::test]
    async fn a_run_of_steps_holds_as_far_as_the_answer_behind_its_wait() {
        // Exchange's mailbox answered: the whole account waits.
        let a = account();
        let mailbox = cal_core::Busy {
            detail: BusyDetail::ServerBusy,
            reach: BusyReach::Account,
        };
        let not_kept = Error::created_may_stand("busy", false, Some(TEN_MINUTES))
            .with_wait_busy(Some(mailbox));
        a.provider.fail(not_kept.to_write_error());
        assert!(a
            .calendar
            .delete_event(&ItemRef::new("cal", "e"), false)
            .await
            .is_err());
        for family in Family::ALL {
            assert!(a.holds(family), "{family:?}");
        }
        // A plugin from before names no answer: the family of the call.
        let b = account();
        let not_kept = Error::deletions_not_kept("busy", false, Some(TEN_MINUTES));
        b.provider.fail(not_kept.to_write_error());
        assert!(b
            .calendar
            .delete_event(&ItemRef::new("cal", "e"), false)
            .await
            .is_err());
        assert!(b.holds(Family::Calendars));
        assert!(!b.holds(Family::Tasks));
    }

    #[tokio::test]
    async fn an_error_without_a_wait_sets_nothing() {
        let a = account();
        let unnamed = Error::provider_busy(BusyDetail::ServerBusy, BusyReach::Account);
        a.provider.fail(unnamed.to_write_error());
        assert!(a.calendar.list_calendars().await.is_err());
        assert!(!a.holds(Family::Calendars));
    }

    /// A busy answer without a wait drops a wait that has passed, where it
    /// reaches, so decision 271's pause governs the reads again; a running
    /// wait stays (stage 1b-1b-4).
    #[tokio::test]
    async fn a_busy_answer_without_a_wait_drops_a_passed_wait() {
        let a = account();
        let long_ago = crate::account_gate::now_ms() - 20 * 60 * 1000;
        a.gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &Error::from(busy(BusyReach::Family)),
                long_ago,
            )
            .expect("note");
        a.gates
            .note(
                "acc",
                Some(Family::Tasks),
                &Error::from(busy(BusyReach::Family)),
            )
            .expect("note");
        let unnamed = Error::provider_busy(BusyDetail::ServerBusy, BusyReach::Account);
        a.provider.fail(unnamed.to_write_error());
        assert!(a.calendar.get_events("cal", range()).await.is_err());
        assert!(!a.gates.names_wait("acc", Family::Calendars).expect("named"));
        assert!(a.holds(Family::Tasks), "a running wait stays");
    }

    /// Every call keeps the declared gap, whatever it asks for; after a busy
    /// answer only what nobody waits for keeps a longer one, until the provider
    /// answers again (stage 4-4).
    #[tokio::test(start_paused = true)]
    async fn calls_keep_the_gap_and_what_has_time_a_longer_one() {
        let a = account();
        a.gates.traffic("acc").declare(100);
        let start = tokio::time::Instant::now();
        let after = || start.elapsed().as_millis();
        a.calendar.list_calendars().await.expect("the calendars");
        assert_eq!(after(), 0);
        a.tasks.get_tasks("list").await.expect("the tasks");
        assert_eq!(after(), 100);
        a.vc.resolve_meeting("url").await.expect("the meeting");
        assert_eq!(after(), 200);

        let unnamed = Error::provider_busy(BusyDetail::ServerBusy, BusyReach::Account);
        a.provider.fail(unnamed.to_write_error());
        assert!(a.contacts.get_contacts("list").await.is_err());
        assert_eq!(after(), 300);
        a.provider.succeed();
        a.tasks
            .delete_task(&ItemRef::new("list", "task"))
            .await
            .expect("your own change");
        assert_eq!(after(), 400);
        let read = a.calendar.get_events("cal", range());
        for_a_refresh(false, read).await.expect("the events");
        // One answer, of the deletion, took an eighth of a second away.
        assert_eq!(after(), 400 + 875);
    }

    /// A wait named while a call of the queue or of a refresh waited for its turn
    /// holds it: it is not sent, and waits as long as the provider said. What you
    /// do or ask for goes (G2, G5, E10).
    #[tokio::test(start_paused = true)]
    async fn a_wait_named_meanwhile_holds_what_waited_for_its_turn() {
        let a = account();
        a.gates.traffic("acc").declare(100);
        a.provider.fail(busy(BusyReach::Account));
        assert!(a.tasks.get_tasks("list").await.is_err());
        a.provider.succeed();
        a.provider.asked.lock().unwrap().clear();

        let refresh = for_a_refresh(false, a.contacts.get_contacts("list")).await;
        let queue = for_the_queue(false, a.tasks.delete_task(&ItemRef::new("list", "task"))).await;
        let meetings = a.vc.list_meetings(range().start, range().end);
        let meetings = for_a_refresh(false, meetings).await;
        let Err(VcError::Provider(meetings)) = meetings else {
            panic!("{meetings:?}");
        };
        for err in [refresh.unwrap_err(), queue.unwrap_err(), meetings] {
            assert!(err.is_provider_busy(), "{err}");
            let left = err.provider_wait().expect("the wait it named");
            assert!(left <= TEN_MINUTES && left > TEN_MINUTES / 2, "{left:?}");
        }
        assert_eq!(a.provider.asked(), [""; 0]);

        // The listing lifts nothing, so the gate still holds for the next one.
        for_a_refresh(true, a.calendar.list_calendars())
            .await
            .expect("a refresh by hand");
        for_the_queue(true, a.tasks.delete_task(&ItemRef::new("list", "task")))
            .await
            .expect("sent as you asked for it");
        assert_eq!(a.provider.asked(), ["list_calendars", "delete_task"]);
    }

    /// While the changes of the account are being sent, a refresh does not read it:
    /// what it read might be from before them (E2). What a view reads anew does not
    /// wait, nor what you do.
    #[tokio::test(start_paused = true)]
    async fn a_refresh_waits_while_the_changes_are_sent() {
        let a = Arc::new(account());
        let lane = a.gates.traffic("acc").to_send().await;
        let refresh = tokio::spawn({
            let a = Arc::clone(&a);
            async move { for_a_refresh(true, a.tasks.get_tasks("list")).await }
        });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(a.provider.asked(), [""; 0]);
        let view = for_a_view(a.calendar.get_events("cal", range()));
        view.await.expect("the events");
        a.tasks
            .delete_task(&ItemRef::new("list", "task"))
            .await
            .expect("your own change");
        assert_eq!(a.provider.asked(), ["get_events", "delete_task"]);
        drop(lane);
        refresh.await.expect("a call").expect("the tasks");
        assert_eq!(a.provider.asked().last(), Some(&"get_tasks"));
        // Its answer is there, so the next change goes.
        a.gates.traffic("acc").to_send().await;
    }

    /// Nobody listens.
    struct Nobody;

    impl CacheObserver for Nobody {
        fn cache_updated(&self, _: &CacheUpdatedPayload) {}
        fn refresh_status(&self, _: &CacheRefreshStatus) {}
        fn pending_changed(&self) {}
    }

    /// Views that are read anew at once stop asking as soon as the provider names
    /// a wait (G1): the first of them meets it, and the others wait for their turn
    /// until then.
    #[tokio::test]
    async fn views_read_anew_stop_at_a_named_wait() {
        let a = account();
        a.gates.traffic("acc").declare(20);
        a.provider.fail(busy(BusyReach::Family));
        let cache = Arc::new(CacheStore::new(a.db.clone()));
        let coord = Arc::new(RefreshCoordinator::new());
        let calendar = Arc::new(a.calendar);
        for id in ["one", "two", "three"] {
            let calendar = Arc::clone(&calendar);
            spawn_read_refresh(
                &tokio::runtime::Handle::current(),
                Arc::new(Nobody),
                Arc::clone(&cache),
                Arc::clone(&coord),
                SyncScope::Events,
                "acc".into(),
                id.into(),
                ReadRefresh::Stale,
                move || async move {
                    calendar.get_events(id, range()).await?;
                    Ok(true)
                },
            );
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(a.provider.asked(), ["get_events"]);
    }

    #[tokio::test]
    async fn a_success_at_the_provider_lifts_the_gate() {
        let a = account();
        a.provider.fail(busy(BusyReach::Account));
        // A call that may answer from memory still sets the gate.
        assert!(a.contacts.get_contacts("book").await.is_err());
        assert!(a.holds(Family::Contacts));
        a.provider.succeed();
        a.contacts
            .get_contacts_delta("book", None)
            .await
            .expect("changes");
        assert!(!a.holds(Family::Contacts));
        assert!(!a.holds(Family::Calendars));
    }

    #[tokio::test]
    async fn a_success_that_may_not_have_asked_lifts_nothing() {
        let a = account();
        a.provider.fail(busy(BusyReach::Account));
        assert!(a.calendar.get_events("cal", range()).await.is_err());
        a.provider.succeed();
        // Listings and a list's contacts, which some adapters answer without
        // asking.
        a.calendar.list_calendars().await.expect("calendars");
        a.tasks.list_task_lists().await.expect("task lists");
        a.contacts
            .list_contact_lists()
            .await
            .expect("contact lists");
        a.contacts.get_contacts("book").await.expect("contacts");
        a.calendar.current_user_email().await.expect("own address");
        a.calendar
            .get_free_busy(&["x@example.com"], range())
            .await
            .expect("free/busy");
        a.calendar
            .get_series_rows(&master())
            .await
            .expect("series rows");
        a.tasks.list_sections("list").await.expect("sections");
        a.tasks.current_user().await.expect("own person");
        a.tasks
            .list_task_list_members("list")
            .await
            .expect("members");
        a.tasks.list_task_list_shares("list").await.expect("shares");
        a.tasks.search_users("ann").await.expect("users");
        a.contacts.search_contacts("ann").await.expect("search");
        a.contacts.get_contact_photo("c").await.expect("photo");
        a.contacts.invalidate_contacts_cache().await.expect("cache");
        a.vc.get_meeting(&"m".to_owned()).await.expect("meeting");
        a.vc.resolve_meeting("https://example.com/j/1")
            .await
            .expect("meeting by link");
        for family in Family::ALL {
            assert!(a.holds(family), "{family:?}");
        }
    }

    /// A series' first row, for the call that reads its rows.
    fn master() -> Event {
        let start = range().start;
        Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            pending: None,
            was: None,
            zones_read_only: false,
            organized_elsewhere: false,
            id: "series".into(),
            calendar_id: "cal".into(),
            title: "Standup".into(),
            description: None,
            location: None,
            start,
            end: start,
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: start,
            updated_at: start,
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    #[tokio::test]
    async fn a_call_that_started_before_the_wait_lifts_nothing() {
        let a = account();
        // Another call meets the busy answer while this one is in flight.
        let gates = a.gates.clone();
        *a.provider.meanwhile.lock().unwrap() = Some(Box::new(move || {
            std::thread::sleep(Duration::from_millis(5));
            let err = Error::from(busy(BusyReach::Account));
            gates.note("acc", Some(Family::Tasks), &err).expect("note");
        }));
        a.calendar.get_events("cal", range()).await.expect("events");
        assert!(a.holds(Family::Calendars));
    }

    #[tokio::test]
    async fn writes_go_out_while_the_gate_holds_and_lift_it() {
        // Each kind of data waits on its own, so each write must go out
        // while its family is held and lift that family alone.
        let a = account();
        a.provider.fail(busy(BusyReach::Family));
        assert!(a.calendar.get_events("cal", range()).await.is_err());
        assert!(a.tasks.get_tasks("list").await.is_err());
        assert!(a.contacts.get_contacts("book").await.is_err());
        a.provider.succeed();
        for family in Family::ALL {
            assert!(a.holds(family), "{family:?}");
        }
        a.calendar
            .delete_event(&ItemRef::new("cal", "e"), false)
            .await
            .expect("delete event");
        assert!(!a.holds(Family::Calendars));
        assert!(a.holds(Family::Tasks) && a.holds(Family::Contacts));
        a.tasks
            .delete_task(&ItemRef::new("l", "t"))
            .await
            .expect("delete task");
        assert!(!a.holds(Family::Tasks));
        assert!(a.holds(Family::Contacts));
        a.contacts
            .delete_contact(&ItemRef::new("book", "c"))
            .await
            .expect("delete contact");
        assert!(!a.holds(Family::Contacts));
        let asked = a.provider.asked();
        for call in ["delete_event", "delete_task", "delete_contact"] {
            assert!(asked.contains(&call), "{call} never reached the provider");
        }
    }

    #[tokio::test]
    async fn a_meeting_providers_wait_holds_the_whole_account() {
        let a = account();
        assert!(a.vc.can_list_meetings());
        a.provider.fail(busy(BusyReach::Family));
        let (start, end) = (range().start, range().end);
        assert!(a.vc.list_meetings(start, end).await.is_err());
        for family in Family::ALL {
            assert!(a.holds(family), "{family:?}");
        }
        a.provider.succeed();
        a.vc.list_meetings(start, end).await.expect("meetings");
        assert!(!a.holds(Family::Calendars));
    }

    #[tokio::test]
    async fn a_move_lifts_and_its_busy_read_back_holds_after_it() {
        let a = account();
        a.provider.fail(busy(BusyReach::Family));
        assert!(a.calendar.get_events("cal", range()).await.is_err());
        assert!(a.holds(Family::Calendars));
        // A move that landed and read back lifts.
        a.provider.succeed();
        let moved = a
            .calendar
            .move_event("e", "from", "to")
            .await
            .expect("moved");
        assert!(moved.read_error.is_none());
        assert!(!a.holds(Family::Calendars));
        // One whose read back met a busy provider holds from then on.
        a.provider.fail(busy(BusyReach::Family));
        let moved = a
            .calendar
            .move_event("e", "from", "to")
            .await
            .expect("moved");
        assert!(moved.read_error.is_some());
        assert!(a.holds(Family::Calendars));
    }

    #[tokio::test]
    async fn a_create_lifts_and_its_busy_last_look_holds_after_it() {
        let a = account();
        let new = || -> NewEvent {
            serde_json::from_value(serde_json::json!({
                "title": "Standup",
                "description": null,
                "location": null,
                "start": range().start,
                "end": range().start,
                "all_day": false,
                "recurrence": null,
                "color_label": null,
                "reminders": [],
                "sound": null,
                "attendees": [],
            }))
            .expect("a new event")
        };
        a.provider.fail(busy(BusyReach::Family));
        assert!(a.calendar.get_events("cal", range()).await.is_err());
        assert!(a.holds(Family::Calendars));
        a.provider.succeed();
        a.calendar.create_event("cal", new()).await.expect("stands");
        assert!(!a.holds(Family::Calendars));
        a.provider.fail(busy(BusyReach::Family));
        let created = a.calendar.create_event("cal", new()).await.expect("stands");
        assert!(created.last_look_error.is_some());
        assert!(a.holds(Family::Calendars));
    }
}
