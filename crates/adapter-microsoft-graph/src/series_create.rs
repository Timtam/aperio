//! A new event in Microsoft Graph's words, sent under a transaction Aperio
//! knows before the answer comes (stage 7-4): so one whose answer was lost is
//! looked for instead of reported as failed, and the same creation sent again
//! makes no second event. And a new series that keeps its deleted occurrences
//! (decisions 202-213, 225, 263-269).
//!
//! Graph has no field for the deleted occurrences of a series. So the adapter
//! creates the series bare, and the shared steps ([`series_steps::Run`])
//! delete each deleted occurrence, check the result and take the series back
//! where one fails. This module makes the create, spells the steps' requests
//! and reads Graph's answers.
//!
//! Graph mails every invitee of an event the moment it is created with them,
//! and mails a cancellation for each occurrence deleted after that; no request
//! can stay silent. So the series is created without its invitees, and one
//! request at the end invites them, as with Exchange (225). Where the listing
//! after that brings no answer, the series stays and the event says why
//! ([`cal_core::Event::last_look_error`]).
//!
//! All of this follows Microsoft's documentation and what other clients
//! report; no Microsoft account has seen it yet. TODO.md lists what is to be
//! measured. Where the documentation is silent, what stands is read, never
//! taken from an answer alone.

use std::future::Future;
use std::time::Duration;

use cal_core::{Event, NewEvent, SettleBudget};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use reqwest::Method;
use serde::Deserialize;
use series_steps::{
    Adjustments, Answer, Cause, Failure, NoAnswer, NotKept, Occurrence, Pacing, Page, Provider,
    Request, Run, Slot, Stopped,
};

use crate::api::{answer_error, throttled, urlencoding, ApiState};
use crate::error::{GraphError, GraphResult};
use crate::mapping::{
    bare_series_body, invitation_body, map_event, new_event_body, EventEntry, GraphDateTime,
    GraphEmailAddressRead,
};

/// How the adapter sends its requests. [`ApiState`] sends them to Graph; the
/// tests send them to a mailbox they script. Any status comes back as an
/// [`Answer`]; only a request that failed on its way is an error.
pub(crate) trait Mailbox {
    fn send(
        &self,
        method: Method,
        path: String,
        body: Option<serde_json::Value>,
    ) -> impl Future<Output = GraphResult<Answer>> + Send;
}

impl Mailbox for ApiState {
    async fn send(
        &self,
        method: Method,
        path: String,
        body: Option<serde_json::Value>,
    ) -> GraphResult<Answer> {
        self.send_raw(method, &path, body.as_ref()).await
    }
}

/// Create `event`. A series with `adjustments` as Graph can: bare, then each
/// deletion made, then the invitation; see the module documentation. Any other
/// event is one request, its invitees with it. A series an earlier try left
/// unfinished ([`NewEvent::resumes`]) is not created again: it is read, and the
/// steps make what is missing. `transaction` names this create to Graph; it,
/// `device`, `budget` and `pacing` are seams for the tests
/// ([`crate::api::create_event`] passes the event's key, the device's clock,
/// [`NewEvent::settle_budget`] and [`Pacing::DOUBLING`]).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create<M, D>(
    mailbox: &M,
    calendar_id: &str,
    event: NewEvent,
    adjustments: &Adjustments,
    device: &D,
    budget: SettleBudget,
    pacing: Pacing,
    transaction: String,
) -> GraphResult<Event>
where
    M: Mailbox + Sync,
    D: TimeZone + Sync,
{
    // Built before anything is sent: a rule Graph cannot store is refused here.
    let at_once = adjustments.is_empty() && event.resumes.is_none();
    let body = if at_once {
        new_event_body(&event, &transaction, device)?
    } else {
        bare_series_body(&event, &transaction, device)?
    };
    let body = serde_json::to_value(body)?;
    let invitation = invitation_body(&event);
    let graph = Graph {
        mailbox,
        calendar_id,
        start: event.start,
        all_day: event.all_day,
        transaction,
        invitation,
    };
    let mut run = Run::new(&graph, &event, adjustments, budget, pacing);
    if at_once {
        return graph.create_at_once(body, &mut run, pacing).await;
    }
    let entry = match &event.resumes {
        Some(id) => graph.standing(id, &mut run).await?,
        None => graph.create(body, &mut run, pacing).await?,
    };
    let mut created = graph.as_asked(entry, &mut run).await?;
    let last_look_error = match run.complete().await {
        Ok(last_look_error) => last_look_error,
        Err(failure) => return Err(run.stop(failure).await.into()),
    };
    run.log_success();
    // The steps changed the series after Graph answered the create: what it
    // holds now, with its etag and its invitees, is what the caller keeps. Not
    // asked for where the last look at it just brought no answer.
    let stored = match &last_look_error {
        None => run.stored().await.and_then(|answer| graph.stored(&answer)),
        Some(_) => None,
    };
    match stored {
        Some(stored) => created = stored,
        None => {
            tracing::debug!(
                target: "adapter_microsoft_graph::write",
                "the finished series was not read back; it is shown as it was created"
            );
            created.etag = None;
            if graph.invitation.is_some() {
                created.attendees = event.attendees.clone();
            }
        }
    }
    if let Some(recurrence) = created.recurrence.as_mut() {
        recurrence.exceptions = run.kept();
    }
    created.last_look_error = last_look_error;
    Ok(created)
}

impl From<Stopped> for GraphError {
    fn from(stopped: Stopped) -> Self {
        match stopped {
            Stopped::NotKept(told) => told.into(),
            Stopped::Unfinished(why) => GraphError::Unfinished(why),
        }
    }
}

impl From<NotKept> for GraphError {
    fn from(told: NotKept) -> Self {
        GraphError::NotKept {
            undone: told.undone,
            why: told.why,
            invited: told.invited,
            wait: told.wait,
            answer: told.answer,
        }
    }
}

/// One Graph calendar, as the steps write a series into it.
struct Graph<'a, M> {
    mailbox: &'a M,
    calendar_id: &'a str,
    start: DateTime<Utc>,
    all_day: bool,
    /// What names this create to Graph (`transactionId`): a repeat of it makes
    /// no second series, and a series whose create was not answered is known
    /// by it.
    transaction: String,
    /// The request body that invites, where someone is to be invited.
    invitation: Option<serde_json::Value>,
}

/// How many occurrences a page of a listing may hold. The reference names no
/// limit for `/instances`; `calendarView`, its sister, takes up to 1000 and is
/// read with this by the adapter. Left out, a page holds 10.
const PAGE: u32 = 500;

/// How far around its start an event whose create was not answered is looked
/// for: which zone Graph compares the filter in is not documented.
const SEARCH_AROUND: chrono::Duration = chrono::Duration::days(2);

/// How far from its start the first occurrence of a series is looked for.
const FIRST_WITHIN: chrono::Duration = chrono::Duration::days(366);

/// What an answer to the create says.
enum Told {
    /// The event was made.
    Made(Box<EventEntry>),
    /// Graph knows the transaction already: an earlier request made the
    /// event, under the id it names, where it names one.
    Known(Option<String>),
    /// It asks to slow down, and made nothing.
    Busy(Answer),
    /// Nothing was made by this request, for this reason.
    NotMade(GraphError),
    /// It may have been made: what went wrong, and what it asks to wait, where
    /// it said.
    Unsure(GraphError, Option<Duration>),
}

/// The events of a calendar.
fn events_path(calendar_id: &str) -> String {
    format!("/me/calendars/{}/events", urlencoding(calendar_id))
}

/// The first page of a calendar's events that start around `start`, among
/// which the one a create made is looked for. Graph does not filter by a
/// transaction, so each event's own is compared ([`FoundPage::made_by`]).
pub(crate) fn search_path(calendar_id: &str, start: DateTime<Utc>) -> String {
    let day = |at: DateTime<Utc>| at.format("%Y-%m-%dT%H:%M:%S").to_string();
    let filter = format!(
        "start/dateTime ge '{}' and start/dateTime lt '{}'",
        day(start - SEARCH_AROUND),
        day(start + SEARCH_AROUND),
    );
    format!(
        "{}?$filter={}&$select=id,transactionId&$top=100",
        events_path(calendar_id),
        urlencoding(&filter),
    )
}

/// One page of [`search_path`].
#[derive(Debug, Deserialize)]
pub(crate) struct FoundPage {
    value: Vec<Found>,
    #[serde(default, rename = "@odata.nextLink")]
    pub(crate) next_link: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Found {
    id: String,
    #[serde(default, rename = "transactionId")]
    transaction_id: Option<String>,
}

impl FoundPage {
    /// The id of the event a create under `transaction` made, where this page
    /// holds it.
    pub(crate) fn made_by(&self, transaction: &str) -> Option<&str> {
        let mine = |found: &&Found| found.transaction_id.as_deref() == Some(transaction);
        self.value.iter().find(mine).map(|found| found.id.as_str())
    }
}

impl<M: Mailbox + Sync> Graph<'_, M> {
    fn event_path(&self, id: &str) -> String {
        format!("/me/events/{}", urlencoding(id))
    }

    fn calendar_path(&self) -> String {
        events_path(self.calendar_id)
    }

    /// A new event with nothing left to write after it: one create. One that
    /// may have been made, or that Graph knows the transaction of already — an
    /// earlier try of the same creation made it —, is looked for. A busy Graph
    /// is that error at once: sending it again is the caller's.
    async fn create_at_once(
        &self,
        body: serde_json::Value,
        run: &mut Run<'_, Self>,
        pacing: Pacing,
    ) -> GraphResult<Event> {
        run.note_request();
        let answer = self
            .mailbox
            .send(Method::POST, self.calendar_path(), Some(body))
            .await;
        let (named, asked, lost) = match self.told(answer) {
            Told::Made(entry) => return self.mapped(*entry),
            Told::Busy(answer) => return Err(error_of(&answer)),
            Told::NotMade(err) => return Err(err),
            // No refusal of this event: under this very name one was made.
            Told::Known(id) => (
                id,
                None,
                GraphError::Network("create: graph knows the transaction already".into()),
            ),
            // A server error's wait is no throttle's: too long to sit out, the
            // event is looked for at once.
            Told::Unsure(err, asked) => (None, asked.filter(|wait| *wait <= pacing.max_wait), err),
        };
        match self.look_for(named, asked, run, pacing).await {
            Some(entry) => self.mapped(*entry),
            None => Err(lost),
        }
    }

    fn mapped(&self, entry: EventEntry) -> GraphResult<Event> {
        map_event(entry, self.calendar_id)?
            .ok_or_else(|| GraphError::Protocol("create returned cancelled event".into()))
    }

    /// The series an earlier try left unfinished, as it stands. Where it cannot
    /// be read, nothing is written and that error says why; one somebody
    /// deleted since is not found.
    async fn standing(&self, id: &str, run: &mut Run<'_, Self>) -> GraphResult<Box<EventEntry>> {
        run.note_request();
        let answer = self
            .mailbox
            .send(Method::GET, self.event_path(id), None)
            .await?;
        if !answer.is_success() {
            return Err(error_of(&answer));
        }
        let entry: EventEntry = serde_json::from_str(&answer.body)?;
        run.found_again(invited(&entry));
        Ok(Box::new(entry))
    }

    /// The create of a series whose steps follow, never cut short by the clock
    /// (226). Turned down whole, it is that error. One that may have been made is
    /// sent once more, word for word: the transaction it names makes no second
    /// series of it. Where that tells nothing either, or a server error asks for
    /// a longer wait than the run sits out, the series is looked for, and where
    /// it cannot be found it may stand. A create asked to slow down made nothing
    /// and is sent again after a wait, a few times. Only a first request whose
    /// answer says so made the series; Graph may answer a repeat the same way,
    /// so guests in it, whom a create never names, tell an earlier try's.
    async fn create(
        &self,
        body: serde_json::Value,
        run: &mut Run<'_, Self>,
        pacing: Pacing,
    ) -> GraphResult<Box<EventEntry>> {
        // Whether an earlier request may have made the series: nothing a later
        // one is refused for says that none stands.
        let mut may_stand = false;
        let entry = loop {
            run.note_request();
            let answer = self
                .mailbox
                .send(Method::POST, self.calendar_path(), Some(body.clone()))
                .await;
            match self.told(answer) {
                Told::Made(entry) if !may_stand && !invited(&entry) => return Ok(entry),
                Told::Made(entry) => break Some(entry),
                Told::Known(id) => break self.look_for(id, None, run, pacing).await,
                Told::Busy(answer) => {
                    run.heard("create", &Method::POST, &answer);
                    if run.wait_to_create_again(&answer).await {
                        continue;
                    }
                    if !may_stand {
                        return Err(error_of(&answer));
                    }
                    break self.look_for(None, answer.retry_after, run, pacing).await;
                }
                Told::NotMade(err) => {
                    if !may_stand {
                        return Err(err);
                    }
                    let asked = run.named_on_the_way(&no_answer(&err));
                    break self.look_for(None, asked, run, pacing).await;
                }
                Told::Unsure(_, asked) => {
                    let wait = asked.unwrap_or(pacing.first_wait);
                    if may_stand || wait > pacing.max_wait {
                        // A server error's wait is no throttle's: too long to
                        // sit out, the series is looked for at once.
                        let short = asked.filter(|wait| *wait <= pacing.max_wait);
                        break self.look_for(None, short, run, pacing).await;
                    }
                    may_stand = true;
                    tokio::time::sleep(wait).await;
                }
            }
        };
        let entry = entry.ok_or_else(|| GraphError::from(run.create_lost()))?;
        run.found_again(invited(&entry));
        Ok(entry)
    }

    /// The series the steps write into, where it is one.
    async fn as_asked(
        &self,
        entry: Box<EventEntry>,
        run: &mut Run<'_, Self>,
    ) -> GraphResult<Event> {
        run.confirm(&entry.id);
        let repeats = entry.recurrence.is_some();
        match map_event(*entry, self.calendar_id) {
            Ok(Some(created)) if repeats => Ok(created),
            // Not a series, or not readable: it stands, so it ends like any
            // whose step failed.
            _ => Err(run.stop(Failure::new("create", "control")).await.into()),
        }
    }

    fn told(&self, answer: GraphResult<Answer>) -> Told {
        let answer = match answer {
            Ok(answer) => answer,
            // Sent, and its answer lost.
            Err(err @ GraphError::Network(_)) => return Told::Unsure(err, None),
            // Never left, or the sign-in was refused.
            Err(err) => return Told::NotMade(err),
        };
        if answer.is_success() {
            return match serde_json::from_str::<EventEntry>(&answer.body) {
                Ok(entry) if self.ours(&entry) != Some(false) => Told::Made(Box::new(entry)),
                Ok(_) => Told::Unsure(
                    GraphError::Protocol("create returned another event".into()),
                    None,
                ),
                Err(err) => Told::Unsure(err.into(), None),
            };
        }
        if answer.status == 429 {
            return Told::Busy(answer);
        }
        if error_code(&answer.body).as_deref() == Some("ErrorDuplicateTransactionId") {
            return Told::Known(existing_event(&answer.body));
        }
        // What the adapter reads as an error of its own for any create: the
        // server refusing the event, the sign-in, or the calendar.
        let turned_down = cal_core::WriteRefusal::refused_status(answer.status)
            || matches!(answer.status, 401 | 404);
        if turned_down {
            return Told::NotMade(error_of(&answer));
        }
        Told::Unsure(error_of(&answer), answer.retry_after)
    }

    /// Whether `entry` is the event this create makes, by the transaction it
    /// names; `None` where Graph names none.
    fn ours(&self, entry: &EventEntry) -> Option<bool> {
        let named = entry.transaction_id.as_deref()?;
        Some(named == self.transaction)
    }

    /// The event a create that was not answered, or that Graph says it knows
    /// already, may have made: under the id Graph named, then among the
    /// calendar's events around its start, known by its transaction. Not found
    /// in two looks, it may still stand. A wait Graph `asked` for is waited
    /// out before a look while it is short; a longer one of a busy Graph is not
    /// read through (§9.4.5a).
    async fn look_for(
        &self,
        mut named: Option<String>,
        asked: Option<Duration>,
        run: &mut Run<'_, Self>,
        pacing: Pacing,
    ) -> Option<Box<EventEntry>> {
        let mut pause = asked.unwrap_or(Duration::ZERO);
        for _ in 0..2 {
            if pause > pacing.max_wait {
                break;
            }
            tokio::time::sleep(pause).await;
            let id = match named.take() {
                Some(id) => Ok(Some(id)),
                None => self.search(run).await,
            };
            let found = match id {
                Ok(Some(id)) => self.read_ours(&id, run).await,
                Ok(None) => Ok(None),
                Err(asked) => Err(asked),
            };
            pause = match found {
                Ok(Some(entry)) => return Some(entry),
                Ok(None) => pacing.first_wait,
                Err(asked) => asked.unwrap_or(pacing.first_wait),
            };
        }
        None
    }

    /// The event under `id`, unless it names another transaction.
    async fn read_ours(
        &self,
        id: &str,
        run: &mut Run<'_, Self>,
    ) -> Result<Option<Box<EventEntry>>, Option<Duration>> {
        let Some(body) = self.look(self.event_path(id), run).await? else {
            return Ok(None);
        };
        let entry: Option<EventEntry> = serde_json::from_str(&body).ok();
        Ok(entry
            .filter(|entry| self.ours(entry) != Some(false))
            .map(Box::new))
    }

    /// The id of the event this create made, among the calendar's events that
    /// start around its start ([`search_path`]).
    async fn search(&self, run: &mut Run<'_, Self>) -> Result<Option<String>, Option<Duration>> {
        let mut next = Some(search_path(self.calendar_id, self.start));
        while let Some(path) = next {
            let Some(body) = self.look(path, run).await? else {
                return Ok(None);
            };
            let Ok(page) = serde_json::from_str::<FoundPage>(&body) else {
                return Ok(None);
            };
            if let Some(id) = page.made_by(&self.transaction) {
                return Ok(Some(id.to_owned()));
            }
            next = page.next_link;
        }
        Ok(None)
    }

    /// The body of one read that looks for the event, `None` where it brought
    /// nothing. An error is one that asked to slow down, with its wait.
    async fn look(
        &self,
        path: String,
        run: &mut Run<'_, Self>,
    ) -> Result<Option<String>, Option<Duration>> {
        run.note_request();
        match self.mailbox.send(Method::GET, path, None).await {
            Ok(answer) if answer.is_success() => Ok(Some(answer.body)),
            Ok(answer) if run.heard("read-back", &Method::GET, &answer) => Err(answer.retry_after),
            Ok(_) => Ok(None),
            Err(err) => match run.named_on_the_way(&no_answer(&err)) {
                Some(asked) => Err(Some(asked)),
                None => Ok(None),
            },
        }
    }

    /// The finished series as Graph holds it, `None` where the answer is no
    /// readable series.
    fn stored(&self, answer: &Answer) -> Option<Event> {
        let entry: EventEntry = serde_json::from_str(&answer.body).ok()?;
        map_event(entry, self.calendar_id)
            .ok()
            .flatten()
            .filter(|stored| stored.recurrence.is_some())
    }

    fn list_window(
        &self,
        series: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        top: u32,
    ) -> String {
        // With an offset, so nobody has to know which zone Graph reads a bare
        // time in.
        let instant = |at: DateTime<Utc>| urlencoding(&at.format("%Y-%m-%dT%H:%M:%SZ").to_string());
        format!(
            "{}/instances?startDateTime={}&endDateTime={}&$top={top}\
             &$select=id,type,originalStart,start,isCancelled",
            self.event_path(series),
            instant(from),
            instant(to),
        )
    }
}

impl<M: Mailbox + Sync> Provider for Graph<'_, M> {
    const NAME: &'static str = "microsoft-graph";

    /// Nothing says how soon a series just created is found.
    const MAY_LAG: bool = true;

    /// The reference names no limit; others report windows refused above
    /// 1825 days and failing with a server error above about 500.
    const LONGEST_SPAN: Option<chrono::Duration> = Some(chrono::Duration::days(180));

    async fn send(&self, request: Request) -> Result<Answer, NoAnswer> {
        let Request { method, path, body } = request;
        let sent = self.mailbox.send(method, path, body).await;
        sent.map_err(|err| no_answer(&err))
    }

    /// As every other request of the adapter reads it ([`throttled`]).
    fn busy(&self, method: &Method, answer: &Answer) -> Option<cal_core::Busy> {
        let writes = method != Method::GET;
        let detail = throttled(answer.status, answer.retry_after.is_some(), writes)?;
        Some(cal_core::Busy {
            detail,
            reach: cal_core::BusyReach::Account,
        })
    }

    /// A 404 for an occurrence the listing named may say that it is gone, or
    /// only that its id changed; others met a 400 for an event deleted before.
    /// Neither is documented, so what stands is read.
    fn unsure(&self, answer: &Answer) -> bool {
        answer.status >= 500 || matches!(answer.status, 400 | 404 | 409 | 410)
    }

    /// Graph's own code where it names one.
    fn why(&self, answer: &Answer) -> String {
        match error_code(&answer.body) {
            Some(code) => format!("graph-{code}"),
            None => format!("http-{}", answer.status),
        }
    }

    /// Graph names the next page by its whole address.
    fn list(
        &self,
        series: &str,
        (from, to): (DateTime<Utc>, DateTime<Utc>),
        page: Option<&str>,
    ) -> Request {
        let path = match page {
            Some(link) => link.to_owned(),
            None => self.list_window(series, from, to, PAGE),
        };
        Request::bare(Method::GET, path)
    }

    /// `/instances` takes no request without a window, so the series' first
    /// year stands for "wherever".
    fn list_any(&self, series: &str) -> Request {
        let from = self.start - chrono::Duration::days(2);
        Request::bare(
            Method::GET,
            self.list_window(series, from, self.start + FIRST_WITHIN, 1),
        )
    }

    /// A row that cannot be placed makes the page unreadable: left out, it
    /// would pass for an occurrence that is gone.
    fn page(&self, body: &str) -> Option<Page> {
        let listed: InstancePage = serde_json::from_str(body).ok()?;
        let occurrences: Option<Vec<Occurrence>> = listed
            .value
            .into_iter()
            .filter(Instance::is_of_a_series)
            .map(|instance| instance.placed(self.all_day))
            .collect();
        Some(Page {
            occurrences: occurrences?,
            next: listed.next_link,
        })
    }

    fn delete_occurrence(&self, id: &str) -> Request {
        Request::bare(Method::DELETE, self.event_path(id))
    }

    /// Graph answers 204 without a body: the listing after the deletes is the
    /// proof.
    fn proves_deleted(&self, _: &str, _: &str, _: &Occurrence) -> Option<bool> {
        Some(true)
    }

    fn read_occurrence(&self, id: &str) -> Request {
        Request::bare(
            Method::GET,
            format!("{}?$select=id,isCancelled", self.event_path(id)),
        )
    }

    fn occurrence_gone(&self, answer: &Answer, _: &Occurrence) -> Option<bool> {
        #[derive(Deserialize)]
        struct State {
            #[serde(default, rename = "isCancelled")]
            is_cancelled: bool,
        }
        match answer.status {
            404 | 410 => Some(true),
            _ if answer.is_success() => serde_json::from_str::<State>(&answer.body)
                .ok()
                .map(|state| state.is_cancelled),
            _ => None,
        }
    }

    /// The invitees named, and nothing else: a start, an end or a pattern sent
    /// along could bring the deleted occurrences back.
    fn invitation(&self, series: &str) -> Option<Request> {
        self.invitation.clone().map(|body| Request {
            method: Method::PATCH,
            path: self.event_path(series),
            body: Some(body),
        })
    }

    /// Graph has no switch: it mails the invitees, if the series has any.
    fn delete_series(&self, series: &str, _notify: bool) -> Request {
        Request::bare(Method::DELETE, self.event_path(series))
    }

    fn series_deleted(&self, answer: &Answer) -> bool {
        answer.is_success()
    }

    fn read_series(&self, series: &str) -> Request {
        Request::bare(Method::GET, self.event_path(series))
    }

    fn series_gone(&self, answer: &Answer) -> Option<bool> {
        match answer.status {
            404 | 410 => Some(true),
            _ if answer.is_success() => Some(false),
            _ => None,
        }
    }
}

/// One page of `/instances`, with the fields [`Graph::list_window`] selects.
#[derive(Debug, Deserialize)]
struct InstancePage {
    value: Vec<Instance>,
    #[serde(default, rename = "@odata.nextLink")]
    next_link: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Instance {
    id: String,
    #[serde(default, rename = "type")]
    event_type: Option<String>,
    /// The start the occurrence was made at, an instant with its offset.
    #[serde(default, rename = "originalStart")]
    original_start: Option<String>,
    #[serde(default)]
    start: Option<GraphDateTime>,
    /// Graph leaves deleted occurrences out; one that is cancelled and still
    /// listed counts as deleted.
    #[serde(default, rename = "isCancelled")]
    is_cancelled: bool,
}

impl Instance {
    /// Never the series itself, whose deletion would delete all of it.
    fn is_of_a_series(&self) -> bool {
        !matches!(
            self.event_type.as_deref(),
            Some("seriesMaster" | "singleInstance")
        )
    }

    /// By the slot it was made for: an all-day one by the day its start names,
    /// which holds in whatever zone Graph gives it, a timed one by its original
    /// start.
    fn placed(self, all_day: bool) -> Option<Occurrence> {
        let start = self.start.as_ref();
        let slot = if all_day {
            let day = start?.date_time.get(..10)?;
            Slot::Day(NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?)
        } else {
            let original = self
                .original_start
                .as_deref()
                .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
                .map(|at| at.with_timezone(&Utc));
            Slot::At(original.or_else(|| start?.to_utc().ok())?)
        };
        Some(Occurrence {
            id: self.id,
            slot,
            deleted: self.is_cancelled,
        })
    }
}

/// The code Graph's error answer names (`{"error":{"code":"…"}}`), where it is
/// one word.
fn error_code(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let code = value.get("error")?.get("code")?.as_str()?;
    let word = !code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
    word.then(|| code.to_owned())
}

/// The event Graph says a transaction made before. Not documented: read where
/// it is there.
fn existing_event(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let id = value.get("error")?.get("@event.existingEventId")?;
    id.as_str().filter(|id| !id.is_empty()).map(str::to_owned)
}

/// A request that failed on its way, as the steps read it.
fn no_answer(err: &GraphError) -> NoAnswer {
    let why = match err {
        GraphError::Http { status, .. } => format!("http-{status}"),
        GraphError::Network(_) | GraphError::Unreached(_) | GraphError::NotBuilt(_) => {
            cal_core::NO_CONNECTION.to_string()
        }
        GraphError::Protocol(_) => "unreadable".to_string(),
        GraphError::Config(_) => "config".to_string(),
        GraphError::Busy { .. } => cal_core::PROVIDER_BUSY.to_string(),
        _ => "other".to_string(),
    };
    let cause = match err {
        GraphError::Network(_) => Cause::Lost,
        GraphError::Unreached(_) => Cause::Unreached,
        GraphError::Busy {
            detail,
            retry_after,
        } => Cause::Busy(
            cal_core::Busy {
                detail: *detail,
                reach: cal_core::BusyReach::Account,
            },
            // As in `send_raw`: a wait of nothing is none named, and the run
            // backs off by its own clock.
            retry_after.filter(|wait| !wait.is_zero()),
        ),
        GraphError::Http { status: 401, .. } => Cause::SignedOut,
        _ => Cause::Failed,
    };
    NoAnswer { cause, why }
}

/// Whether anybody was invited to the series `entry`. No create names a guest,
/// so whoever stands in it was put there by an invitation. Which address Graph
/// shows for a guest is its own affair, so none is compared with those that
/// were asked for. The organizer, whom Graph may list too, tells nothing.
fn invited(entry: &EventEntry) -> bool {
    fn address(row: Option<&GraphEmailAddressRead>) -> Option<&str> {
        row.and_then(|email| email.address.as_deref())
    }
    let organizer = entry
        .organizer
        .as_ref()
        .and_then(|one| address(one.email_address.as_ref()));
    entry.attendees.iter().any(|row| {
        let answer = row.status.as_ref().and_then(|s| s.response.as_deref());
        let own = address(row.email_address.as_ref())
            .zip(organizer)
            .is_some_and(|(row, organizer)| cal_core::attendee::same_address(row, organizer));
        answer != Some("organizer") && !own
    })
}

/// A create turned down, as the error every other write of the adapter makes
/// of it.
fn error_of(answer: &Answer) -> GraphError {
    answer_error(answer.status, answer.retry_after, &answer.body, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::{Error, ErrorClass, EventRecurrence};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use tokio::time::Instant;

    /// What a request asked Graph to do.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Kind {
        Create,
        Search,
        List,
        DeleteOne,
        GetOne,
        Invite,
        GetSeries,
        DeleteSeries,
    }
    use Kind::*;

    /// What goes wrong with the `nth` request of a kind.
    #[derive(Debug, Clone)]
    enum Fault {
        /// 429, with what it asks to wait.
        Busy(Option<Duration>),
        /// This status, nothing done.
        Http(u16),
        /// This status with a wait to retry after, nothing done.
        HttpAfter(u16, Duration),
        /// Done, and answered with this status.
        DoneBut(u16),
        /// Done, and the answer lost.
        LostAfter,
        /// Not done, and the answer lost.
        LostBefore,
        /// Never left.
        Unreached,
        /// Answered after this long.
        Slow(Duration),
        /// An occurrence's delete answered as done, but nothing done.
        Pretend,
        /// Done, answered with something no reader takes.
        Garbled,
        /// Someone else deletes the occurrence at this index first.
        Foreign(usize),
        /// A listing that shows the occurrences as before the last delete.
        StaleList,
        /// A listing that answers with no occurrence at all.
        EmptyList,
        /// An invitation that brings the deleted occurrences back.
        Restores,
        /// The sign-in could not be renewed.
        RefreshRefused,
        /// The token endpoint busy while renewing the sign-in.
        TokenBusy(Duration),
    }

    /// What Graph answers a create it knows the transaction of.
    #[derive(Debug, Clone, Copy, Default, PartialEq)]
    enum Repeat {
        /// The event again, as one client measured.
        #[default]
        Same,
        /// `ErrorDuplicateTransactionId` with the event's id, as another
        /// client's logs show.
        Named,
        /// The same code without an id.
        Unnamed,
        /// A server error every time.
        Fails,
    }

    #[derive(Debug, Clone)]
    struct Occ {
        id: String,
        slot: Slot,
        deleted: bool,
    }

    #[derive(Debug, Clone)]
    struct Series {
        id: String,
        deleted: bool,
        /// What the create sent.
        stored: serde_json::Value,
        attendees: serde_json::Value,
        occurrences: Vec<Occ>,
        version: u32,
    }

    #[derive(Debug, Default)]
    struct State {
        series: Vec<Series>,
        /// Every request, in order: its kind, its path and query, its body.
        log: Vec<(Kind, String, Option<serde_json::Value>)>,
        /// When each request went out, in order.
        sent: Vec<(Kind, Instant)>,
        faults: Vec<(Kind, usize, Fault)>,
        counts: HashMap<Kind, usize>,
        repeat: Repeat,
        /// This many requests on the new series do not find it yet.
        lag: usize,
        stale: usize,
        before_last: Option<Vec<Occ>>,
        /// Occurrences per page of a listing.
        page: usize,
        /// Changes a row of a listing.
        row: Option<fn(&mut serde_json::Value)>,
        /// The mails Graph sent.
        mails: Vec<&'static str>,
    }

    /// One Graph mailbox, holding the series a run creates: the occurrences
    /// its rule makes are `shape`.
    struct Fake {
        shape: Vec<Slot>,
        state: Mutex<State>,
    }

    const LINK: &str = "https://graph.example/v1.0";

    impl Fake {
        fn new(shape: Vec<Slot>, faults: Vec<(Kind, usize, Fault)>) -> Self {
            Self {
                shape,
                state: Mutex::new(State {
                    faults,
                    page: 1000,
                    ..State::default()
                }),
            }
        }

        fn with(self, change: impl FnOnce(&mut State)) -> Self {
            change(&mut self.state.lock().unwrap());
            self
        }

        /// The same mailbox as a later try finds it, with these faults: what
        /// it holds and the mails it sent, no request yet.
        fn later(&self, faults: Vec<(Kind, usize, Fault)>) -> Self {
            let was = self.state.lock().unwrap();
            Self::new(self.shape.clone(), faults).with(|state| {
                state.series = was.series.clone();
                state.mails = was.mails.clone();
            })
        }

        fn requests(&self, kind: Kind) -> Vec<(String, Option<serde_json::Value>)> {
            let state = self.state.lock().unwrap();
            let of_kind = state.log.iter().filter(|(k, _, _)| *k == kind);
            of_kind.map(|(_, p, b)| (p.clone(), b.clone())).collect()
        }

        fn kinds(&self) -> Vec<Kind> {
            let state = self.state.lock().unwrap();
            state.log.iter().map(|(k, _, _)| *k).collect()
        }

        fn sent_at(&self, kind: Kind) -> Vec<Instant> {
            let state = self.state.lock().unwrap();
            let sent = state.sent.iter().filter(|(k, _)| *k == kind);
            sent.map(|(_, at)| *at).collect()
        }

        fn mails(&self) -> Vec<&'static str> {
            self.state.lock().unwrap().mails.clone()
        }

        /// The series that stand.
        fn standing(&self) -> Vec<Series> {
            let state = self.state.lock().unwrap();
            state
                .series
                .iter()
                .filter(|s| !s.deleted)
                .cloned()
                .collect()
        }

        /// The deleted slots of the one series that stands.
        fn deleted_slots(&self) -> Vec<Slot> {
            let standing = self.standing();
            assert_eq!(standing.len(), 1);
            let gone = standing[0].occurrences.iter().filter(|o| o.deleted);
            gone.map(|o| o.slot).collect()
        }
    }

    fn query(path: &str, key: &str) -> Option<String> {
        let (_, query) = path.split_once('?')?;
        let prefix = format!("{key}=");
        let raw = query.split('&').find_map(|p| p.strip_prefix(&*prefix))?;
        let mut out = Vec::new();
        let mut bytes = raw.bytes();
        while let Some(b) = bytes.next() {
            if b == b'%' {
                let pair = [bytes.next().unwrap(), bytes.next().unwrap()];
                let hex = std::str::from_utf8(&pair).unwrap();
                out.push(u8::from_str_radix(hex, 16).unwrap());
            } else {
                out.push(b);
            }
        }
        Some(String::from_utf8(out).unwrap())
    }

    fn instant(slot: Slot) -> DateTime<Utc> {
        match slot {
            Slot::At(at) => at,
            Slot::Day(day) => day.and_hms_opt(0, 0, 0).unwrap().and_utc(),
        }
    }

    fn answer(status: u16, body: serde_json::Value) -> GraphResult<Answer> {
        Ok(Answer {
            status,
            retry_after: None,
            body: body.to_string(),
        })
    }

    fn refused(status: u16, code: &str) -> GraphResult<Answer> {
        let error = serde_json::json!({ "code": code, "message": "No." });
        answer(status, serde_json::json!({ "error": error }))
    }

    fn done() -> GraphResult<Answer> {
        Ok(Answer {
            status: 204,
            retry_after: None,
            body: String::new(),
        })
    }

    impl Series {
        fn json(&self) -> serde_json::Value {
            let mut json = self.stored.clone();
            json["id"] = self.id.clone().into();
            json["type"] = "seriesMaster".into();
            json["isOrganizer"] = true.into();
            json["attendees"] = self.attendees.clone();
            json["@odata.etag"] = format!("W/\"{}\"", self.version).into();
            json
        }
    }

    impl Fake {
        fn kind_of(&self, method: &Method, path: &str) -> (Kind, String) {
            let path = path.strip_prefix(LINK).unwrap_or(path);
            let bare = path.split('?').next().unwrap();
            let segments: Vec<&str> = bare.split('/').skip(1).collect();
            let state = self.state.lock().unwrap();
            let series = |id: &str| state.series.iter().any(|s| s.id == id);
            match (method.as_str(), segments.as_slice()) {
                ("POST", ["me", "calendars", _, "events"]) => (Create, String::new()),
                ("GET", ["me", "calendars", _, "events"]) => (Search, String::new()),
                ("GET", ["me", "events", id, "instances"]) => (List, id.to_string()),
                ("PATCH", ["me", "events", id]) => (Invite, id.to_string()),
                ("GET", ["me", "events", id]) if series(id) => (GetSeries, id.to_string()),
                ("GET", ["me", "events", id]) => (GetOne, id.to_string()),
                ("DELETE", ["me", "events", id]) if series(id) => (DeleteSeries, id.to_string()),
                ("DELETE", ["me", "events", id]) => (DeleteOne, id.to_string()),
                other => panic!("unexpected request {other:?}"),
            }
        }

        /// Do what the request asks, and answer as Graph does.
        fn handle(
            &self,
            kind: Kind,
            id: &str,
            path: &str,
            body: Option<&serde_json::Value>,
        ) -> GraphResult<Answer> {
            let mut state = self.state.lock().unwrap();
            let state = &mut *state;
            let missing = || refused(404, "ErrorItemNotFound");
            if !matches!(kind, Create | Search) && state.lag > 0 {
                state.lag -= 1;
                return missing();
            }
            match kind {
                Create => {
                    let body = body.unwrap().clone();
                    let same = |s: &&Series| s.stored["transactionId"] == body["transactionId"];
                    if let Some(made) = state.series.iter().find(same) {
                        return match state.repeat {
                            Repeat::Same => answer(201, made.json()),
                            Repeat::Named => {
                                let error = serde_json::json!({
                                    "code": "ErrorDuplicateTransactionId",
                                    "@event.existingEventId": made.id,
                                });
                                answer(400, serde_json::json!({ "error": error }))
                            }
                            Repeat::Unnamed => refused(400, "ErrorDuplicateTransactionId"),
                            Repeat::Fails => refused(502, "BadGateway"),
                        };
                    }
                    let id = format!("series{}", state.series.len());
                    let occurrence = |(n, slot): (usize, &Slot)| Occ {
                        id: format!("{id}-{n}"),
                        slot: *slot,
                        deleted: false,
                    };
                    let attendees = body.get("attendees").cloned();
                    if attendees.is_some() {
                        state.mails.push("invitation");
                    }
                    state.series.push(Series {
                        occurrences: self.shape.iter().enumerate().map(occurrence).collect(),
                        id,
                        deleted: false,
                        stored: body,
                        attendees: attendees.unwrap_or(serde_json::json!([])),
                        version: 1,
                    });
                    answer(201, state.series.last().unwrap().json())
                }
                Search => {
                    let filter = query(path, "$filter").unwrap();
                    let bounds: Vec<DateTime<Utc>> = filter
                        .split('\'')
                        .skip(1)
                        .step_by(2)
                        .map(|at| format!("{at}Z").parse().unwrap())
                        .collect();
                    let around = |s: &&Series| {
                        let start: GraphDateTime =
                            serde_json::from_value(s.stored["start"].clone()).unwrap();
                        let start = start.to_utc().unwrap();
                        !s.deleted && start >= bounds[0] && start < bounds[1]
                    };
                    let found = state.series.iter().filter(around);
                    let mut rows = vec![serde_json::json!({ "id": "other" })];
                    rows.extend(found.map(|s| {
                        serde_json::json!({
                            "id": s.id, "transactionId": s.stored["transactionId"],
                        })
                    }));
                    // One row a page, as the smallest page there is.
                    let skip = query(path, "$skip").map_or(0, |n| n.parse().unwrap());
                    let mut page = serde_json::json!({ "value": [rows[skip]] });
                    if skip + 1 < rows.len() {
                        let first = path.strip_prefix(LINK).unwrap_or(path);
                        let first = first.split("&$skip").next().unwrap();
                        page["@odata.nextLink"] =
                            format!("{LINK}{first}&$skip={}", skip + 1).into();
                    }
                    answer(200, page)
                }
                List => {
                    let Some(series) = state.series.iter().find(|s| s.id == id && !s.deleted)
                    else {
                        return missing();
                    };
                    let mut occurrences = series.occurrences.clone();
                    if state.stale > 0 {
                        state.stale -= 1;
                        occurrences = state.before_last.clone().unwrap_or(occurrences);
                    }
                    let at = |key| query(path, key).unwrap().parse::<DateTime<Utc>>().unwrap();
                    let (from, to) = (at("startDateTime"), at("endDateTime"));
                    let top: usize = query(path, "$top").unwrap().parse().unwrap();
                    let skip = query(path, "$skip").map_or(0, |n| n.parse().unwrap());
                    let size = top.min(state.page);
                    let listed: Vec<&Occ> = occurrences
                        .iter()
                        .filter(|o| !o.deleted && instant(o.slot) >= from && instant(o.slot) < to)
                        .collect();
                    let rows: Vec<serde_json::Value> = listed
                        .iter()
                        .skip(skip)
                        .take(size)
                        .map(|o| {
                            let start = instant(o.slot).format("%Y-%m-%dT%H:%M:%S.0000000");
                            let mut row = serde_json::json!({
                                "id": o.id,
                                "type": "occurrence",
                                "originalStart": instant(o.slot).to_rfc3339(),
                                "start": { "dateTime": start.to_string(), "timeZone": "UTC" },
                                "isCancelled": false,
                            });
                            if let Some(change) = state.row {
                                change(&mut row);
                            }
                            row
                        })
                        .collect();
                    let mut page = serde_json::json!({ "value": rows });
                    if skip + size < listed.len() {
                        let first = path.strip_prefix(LINK).unwrap_or(path);
                        let first = first.split("&$skip").next().unwrap();
                        let next = format!("{LINK}{first}&$skip={}", skip + size);
                        page["@odata.nextLink"] = next.into();
                    }
                    answer(200, page)
                }
                DeleteOne | GetOne => {
                    let mut all = state.series.iter_mut().filter(|s| !s.deleted);
                    let Some(series) = all.find(|s| s.occurrences.iter().any(|o| o.id == id))
                    else {
                        return missing();
                    };
                    let before = series.occurrences.clone();
                    let mut of_series = series.occurrences.iter_mut();
                    let occurrence = of_series.find(|o| o.id == id).unwrap();
                    if occurrence.deleted {
                        return missing();
                    }
                    if kind == GetOne {
                        return answer(200, serde_json::json!({ "id": id, "isCancelled": false }));
                    }
                    occurrence.deleted = true;
                    series.version += 1;
                    if series.attendees != serde_json::json!([]) {
                        state.mails.push("cancellation");
                    }
                    state.before_last = Some(before);
                    done()
                }
                Invite => {
                    let series = state.series.iter_mut().find(|s| s.id == id && !s.deleted);
                    let Some(series) = series else {
                        return missing();
                    };
                    series.attendees = body.unwrap()["attendees"].clone();
                    series.version += 1;
                    state.mails.push("invitation");
                    answer(200, series.json())
                }
                GetSeries => match state.series.iter().find(|s| s.id == id && !s.deleted) {
                    Some(series) => answer(200, series.json()),
                    None => missing(),
                },
                DeleteSeries => {
                    let series = state.series.iter_mut().find(|s| s.id == id && !s.deleted);
                    let Some(series) = series else {
                        return refused(400, "ErrorInvalidRequest");
                    };
                    series.deleted = true;
                    if series.attendees != serde_json::json!([]) {
                        state.mails.push("cancellation");
                    }
                    done()
                }
            }
        }
    }

    impl Mailbox for Fake {
        async fn send(
            &self,
            method: Method,
            path: String,
            body: Option<serde_json::Value>,
        ) -> GraphResult<Answer> {
            let (kind, id) = self.kind_of(&method, &path);
            let fault = {
                let mut state = self.state.lock().unwrap();
                state.log.push((kind, path.clone(), body.clone()));
                state.sent.push((kind, Instant::now()));
                let count = state.counts.entry(kind).or_insert(0);
                let nth = *count;
                *count += 1;
                let mut faults = state.faults.iter();
                let hit = faults.find(|(k, n, _)| *k == kind && *n == nth);
                hit.map(|(_, _, fault)| fault.clone())
            };
            let handle = || self.handle(kind, &id, &path, body.as_ref());
            let lost = || Err(GraphError::Network("connection reset".into()));
            match fault {
                None => handle(),
                Some(Fault::Busy(after)) => refused(429, "TooManyRequests").map(|mut answer| {
                    answer.retry_after = after;
                    answer
                }),
                Some(Fault::Http(status)) => refused(status, "ErrorOfSomeKind"),
                Some(Fault::HttpAfter(status, after)) => {
                    refused(status, "ErrorOfSomeKind").map(|mut answer| {
                        answer.retry_after = Some(after);
                        answer
                    })
                }
                Some(Fault::DoneBut(status)) => {
                    let _ = handle();
                    refused(status, "ErrorOfSomeKind")
                }
                Some(Fault::LostAfter) => {
                    let _ = handle();
                    lost()
                }
                Some(Fault::LostBefore) => lost(),
                Some(Fault::Unreached) => Err(GraphError::Unreached("refused".into())),
                Some(Fault::Slow(delay)) => {
                    tokio::time::sleep(delay).await;
                    handle()
                }
                Some(Fault::Pretend) if kind == DeleteOne => done(),
                Some(Fault::Pretend) => handle(),
                Some(Fault::Garbled) => handle().map(|mut answer| {
                    answer.body = "<<garbled".into();
                    answer
                }),
                Some(Fault::Foreign(index)) => {
                    if let Some(series) = self.state.lock().unwrap().series.last_mut() {
                        series.occurrences[index].deleted = true;
                    }
                    handle()
                }
                Some(Fault::StaleList) => {
                    self.state.lock().unwrap().stale = 1;
                    handle()
                }
                Some(Fault::EmptyList) if kind == List => {
                    answer(200, serde_json::json!({ "value": [] }))
                }
                Some(Fault::EmptyList) => handle(),
                Some(Fault::Restores) => {
                    let done = handle();
                    if kind == Invite {
                        let mut state = self.state.lock().unwrap();
                        let series = state.series.last_mut().unwrap();
                        series
                            .occurrences
                            .iter_mut()
                            .for_each(|o| o.deleted = false);
                    }
                    done
                }
                Some(Fault::RefreshRefused) => Err(GraphError::Http {
                    status: 401,
                    message: "token refresh refused (HTTP 400): invalid_grant".into(),
                }),
                Some(Fault::TokenBusy(after)) => Err(GraphError::Busy {
                    detail: cal_core::BusyDetail::TooManyRequests,
                    retry_after: Some(after),
                }),
            }
        }
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    /// Mondays at 09:00 UTC, six of them from 2 November 2026.
    fn mondays() -> Vec<Slot> {
        (0..6)
            .map(|week| Slot::At(at("2026-11-02T09:00:00Z") + chrono::Duration::weeks(week)))
            .collect()
    }

    fn slot_at(slots: &[Slot], index: usize) -> DateTime<Utc> {
        instant(slots[index])
    }

    /// A weekly series from 2 November 2026, 09:00 UTC, with `deleted`.
    fn series(deleted: Vec<DateTime<Utc>>, notify: bool) -> NewEvent {
        NewEvent {
            title: "Teamrunde".into(),
            description: None,
            location: None,
            start: at("2026-11-02T09:00:00Z"),
            end: at("2026-11-02T10:00:00Z"),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO;COUNT=6".into(),
                exceptions: deleted,
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec!["Lea <lea@example.com>".into()],
            send_invitations: notify,
            organizer: None,
            organized_elsewhere: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    /// `event` as a caller asks for it that sends the same creation again
    /// until it is through.
    fn sent_again(event: NewEvent) -> NewEvent {
        NewEvent {
            key: Some("0123456789abcdef".into()),
            ..event
        }
    }

    /// `event` whose series an earlier try made and left unfinished.
    fn resumed(event: NewEvent) -> NewEvent {
        NewEvent {
            resumes: Some("series0".into()),
            ..sent_again(event)
        }
    }

    /// What the host hears of a series left for the next try.
    fn unfinished(result: GraphResult<Event>) -> Error {
        let why = crate::core_error(result.expect_err("expected an unfinished series"));
        assert_eq!(why.landed(), cal_core::Landed::Maybe, "{why:?}");
        why
    }

    /// What the host hears of a series no try can finish.
    fn given_up(result: GraphResult<Event>) -> cal_core::WriteError {
        let why = crate::core_error(result.expect_err("expected a refused step"));
        assert_eq!(why.partly_saved_step(), Some(cal_core::OCCURRENCES_STEP));
        let facts = why.facts().expect("facts");
        *facts.cause.clone().expect("a cause")
    }

    const NOW: &str = "2026-10-18T10:00:00Z";
    const TRANSACTION: &str = "5a9d0b0e-3c55-4d8e-9d0c-6a4c8f0e2b11";

    fn budget() -> SettleBudget {
        SettleBudget {
            settle: Duration::from_millis(600),
            undo: Duration::from_millis(400),
        }
    }

    fn pace() -> Pacing {
        Pacing {
            first_wait: Duration::from_millis(10),
            max_wait: Duration::from_millis(40),
            proof_borrow: Duration::from_millis(100),
            undo_floor: Duration::from_millis(200),
        }
    }

    async fn run(fake: &Fake, event: NewEvent) -> GraphResult<Event> {
        run_on(fake, event, &Utc).await
    }

    async fn run_on<D: TimeZone + Sync>(
        fake: &Fake,
        event: NewEvent,
        device: &D,
    ) -> GraphResult<Event> {
        run_paced(fake, event, device, pace()).await
    }

    async fn run_paced<D: TimeZone + Sync>(
        fake: &Fake,
        event: NewEvent,
        device: &D,
        pacing: Pacing,
    ) -> GraphResult<Event> {
        let adjustments = Adjustments::from_today(&event, at(NOW), device);
        create(
            fake,
            "cal@example.com",
            event,
            &adjustments,
            device,
            budget(),
            pacing,
            TRANSACTION.to_string(),
        )
        .await
    }

    /// A series not kept: whether it was taken back, why, and whether the
    /// invitees may have heard of it.
    fn not_kept(result: GraphResult<Event>) -> (bool, String, bool) {
        match result.expect_err("expected NotKept") {
            GraphError::NotKept {
                undone,
                why,
                invited,
                ..
            } => (undone, why, invited),
            err => panic!("expected NotKept, got {err:?}"),
        }
    }

    // ── success ─────────────────────────────────────────────────────────

    #[tokio::test(start_paused = true)]
    async fn the_series_is_created_bare_then_its_deletions_made_then_invited() {
        for notify in [false, true] {
            let shape = mondays();
            let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
            let fake = Fake::new(shape.clone(), vec![]);
            let created = run(&fake, series(deleted.clone(), notify)).await.unwrap();
            let mut kinds = vec![Create, List, DeleteOne, DeleteOne, List];
            if notify {
                kinds.extend([Invite, List]);
            }
            kinds.push(GetSeries);
            assert_eq!(fake.kinds(), kinds, "{notify}");
            // Created with its rule and a transaction, and without its
            // invitees, whom Graph would mail at once.
            let (path, body) = &fake.requests(Create)[0];
            assert_eq!(path, "/me/calendars/cal%40example.com/events");
            let body = body.as_ref().unwrap();
            assert_eq!(body["transactionId"], TRANSACTION);
            assert_eq!(body["recurrence"]["pattern"]["type"], "weekly");
            assert!(body.get("attendees").is_none(), "{body}");
            assert_eq!(fake.deleted_slots(), [shape[1], shape[3]]);
            assert_eq!(created.recurrence.unwrap().exceptions, deleted);
            // One mail in all, and the row as Graph holds it at the end.
            let mails: &[&str] = if notify { &["invitation"] } else { &[] };
            assert_eq!(fake.mails(), mails);
            assert_eq!(created.attendees.len(), usize::from(notify));
            let version = fake.standing()[0].version;
            assert_eq!(created.etag, Some(format!("W/\"{version}\"")));
        }
    }

    /// Graph brings deleted occurrences back when a start, an end or a changed
    /// pattern comes along.
    #[tokio::test(start_paused = true)]
    async fn the_invitation_names_the_invitees_and_nothing_else() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![]);
        run(&fake, series(vec![slot_at(&shape, 1)], true))
            .await
            .unwrap();
        let sent = fake.requests(Invite);
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].1,
            Some(serde_json::json!({ "attendees": [{
                "emailAddress": { "address": "lea@example.com", "name": "Lea" },
                "type": "required",
            }] }))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_way_between_deletions_is_listed_in_windows_and_every_page_read() {
        let start = at("2026-11-02T09:00:00Z");
        let shape: Vec<Slot> = (0..3000)
            .map(|d| Slot::At(start + chrono::Duration::days(d)))
            .collect();
        let deleted = [5, 100, 2900].map(|n| slot_at(&shape, n)).to_vec();
        let fake = Fake::new(shape.clone(), vec![]).with(|s| s.page = 40);
        let mut event = series(deleted, false);
        event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=3000".into();
        run(&fake, event).await.unwrap();
        assert_eq!(fake.deleted_slots(), [shape[5], shape[100], shape[2900]]);
        let first: Vec<String> = fake
            .requests(List)
            .into_iter()
            .map(|(path, _)| path)
            .filter(|path| !path.starts_with(LINK))
            .collect();
        assert_eq!(first.len(), 4, "two windows, listed twice: {first:?}");
        for path in &first {
            let at = |key| query(path, key).unwrap().parse::<DateTime<Utc>>().unwrap();
            let span = at("endDateTime") - at("startDateTime");
            assert!(span < chrono::Duration::days(190), "{path}");
        }
        // A hundred days at forty a page.
        assert!(fake.requests(List).len() > first.len());
    }

    #[tokio::test(start_paused = true)]
    async fn all_day_deletions_are_made_by_the_day_they_name() {
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let shape: Vec<Slot> = (2..8).map(|d| Slot::Day(day(d))).collect();
        for hours in [-8, 13] {
            let device = chrono::FixedOffset::east_opt(hours * 3600).unwrap();
            let midnight = |d: u32| {
                device
                    .from_local_datetime(&day(d).and_hms_opt(0, 0, 0).unwrap())
                    .unwrap()
                    .with_timezone(&Utc)
            };
            let mut event = series(vec![midnight(4), midnight(6)], false);
            event.all_day = true;
            event.start = midnight(2);
            event.end = midnight(3);
            event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=6".into();
            event.tzid = None;
            // The day counts, whatever zone it is labelled with and wherever
            // the original start lies.
            let fake = Fake::new(shape.clone(), vec![]).with(|s| {
                s.row = Some(|row| {
                    row["start"]["timeZone"] = "Tokyo Standard Time".into();
                    row["originalStart"] = "2026-01-01T15:00:00Z".into();
                })
            });
            run_on(&fake, event, &device).await.unwrap();
            assert_eq!(fake.deleted_slots(), [shape[2], shape[4]], "{hours}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_timed_occurrence_is_found_by_its_original_start_else_its_start() {
        let changes: [fn(&mut serde_json::Value); 3] = [
            // The same instant, spelled with an offset.
            |row| {
                let at: DateTime<Utc> = row["originalStart"].as_str().unwrap().parse().unwrap();
                let berlin = chrono::FixedOffset::east_opt(3600).unwrap();
                row["originalStart"] = at.with_timezone(&berlin).to_rfc3339().into();
            },
            |row| row["originalStart"] = serde_json::Value::Null,
            |row| {
                row.as_object_mut().unwrap().remove("originalStart");
            },
        ];
        for change in changes {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![]).with(|s| s.row = Some(change));
            run(&fake, series(vec![slot_at(&shape, 2)], false))
                .await
                .unwrap();
            assert_eq!(fake.deleted_slots(), [shape[2]]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slot_the_series_makes_nothing_at_is_skipped() {
        let shape = mondays();
        let wednesday = at("2026-11-11T09:00:00Z");
        let fake = Fake::new(shape.clone(), vec![]);
        let created = run(&fake, series(vec![wednesday, slot_at(&shape, 1)], false))
            .await
            .unwrap();
        assert_eq!(fake.deleted_slots(), [shape[1]]);
        assert_eq!(created.recurrence.unwrap().exceptions, [slot_at(&shape, 1)]);
        // All of them past the series' end: nothing to delete, and still
        // invited.
        let fake = Fake::new(shape, vec![]);
        run(&fake, series(vec![at("2027-03-01T09:00:00Z")], true))
            .await
            .unwrap();
        assert_eq!(fake.kinds(), [Create, List, List, List, Invite, GetSeries]);
        assert_eq!(fake.mails(), ["invitation"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_finished_series_is_shown_even_where_it_cannot_be_read_back() {
        for fault in [Fault::Http(500), Fault::LostAfter, Fault::Garbled] {
            let shape = mondays();
            let faults = (0..30).map(|n| (GetSeries, n, fault.clone())).collect();
            let fake = Fake::new(shape.clone(), faults);
            let deleted = vec![slot_at(&shape, 1)];
            let created = run(&fake, series(deleted.clone(), true)).await.unwrap();
            assert_eq!(created.recurrence.unwrap().exceptions, deleted);
            assert_eq!(created.attendees, ["Lea <lea@example.com>"]);
            assert_eq!(created.etag, None, "an old one would name a conflict");
        }
    }

    // ── what the listing says ───────────────────────────────────────────

    #[tokio::test(start_paused = true)]
    async fn a_row_that_cannot_be_placed_takes_everything_back() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![]).with(|s| {
            s.row = Some(|row| {
                row["originalStart"] = "someday".into();
                row["start"] = serde_json::Value::Null;
            })
        });
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (true, "unreadable".into(), false));
        assert!(fake.standing().is_empty());
        assert!(fake.mails().is_empty());
    }

    /// Deleting the series' own row would delete the whole series.
    #[tokio::test(start_paused = true)]
    async fn the_series_itself_is_never_taken_for_an_occurrence() {
        let changes: [fn(&mut serde_json::Value); 2] = [
            |row| row["type"] = "seriesMaster".into(),
            |row| row["id"] = "series0".into(),
        ];
        for change in changes {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![]).with(|s| s.row = Some(change));
            let (undone, why, _) =
                not_kept(run(&fake, series(vec![slot_at(&shape, 1)], false)).await);
            assert!(undone);
            assert_eq!(why, "control");
            assert!(fake.requests(DeleteOne).is_empty());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_series_not_found_yet_is_asked_for_again() {
        for lag in [1, 3] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![]).with(|s| s.lag = lag);
            run(&fake, series(vec![slot_at(&shape, 1)], true))
                .await
                .unwrap();
            assert_eq!(fake.deleted_slots(), [shape[1]], "{lag}");
        }
    }

    /// A listing that hangs is cut off with time left for another one, and
    /// how long it hung keeps no write back.
    #[tokio::test(start_paused = true)]
    async fn a_listing_that_hangs_is_sent_again() {
        let shape = mondays();
        let hangs = |nth| (List, nth, Fault::Slow(Duration::from_secs(60)));
        let fake = Fake::new(shape.clone(), vec![hangs(0)]);
        run(&fake, series(vec![slot_at(&shape, 1)], true))
            .await
            .unwrap();
        assert_eq!(fake.deleted_slots(), [shape[1]]);
        // Each one hangs: the time ran out.
        let fake = Fake::new(shape.clone(), (0..30).map(hangs).collect());
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (true, cal_core::OUT_OF_TIME.into(), false));
    }

    /// A busy token endpoint that names no wait is asked again by the run's own
    /// clock, not as fast as the network allows.
    #[tokio::test(start_paused = true)]
    async fn a_token_endpoint_naming_no_wait_is_not_asked_without_a_pause() {
        let shape = mondays();
        let busy = (0..500).map(|n| (List, n, Fault::TokenBusy(Duration::ZERO)));
        let fake = Fake::new(shape.clone(), busy.collect());
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (true, cal_core::PROVIDER_BUSY.into(), false));
        // 10, 20 and from then on 40 ms fit no more than these into 600 ms.
        let asked = fake.requests(List).len();
        assert!(asked <= 18, "{asked}");
    }

    /// A sign-in refused once is refused again: nothing to wait for.
    #[tokio::test(start_paused = true)]
    async fn a_refused_sign_in_ends_the_run_at_once() {
        let shape = mondays();
        let refused = (0..30).map(|n| (List, n, Fault::RefreshRefused)).collect();
        let fake = Fake::new(shape.clone(), refused);
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (true, "http-401".into(), false));
        assert_eq!(fake.requests(List).len(), 1);
    }

    /// Graph asking to slow down is why the run stops, whatever it answered
    /// before.
    #[tokio::test(start_paused = true)]
    async fn a_busy_graph_is_told_also_after_a_404() {
        let shape = mondays();
        let minute = Fault::Busy(Some(Duration::from_secs(60)));
        let fake = Fake::new(shape.clone(), vec![(List, 1, minute)]).with(|s| s.lag = 1);
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (true, cal_core::PROVIDER_BUSY.into(), false));
    }

    /// Never found, a 404 while taking the series back says nothing: it may
    /// turn up a minute later.
    #[tokio::test(start_paused = true)]
    async fn a_series_never_found_may_stand() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![]).with(|s| s.lag = usize::MAX);
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (false, "graph-ErrorItemNotFound".into(), false));
        assert_eq!(fake.standing().len(), 1);
        assert!(fake.requests(DeleteSeries).len() > 1, "tried again");
    }

    #[tokio::test(start_paused = true)]
    async fn a_listing_that_lags_after_the_delete_is_read_again() {
        for reads in [1, 2] {
            let shape = mondays();
            let faults = (1..=reads).map(|n| (List, n, Fault::StaleList)).collect();
            let fake = Fake::new(shape.clone(), faults);
            run(&fake, series(vec![slot_at(&shape, 1)], false))
                .await
                .unwrap();
            assert_eq!(fake.deleted_slots(), [shape[1]]);
        }
    }

    // ── a delete ────────────────────────────────────────────────────────

    #[tokio::test(start_paused = true)]
    async fn what_a_delete_did_is_read_where_its_answer_does_not_say() {
        let unsure = [
            Fault::DoneBut(404),
            Fault::DoneBut(400),
            Fault::DoneBut(502),
            Fault::LostAfter,
            Fault::Http(404),
            Fault::Http(409),
            Fault::LostBefore,
        ];
        for fault in unsure {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![(DeleteOne, 0, fault.clone())]);
            run(&fake, series(vec![slot_at(&shape, 1)], true))
                .await
                .unwrap_or_else(|err| panic!("{fault:?}: {err:?}"));
            assert_eq!(fake.deleted_slots(), [shape[1]], "{fault:?}");
            assert_eq!(fake.requests(GetOne).len(), 1, "{fault:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_delete_not_made_takes_everything_back_before_anyone_hears_of_it() {
        for (fault, why) in [
            (Fault::Pretend, "after-control"),
            (Fault::Http(403), "graph-ErrorOfSomeKind"),
            (Fault::Unreached, "network"),
            (Fault::Foreign(2), "foreign-deletion"),
        ] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![(DeleteOne, 0, fault.clone())]);
            let wanted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
            let told = not_kept(run(&fake, series(wanted, true)).await);
            assert_eq!(told, (true, why.into(), false), "{fault:?}");
            assert!(fake.standing().is_empty());
            assert!(fake.mails().is_empty(), "{fault:?}");
        }
    }

    // ── the invitation ──────────────────────────────────────────────────

    #[tokio::test(start_paused = true)]
    async fn an_invitation_that_did_not_go_out_takes_back_silently() {
        for fault in [
            Fault::Http(400),
            Fault::Http(403),
            Fault::Unreached,
            Fault::Busy(Some(Duration::from_secs(60))),
        ] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![(Invite, 0, fault.clone())]);
            let (undone, why, invited) =
                not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
            assert!(undone && !invited, "{fault:?}");
            let busy = matches!(fault, Fault::Busy(_));
            let expected = if busy { "busy" } else { "invitation" };
            assert_eq!(why, expected, "{fault:?}");
            assert!(fake.mails().is_empty(), "{fault:?}");
        }
    }

    /// Where the token endpoint is what was busy, that is why.
    #[tokio::test(start_paused = true)]
    async fn a_busy_token_endpoint_at_the_invitation_is_told_as_busy() {
        let shape = mondays();
        let minute = Fault::TokenBusy(Duration::from_secs(60));
        let fake = Fake::new(shape.clone(), vec![(Invite, 0, minute)]);
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (true, cal_core::PROVIDER_BUSY.into(), false));
    }

    #[tokio::test(start_paused = true)]
    async fn an_invitation_that_may_have_gone_out_is_told() {
        for (fault, why) in [
            (Fault::LostAfter, "invitation"),
            (Fault::DoneBut(502), "invitation"),
            // It brought the deleted occurrences back.
            (Fault::Restores, "after-control"),
        ] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![(Invite, 0, fault.clone())]);
            let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
            assert_eq!(told, (true, why.into(), true), "{fault:?}");
            assert_eq!(fake.mails(), ["invitation", "cancellation"]);
        }
    }

    /// Past the invitation, a series taken back mails everyone a cancellation:
    /// a listing whose answer is lost is no reason for one.
    #[tokio::test(start_paused = true)]
    async fn an_invited_series_is_listed_again_before_it_is_given_up() {
        for faults in [
            vec![(List, 2, Fault::LostAfter)],
            vec![(List, 2, Fault::Unreached), (List, 3, Fault::Http(502))],
            // A proxy's page.
            vec![(List, 2, Fault::Garbled)],
            // The token endpoint asks for a moment, too.
            vec![(List, 2, Fault::TokenBusy(Duration::from_millis(30)))],
            // It hangs: cut off with time left for another one.
            vec![(List, 2, Fault::Slow(Duration::from_secs(60)))],
            // Slower than what is left for the listing.
            vec![(Invite, 0, Fault::Slow(Duration::from_millis(400)))],
        ] {
            let label = format!("{faults:?}");
            let shape = mondays();
            let fake = Fake::new(shape.clone(), faults);
            let kept = run(&fake, series(vec![slot_at(&shape, 1)], true))
                .await
                .unwrap_or_else(|err| panic!("{label}: {err:?}"));
            // The listing brought its answer in the end: nothing to check by
            // hand.
            assert_eq!(kept.last_look_error, None, "{label}");
            assert_eq!(fake.deleted_slots(), [shape[1]], "{label}");
            assert_eq!(fake.mails(), ["invitation"], "{label}");
        }
    }

    /// The deletions are proven and the invitation is out: a last listing that
    /// brings no answer is told, and no reason to cancel the meeting (Toni,
    /// 2026-12-22).
    #[tokio::test(start_paused = true)]
    async fn an_invited_series_is_kept_where_the_last_listing_brings_no_answer() {
        let shape = mondays();
        let network = |why: &str| cal_core::Error::Network(why.into()).to_write_error();
        let from_then_on = |fault: Fault| (2..500).map(|n| (List, n, fault.clone())).collect();
        for (faults, told) in [
            (
                vec![(List, 2, Fault::Http(403))],
                vec![network("graph-ErrorOfSomeKind")],
            ),
            (
                vec![(List, 2, Fault::RefreshRefused)],
                vec![network("http-401")],
            ),
            (
                from_then_on(Fault::Http(502)),
                vec![network(cal_core::OUT_OF_TIME)],
            ),
            // No answer to wait longer for each time: which of the two the
            // last attempt meets is up to the clock.
            (
                from_then_on(Fault::Garbled),
                vec![network("unreadable"), network(cal_core::OUT_OF_TIME)],
            ),
        ] {
            let label = format!("{:?}", faults[0]);
            let fake = Fake::new(shape.clone(), faults);
            let kept = run(&fake, series(vec![slot_at(&shape, 1)], true))
                .await
                .unwrap_or_else(|err| panic!("{label}: {err:?}"));
            let missed = kept.last_look_error.expect("told");
            assert!(told.contains(&missed), "{label}: {missed:?}");
            assert_eq!(fake.mails(), ["invitation"], "{label}");
            assert_eq!(fake.deleted_slots(), [shape[1]], "{label}");
            // Not asked once more for what it holds; shown as it was sent.
            assert!(fake.requests(GetSeries).is_empty(), "{label}");
            assert_eq!(kept.etag, None, "{label}");
            assert!(!kept.attendees.is_empty(), "{label}");
        }
        // Nobody has heard of it, the listing showed something wrong before
        // the answers stopped, or Graph no longer knows the series: taken back.
        let lost_after = |first: Vec<(Kind, usize, Fault)>, from: usize| {
            first
                .into_iter()
                .chain((from..500).map(|n| (List, n, Fault::LostBefore)))
                .collect::<Vec<_>>()
        };
        for (faults, mails) in [
            (lost_after(vec![], 1), vec![]),
            (
                lost_after(vec![(Invite, 0, Fault::Restores)], 3),
                vec!["invitation", "cancellation"],
            ),
            (
                from_then_on(Fault::Http(404)),
                vec!["invitation", "cancellation"],
            ),
            // Not found, and then no answer that says otherwise.
            (
                vec![(List, 2, Fault::Http(404)), (List, 3, Fault::Http(403))],
                vec!["invitation", "cancellation"],
            ),
            (
                lost_after(vec![(List, 2, Fault::Http(404))], 3),
                vec!["invitation", "cancellation"],
            ),
        ] {
            let fake = Fake::new(shape.clone(), faults);
            let (undone, _, _) = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
            assert!(undone);
            assert_eq!(fake.mails(), mails);
        }
    }

    /// A last listing that broke off after a page showed something wrong was
    /// seen: the series is taken back, and kept where that page was right.
    #[tokio::test(start_paused = true)]
    async fn a_page_that_shows_something_wrong_counts_though_the_next_is_missing() {
        let shape = mondays();
        let wanted = vec![slot_at(&shape, 1), slot_at(&shape, 4)];
        let faulty = |faults| Fake::new(shape.clone(), faults).with(|s| s.page = 1);
        let clean = faulty(vec![]);
        run(&clean, series(wanted.clone(), true)).await.unwrap();
        // Three listings; the last one's second page brings no answer.
        let lists = clean.requests(List);
        let last = lists.iter().rposition(|(path, _)| !path.starts_with(LINK));
        let last = last.expect("a first page");
        assert!(lists.len() > last + 1, "more than one page: {lists:?}");
        let refused = (List, last + 1, Fault::Http(403));
        let fake = faulty(vec![(Invite, 0, Fault::Restores), refused.clone()]);
        let (undone, why, _) = not_kept(run(&fake, series(wanted.clone(), true)).await);
        assert_eq!((undone, &*why), (true, "graph-ErrorOfSomeKind"));
        assert_eq!(fake.mails(), ["invitation", "cancellation"]);
        let fake = faulty(vec![refused]);
        let kept = run(&fake, series(wanted, true)).await.unwrap();
        assert!(kept.last_look_error.is_some());
        assert_eq!(fake.mails(), ["invitation"]);
    }

    /// The proof's read may borrow time past the budget; the invitation, which
    /// mails the invitees, may not.
    #[tokio::test(start_paused = true)]
    async fn no_invitation_goes_out_once_the_steps_time_is_spent() {
        let shape = mondays();
        let slow = |millis| Fault::Slow(Duration::from_millis(millis));
        // The proof ends in the borrowed time, with enough of it left for one
        // more request.
        let faults = vec![
            (List, 0, slow(200)),
            (DeleteOne, 0, slow(200)),
            (List, 1, slow(250)),
        ];
        let fake = Fake::new(shape.clone(), faults);
        let pacing = Pacing {
            proof_borrow: Duration::from_millis(600),
            ..pace()
        };
        let event = series(vec![slot_at(&shape, 1)], true);
        let result = run_paced(&fake, event, &Utc, pacing).await;
        let (undone, why, invited) = not_kept(result);
        assert_eq!((undone, why.as_str(), invited), (true, "time", false));
        assert!(fake.requests(Invite).is_empty());
    }

    // ── the create ──────────────────────────────────────────────────────

    /// The transaction makes one series of however many requests.
    #[tokio::test(start_paused = true)]
    async fn a_create_that_may_have_been_made_is_sent_again_word_for_word() {
        for repeat in [Repeat::Same, Repeat::Named, Repeat::Unnamed, Repeat::Fails] {
            for fault in [
                Fault::LostAfter,
                Fault::LostBefore,
                Fault::DoneBut(502),
                Fault::Http(503),
                Fault::Garbled,
            ] {
                let shape = mondays();
                let fake = Fake::new(shape.clone(), vec![(Create, 0, fault.clone())])
                    .with(|s| s.repeat = repeat);
                let deleted = vec![slot_at(&shape, 1)];
                let created = run(&fake, series(deleted.clone(), true))
                    .await
                    .unwrap_or_else(|err| panic!("{repeat:?} {fault:?}: {err:?}"));
                assert_eq!(fake.deleted_slots(), [shape[1]], "{repeat:?} {fault:?}");
                assert_eq!(created.recurrence.unwrap().exceptions, deleted);
                let sent = fake.requests(Create);
                assert_eq!(sent.len(), 2);
                assert_eq!(sent[0], sent[1]);
            }
        }
    }

    /// A single appointment, nothing to write after its create.
    fn single() -> NewEvent {
        let mut event = series(vec![], true);
        event.recurrence = None;
        event
    }

    /// A server error that names a long wait may have made the event all the
    /// same: it is looked for at once.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_is_looked_for_whatever_wait_a_server_error_names() {
        let minute = Duration::from_secs(60);
        let fake = Fake::new(mondays(), vec![(Create, 0, Fault::HttpAfter(503, minute))]);
        let started = Instant::now();
        run(&fake, single()).await.unwrap_err();
        assert_eq!(fake.kinds(), [Create, Search, Search]);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// Nobody heard the end of the create, or Graph says it knows the
    /// transaction already: the event is looked for, and its create counts.
    /// Nobody is invited twice.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_whose_end_is_unknown_is_looked_for() {
        for fault in [Fault::LostAfter, Fault::Garbled, Fault::DoneBut(502)] {
            for event in [single(), series(vec![], true)] {
                let fake = Fake::new(mondays(), vec![(Create, 0, fault.clone())]);
                let created = run(&fake, event).await.unwrap();
                assert_eq!(
                    fake.kinds(),
                    [Create, Search, Search, GetSeries],
                    "{fault:?}"
                );
                assert_eq!(created.id, "series0", "{fault:?}");
                assert_eq!(created.attendees, ["Lea <lea@example.com>"], "{fault:?}");
                assert_eq!(fake.mails(), ["invitation"], "{fault:?}");
            }
        }
    }

    /// The same creation sent again: the event the first try made is the one.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_sent_again_finds_what_the_first_try_made() {
        for repeat in [Repeat::Same, Repeat::Named, Repeat::Unnamed] {
            let fake = Fake::new(mondays(), vec![]).with(|s| s.repeat = repeat);
            let first = run(&fake, single()).await.unwrap();
            let second = run(&fake, single()).await.unwrap();
            assert_eq!(first.id, second.id, "{repeat:?}");
            assert_eq!(fake.standing().len(), 1, "{repeat:?}");
            assert_eq!(fake.mails(), ["invitation"], "{repeat:?}");
        }
        // Known, but not to be found: it may stand, which is no refusal.
        let fake = Fake::new(mondays(), vec![]).with(|s| s.repeat = Repeat::Unnamed);
        run(&fake, single()).await.unwrap();
        fake.state.lock().unwrap().series[0].deleted = true;
        let err = run(&fake, single()).await.unwrap_err();
        assert!(!crate::core_error(err).never_landed());
    }

    /// Not found: what went wrong with the create is told, once.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_not_found_is_what_went_wrong() {
        let fake = Fake::new(mondays(), vec![(Create, 0, Fault::LostBefore)]);
        let err = run(&fake, single()).await.unwrap_err();
        assert!(matches!(&err, GraphError::Network(_)), "{err:?}");
        assert_eq!(fake.requests(Create).len(), 1);
        let fake = Fake::new(mondays(), vec![(Create, 0, Fault::Http(502))]);
        let err = run(&fake, single()).await.unwrap_err();
        assert!(
            matches!(&err, GraphError::Http { status: 502, .. }),
            "{err:?}"
        );
    }

    /// Turned down or never sent, nothing is looked for, and a busy Graph is
    /// told at once.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_that_made_nothing_asks_nothing() {
        for fault in [
            Fault::Http(400),
            Fault::Http(404),
            Fault::Busy(Some(Duration::from_millis(1))),
            Fault::Unreached,
            Fault::RefreshRefused,
        ] {
            let fake = Fake::new(mondays(), vec![(Create, 0, fault.clone())]);
            assert!(run(&fake, single()).await.is_err(), "{fault:?}");
            assert_eq!(fake.kinds(), [Create], "{fault:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_lost_and_not_found_may_stand() {
        let shape = mondays();
        let faults = vec![
            (Create, 0, Fault::LostBefore),
            (Create, 1, Fault::LostBefore),
        ];
        let fake = Fake::new(shape.clone(), faults);
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
        assert_eq!(told, (false, "create-answer-lost".into(), false));
        assert_eq!(fake.kinds(), [Create, Create, Search, Search]);
    }

    /// Refused after a request that may have made it, a create says nothing
    /// about what stands.
    #[tokio::test(start_paused = true)]
    async fn a_create_refused_only_the_second_time_is_looked_for() {
        for second in [Fault::Http(400), Fault::Unreached, Fault::RefreshRefused] {
            let shape = mondays();
            let faults = vec![(Create, 0, Fault::LostAfter), (Create, 1, second.clone())];
            let fake = Fake::new(shape.clone(), faults);
            run(&fake, series(vec![slot_at(&shape, 1)], false))
                .await
                .unwrap_or_else(|err| panic!("{second:?}: {err:?}"));
            assert_eq!(fake.deleted_slots(), [shape[1]]);
            let faults = vec![(Create, 0, Fault::LostBefore), (Create, 1, second)];
            let fake = Fake::new(shape.clone(), faults);
            let (undone, ..) = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], false)).await);
            assert!(!undone);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_wait_named_after_a_lost_create_is_not_read_through() {
        for second in [
            Fault::Busy(Some(Duration::from_secs(60))),
            Fault::TokenBusy(Duration::from_secs(60)),
        ] {
            let shape = mondays();
            let faults = vec![(Create, 0, Fault::LostAfter), (Create, 1, second)];
            let fake = Fake::new(shape.clone(), faults);
            let err = run(&fake, series(vec![slot_at(&shape, 1)], false))
                .await
                .unwrap_err();
            assert_eq!(fake.kinds(), [Create, Create]);
            let core = crate::core_error(err);
            assert!(!core.never_landed());
            assert!(core.provider_wait() > Some(Duration::from_secs(50)));
        }
    }

    /// A server error's wait is waited out before the series is looked for,
    /// too, and a longer one is no reason not to look at all.
    #[tokio::test(start_paused = true)]
    async fn a_server_error_with_a_wait_is_followed_by_a_look() {
        let short = Duration::from_millis(30);
        let minute = Duration::from_secs(60);
        for (faults, waited) in [
            (
                vec![
                    (Create, 0, Fault::LostAfter),
                    (Create, 1, Fault::HttpAfter(503, short)),
                ],
                short,
            ),
            (
                vec![
                    (Create, 0, Fault::DoneBut(503)),
                    (Create, 1, Fault::HttpAfter(503, minute)),
                ],
                Duration::ZERO,
            ),
        ] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), faults.clone());
            run(&fake, series(vec![slot_at(&shape, 1)], false))
                .await
                .unwrap_or_else(|err| panic!("{faults:?}: {err:?}"));
            assert_eq!(fake.deleted_slots(), [shape[1]]);
            let looked = fake.sent_at(Search)[0] - fake.sent_at(Create)[1];
            assert!(looked >= waited, "{faults:?}: {looked:?}");
        }
        // The first create, too, is not sent again after a minute behind the
        // wait dialog.
        let shape = mondays();
        let long = vec![(Create, 0, Fault::HttpAfter(503, minute))];
        let fake = Fake::new(shape.clone(), long);
        let started = Instant::now();
        let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], false)).await);
        assert_eq!(told, (false, "create-answer-lost".into(), false));
        assert_eq!(fake.kinds(), [Create, Search, Search]);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_turned_down_is_that_error_and_nothing_stands() {
        for (fault, status) in [
            (Fault::Http(400), 400),
            (Fault::Http(403), 403),
            (Fault::Http(404), 404),
            (Fault::RefreshRefused, 401),
        ] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![(Create, 0, fault)]);
            let err = run(&fake, series(vec![slot_at(&shape, 1)], true))
                .await
                .unwrap_err();
            assert!(
                matches!(&err, GraphError::Http { status: s, .. } if *s == status),
                "{err:?}"
            );
            assert_eq!(fake.kinds(), [Create]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_rule_graph_cannot_store_is_refused_before_anything_is_sent() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![]);
        let mut event = series(vec![slot_at(&shape, 1)], true);
        event.recurrence.as_mut().unwrap().rrule = "FREQ=MONTHLY;BYDAY=5MO".into();
        let err = run(&fake, event).await.unwrap_err();
        assert!(
            matches!(
                err,
                GraphError::Refused {
                    refusal: cal_core::WriteRefusal::RuleNotStorable,
                    ..
                }
            ),
            "{err:?}"
        );
        assert!(fake.kinds().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_asked_to_slow_down_is_sent_again_a_few_times() {
        let shape = mondays();
        let busy = |n| (Create, n, Fault::Busy(None));
        let fake = Fake::new(shape.clone(), vec![busy(0), busy(1)]);
        run(&fake, series(vec![slot_at(&shape, 1)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(Create).len(), 3);
        let fake = Fake::new(shape.clone(), vec![busy(0), busy(1), busy(2)]);
        let err = run(&fake, series(vec![slot_at(&shape, 1)], false))
            .await
            .unwrap_err();
        assert!(matches!(err, GraphError::Busy { .. }), "{err:?}");
        assert!(fake.standing().is_empty());
    }

    // ── busy ────────────────────────────────────────────────────────────

    /// 503 with a wait is a busy Graph for a read, and leaves a write open
    /// (decision 270).
    #[tokio::test(start_paused = true)]
    async fn a_busy_graph_names_its_wait_for_the_account() {
        let minute = Duration::from_secs(60);
        for (kind, fault, names) in [
            (List, Fault::Busy(Some(minute)), true),
            (List, Fault::HttpAfter(503, minute), true),
            (DeleteOne, Fault::Busy(Some(minute)), true),
            (DeleteOne, Fault::HttpAfter(503, minute), false),
        ] {
            let shape = mondays();
            // Every request of the kind, so the 503 to a delete stands.
            let faults = (0..9).map(|n| (kind, n, fault.clone())).collect();
            let fake = Fake::new(shape.clone(), faults);
            let err = run(&fake, series(vec![slot_at(&shape, 1)], false))
                .await
                .unwrap_err();
            let core = crate::core_error(err);
            assert_eq!(
                core.refusal(),
                Some(cal_core::WriteRefusal::DeletionsNotKept),
                "{kind:?} {fault:?}"
            );
            assert_eq!(core.provider_wait().is_some(), names, "{kind:?} {fault:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_short_wait_is_waited_out() {
        let shape = mondays();
        let wait = Duration::from_millis(50);
        for kind in [List, DeleteOne, Invite] {
            let fake = Fake::new(shape.clone(), vec![(kind, 0, Fault::Busy(Some(wait)))]);
            run(&fake, series(vec![slot_at(&shape, 1)], true))
                .await
                .unwrap();
            let sent = fake.sent_at(kind);
            assert!(sent[1] - sent[0] >= wait, "{kind:?}");
        }
    }

    // ── what stands ─────────────────────────────────────────────────────

    #[tokio::test(start_paused = true)]
    async fn the_take_back_decides_what_stands() {
        for (faults, undone) in [
            (vec![], true),
            (vec![Fault::DoneBut(502)], true),
            (vec![Fault::LostAfter], true),
            (vec![Fault::LostBefore], true),
            (vec![Fault::DoneBut(400)], true),
            (vec![Fault::Http(403)], false),
            (vec![Fault::Http(502); 3], false),
            (vec![Fault::TokenBusy(Duration::from_millis(30))], true),
        ] {
            let shape = mondays();
            let label = format!("{faults:?}");
            let mut all = vec![(DeleteOne, 0, Fault::Http(403))];
            let each = faults.into_iter().enumerate();
            all.extend(each.map(|(n, fault)| (DeleteSeries, n, fault)));
            let fake = Fake::new(shape.clone(), all);
            let told = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], true)).await);
            assert_eq!(told.0, undone, "{label}");
            assert_eq!(fake.standing().is_empty(), undone, "{label}");
        }
    }

    /// Whatever goes wrong with one request or two, what the outcome says is
    /// what Graph holds, and there is never a second series.
    #[tokio::test(start_paused = true)]
    async fn every_fault_ends_in_what_stands() {
        let faults = [
            Fault::Busy(None),
            Fault::Busy(Some(Duration::from_secs(60))),
            Fault::Http(400),
            Fault::Http(403),
            Fault::Http(404),
            Fault::Http(500),
            Fault::DoneBut(404),
            Fault::DoneBut(502),
            Fault::LostAfter,
            Fault::LostBefore,
            Fault::Unreached,
            Fault::Pretend,
            Fault::Garbled,
            Fault::StaleList,
            Fault::EmptyList,
            Fault::Restores,
            Fault::RefreshRefused,
            Fault::HttpAfter(503, Duration::from_millis(30)),
            Fault::HttpAfter(503, Duration::from_secs(60)),
            Fault::TokenBusy(Duration::from_millis(30)),
            Fault::TokenBusy(Duration::from_secs(60)),
            Fault::Slow(Duration::from_secs(1)),
        ];
        let kinds = [
            Create,
            Search,
            List,
            DeleteOne,
            GetOne,
            Invite,
            GetSeries,
            DeleteSeries,
        ];
        let single: Vec<(Kind, usize, Fault)> = kinds
            .into_iter()
            .flat_map(|kind| (0..4).map(move |nth| (kind, nth)))
            .flat_map(|(kind, nth)| faults.iter().map(move |f| (kind, nth, f.clone())))
            // Done, and answered 404: only a delete can be.
            .filter(|(kind, _, fault)| {
                !matches!(fault, Fault::DoneBut(404)) || matches!(kind, DeleteOne | DeleteSeries)
            })
            .collect();
        // Each alone, and each after a create, a delete and an invitation
        // whose answer was lost; two creates lost, the series is looked for.
        let openings = [
            vec![],
            vec![(Create, 0, Fault::LostAfter)],
            vec![
                (Create, 0, Fault::LostAfter),
                (Create, 1, Fault::LostBefore),
            ],
            vec![(DeleteOne, 0, Fault::LostAfter)],
            vec![(Invite, 0, Fault::LostAfter)],
        ];
        let mut runs = Vec::new();
        for opening in &openings {
            for fault in &single {
                let spoken_for = |(k, n, _): &(Kind, usize, Fault)| (*k, *n) == (fault.0, fault.1);
                if !opening.iter().any(spoken_for) {
                    runs.push([opening.as_slice(), std::slice::from_ref(fault)].concat());
                }
            }
        }
        // Most of a run is waiting: many at a time.
        let mut going = tokio::task::JoinSet::new();
        for faults in runs {
            if going.len() == 256 {
                going.join_next().await.unwrap().unwrap();
            }
            going.spawn(ends_in_what_stands(faults));
        }
        while let Some(ended) = going.join_next().await {
            ended.unwrap();
        }
    }

    async fn ends_in_what_stands(faults: Vec<(Kind, usize, Fault)>) {
        let label = format!("{faults:?}");
        let shape = mondays();
        let fake = Fake::new(shape.clone(), faults);
        let wanted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
        let result = run(&fake, series(wanted, true)).await;
        let standing = fake.standing();
        assert!(standing.len() <= 1, "{label}: a second series");
        match result {
            Ok(_) => {
                assert_eq!(fake.deleted_slots(), [shape[1], shape[3]], "{label}");
                assert_eq!(fake.mails(), ["invitation"], "{label}");
            }
            Err(GraphError::NotKept {
                undone, invited, ..
            }) => {
                assert!(!undone || standing.is_empty(), "{label}");
                assert!(invited || fake.mails().is_empty(), "{label}");
            }
            Err(err) => assert!(standing.is_empty(), "{label}: {err:?}"),
        }
    }

    // ── a creation sent again until it is through ───────────────────────

    /// A step Graph does not get to leaves the series as far as it got, with
    /// nobody told; the next try makes what is missing and invites once.
    #[tokio::test(start_paused = true)]
    async fn a_busy_step_leaves_the_series_and_the_next_try_ends_it() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1), slot_at(&shape, 3)], true);
        let long = Some(Duration::from_secs(600));
        let fake = Fake::new(shape.clone(), vec![(DeleteOne, 1, Fault::Busy(long))]);
        let why = unfinished(run(&fake, sent_again(event())).await);
        assert!(why.wait_busy().is_some(), "{why:?}");
        let wait = why.provider_wait().expect("a wait");
        assert!(wait > Duration::from_secs(590), "{wait:?}");
        assert_eq!(fake.deleted_slots(), [shape[1]]);
        assert!(fake.mails().is_empty());

        let fake = fake.later(vec![]);
        let created = run(&fake, resumed(event())).await.unwrap();
        assert_eq!(created.id, "series0");
        let exceptions = created.recurrence.unwrap().exceptions;
        assert_eq!(exceptions, [slot_at(&shape, 1), slot_at(&shape, 3)]);
        assert_eq!(fake.deleted_slots(), [shape[1], shape[3]]);
        assert_eq!(fake.requests(DeleteOne).len(), 1);
        assert!(fake.requests(Create).is_empty());
        assert_eq!(fake.mails(), ["invitation"]);
    }

    /// Nobody sends a creation without a key again: its series is taken back.
    /// So is one Graph turns down for good.
    #[tokio::test(start_paused = true)]
    async fn a_series_nobody_ends_is_taken_back() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1)], true);
        let long = Fault::Busy(Some(Duration::from_secs(600)));
        for (event, fault) in [(event(), long), (sent_again(event()), Fault::Http(403))] {
            let fake = Fake::new(shape.clone(), vec![(DeleteOne, 0, fault)]);
            let (undone, _, invited) = not_kept(run(&fake, event).await);
            assert!(undone && !invited);
            assert!(fake.standing().is_empty());
            assert!(fake.mails().is_empty());
        }
    }

    /// Whether an invitation nobody answered went out is read from the series
    /// by the next try: the guests stand in it, or they are invited now.
    #[tokio::test(start_paused = true)]
    async fn an_invitation_nobody_answered_goes_out_once() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1)], true);
        for (fault, sent_now) in [(Fault::LostAfter, 0), (Fault::LostBefore, 1)] {
            let label = format!("{fault:?}");
            let fake = Fake::new(shape.clone(), vec![(Invite, 0, fault)]);
            unfinished(run(&fake, sent_again(event())).await);
            assert_eq!(fake.standing().len(), 1, "{label}");
            let fake = fake.later(vec![]);
            run(&fake, resumed(event())).await.unwrap();
            assert_eq!(fake.requests(Invite).len(), sent_now, "{label}");
            assert_eq!(fake.mails(), ["invitation"], "{label}");
            assert_eq!(fake.deleted_slots(), [shape[1]], "{label}");
        }
    }

    /// Who was invited is read from the rows Graph shows, whatever address it
    /// shows them under: one written with an alias may stand there with the
    /// account's main address. The organizer's own row says nothing.
    #[test]
    fn whoever_stands_in_the_series_was_invited_but_for_its_organizer() {
        let row = |address: &str, response: &str| {
            serde_json::json!({
                "emailAddress": { "address": address },
                "status": { "response": response },
            })
        };
        let me = || row("me@example.com", "organizer");
        for (rows, expected) in [
            (vec![], false),
            (vec![me()], false),
            (vec![row("Me@Example.com", "none")], false),
            (vec![row("lea.main@example.com", "none")], true),
            (vec![me(), row("lea@example.com", "accepted")], true),
        ] {
            let time = serde_json::json!({
                "dateTime": "2026-11-02T09:00:00.0000000",
                "timeZone": "UTC",
            });
            let entry = serde_json::from_value(serde_json::json!({
                "id": "series0",
                "start": time,
                "end": time,
                "organizer": { "emailAddress": { "address": "me@example.com" } },
                "attendees": rows,
            }))
            .unwrap();
            assert_eq!(invited(&entry), expected, "{entry:?}");
        }
    }

    /// Once the invitation is out, a series somebody will send again is not
    /// taken back for what may pass: a last look that keeps showing the deleted
    /// occurrences may only lag behind. Where it is right and they came back
    /// with the invitation, the next try deletes them, which the guests hear
    /// of. Nobody is invited twice.
    #[tokio::test(start_paused = true)]
    async fn a_series_everyone_was_invited_to_is_brought_to_its_end() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1), slot_at(&shape, 3)], true);
        let clean = Fake::new(shape.clone(), vec![]);
        run(&clean, event()).await.unwrap();
        let last_look = clean.requests(List).len() - 1;
        let stale = (last_look..500).map(|nth| (List, nth, Fault::StaleList));
        let lags: (Vec<_>, &[&str]) = (stale.collect(), &[]);
        let restored = (vec![(Invite, 0, Fault::Restores)], &["cancellation"; 2][..]);
        for (faults, told) in [lags, restored] {
            let label = format!("{:?}", faults[0]);
            let fake = Fake::new(shape.clone(), faults);
            unfinished(run(&fake, sent_again(event())).await);
            assert!(fake.requests(DeleteSeries).is_empty(), "{label}");
            let fake = fake.later(vec![]);
            run(&fake, resumed(event())).await.expect(&label);
            assert_eq!(fake.mails(), [&["invitation"], told].concat(), "{label}");
            assert_eq!(fake.deleted_slots(), [shape[1], shape[3]], "{label}");
        }
    }

    /// Tries can lie weeks apart. A series whose deletions all lie in the
    /// past by then still has its guests to invite.
    #[tokio::test(start_paused = true)]
    async fn a_series_ended_late_still_invites_its_guests() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 0)], true);
        let fake = Fake::new(shape.clone(), vec![(Invite, 0, Fault::Unreached)]);
        unfinished(run(&fake, sent_again(event())).await);
        assert!(fake.mails().is_empty());
        let fake = fake.later(vec![]);
        let event = resumed(event());
        let adjustments = Adjustments::from_today(&event, at("2026-11-20T10:00:00Z"), &Utc);
        assert!(adjustments.is_empty());
        create(
            &fake,
            "cal@example.com",
            event,
            &adjustments,
            &Utc,
            budget(),
            pace(),
            TRANSACTION.to_string(),
        )
        .await
        .unwrap();
        assert_eq!(fake.mails(), ["invitation"]);
        assert_eq!(fake.deleted_slots(), [shape[0]]);
        assert!(fake.requests(Create).is_empty());
    }

    /// Deleted by somebody since, or not to be read: nothing is written, and
    /// which of the two is said.
    #[tokio::test(start_paused = true)]
    async fn a_series_gone_or_unread_since_is_not_written_into() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1)], true);
        let left = || async {
            let fake = Fake::new(shape.clone(), vec![(DeleteOne, 0, Fault::Unreached)]);
            unfinished(run(&fake, sent_again(event())).await);
            fake
        };
        let fake = left().await.later(vec![]).with(|state| {
            state.series[0].deleted = true;
        });
        let err = crate::core_error(run(&fake, resumed(event())).await.unwrap_err());
        assert_eq!(err.class(), ErrorClass::NotFound, "{err:?}");
        assert_eq!(fake.kinds(), [GetSeries]);

        let fake = left().await.later(vec![(GetSeries, 0, Fault::Unreached)]);
        let err = crate::core_error(run(&fake, resumed(event())).await.unwrap_err());
        assert_eq!(err.class(), ErrorClass::Unreached, "{err:?}");
        assert_eq!(fake.kinds(), [GetSeries]);
    }

    /// What Graph turns down for good in a series an earlier try made stays
    /// undone: nothing takes the series back, and the refusal is said.
    #[tokio::test(start_paused = true)]
    async fn a_step_turned_down_for_good_leaves_a_series_made_before() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1)], true);
        let fake = Fake::new(shape.clone(), vec![(DeleteOne, 0, Fault::Unreached)]);
        unfinished(run(&fake, sent_again(event())).await);
        let refused = |nth| (DeleteOne, nth, Fault::Http(400));
        let fake = fake.later((0..9).map(refused).collect());
        let why = given_up(run(&fake, resumed(event())).await);
        assert_eq!(why.refusal, Some(cal_core::WriteRefusal::ServerRefused));
        assert_eq!(fake.standing().len(), 1);
        assert!(fake.requests(DeleteSeries).is_empty());
        assert!(fake.mails().is_empty());
    }

    /// The same creation sent once more meets the series the first try made,
    /// however Graph says so: its own, with what was done to it so far.
    #[tokio::test(start_paused = true)]
    async fn a_creation_sent_twice_goes_on_where_the_first_try_stopped() {
        for repeat in [Repeat::Named, Repeat::Unnamed, Repeat::Same] {
            let shape = mondays();
            let wanted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
            let event = || sent_again(series(wanted.clone(), true));
            let fake = Fake::new(shape.clone(), vec![(DeleteOne, 1, Fault::Unreached)]);
            unfinished(run(&fake, event()).await);
            let fake = fake.later(vec![]).with(|state| state.repeat = repeat);
            let created = run(&fake, event()).await.unwrap();
            assert_eq!(created.recurrence.unwrap().exceptions, wanted, "{repeat:?}");
            assert_eq!(fake.standing().len(), 1, "{repeat:?}");
            assert_eq!(fake.deleted_slots(), [shape[1], shape[3]], "{repeat:?}");
            assert_eq!(fake.mails(), ["invitation"], "{repeat:?}");
        }
    }

    /// A server that fails twice at the same deletion may be well later.
    #[tokio::test(start_paused = true)]
    async fn a_deletion_the_server_fails_at_twice_is_left_for_the_next_try() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1)], true);
        let failing = (0..2).map(|nth| (DeleteOne, nth, Fault::Http(500)));
        let fake = Fake::new(shape.clone(), failing.collect());
        unfinished(run(&fake, sent_again(event())).await);
        assert_eq!(fake.requests(DeleteOne).len(), 2);
        let fake = fake.later(vec![]);
        run(&fake, resumed(event())).await.unwrap();
        assert_eq!(fake.deleted_slots(), [shape[1]]);
    }

    /// Whatever goes wrong with a request of either of two tries, a series
    /// left unfinished stands, and a try without a fault brings it to its
    /// end: made once, invited to once, never deleted.
    #[tokio::test(start_paused = true)]
    async fn every_fault_leaves_a_series_the_next_try_ends() {
        let faults = [
            Fault::Busy(None),
            Fault::Busy(Some(Duration::from_secs(60))),
            Fault::Http(403),
            Fault::Http(404),
            Fault::Http(500),
            Fault::DoneBut(502),
            Fault::LostAfter,
            Fault::LostBefore,
            Fault::Unreached,
            Fault::Pretend,
            Fault::Garbled,
            Fault::StaleList,
            Fault::EmptyList,
            Fault::RefreshRefused,
            Fault::HttpAfter(503, Duration::from_secs(60)),
        ];
        let kinds = [Create, Search, List, DeleteOne, GetOne, Invite, GetSeries];
        let single: Vec<(Kind, usize, Fault)> = kinds
            .into_iter()
            .flat_map(|kind| (0..3).map(move |nth| (kind, nth)))
            .flat_map(|(kind, nth)| faults.iter().map(move |f| (kind, nth, f.clone())))
            .collect();
        // What the next try meets on top: one fault of each sort.
        let then = single.iter().filter(|(_, nth, fault)| {
            *nth < 2
                && matches!(
                    fault,
                    Fault::Busy(Some(_))
                        | Fault::Http(403)
                        | Fault::LostAfter
                        | Fault::LostBefore
                        | Fault::StaleList
                )
        });
        let then: Vec<_> = then.cloned().collect();
        let mut going = tokio::task::JoinSet::new();
        for first in &single {
            going.spawn(is_ended_in_the_end(first.clone(), then.clone()));
        }
        let (mut left, mut left_again) = (0, 0);
        while let Some(ended) = going.join_next().await {
            let (first, second) = ended.unwrap();
            left += first;
            left_again += second;
        }
        assert!(left > 20 && left_again > 250, "{left}, {left_again}");
    }

    /// One first try and every second one of `then` after it: whether the
    /// first left the series unfinished, and how many of the second did.
    async fn is_ended_in_the_end(
        first: (Kind, usize, Fault),
        then: Vec<(Kind, usize, Fault)>,
    ) -> (usize, usize) {
        let label = format!("{first:?}");
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1), slot_at(&shape, 3)], true);
        let may_pass = matches!(
            first.2,
            Fault::Busy(_)
                | Fault::Http(500)
                | Fault::DoneBut(_)
                | Fault::HttpAfter(..)
                | Fault::LostAfter
                | Fault::LostBefore
                | Fault::Unreached
                | Fault::Garbled
                | Fault::StaleList
                | Fault::RefreshRefused
        );
        let fake = Fake::new(shape.clone(), vec![first]);
        let answer = run(&fake, sent_again(event())).await;
        let taken_back = !fake.requests(DeleteSeries).is_empty();
        assert!(!(taken_back && may_pass), "{label}: {answer:?}");
        match answer {
            // Left as it got, not one whose take-back failed.
            Err(GraphError::NotKept { undone: false, .. })
                if fake.requests(DeleteSeries).is_empty() => {}
            _ => return (0, 0),
        }
        if fake.standing().is_empty() {
            return (0, 0); // The create itself went astray.
        }
        let mut left_again = 0;
        for second in then {
            let label = format!("{label}, then {second:?}");
            let mut fake = fake.later(vec![second]);
            if run(&fake, resumed(event())).await.is_err() {
                assert!(fake.requests(DeleteSeries).is_empty(), "{label}");
                left_again += 1;
                fake = fake.later(vec![]);
                run(&fake, resumed(event())).await.expect(&label);
            }
            assert!(fake.requests(Create).is_empty(), "{label}");
            assert!(fake.requests(DeleteSeries).is_empty(), "{label}");
            assert_eq!(fake.deleted_slots(), [shape[1], shape[3]], "{label}");
            assert_eq!(fake.mails(), ["invitation"], "{label}");
        }
        (1, left_again)
    }
}
