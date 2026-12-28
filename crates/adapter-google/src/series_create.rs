//! A new event in Google's words, sent under an id Aperio knows before the
//! answer comes (268, stage 7-4): so one whose answer was lost is read back
//! instead of reported as failed, and the same creation sent again makes no
//! second event. And a new series that keeps its deleted and its changed
//! occurrences (decisions 202-213, 263-269).
//!
//! Google takes deletion lines with a new series, but whether it heeds them
//! was never measured (137); its own deletions are cancelled occurrences. A
//! changed occurrence it takes only once the series stands. So the adapter
//! creates the series without a deletion line, under an id of its own (268),
//! and the shared steps ([`series_steps::Run`]) cancel each deleted
//! occurrence, write each changed one, check the result and take the series
//! back where one fails. This module makes the create, spells the steps'
//! requests and reads Google's answers. The invitees hear of each step as the
//! notify switch says (204, 267): the invitation with the series, a
//! cancellation or a change with each occurrence. So the check after the
//! writes is the last look at an invited series: where
//! it brings no answer, the series stays and the event says why
//! ([`cal_core::Event::last_look_error`]).

use std::future::Future;

use cal_core::{Event, NewEvent, SettleBudget};
use chrono::{DateTime, TimeZone, Utc};
use reqwest::Method;
use series_steps::{
    Adjustments, Cause, Failure, NoAnswer, NotKept, Occurrence, Pacing, Page, Provider, Request,
    Run, Slot, Stopped,
};

use crate::api::{error_reason, urlencoding, Answer, ApiState};
use crate::error::{GoogleError, GoogleResult};
use crate::mapping::{
    bare_series_body, changed_occurrence_body, map_event, written_attendees, EventEntry,
    EventListResponse,
};

/// How the adapter sends its requests. [`ApiState`] sends them to Google; the
/// tests send them to a series they script. Any status comes back as an
/// [`Answer`]; only a request that failed on its way is an error.
pub(crate) trait Calendar {
    fn send(
        &self,
        method: Method,
        path: String,
        body: Option<serde_json::Value>,
    ) -> impl Future<Output = GoogleResult<Answer>> + Send;
}

impl Calendar for ApiState {
    async fn send(
        &self,
        method: Method,
        path: String,
        body: Option<serde_json::Value>,
    ) -> GoogleResult<Answer> {
        self.send_raw(method, &path, body.as_ref()).await
    }
}

/// Create `event` under `id`. A series with deleted or changed occurrences as
/// Google can: bare, then each deletion from today on cancelled and each
/// changed occurrence written. See the module documentation. One an earlier try
/// left unfinished ([`NewEvent::resumes`]) is not created again: it is read,
/// and the steps make what is missing. `device`, `now`, `budget`, `pacing` and
/// `id` are seams for the tests;
/// [`crate::api::create_event`] passes the device's clock,
/// [`NewEvent::settle_budget`], [`Pacing::DOUBLING`] and the id of the
/// event's key.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create<C, D>(
    cal: &C,
    calendar_id: &str,
    event: NewEvent,
    device: &D,
    now: DateTime<Utc>,
    budget: SettleBudget,
    pacing: Pacing,
    id: String,
) -> GoogleResult<Event>
where
    C: Calendar + Sync,
    D: TimeZone + Sync,
{
    let adjustments = if event.settles_in_steps() {
        Adjustments::from_today(&event, now, device)
    } else {
        Adjustments::default()
    };
    let google = Google {
        cal,
        calendar_id,
        calendar: urlencoding(calendar_id),
        all_day: event.all_day,
        // Never where the user sends the invitations as a file.
        invite: event.send_invitations && written_attendees(&event) && !event.invites_by_file,
    };
    let mut run = Run::new(&google, &event, &adjustments, budget, pacing);
    if adjustments.is_empty() {
        let created = match &event.resumes {
            Some(id) => google.mapped(google.standing(id, &mut run).await?)?,
            None => google.create_plain(&event, id, &mut run, pacing).await?,
        };
        if adjustments.past() > 0 {
            // Every deletion lies in the past (263): the series is created as
            // every series is, invitations with it, and shows them again.
            tracing::info!(
                target: "adapter_google::write",
                past = adjustments.past(),
                "google series created; its deleted occurrences all lie in the past and show again"
            );
        }
        return Ok(created);
    }
    let entry = match &event.resumes {
        Some(id) => google.standing(id, &mut run).await?,
        None => google.create(&event, id, &mut run, pacing).await?,
    };
    let mut created = google.as_asked(entry, &mut run).await?;
    match run.complete().await {
        Ok(last_look_error) => {
            run.log_success();
            created.last_look_error = last_look_error;
            if let Some(recurrence) = created.recurrence.as_mut() {
                recurrence.exceptions = run.kept();
            }
            Ok(created)
        }
        Err(failure) => Err(run.stop(failure).await.into()),
    }
}

impl From<Stopped> for GoogleError {
    fn from(stopped: Stopped) -> Self {
        match stopped {
            Stopped::NotKept(told) => told.into(),
            Stopped::Unfinished(why) => GoogleError::Unfinished(why),
        }
    }
}

impl From<NotKept> for GoogleError {
    fn from(told: NotKept) -> Self {
        GoogleError::NotKept {
            undone: told.undone,
            why: told.why,
            invited: told.invited,
            wait: told.wait,
            answer: told.answer,
        }
    }
}

/// One Google calendar, as the steps write a series into it.
struct Google<'a, C> {
    cal: &'a C,
    calendar_id: &'a str,
    /// The calendar's id as a path segment.
    calendar: String,
    all_day: bool,
    /// Whether the invitees hear of each step.
    invite: bool,
}

impl<C: Calendar + Sync> Google<'_, C> {
    fn event_path(&self, id: &str) -> String {
        format!("/calendars/{}/events/{}", self.calendar, urlencoding(id))
    }

    fn create_path(&self) -> String {
        format!(
            "/calendars/{}/events?sendUpdates={}",
            self.calendar,
            send_updates(self.invite)
        )
    }

    /// Whether an answer to a write is this occurrence of this series, at this
    /// slot, where it names them.
    fn names(&self, entry: &EventEntry, series: &str, occurrence: &Occurrence) -> bool {
        let same_series = entry
            .recurring_event_id
            .as_deref()
            .is_none_or(|of| of == series);
        let same_slot = entry
            .original_start_time
            .as_ref()
            .and_then(|at| slot_of(at, self.all_day))
            .is_none_or(|slot| slot == occurrence.slot);
        entry.id == occurrence.id && same_series && same_slot
    }

    /// A new event with nothing left to write after it: one create. A busy
    /// Google is that error at once: sending it again is the caller's.
    async fn create_plain(
        &self,
        event: &NewEvent,
        id: String,
        run: &mut Run<'_, Self>,
        pacing: Pacing,
    ) -> GoogleResult<Event> {
        match self.make(event, &id, run, pacing, false).await {
            Ok(entry) => self.mapped(entry),
            Err(NotMade::Refused(err) | NotMade::Unsure(err)) => Err(err),
        }
    }

    fn mapped(&self, entry: EventEntry) -> GoogleResult<Event> {
        map_event(entry, self.calendar_id)?
            .ok_or_else(|| GoogleError::Protocol("create returned cancelled event".into()))
    }

    /// The series an earlier try left unfinished, as it stands. Where it
    /// cannot be read, nothing is written and that error says why; one
    /// somebody deleted since is not found.
    async fn standing(&self, id: &str, run: &mut Run<'_, Self>) -> GoogleResult<EventEntry> {
        let gone = || GoogleError::Http {
            status: 404,
            message: "the unfinished series was deleted meanwhile".into(),
        };
        run.note_request();
        let answer = self
            .cal
            .send(Method::GET, self.event_path(id), None)
            .await?;
        match answer.status {
            404 | 410 => return Err(gone()),
            _ if !answer.is_success() => return Err(answer_error(&answer)),
            _ => {}
        }
        let entry: EventEntry = serde_json::from_str(&answer.body)?;
        if is_cancelled(&entry) {
            return Err(gone());
        }
        // Its create invited whom there was to invite.
        run.found_again(self.invite);
        Ok(entry)
    }

    /// The create of a series whose steps follow, never cut short by the
    /// clock (226). Where nobody knows whether it was made, it may stand. A
    /// create asked to slow down made nothing and is sent again after a wait,
    /// a few times.
    async fn create(
        &self,
        event: &NewEvent,
        id: String,
        run: &mut Run<'_, Self>,
        pacing: Pacing,
    ) -> GoogleResult<EventEntry> {
        match self.make(event, &id, run, pacing, true).await {
            Ok(entry) => {
                if self.invite {
                    run.note_invited();
                }
                Ok(entry)
            }
            Err(NotMade::Refused(err)) => Err(err),
            Err(NotMade::Unsure(_)) => Err(run.create_lost().into()),
        }
    }

    /// The series the steps write into, where it is the one that was asked for.
    async fn as_asked(&self, entry: EventEntry, run: &mut Run<'_, Self>) -> GoogleResult<Event> {
        run.confirm(&entry.id);
        // The series as Google stored it carries its rule and no deletion: a
        // line of its own would be taken for what the steps are to make.
        let lines = entry.recurrence.clone().unwrap_or_default();
        let rules = lines.iter().filter(|l| l.starts_with("RRULE")).count();
        let others = lines
            .iter()
            .any(|l| l.starts_with("EXDATE") || l.starts_with("RDATE") || l.starts_with("EXRULE"));
        match map_event(entry, self.calendar_id) {
            Ok(Some(created)) if rules == 1 && !others => Ok(created),
            // Not the series that was asked for, or not readable: it stands,
            // so it ends like any whose step failed.
            _ => Err(run.stop(Failure::new("create", "control")).await.into()),
        }
    }

    /// Send the create under `id` (268), and again where Google was busy and
    /// `again` says so. Where its answer was lost, or Google holds an event
    /// under `id` already — an earlier try of the same creation made it —,
    /// the event is read back by its id.
    async fn make(
        &self,
        event: &NewEvent,
        id: &str,
        run: &mut Run<'_, Self>,
        pacing: Pacing,
        again: bool,
    ) -> Result<EventEntry, NotMade> {
        let lost = loop {
            let body = serde_json::to_value(bare_series_body(event, id))
                .map_err(|err| NotMade::Refused(err.into()))?;
            run.note_request();
            let answer = self
                .cal
                .send(Method::POST, self.create_path(), Some(body))
                .await;
            let answer = match answer {
                Ok(answer) => answer,
                // Sent, and its answer lost: it may have been made.
                Err(err @ GoogleError::Network(_)) => break err,
                // Never left, or the sign-in was refused: nothing was made.
                Err(err) => return Err(NotMade::Refused(err)),
            };
            if answer.is_success() {
                match serde_json::from_str::<EventEntry>(&answer.body) {
                    Ok(entry) if !is_cancelled(&entry) => {
                        if id != entry.id {
                            tracing::info!(
                                target: "adapter_google::write",
                                "google created the event under an id of its own"
                            );
                        }
                        return Ok(entry);
                    }
                    // An answer that says nothing readable: it may have been made.
                    Ok(_) => break GoogleError::Protocol("create returned cancelled event".into()),
                    Err(err) => break GoogleError::Protocol(format!("json: {err}")),
                }
            }
            if run.heard("create", &Method::POST, &answer)
                && again
                && run.wait_to_create_again(&answer).await
            {
                continue;
            }
            match answer.status {
                // Under this very id an earlier try made one: no refusal of
                // this event.
                409 => {
                    break GoogleError::Network(
                        "create: google knows the event's id already".into(),
                    );
                }
                // The server failed, maybe after making it.
                500.. => break answer_error(&answer),
                _ => return Err(NotMade::Refused(answer_error(&answer))),
            }
        };
        match self.read_back(id, run, pacing).await {
            Some(entry) => {
                // Which try made it, no answer said.
                run.found_again(self.invite);
                Ok(entry)
            }
            None => Err(NotMade::Unsure(lost)),
        }
    }

    /// The event a create nobody knows the end of may have made, read by the
    /// id Aperio gave it: there, it was made; not found, it may still stand.
    /// An answer asking to slow down is waited out before the second read
    /// while its wait is short; a longer one is not read through (§9.4.5a).
    async fn read_back(
        &self,
        id: &str,
        run: &mut Run<'_, Self>,
        pacing: Pacing,
    ) -> Option<EventEntry> {
        if self.invite {
            // The invitees may have heard of it: the create was sent.
            run.note_invited();
        }
        let path = self.event_path(id);
        let mut pause = pacing.first_wait;
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(pause).await;
            }
            run.note_request();
            let asked = match self.cal.send(Method::GET, path.clone(), None).await {
                Ok(answer) if answer.is_success() => {
                    match serde_json::from_str::<EventEntry>(&answer.body) {
                        Ok(entry) if !is_cancelled(&entry) => return Some(entry),
                        _ => continue,
                    }
                }
                Ok(answer) if run.heard("read-back", &Method::GET, &answer) => answer.retry_after,
                Ok(_) => continue,
                Err(err) => run.named_on_the_way(&no_answer(&err)),
            };
            if let Some(asked) = asked {
                if asked > pacing.max_wait {
                    break;
                }
                pause = asked;
            }
        }
        None
    }
}

/// How a create ended that brought no event.
enum NotMade {
    /// Google turned it down, or it never left: there is none.
    Refused(GoogleError),
    /// Nobody knows, and its id names none: it may stand. With what went
    /// wrong.
    Unsure(GoogleError),
}

impl<C: Calendar + Sync> Provider for Google<'_, C> {
    const NAME: &'static str = "google";
    /// The answer to a cancel is the cancelled occurrence.
    const PROVES_EACH_DELETION: bool = true;

    async fn send(&self, request: Request) -> Result<Answer, NoAnswer> {
        let Request { method, path, body } = request;
        let sent = self.cal.send(method, path, body).await;
        sent.map_err(|err| no_answer(&err))
    }

    /// What Google answered where it asked to slow down
    /// ([`crate::api::throttled`]): not a quota used up for a while, unless it
    /// names when that is filled again. Calendar's throttle reaches the
    /// calendars only (G7).
    fn busy(&self, _: &Method, answer: &Answer) -> Option<cal_core::Busy> {
        match throttled(answer) {
            Some(GoogleError::Busy { detail, reach, .. }) => Some(cal_core::Busy { detail, reach }),
            _ => None,
        }
    }

    /// Google's own reason where it names one.
    fn why(&self, answer: &Answer) -> String {
        match error_reason(&answer.body) {
            Some(reason) => format!("google-{reason}"),
            None => format!("http-{}", answer.status),
        }
    }

    fn list(
        &self,
        series: &str,
        (from, to): (DateTime<Utc>, DateTime<Utc>),
        page: Option<&str>,
    ) -> Request {
        let instant = |at: DateTime<Utc>| urlencoding(&at.format("%Y-%m-%dT%H:%M:%SZ").to_string());
        let mut path = format!(
            "{}/instances?showDeleted=true&timeMin={}&timeMax={}&maxResults=2500",
            self.event_path(series),
            instant(from),
            instant(to),
        );
        if let Some(token) = page {
            path.push_str(&format!("&pageToken={}", urlencoding(token)));
        }
        Request::bare(Method::GET, path)
    }

    fn list_any(&self, series: &str) -> Request {
        let series = self.event_path(series);
        Request::bare(
            Method::GET,
            format!("{series}/instances?showDeleted=true&maxResults=1"),
        )
    }

    fn page(&self, body: &str) -> Option<Page> {
        let listed: EventListResponse = serde_json::from_str(body).ok()?;
        Some(Page {
            occurrences: listed
                .items
                .into_iter()
                .filter_map(|entry| occurrence_of(entry, self.all_day))
                .collect(),
            next: listed.next_page_token,
        })
    }

    /// As Google itself deletes one: cancelled.
    fn delete_occurrence(&self, id: &str) -> Request {
        Request {
            method: Method::PATCH,
            path: format!(
                "{}?sendUpdates={}",
                self.event_path(id),
                send_updates(self.invite)
            ),
            body: Some(serde_json::json!({ "status": "cancelled" })),
        }
    }

    fn proves_deleted(&self, body: &str, series: &str, occurrence: &Occurrence) -> Option<bool> {
        let entry: EventEntry = serde_json::from_str(body).ok()?;
        Some(self.names(&entry, series, occurrence) && is_cancelled(&entry))
    }

    fn change_occurrence(&self, id: &str, row: &Event, series: &NewEvent) -> Option<Request> {
        Some(Request {
            method: Method::PATCH,
            path: format!(
                "{}?sendUpdates={}",
                self.event_path(id),
                send_updates(self.invite)
            ),
            body: Some(changed_occurrence_body(row, series).ok()?),
        })
    }

    fn proves_changed(&self, body: &str, series: &str, occurrence: &Occurrence) -> Option<bool> {
        let entry: EventEntry = serde_json::from_str(body).ok()?;
        Some(self.names(&entry, series, occurrence) && !is_cancelled(&entry))
    }

    fn read_occurrence(&self, id: &str) -> Request {
        Request::bare(Method::GET, self.event_path(id))
    }

    fn occurrence_gone(&self, answer: &Answer, occurrence: &Occurrence) -> Option<bool> {
        if !answer.is_success() {
            return None;
        }
        let entry: EventEntry = serde_json::from_str(&answer.body).ok()?;
        (entry.id == occurrence.id).then(|| is_cancelled(&entry))
    }

    fn delete_series(&self, series: &str, notify: bool) -> Request {
        let path = format!(
            "{}?sendUpdates={}",
            self.event_path(series),
            send_updates(notify)
        );
        Request::bare(Method::DELETE, path)
    }

    /// Google answers 404 only for an event it does not hold, and 410 for one
    /// deleted before: after a create it confirmed, either says the series is
    /// gone.
    fn series_deleted(&self, answer: &Answer) -> bool {
        answer.is_success() || matches!(answer.status, 404 | 410)
    }

    fn read_series(&self, series: &str) -> Request {
        Request::bare(Method::GET, self.event_path(series))
    }

    /// A deleted event still reads, as cancelled.
    fn series_gone(&self, answer: &Answer) -> Option<bool> {
        match answer.status {
            404 | 410 => Some(true),
            _ if answer.is_success() => Some(
                serde_json::from_str::<EventEntry>(&answer.body)
                    .is_ok_and(|entry| is_cancelled(&entry)),
            ),
            _ => None,
        }
    }
}

fn send_updates(notify: bool) -> &'static str {
    if notify {
        "all"
    } else {
        "none"
    }
}

fn is_cancelled(entry: &EventEntry) -> bool {
    entry.status.as_deref() == Some("cancelled")
}

/// An occurrence as Google listed it, by the slot it was made for.
fn occurrence_of(entry: EventEntry, all_day: bool) -> Option<Occurrence> {
    let slot = entry
        .original_start_time
        .as_ref()
        .and_then(|at| slot_of(at, all_day))
        .or_else(|| slot_of(&entry.start, all_day))?;
    Some(Occurrence {
        deleted: is_cancelled(&entry),
        id: entry.id,
        slot,
    })
}

fn slot_of(at: &crate::mapping::EventDateTime, all_day: bool) -> Option<Slot> {
    if all_day {
        at.date.map(Slot::Day)
    } else {
        at.date_time.map(Slot::At)
    }
}

/// A request that failed on its way, as the steps read it.
fn no_answer(err: &GoogleError) -> NoAnswer {
    let why = match err {
        GoogleError::Http { status, .. } => format!("http-{status}"),
        GoogleError::Network(_) | GoogleError::Unreached(_) | GoogleError::NotBuilt(_) => {
            cal_core::NO_CONNECTION.to_string()
        }
        GoogleError::Protocol(_) => "unreadable".to_string(),
        GoogleError::Config(_) => "config".to_string(),
        GoogleError::Busy { .. } => cal_core::PROVIDER_BUSY.to_string(),
        _ => "other".to_string(),
    };
    let cause = match err {
        GoogleError::Network(_) => Cause::Lost,
        GoogleError::Unreached(_) => Cause::Unreached,
        GoogleError::Busy {
            detail,
            retry_after,
            reach,
        } => Cause::Busy(
            cal_core::Busy {
                detail: *detail,
                reach: *reach,
            },
            *retry_after,
        ),
        GoogleError::Http { status: 401, .. } => Cause::SignedOut,
        _ => Cause::Failed,
    };
    NoAnswer { cause, why }
}

fn throttled(answer: &Answer) -> Option<GoogleError> {
    crate::api::throttled(
        answer.status,
        answer.retry_after,
        &answer.body,
        cal_core::BusyReach::Family,
    )
}

/// An answer that is no success, as the error a create gives back: its
/// status, and the start of what Google said.
fn answer_error(answer: &Answer) -> GoogleError {
    throttled(answer).unwrap_or_else(|| GoogleError::Http {
        status: answer.status,
        message: answer.body.chars().take(300).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::{Error, ErrorClass, EventRecurrence, WriteRefusal};
    use chrono::NaiveDate;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Duration;
    use tokio::time::Instant;

    /// What a request asked Google to do.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Kind {
        Insert,
        List,
        Cancel,
        /// Writes a changed occurrence.
        Change,
        GetSeries,
        GetOccurrence,
        Delete,
    }
    use Kind::*;

    /// What goes wrong with the `nth` request of a kind.
    #[derive(Debug, Clone)]
    enum Fault {
        /// 429, with what it asks to wait.
        Busy429(Option<Duration>),
        /// 403 with this reason.
        Busy403(&'static str),
        /// This status, nothing done.
        Http(u16),
        /// This status with a wait to retry after, nothing done: no
        /// throttling, so no wait Google named for the account.
        HttpAfter(u16, Duration),
        /// Done, and the answer lost.
        LostAfter,
        /// Not done, and the answer lost.
        LostBefore,
        /// Never left.
        Unreached,
        /// Never built: it never left either.
        NotBuilt,
        /// Answered after this long.
        Slow(Duration),
        /// A cancel answered as done, but nothing done.
        Pretend,
        /// Done, answered with something no reader takes.
        Garbled,
        /// A cancel that also cancels the occurrence at this index.
        Foreign(usize),
        /// A cancel answered as another series' occurrence.
        OtherSeries,
        /// A cancel answered as another slot's.
        OtherSlot,
        /// A cancel answered with the id and the status only.
        Bare,
        /// A change done, and answered with the occurrence cancelled.
        Cancelled,
        /// A create under an id Google holds an event by already.
        KnownId,
        /// The sign-in could not be renewed.
        RefreshRefused,
        /// The token endpoint busy while renewing the sign-in, with what it
        /// asks to wait.
        TokenBusy(Option<Duration>),
        /// A listing that shows the occurrences as before the last cancel.
        StaleList,
        /// A listing that answers with no occurrence at all.
        EmptyList,
    }

    #[derive(Debug, Clone)]
    struct Occ {
        id: String,
        slot: Slot,
        cancelled: bool,
        /// Where it stands once it was changed.
        moved: Option<DateTime<Utc>>,
    }

    #[derive(Debug, Clone)]
    struct Series {
        id: String,
        deleted: bool,
        lines: Vec<String>,
        /// What the create sent: the series as Google stores it.
        stored: serde_json::Value,
        occurrences: Vec<Occ>,
    }

    #[derive(Debug, Default)]
    struct State {
        series: Option<Series>,
        /// Every request, in order: its kind, its path and query, its body.
        log: Vec<(Kind, String, Option<serde_json::Value>)>,
        /// When each request went out, in order.
        sent: Vec<(Kind, Instant)>,
        faults: Vec<(Kind, usize, Fault)>,
        counts: HashMap<Kind, usize>,
        /// Listings leave cancelled occurrences out.
        hide_cancelled: bool,
        /// This many listings show the occurrences as before the last change.
        stale: usize,
        before_last: Option<Vec<Occ>>,
        /// Occurrences per page of a listing.
        page: usize,
        /// The create stores a deletion line of its own.
        extra_line: bool,
        /// The create stores its rule spelled another way.
        normalized: bool,
    }

    /// One Google calendar, holding the series a run creates: the occurrences
    /// its rule makes are `shape`.
    struct Fake {
        shape: Vec<Slot>,
        state: Mutex<State>,
    }

    impl Fake {
        fn new(shape: Vec<Slot>, faults: Vec<(Kind, usize, Fault)>) -> Self {
            Self {
                shape,
                state: Mutex::new(State {
                    faults,
                    page: 2500,
                    ..State::default()
                }),
            }
        }

        fn with(self, change: impl FnOnce(&mut State)) -> Self {
            change(&mut self.state.lock().unwrap());
            self
        }

        /// The same calendar as a later try finds it, with these faults.
        fn later(self, faults: Vec<(Kind, usize, Fault)>) -> Self {
            let series = self.state.into_inner().unwrap().series;
            Self::new(self.shape, faults).with(|state| state.series = series)
        }

        /// When each request of `kind` went out.
        fn sent_at(&self, kind: Kind) -> Vec<Instant> {
            let state = self.state.lock().unwrap();
            let sent = state.sent.iter().filter(|(k, _)| *k == kind);
            sent.map(|(_, at)| *at).collect()
        }

        fn requests(&self, kind: Kind) -> Vec<(String, Option<serde_json::Value>)> {
            self.state
                .lock()
                .unwrap()
                .log
                .iter()
                .filter(|(k, _, _)| *k == kind)
                .map(|(_, path, body)| (path.clone(), body.clone()))
                .collect()
        }

        fn kinds(&self) -> Vec<Kind> {
            self.state
                .lock()
                .unwrap()
                .log
                .iter()
                .map(|(k, _, _)| *k)
                .collect()
        }

        /// The series as Google holds it: standing, and its occurrences.
        fn standing(&self) -> Option<Series> {
            self.state
                .lock()
                .unwrap()
                .series
                .clone()
                .filter(|s| !s.deleted)
        }

        fn cancelled_slots(&self) -> Vec<Slot> {
            self.standing()
                .map(|s| {
                    s.occurrences
                        .iter()
                        .filter(|o| o.cancelled)
                        .map(|o| o.slot)
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    fn occurrence_id(series: &str, slot: Slot) -> String {
        match slot {
            Slot::At(at) => format!("{series}_{}", at.format("%Y%m%dT%H%M%SZ")),
            Slot::Day(day) => format!("{series}_{}", day.format("%Y%m%d")),
        }
    }

    fn slot_json(slot: Slot) -> serde_json::Value {
        match slot {
            Slot::At(at) => serde_json::json!({ "dateTime": at.to_rfc3339() }),
            Slot::Day(day) => serde_json::json!({ "date": day.to_string() }),
        }
    }

    fn instant(slot: Slot) -> DateTime<Utc> {
        match slot {
            Slot::At(at) => at,
            Slot::Day(day) => day.and_hms_opt(12, 0, 0).unwrap().and_utc(),
        }
    }

    fn query<'q>(path: &'q str, key: &str) -> Option<&'q str> {
        let (_, query) = path.split_once('?')?;
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix(&format!("{key}=")))
    }

    fn decoded(value: &str) -> String {
        let bytes = value.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                out.push(u8::from_str_radix(&value[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn answer(status: u16, body: serde_json::Value) -> GoogleResult<Answer> {
        Ok(Answer {
            status,
            retry_after: None,
            body: body.to_string(),
        })
    }

    fn refused(status: u16, reason: &str) -> GoogleResult<Answer> {
        answer(
            status,
            serde_json::json!({ "error": { "code": status, "errors": [{ "reason": reason }] } }),
        )
    }

    impl Fake {
        fn kind_of(&self, method: &Method, path: &str, body: Option<&serde_json::Value>) -> Kind {
            let bare = path.split('?').next().unwrap();
            let segments: Vec<&str> = bare.split('/').collect();
            // ["", "calendars", cal, "events", id?, "instances"?]
            match (method.clone(), segments.len()) {
                (Method::POST, 4) => Insert,
                (Method::GET, 6) => List,
                (Method::GET, 5) => {
                    let id = decoded(segments[4]);
                    let series = self
                        .state
                        .lock()
                        .unwrap()
                        .series
                        .as_ref()
                        .map(|s| s.id.clone());
                    if series.as_deref() == Some(id.as_str()) {
                        GetSeries
                    } else {
                        GetOccurrence
                    }
                }
                (Method::PATCH, 5) if body.unwrap()["status"] == "cancelled" => Cancel,
                (Method::PATCH, 5) => Change,
                (Method::DELETE, 5) => Delete,
                other => panic!("unexpected request {other:?} {path}"),
            }
        }

        /// Do what the request asks, and answer as Google does.
        fn handle(
            &self,
            kind: Kind,
            path: &str,
            body: Option<&serde_json::Value>,
        ) -> GoogleResult<Answer> {
            let mut state = self.state.lock().unwrap();
            match kind {
                Insert => {
                    let body = body.unwrap();
                    let id = body["id"].as_str().unwrap().to_string();
                    // An id once used stays used, by a deleted event as well.
                    if state.series.as_ref().is_some_and(|s| s.id == id) {
                        return refused(409, "duplicate");
                    }
                    let mut lines: Vec<String> = body["recurrence"]
                        .as_array()
                        .map(|a| a.iter().map(|l| l.as_str().unwrap().to_string()).collect())
                        .unwrap_or_default();
                    if state.normalized {
                        lines = lines.into_iter().map(|l| format!("{l};WKST=SU")).collect();
                    }
                    if state.extra_line {
                        lines.push("EXDATE:20261109T090000Z".into());
                    }
                    let occurrences = self
                        .shape
                        .iter()
                        .map(|&slot| Occ {
                            id: occurrence_id(&id, slot),
                            slot,
                            cancelled: false,
                            moved: None,
                        })
                        .collect();
                    let stored = serde_json::json!({
                        "id": id,
                        "status": "confirmed",
                        "summary": body["summary"],
                        "start": body["start"],
                        "end": body["end"],
                        "recurrence": lines,
                    });
                    state.series = Some(Series {
                        id: id.clone(),
                        deleted: false,
                        lines: lines.clone(),
                        stored: stored.clone(),
                        occurrences,
                    });
                    answer(200, stored)
                }
                List => {
                    let Some(series) = state.series.clone() else {
                        return refused(404, "notFound");
                    };
                    let mut occurrences = series.occurrences.clone();
                    if state.stale > 0 {
                        state.stale -= 1;
                        if let Some(before) = state.before_last.clone() {
                            occurrences = before;
                        }
                    }
                    let from = query(path, "timeMin")
                        .map(|v| decoded(v).parse::<DateTime<Utc>>().unwrap());
                    let to = query(path, "timeMax")
                        .map(|v| decoded(v).parse::<DateTime<Utc>>().unwrap());
                    let limit: usize = query(path, "maxResults").unwrap().parse().unwrap();
                    let listed: Vec<&Occ> = occurrences
                        .iter()
                        .filter(|o| !(state.hide_cancelled && o.cancelled))
                        .map(|o| (o.moved.unwrap_or(instant(o.slot)), o))
                        .filter(|(start, _)| from.is_none_or(|from| *start >= from))
                        .filter(|(start, _)| to.is_none_or(|to| *start < to))
                        .map(|(_, o)| o)
                        .collect();
                    let offset: usize = query(path, "pageToken")
                        .map(|t| decoded(t).parse().unwrap())
                        .unwrap_or(0);
                    let size = limit.min(state.page);
                    let items: Vec<serde_json::Value> = listed
                        .iter()
                        .skip(offset)
                        .take(size)
                        .map(|o| {
                            serde_json::json!({
                                "id": o.id,
                                "status": if o.cancelled { "cancelled" } else { "confirmed" },
                                "recurringEventId": series.id,
                                "originalStartTime": slot_json(o.slot),
                                "start": slot_json(o.slot),
                            })
                        })
                        .collect();
                    let mut page = serde_json::json!({ "items": items });
                    if offset + size < listed.len() {
                        page["nextPageToken"] = serde_json::json!((offset + size).to_string());
                    }
                    answer(200, page)
                }
                GetSeries => {
                    let series = state.series.as_ref().unwrap();
                    let mut stored = series.stored.clone();
                    stored["recurrence"] = serde_json::json!(series.lines);
                    stored["status"] = serde_json::json!(if series.deleted {
                        "cancelled"
                    } else {
                        "confirmed"
                    });
                    answer(200, stored)
                }
                GetOccurrence => {
                    let id = decoded(path.split('?').next().unwrap().rsplit('/').next().unwrap());
                    let found = state
                        .series
                        .as_ref()
                        .and_then(|s| s.occurrences.iter().find(|o| o.id == id).cloned());
                    match found {
                        Some(o) => answer(
                            200,
                            serde_json::json!({
                                "id": o.id,
                                "status": if o.cancelled { "cancelled" } else { "confirmed" },
                            }),
                        ),
                        None => refused(404, "notFound"),
                    }
                }
                Cancel => {
                    let id = decoded(path.split('?').next().unwrap().rsplit('/').next().unwrap());
                    let before = state.series.as_ref().map(|s| s.occurrences.clone());
                    let Some(series) = state.series.as_mut() else {
                        return refused(404, "notFound");
                    };
                    let Some(occurrence) = series.occurrences.iter_mut().find(|o| o.id == id)
                    else {
                        return refused(404, "notFound");
                    };
                    occurrence.cancelled = true;
                    let (slot, series_id) = (occurrence.slot, series.id.clone());
                    state.before_last = before;
                    answer(
                        200,
                        serde_json::json!({
                            "id": id,
                            "status": "cancelled",
                            "recurringEventId": series_id,
                            "originalStartTime": slot_json(slot),
                        }),
                    )
                }
                Change => {
                    let id = decoded(path.split('?').next().unwrap().rsplit('/').next().unwrap());
                    let found = state.series.as_mut().and_then(|s| {
                        let series = s.id.clone();
                        let occurrence = s.occurrences.iter_mut().find(|o| o.id == id)?;
                        Some((series, occurrence))
                    });
                    let Some((series, occurrence)) = found else {
                        return refused(404, "notFound");
                    };
                    let start = body.unwrap()["start"]["dateTime"].as_str().map(at);
                    occurrence.moved = start;
                    answer(
                        200,
                        serde_json::json!({
                            "id": id,
                            "status": "confirmed",
                            "recurringEventId": series,
                            "originalStartTime": slot_json(occurrence.slot),
                        }),
                    )
                }
                Delete => match state.series.as_mut() {
                    Some(series) if !series.deleted => {
                        series.deleted = true;
                        Ok(Answer {
                            status: 204,
                            retry_after: None,
                            body: String::new(),
                        })
                    }
                    Some(_) => refused(410, "deleted"),
                    None => refused(404, "notFound"),
                },
            }
        }
    }

    impl Calendar for Fake {
        async fn send(
            &self,
            method: Method,
            path: String,
            body: Option<serde_json::Value>,
        ) -> GoogleResult<Answer> {
            let kind = self.kind_of(&method, &path, body.as_ref());
            let fault = {
                let mut state = self.state.lock().unwrap();
                state.log.push((kind, path.clone(), body.clone()));
                state.sent.push((kind, Instant::now()));
                let nth = *state.counts.get(&kind).unwrap_or(&0);
                state.counts.insert(kind, nth + 1);
                state
                    .faults
                    .iter()
                    .find(|(k, n, _)| *k == kind && *n == nth)
                    .map(|(_, _, fault)| fault.clone())
            };
            match fault {
                None => self.handle(kind, &path, body.as_ref()),
                Some(Fault::Busy429(after)) => Ok(Answer {
                    status: 429,
                    retry_after: after,
                    body: r#"{"error":{"code":429,"errors":[{"reason":"rateLimitExceeded"}]}}"#
                        .into(),
                }),
                Some(Fault::Busy403(reason)) => refused(403, reason),
                Some(Fault::TokenBusy(after)) => Err(GoogleError::Busy {
                    detail: cal_core::BusyDetail::TooManyRequests,
                    retry_after: after,
                    reach: cal_core::BusyReach::Account,
                }),
                Some(Fault::Http(status)) => {
                    answer(status, serde_json::json!({ "error": { "code": status } }))
                }
                Some(Fault::HttpAfter(status, after)) => {
                    answer(status, serde_json::json!({ "error": { "code": status } })).map(
                        |mut answer| {
                            answer.retry_after = Some(after);
                            answer
                        },
                    )
                }
                Some(Fault::LostAfter) => {
                    let _ = self.handle(kind, &path, body.as_ref());
                    Err(GoogleError::Network("connection reset".into()))
                }
                Some(Fault::LostBefore) => Err(GoogleError::Network("connection reset".into())),
                Some(Fault::Unreached) => Err(GoogleError::Unreached("refused".into())),
                Some(Fault::NotBuilt) => Err(GoogleError::NotBuilt("relative URL".into())),
                Some(Fault::Slow(delay)) => {
                    tokio::time::sleep(delay).await;
                    self.handle(kind, &path, body.as_ref())
                }
                // The faults of a cancel or a change; any other request goes
                // as asked.
                Some(
                    Fault::Pretend
                    | Fault::OtherSeries
                    | Fault::OtherSlot
                    | Fault::Bare
                    | Fault::Cancelled,
                ) if !matches!(kind, Cancel | Change) => self.handle(kind, &path, body.as_ref()),
                Some(Fault::Pretend) => {
                    let id = decoded(path.split('?').next().unwrap().rsplit('/').next().unwrap());
                    answer(200, serde_json::json!({ "id": id, "status": "cancelled" }))
                }
                Some(Fault::StaleList) => {
                    self.state.lock().unwrap().stale = 1;
                    self.handle(kind, &path, body.as_ref())
                }
                Some(Fault::EmptyList) => answer(200, serde_json::json!({ "items": [] })),
                Some(Fault::Garbled) => {
                    let _ = self.handle(kind, &path, body.as_ref());
                    answer(200, serde_json::json!("<<garbled")).map(|mut a| {
                        a.body = "<<garbled".into();
                        a
                    })
                }
                // Someone else cancels an occurrence, before this request is
                // answered (after it, for the create that makes the series).
                Some(Fault::Foreign(index)) => {
                    let foreign = |fake: &Fake| {
                        if let Some(series) = fake.state.lock().unwrap().series.as_mut() {
                            series.occurrences[index].cancelled = true;
                        }
                    };
                    if kind == Insert {
                        let done = self.handle(kind, &path, body.as_ref());
                        foreign(self);
                        done
                    } else {
                        foreign(self);
                        self.handle(kind, &path, body.as_ref())
                    }
                }
                Some(Fault::OtherSeries | Fault::OtherSlot | Fault::Bare | Fault::Cancelled) => {
                    let done = self.handle(kind, &path, body.as_ref())?;
                    let mut value: serde_json::Value = serde_json::from_str(&done.body).unwrap();
                    match fault {
                        Some(Fault::OtherSeries) => {
                            value["recurringEventId"] = "someoneelse".into()
                        }
                        Some(Fault::OtherSlot) => {
                            value["originalStartTime"] =
                                serde_json::json!({ "dateTime": "2030-01-01T00:00:00Z" })
                        }
                        Some(Fault::Cancelled) => value["status"] = "cancelled".into(),
                        _ => {
                            let id = value["id"].clone();
                            value = serde_json::json!({ "id": id, "status": "cancelled" });
                        }
                    }
                    answer(done.status, value)
                }
                Some(Fault::KnownId) => {
                    let _ = self.handle(kind, &path, body.as_ref());
                    refused(409, "duplicate")
                }
                Some(Fault::RefreshRefused) => Err(GoogleError::Http {
                    status: 401,
                    message: "token refresh refused (HTTP 400): invalid_grant".into(),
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
        match slots[index] {
            Slot::At(at) => at,
            Slot::Day(_) => unreachable!(),
        }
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
            attendees: if notify {
                vec!["Lea <lea@example.com>".into()]
            } else {
                vec![]
            },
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

    /// The occurrence at `slot` as the old series held it, moved to `start`.
    fn changed(slot: DateTime<Utc>, title: &str, start: DateTime<Utc>) -> Event {
        serde_json::from_value(serde_json::json!({
            "id": format!("old::rid::{}", slot.format("%Y-%m-%dT%H:%M:%SZ")),
            "calendar_id": "old",
            "title": title,
            "start": start,
            "end": start + chrono::Duration::hours(1),
            "all_day": false,
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin",
            "reminders": [],
            "attendees": [],
            "created_at": "2026-10-01T00:00:00Z",
            "updated_at": "2026-10-01T00:00:00Z",
        }))
        .unwrap()
    }

    /// [`series`], silent, with these changed occurrences.
    fn with_changed(deleted: Vec<DateTime<Utc>>, rows: Vec<Event>) -> NewEvent {
        NewEvent {
            changed_occurrences: rows,
            ..series(deleted, false)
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
            resumes: Some(OWN_ID.into()),
            ..sent_again(event)
        }
    }

    /// What the host hears of a series left for the next try.
    fn unfinished(result: GoogleResult<Event>) -> Error {
        let why = crate::core_error(result.expect_err("expected an unfinished series"));
        assert_eq!(why.landed(), cal_core::Landed::Maybe, "{why:?}");
        why
    }

    /// What the host hears of a series no try can finish.
    fn given_up(result: GoogleResult<Event>) -> cal_core::WriteError {
        let why = crate::core_error(result.expect_err("expected a refused step"));
        assert_eq!(why.partly_saved_step(), Some(cal_core::OCCURRENCES_STEP));
        let facts = why.facts().expect("facts");
        *facts.cause.clone().expect("a cause")
    }

    const NOW: &str = "2026-10-18T10:00:00Z";
    const OWN_ID: &str = "0123456789abcdef0123456789abcdef";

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

    async fn run(fake: &Fake, event: NewEvent) -> GoogleResult<Event> {
        run_on(fake, event, &Utc).await
    }

    async fn run_on<D: TimeZone + Sync>(
        fake: &Fake,
        event: NewEvent,
        device: &D,
    ) -> GoogleResult<Event> {
        create(
            fake,
            "cal@example.com",
            event,
            device,
            at(NOW),
            budget(),
            pace(),
            OWN_ID.to_string(),
        )
        .await
    }

    /// What a series not kept tells (stage 2-2c): its log text behind its
    /// token, and the facts it carries.
    #[derive(Debug)]
    struct Told {
        text: String,
        why: String,
        invited: bool,
        wait: Option<Duration>,
        /// The busy answer behind `wait`: how far the account gate holds.
        held: Option<cal_core::Busy>,
    }

    /// Google's answer 429 for the calendars: a calendar call that met it
    /// holds no other kind of data.
    const CALENDARS_BUSY: cal_core::Busy = cal_core::Busy {
        detail: cal_core::BusyDetail::TooManyRequests,
        reach: cal_core::BusyReach::Family,
    };

    /// A series not kept: whether it was taken back, and what it tells.
    fn not_kept(result: GoogleResult<Event>) -> (bool, Told) {
        let err = result.expect_err("expected NotKept");
        let GoogleError::NotKept { undone, .. } = &err else {
            panic!("expected NotKept, got {err:?}");
        };
        let undone = *undone;
        let core = crate::core_error(err);
        let token = if undone {
            "deletions-not-kept: "
        } else {
            "created-may-stand: "
        };
        let facts = core.facts().expect("a series not kept carries its facts");
        let told = Told {
            text: core
                .message()
                .strip_prefix(token)
                .unwrap_or_else(|| panic!("{core:?}"))
                .to_string(),
            why: facts.why.clone().unwrap_or_default(),
            invited: facts.invited,
            wait: core.provider_wait(),
            held: core.wait_busy(),
        };
        (undone, told)
    }

    // ── success ─────────────────────────────────────────────────────────

    /// Each changed occurrence is written at its slot; one moved out of the
    /// window its series is listed in is still no foreign deletion.
    #[tokio::test(start_paused = true)]
    async fn a_changed_occurrence_is_written_at_its_slot() {
        let shape = mondays();
        let (second, third, fourth) = (slot_at(&shape, 1), slot_at(&shape, 2), slot_at(&shape, 3));
        let away = second + chrono::Duration::days(90);
        let rows = vec![
            changed(fourth, "Rueckblick", fourth),
            changed(second, "Teamrunde", away),
        ];
        let fake = Fake::new(shape, vec![]);
        let created = run(&fake, with_changed(vec![third], rows)).await.unwrap();
        assert_eq!(
            fake.kinds(),
            vec![Insert, List, Change, Cancel, Change, List]
        );
        let sent = fake.requests(Change);
        for (path, _) in &sent {
            assert!(path.ends_with("?sendUpdates=none"), "{path}");
        }
        let body = |nth: usize| sent[nth].1.clone().unwrap();
        assert!(sent[0].0.contains("20261109T090000Z"), "{}", sent[0].0);
        assert_eq!(
            body(0)["start"]["dateTime"].as_str().map(at),
            Some(away),
            "{}",
            body(0)
        );
        assert_eq!(body(1)["summary"], "Rueckblick");
        assert!(body(1).get("recurrence").is_none());
        assert_eq!(fake.cancelled_slots(), vec![Slot::At(third)]);
        assert_eq!(created.recurrence.unwrap().exceptions, vec![third]);
    }

    /// One the series makes no occurrence for is never dropped: nothing more
    /// is written, and the series goes again.
    #[tokio::test(start_paused = true)]
    async fn a_changed_occurrence_without_a_place_takes_the_series_back() {
        let shape = mondays();
        let (second, behind) = (
            slot_at(&shape, 1),
            slot_at(&shape, 5) + chrono::Duration::weeks(1),
        );
        for off in [behind, second + chrono::Duration::days(2)] {
            let fake = Fake::new(shape.clone(), vec![]);
            let rows = vec![changed(off, "Rueckblick", off)];
            let (undone, told) = not_kept(run(&fake, with_changed(vec![second], rows)).await);
            assert!(undone && fake.standing().is_none());
            assert_eq!(told.why, "no-occurrence");
            assert!(fake.requests(Change).is_empty() && fake.requests(Cancel).is_empty());
        }
    }

    /// A change says the same each time, so one whose answer was lost is sent
    /// again; one turned down, or answered for another occurrence, takes the
    /// series back.
    #[tokio::test(start_paused = true)]
    async fn a_change_is_proved_by_its_answer() {
        let shape = mondays();
        let slot = slot_at(&shape, 1);
        let rows = || vec![changed(slot, "Rueckblick", slot)];
        for fault in [
            Fault::LostAfter,
            Fault::LostBefore,
            Fault::Http(503),
            Fault::Garbled,
            Fault::Busy429(None),
        ] {
            let fake = Fake::new(shape.clone(), vec![(Change, 0, fault.clone())]);
            run(&fake, with_changed(vec![], rows()))
                .await
                .unwrap_or_else(|err| panic!("{fault:?}: {err:?}"));
            assert_eq!(fake.requests(Change).len(), 2, "{fault:?}");
        }
        for (fault, why) in [
            (Fault::Busy403("forbidden"), "forbidden"),
            (Fault::OtherSlot, "control"),
            (Fault::OtherSeries, "control"),
            (Fault::Cancelled, "control"),
        ] {
            let fake = Fake::new(shape.clone(), vec![(Change, 0, fault.clone())]);
            let (undone, told) = not_kept(run(&fake, with_changed(vec![], rows())).await);
            assert!(undone && fake.standing().is_none(), "{fault:?}");
            assert!(told.why.contains(why), "{fault:?}: {}", told.why);
            assert_eq!(fake.requests(Change).len(), 1, "{fault:?}");
        }
    }

    /// The guests hear of a changed occurrence only where the create tells
    /// them of the series.
    #[tokio::test(start_paused = true)]
    async fn a_change_tells_the_guests_as_the_create_does() {
        for (notify, su) in [(true, "?sendUpdates=all"), (false, "?sendUpdates=none")] {
            let shape = mondays();
            let slot = slot_at(&shape, 1);
            let fake = Fake::new(shape, vec![]);
            let event = NewEvent {
                changed_occurrences: vec![changed(slot, "Rueckblick", slot)],
                ..series(vec![], notify)
            };
            run(&fake, event).await.unwrap();
            let sent = fake.requests(Change);
            assert_eq!(sent.len(), 1);
            assert!(sent[0].0.ends_with(su), "{}", sent[0].0);
        }
    }

    /// An occurrence changed here that someone else deletes meanwhile is a
    /// foreign deletion as any other.
    #[tokio::test(start_paused = true)]
    async fn a_changed_occurrence_deleted_by_another_takes_the_series_back() {
        let shape = mondays();
        let slot = slot_at(&shape, 1);
        let fake = Fake::new(shape, vec![(List, 1, Fault::Foreign(1))]);
        let rows = vec![changed(slot, "Rueckblick", slot)];
        let (undone, told) = not_kept(run(&fake, with_changed(vec![], rows)).await);
        assert!(undone);
        assert_eq!(told.why, "foreign-deletion");
    }

    #[tokio::test(start_paused = true)]
    async fn the_series_is_created_bare_then_its_deletions_cancelled() {
        for (notify, hide) in [(false, false), (true, false), (false, true)] {
            let shape = mondays();
            let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
            // Listings with or without the cancelled occurrences.
            let fake = Fake::new(shape.clone(), vec![]).with(|s| s.hide_cancelled = hide);
            let created = run(&fake, series(deleted.clone(), notify)).await.unwrap();
            assert_eq!(
                fake.kinds(),
                [Insert, List, Cancel, Cancel, List],
                "{notify}"
            );
            // Created under Aperio's id, with its rule and no deletion line.
            let (_, body) = &fake.requests(Insert)[0];
            let body = body.as_ref().unwrap();
            assert_eq!(body["id"], OWN_ID);
            assert_eq!(
                body["recurrence"],
                serde_json::json!(["RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=6"])
            );
            // Every write tells the invitees as the switch says (204, 267).
            let su = if notify {
                "sendUpdates=all"
            } else {
                "sendUpdates=none"
            };
            for (path, _) in fake.requests(Insert).iter().chain(&fake.requests(Cancel)) {
                assert!(path.ends_with(su), "{path}");
            }
            assert_eq!(fake.cancelled_slots(), [shape[1], shape[3]]);
            assert_eq!(created.recurrence.unwrap().exceptions, deleted);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_listing_reads_every_page() {
        // Three thousand days: three pages of a thousand.
        let start = at("2026-11-02T09:00:00Z");
        let shape: Vec<Slot> = (0..3000)
            .map(|d| Slot::At(start + chrono::Duration::days(d)))
            .collect();
        let deleted = vec![slot_at(&shape, 5), slot_at(&shape, 2900)];
        let fake = Fake::new(shape.clone(), vec![]).with(|s| s.page = 1000);
        let mut event = series(deleted, false);
        event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=3000".into();
        run(&fake, event).await.unwrap();
        let pages = fake.requests(List);
        assert_eq!(pages.len(), 6, "two listings of three pages");
        assert!(pages[1].0.contains("pageToken=1000"));
        assert_eq!(fake.cancelled_slots(), [shape[5], shape[2900]]);
    }

    #[tokio::test(start_paused = true)]
    async fn all_day_deletions_are_cancelled_by_the_day_they_name() {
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
            // The 4th as the device's own midnight, the 6th as a UTC midnight
            // another provider spells, and the 4th once more.
            let deleted = vec![midnight(4), at("2026-11-06T00:00:00Z"), midnight(4)];
            let mut event = series(deleted, false);
            event.all_day = true;
            event.start = midnight(2);
            event.end = midnight(3);
            event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=6".into();
            event.tzid = None;
            let fake = Fake::new(shape.clone(), vec![]);
            run_on(&fake, event, &device).await.unwrap();
            assert_eq!(
                fake.cancelled_slots(),
                [Slot::Day(day(4)), Slot::Day(day(6))],
                "{hours}"
            );
            assert_eq!(fake.requests(Cancel).len(), 2, "one cancel per day");
            // Both spellings of the 4th are one slot: nothing left to list again.
            assert_eq!(fake.requests(List).len(), 2, "{hours}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_occurrence_an_hour_off_is_the_one_deleted_but_not_one_further() {
        // Google puts the 16th at 10:00 where Aperio's zone table says 09:00.
        let mut shape = mondays();
        shape[2] = Slot::At(slot_at(&shape, 2) + chrono::Duration::hours(1));
        let deleted = vec![at("2026-11-16T09:00:00Z")];
        let fake = Fake::new(shape.clone(), vec![]);
        run(&fake, series(deleted, false)).await.unwrap();
        assert_eq!(fake.cancelled_slots(), [shape[2]]);
        // A deletion at 15:00 names no occurrence at 09:00.
        let fake = Fake::new(mondays(), vec![]);
        run(&fake, series(vec![at("2026-11-16T15:00:00Z")], false))
            .await
            .unwrap();
        assert!(fake.cancelled_slots().is_empty());
        assert!(fake.requests(Cancel).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_slot_the_series_makes_nothing_at_is_skipped_after_a_second_listing() {
        let shape = mondays();
        // Before its start, a Tuesday, after its end.
        let deleted = vec![
            at("2026-10-26T09:00:00Z"),
            at("2026-11-10T09:00:00Z"),
            slot_at(&shape, 1),
            at("2026-12-21T09:00:00Z"),
        ];
        let fake = Fake::new(shape.clone(), vec![]);
        let created = run(&fake, series(deleted, false)).await.unwrap();
        assert_eq!(fake.kinds(), [Insert, List, List, Cancel, List]);
        assert_eq!(fake.cancelled_slots(), [shape[1]]);
        assert_eq!(created.recurrence.unwrap().exceptions, [slot_at(&shape, 1)]);
    }

    #[tokio::test(start_paused = true)]
    async fn deletions_only_in_the_past_create_the_series_as_any() {
        let fake = Fake::new(mondays(), vec![]);
        let created = run(&fake, series(vec![at("2026-10-12T09:00:00Z")], true))
            .await
            .unwrap();
        assert_eq!(fake.kinds(), [Insert]);
        let (path, body) = &fake.requests(Insert)[0];
        let body = body.as_ref().unwrap();
        assert_eq!(body["id"], OWN_ID);
        assert!(!body.to_string().contains("EXDATE"));
        assert!(path.ends_with("sendUpdates=all"));
        assert!(created.recurrence.unwrap().exceptions.is_empty());
    }

    /// A single appointment, nothing to write after its create.
    fn single() -> NewEvent {
        let mut event = series(vec![], false);
        event.recurrence = None;
        event
    }

    /// Nobody heard the end of the create, or Google says it holds the id
    /// already: the event is read back by its id, and its create counts.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_whose_end_is_unknown_is_read_back() {
        for fault in [Fault::LostAfter, Fault::Garbled, Fault::KnownId] {
            for event in [single(), series(vec![], false)] {
                let fake = Fake::new(mondays(), vec![(Insert, 0, fault.clone())]);
                let created = run(&fake, event).await.unwrap();
                assert_eq!(fake.kinds(), [Insert, GetSeries], "{fault:?}");
                assert_eq!(created.id, OWN_ID, "{fault:?}");
            }
        }
    }

    /// Not found by its id, the create ends as what went wrong: it may still
    /// stand, and nothing says it does.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_not_found_again_is_what_went_wrong() {
        for (fault, unsure) in [
            (Fault::LostBefore, true),
            (Fault::Http(503), false),
            (Fault::Http(409), true),
        ] {
            let fake = Fake::new(mondays(), vec![(Insert, 0, fault.clone())]);
            let err = run(&fake, single()).await.unwrap_err();
            assert_eq!(
                fake.kinds(),
                [Insert, GetOccurrence, GetOccurrence],
                "{fault:?}"
            );
            match err {
                GoogleError::Network(_) => assert!(unsure, "{fault:?}"),
                GoogleError::Http { status: 503, .. } => assert!(!unsure, "{fault:?}"),
                other => panic!("{fault:?}: {other:?}"),
            }
        }
    }

    /// Refused, never left or busy: nothing was made, nothing is read back,
    /// and a plain create does not wait for a busy Google.
    #[tokio::test(start_paused = true)]
    async fn a_plain_create_that_made_nothing_asks_nothing() {
        let after = Some(Duration::from_millis(1));
        for fault in [
            Fault::Http(403),
            Fault::Unreached,
            Fault::NotBuilt,
            Fault::Busy429(after),
            Fault::TokenBusy(after),
        ] {
            let fake = Fake::new(mondays(), vec![(Insert, 0, fault.clone())]);
            run(&fake, single()).await.unwrap_err();
            assert_eq!(fake.kinds(), [Insert], "{fault:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_deletion_earlier_today_is_kept() {
        let mut shape = mondays();
        shape.insert(0, Slot::At(at("2026-10-18T08:00:00Z")));
        let fake = Fake::new(shape.clone(), vec![]);
        let mut event = series(vec![at("2026-10-18T08:00:00Z")], false);
        event.start = at("2026-10-18T08:00:00Z");
        event.end = at("2026-10-18T09:00:00Z");
        run(&fake, event).await.unwrap();
        assert_eq!(fake.cancelled_slots(), [shape[0]]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_rule_google_spells_otherwise_still_passes_and_a_line_of_its_own_does_not() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![]).with(|s| s.normalized = true);
        run(&fake, series(vec![slot_at(&shape, 1)], false))
            .await
            .unwrap();
        let fake = Fake::new(shape.clone(), vec![]).with(|s| s.extra_line = true);
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 1)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, "control");
        assert!(fake.standing().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_series_that_ends_before_its_deletions_skips_them_all() {
        // Google lists nothing in the window; the series has occurrences.
        let fake = Fake::new(mondays(), vec![]);
        let created = run(
            &fake,
            series(
                vec![at("2027-03-01T09:00:00Z"), at("2027-03-08T09:00:00Z")],
                false,
            ),
        )
        .await
        .unwrap();
        assert_eq!(fake.kinds(), [Insert, List, List, List]);
        assert!(fake.requests(List)[2].0.contains("maxResults=1"));
        assert!(created.recurrence.unwrap().exceptions.is_empty());
        // Nothing listed at all: not to be told.
        let fake = Fake::new(vec![], vec![]);
        let (undone, detail) =
            not_kept(run(&fake, series(vec![at("2026-11-09T09:00:00Z")], false)).await);
        assert!(undone);
        assert_eq!(detail.text, "control");
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_answered_with_less_is_taken_as_it_is() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::Bare)]);
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.cancelled_slots(), [shape[2]]);
    }

    // ── failures ────────────────────────────────────────────────────────

    #[tokio::test(start_paused = true)]
    async fn a_cancel_answered_as_another_one_takes_everything_back() {
        for fault in [Fault::OtherSeries, Fault::OtherSlot] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![(Cancel, 0, fault.clone())]);
            let (undone, detail) =
                not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
            assert!(undone, "{fault:?}");
            assert_eq!(detail.text, "control", "{fault:?}");
            assert!(fake.standing().is_none());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_asking_to_slow_down_is_waited_out() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Cancel, 0, Fault::Busy429(Some(Duration::from_millis(30)))),
                (Cancel, 1, Fault::Busy403("rateLimitExceeded")),
                (List, 0, Fault::Busy403("userRateLimitExceeded")),
            ],
        );
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(Cancel).len(), 3);
        assert_eq!(fake.cancelled_slots(), [shape[2]]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_quota_used_up_is_not_waited_out() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![(Cancel, 0, Fault::Busy403("quotaExceeded"))],
        );
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, "google-quotaExceeded");
        assert_eq!(fake.requests(Cancel).len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn slowing_down_past_the_budget_takes_back_in_time() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![(Cancel, 0, Fault::Busy429(Some(Duration::from_secs(30))))],
        );
        let started = Instant::now();
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], true)).await);
        // The 30 s asked for are not waited: the run ends within its budget.
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert!(undone);
        // The provider was busy, not the run slow (276), and what is left of
        // the wait it named goes with the outcome (§9.4.5a).
        assert_eq!(detail.why, cal_core::PROVIDER_BUSY);
        assert!(detail.invited, "{detail:?}");
        let left = detail.wait.unwrap();
        assert!(left > Duration::from_secs(26), "{detail:?}");
        assert!(left <= Duration::from_secs(30), "{detail:?}");
        // With the answer that named it: the gate holds the calendars.
        assert_eq!(detail.held, Some(CALENDARS_BUSY), "{detail:?}");
        // The take-back tells the invitees who heard of the series (212).
        assert!(fake.requests(Delete)[0].0.ends_with("sendUpdates=all"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_take_back_sits_out_a_short_wait_first() {
        // Google asks for 250 ms on every cancel: the run waits it out while
        // it fits, then stops with what is left of it. The time kept to take
        // back holds it and the first delete's floor, so it is sat out before
        // the delete goes out (G4), and by the outcome it has passed.
        let shape = mondays();
        let busy = || Fault::Busy429(Some(Duration::from_millis(250)));
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Cancel, 0, busy()),
                (Cancel, 1, busy()),
                (Cancel, 2, busy()),
            ],
        );
        let budget = SettleBudget {
            settle: Duration::from_millis(600),
            undo: Duration::from_millis(800),
        };
        let event = series(vec![slot_at(&shape, 2)], true);
        let result = create(
            &fake,
            "cal@example.com",
            event,
            &Utc,
            at(NOW),
            budget,
            pace(),
            OWN_ID.to_string(),
        )
        .await;
        let (undone, detail) = not_kept(result);
        assert!(undone);
        assert_eq!(detail.why, cal_core::PROVIDER_BUSY);
        assert_eq!(detail.wait, None, "{detail:?}");
        let last_busy = *fake.sent_at(Cancel).last().expect("a cancel");
        let deletes = fake.sent_at(Delete);
        assert_eq!(deletes.len(), 1);
        assert!(
            deletes[0] >= last_busy + Duration::from_millis(250),
            "the delete went out while Google's wait ran"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_take_back_keeps_room_for_its_first_deletes_floor() {
        // The same 250 ms, but only 350 ms kept to take back: the wait fits
        // beside the fake's quick answers, not beside the 200 ms the first
        // delete is always given. So the delete goes out at once, and the
        // rest of the wait goes with the outcome.
        let shape = mondays();
        let busy = || Fault::Busy429(Some(Duration::from_millis(250)));
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Cancel, 0, busy()),
                (Cancel, 1, busy()),
                (Cancel, 2, busy()),
            ],
        );
        let budget = SettleBudget {
            settle: Duration::from_millis(600),
            undo: Duration::from_millis(350),
        };
        let event = series(vec![slot_at(&shape, 2)], true);
        let result = create(
            &fake,
            "cal@example.com",
            event,
            &Utc,
            at(NOW),
            budget,
            pace(),
            OWN_ID.to_string(),
        )
        .await;
        let (undone, detail) = not_kept(result);
        assert!(undone);
        assert_eq!(detail.why, cal_core::PROVIDER_BUSY);
        assert!(detail.wait.is_some(), "{detail:?}");
        let last_busy = *fake.sent_at(Cancel).last().expect("a cancel");
        let deletes = fake.sent_at(Delete);
        assert_eq!(deletes.len(), 1);
        assert!(
            deletes[0] < last_busy + Duration::from_millis(250),
            "the delete sat out a wait that left no room for its floor"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_shorter_wait_never_shortens_a_longer_one() {
        // 30 s named on a cancel, then 50 ms on the take-back: what is left of
        // the 30 s goes with the outcome.
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Cancel, 0, Fault::Busy429(Some(Duration::from_secs(30)))),
                (Delete, 0, Fault::Busy429(Some(Duration::from_millis(50)))),
            ],
        );
        let (_, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], true)).await);
        let left = detail.wait.unwrap();
        assert!(left > Duration::from_secs(26), "{detail:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_busy_token_endpoint_names_its_wait() {
        // Renewing the sign-in on a cancel meets a busy token endpoint: the
        // step stops, and its wait goes with the outcome.
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![(Cancel, 0, Fault::TokenBusy(Some(Duration::from_secs(30))))],
        );
        let (_, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], true)).await);
        let left = detail.wait.unwrap();
        assert!(left > Duration::from_secs(26), "{detail:?}");
        assert!(left <= Duration::from_secs(30), "{detail:?}");
        // The token endpoint's answer reaches the whole account.
        let account = cal_core::Busy {
            detail: cal_core::BusyDetail::TooManyRequests,
            reach: cal_core::BusyReach::Account,
        };
        assert_eq!(detail.held, Some(account), "{detail:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_already_waited_out_is_not_named() {
        // Asked for 30 ms, waited, and the run went on: by the outcome it has
        // passed, so the outcome names none.
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Cancel, 0, Fault::Busy429(Some(Duration::from_millis(30)))),
                (Cancel, 1, Fault::OtherSlot),
            ],
        );
        let (_, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert_eq!(detail.wait, None, "{detail:?}");
        assert_eq!(detail.held, None, "{detail:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_wait_named_on_reading_back_is_not_read_through() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Insert, 0, Fault::LostBefore),
                // Nothing was made, so the fake files the read as an
                // occurrence's.
                (
                    GetOccurrence,
                    0,
                    Fault::Busy429(Some(Duration::from_secs(5))),
                ),
            ],
        );
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], true)).await);
        assert!(!undone);
        // One read only: the second would knock before the named time.
        assert_eq!(
            fake.requests(GetSeries).len() + fake.requests(GetOccurrence).len(),
            1
        );
        assert_eq!(detail.why, "create-answer-lost");
        assert!(detail.invited);
        let left = detail.wait.unwrap();
        assert!(left > Duration::from_secs(3), "{detail:?}");
        assert!(left <= Duration::from_secs(5), "{detail:?}");
        assert_eq!(detail.held, Some(CALENDARS_BUSY), "{detail:?}");
        // A short one is waited out, then read again.
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Insert, 0, Fault::LostAfter),
                (
                    GetSeries,
                    0,
                    Fault::Busy429(Some(Duration::from_millis(30))),
                ),
            ],
        );
        let started = Instant::now();
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert!(fake.requests(GetSeries).len() >= 2);
    }

    /// A server failure that names a time to retry after is no busy
    /// provider: the wait travels only with a throttling answer (§9.4.5a),
    /// on a step's read and on the read-back alike.
    #[tokio::test(start_paused = true)]
    async fn a_failure_naming_a_wait_names_none_for_the_account() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![(List, 0, Fault::HttpAfter(503, Duration::from_secs(30)))],
        );
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, cal_core::OUT_OF_TIME);
        assert_eq!(detail.wait, None, "{detail:?}");
        // The read-back reads again after its own short pause, not the
        // failure's.
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Insert, 0, Fault::LostBefore),
                (
                    GetOccurrence,
                    0,
                    Fault::HttpAfter(503, Duration::from_secs(5)),
                ),
            ],
        );
        let started = Instant::now();
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(!undone);
        assert_eq!(
            fake.requests(GetSeries).len() + fake.requests(GetOccurrence).len(),
            2
        );
        assert_eq!(detail.why, "create-answer-lost");
        assert_eq!(detail.wait, None, "{detail:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_busy_token_endpoint_on_reading_back_is_not_read_through() {
        // Renewing the sign-in for the read meets a busy token endpoint: its
        // wait counts as Google's own.
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Insert, 0, Fault::LostBefore),
                (
                    GetOccurrence,
                    0,
                    Fault::TokenBusy(Some(Duration::from_secs(5))),
                ),
            ],
        );
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], true)).await);
        assert!(!undone);
        assert_eq!(
            fake.requests(GetSeries).len() + fake.requests(GetOccurrence).len(),
            1
        );
        let left = detail.wait.unwrap();
        assert!(left > Duration::from_secs(3), "{detail:?}");
        assert!(left <= Duration::from_secs(5), "{detail:?}");
        // The token endpoint's answer reaches the whole account.
        assert_eq!(
            detail.held,
            Some(cal_core::Busy {
                detail: cal_core::BusyDetail::TooManyRequests,
                reach: cal_core::BusyReach::Account,
            }),
            "{detail:?}"
        );
        // A short one is waited out, then read again.
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Insert, 0, Fault::LostAfter),
                (
                    GetSeries,
                    0,
                    Fault::TokenBusy(Some(Duration::from_millis(30))),
                ),
            ],
        );
        let started = Instant::now();
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert!(fake.requests(GetSeries).len() >= 2);
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_half_the_time_for_a_busy_provider_names_it_when_time_runs_out() {
        // Two answers asking to wait 160 ms each, then a slow cancel: the run
        // is out of time at the next step, and half its 600 ms went to waiting.
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Cancel, 0, Fault::Busy429(Some(Duration::from_millis(160)))),
                (Cancel, 1, Fault::Busy429(Some(Duration::from_millis(160)))),
                (Cancel, 2, Fault::Slow(Duration::from_millis(200))),
            ],
        );
        let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
        let (undone, detail) = not_kept(run(&fake, series(deleted, false)).await);
        assert!(undone);
        assert_eq!(detail.text, cal_core::PROVIDER_BUSY);
        // Without the waits, the same slow run is just out of time.
        let fake = Fake::new(
            shape.clone(),
            vec![(Cancel, 0, Fault::Slow(Duration::from_millis(560)))],
        );
        let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
        let (undone, detail) = not_kept(run(&fake, series(deleted, false)).await);
        assert!(undone);
        assert_eq!(detail.text, cal_core::OUT_OF_TIME);
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_whose_answer_was_lost_is_read_back_by_its_id() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::LostAfter)]);
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(Insert).len(), 1, "never created twice");
        assert!(fake.requests(GetSeries)[0].0.ends_with(OWN_ID));
        assert_eq!(fake.cancelled_slots(), [shape[2]]);
        // An answer no reader takes, the same.
        let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::Garbled)]);
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(Insert).len(), 1);
        // A server failing, the same: read back, not found, may stand.
        let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::Http(503))]);
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], true)).await);
        assert!(!undone);
        assert_eq!(detail.text, "invited create-answer-lost");
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_lost_and_not_found_may_stand() {
        for notify in [false, true] {
            let shape = mondays();
            let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::LostBefore)]);
            let (undone, detail) =
                not_kept(run(&fake, series(vec![slot_at(&shape, 2)], notify)).await);
            assert!(!undone);
            assert_eq!(detail.why, "create-answer-lost");
            assert_eq!(detail.invited, notify);
            assert_eq!(fake.requests(Insert).len(), 1, "never created twice");
            assert_eq!(
                fake.requests(GetSeries).len() + fake.requests(GetOccurrence).len(),
                2
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_that_never_left_or_was_turned_down_is_that_error() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::Unreached)]);
        let err = run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap_err();
        assert!(matches!(err, GoogleError::Unreached(_)), "{err:?}");
        assert_eq!(fake.kinds(), [Insert]);
        // One never built never left either: no read back, nothing that may
        // stand.
        let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::NotBuilt)]);
        let err = run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap_err();
        assert!(matches!(err, GoogleError::NotBuilt(_)), "{err:?}");
        assert_eq!(fake.kinds(), [Insert]);
        for status in [403, 413] {
            let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::Http(status))]);
            let err = run(&fake, series(vec![slot_at(&shape, 2)], false))
                .await
                .unwrap_err();
            assert!(
                matches!(err, GoogleError::Http { status: s, .. } if s == status),
                "{err:?}"
            );
            assert_eq!(fake.kinds(), [Insert]);
        }
        let fake = Fake::new(shape.clone(), vec![(Insert, 0, Fault::RefreshRefused)]);
        let err = run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap_err();
        assert!(
            matches!(err, GoogleError::Http { status: 401, .. }),
            "{err:?}"
        );
        assert_eq!(fake.kinds(), [Insert]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_asked_to_slow_down_is_sent_again_a_few_times() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Insert, 0, Fault::Busy429(None)),
                (Insert, 1, Fault::Busy403("rateLimitExceeded")),
            ],
        );
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(Insert).len(), 3);
        let fake = Fake::new(
            shape.clone(),
            (0..3).map(|n| (Insert, n, Fault::Busy429(None))).collect(),
        );
        let err = run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap_err();
        assert!(matches!(err, GoogleError::Busy { .. }), "{err:?}");
        assert_eq!(fake.requests(Insert).len(), 3);
    }

    /// A create Google asks to wait longer than the steps ever do is the
    /// busy provider at once: it made nothing, and the save is not held for
    /// the wait (270).
    #[tokio::test(start_paused = true)]
    async fn a_create_asked_to_wait_long_is_busy_at_once() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![(Insert, 0, Fault::Busy429(Some(Duration::from_secs(30))))],
        );
        let started = Instant::now();
        let err = run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap_err();
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        // Its wait travels with it, for the account's gate (§9.4.5a).
        assert!(
            matches!(
                err,
                GoogleError::Busy {
                    retry_after: Some(wait),
                    ..
                } if wait == Duration::from_secs(30)
            ),
            "{err:?}"
        );
        assert_eq!(fake.requests(Insert).len(), 1);
    }

    /// A create that takes longer than the steps' budget leaves them their
    /// whole time from its confirmation (226): its own time is no step's.
    #[tokio::test(start_paused = true)]
    async fn a_slow_create_leaves_the_steps_their_time() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![(
                Insert,
                0,
                Fault::Slow(budget().settle + Duration::from_millis(100)),
            )],
        );
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.cancelled_slots(), [shape[2]]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_that_did_nothing_takes_everything_back() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::Pretend)]);
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, "after-control");
        assert_eq!(
            fake.requests(List).len(),
            3,
            "one more listing before giving up"
        );
    }

    /// A second listing that lost an occurrence the first one held: the
    /// deletion matched before is never skipped for it; the run takes the
    /// series back (269).
    #[tokio::test(start_paused = true)]
    async fn a_second_listing_that_lost_an_occurrence_takes_back() {
        let shape = mondays();
        // One deletion on the rule, one on a Tuesday: the Tuesday sends a
        // second listing, which answers with nothing.
        let deleted = vec![slot_at(&shape, 1), at("2026-11-10T09:00:00Z")];
        let fake = Fake::new(shape.clone(), vec![(List, 1, Fault::EmptyList)]);
        let (undone, detail) = not_kept(run(&fake, series(deleted, false)).await);
        assert!(undone);
        assert!(detail.text.contains("control"), "{detail:?}");
        assert!(fake.requests(Cancel).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_listing_that_lags_once_is_read_again() {
        let shape = mondays();
        // The listing after the cancel shows the series as before it, once.
        let fake = Fake::new(shape.clone(), vec![(List, 1, Fault::StaleList)]);
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(List).len(), 3);
        // Twice: the cancel did not hold.
        let fake = Fake::new(
            shape.clone(),
            vec![(List, 1, Fault::StaleList), (List, 2, Fault::StaleList)],
        );
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, "after-control");
    }

    /// Google invites with the create, and each cancel is proven by its own
    /// answer: a check that brings no answer is told, and no reason to cancel
    /// the meeting for everyone (Toni, 2026-12-22).
    #[tokio::test(start_paused = true)]
    async fn an_invited_series_is_kept_where_the_check_brings_no_answer() {
        let shape = mondays();
        let network = |why: &str| cal_core::Error::Network(why.into()).to_write_error();
        let lost_from = |from: usize| (from..500).map(|n| (List, n, Fault::Http(500)));
        let event = |notify| series(vec![slot_at(&shape, 2)], notify);
        for (faults, told) in [
            (
                lost_from(1).collect::<Vec<_>>(),
                network(cal_core::OUT_OF_TIME),
            ),
            (vec![(List, 1, Fault::Http(400))], network("http-400")),
        ] {
            let fake = Fake::new(shape.clone(), faults.clone());
            let kept = run(&fake, event(true)).await.unwrap();
            assert_eq!(kept.last_look_error, Some(told));
            assert!(fake.standing().is_some());
            // Nobody was invited: nobody hears of a series taken back.
            let fake = Fake::new(shape.clone(), faults);
            let (undone, _) = not_kept(run(&fake, event(false)).await);
            assert!(undone && fake.standing().is_none());
        }
        // Seen standing before the answers stopped, never listed at all, or no
        // longer known to Google.
        for faults in [
            vec![(List, 1, Fault::Http(410))],
            std::iter::once((List, 1, Fault::StaleList))
                .chain(lost_from(2))
                .collect::<Vec<_>>(),
            lost_from(0).collect(),
        ] {
            let fake = Fake::new(shape.clone(), faults);
            let (undone, _) = not_kept(run(&fake, event(true)).await);
            assert!(undone);
        }
        let fake = Fake::new(shape.clone(), vec![]);
        assert_eq!(run(&fake, event(true)).await.unwrap().last_look_error, None);
    }

    /// A check that broke off after a page showed something wrong was seen:
    /// the series is taken back, and kept where that page was right.
    #[tokio::test(start_paused = true)]
    async fn a_page_that_shows_something_wrong_counts_though_the_next_is_missing() {
        let shape = mondays();
        let faulty = |faults| Fake::new(shape.clone(), faults).with(|s| s.page = 2);
        let event = || series(vec![slot_at(&shape, 1), slot_at(&shape, 4)], true);
        let clean = faulty(vec![]);
        run(&clean, event()).await.unwrap();
        // Two listings; the check's second page brings no answer.
        let lists = clean.requests(List);
        let last = lists
            .iter()
            .rposition(|(path, _)| !path.contains("pageToken"));
        let last = last.expect("a first page");
        assert!(lists.len() > last + 1, "more than one page: {lists:?}");
        let refused = (List, last + 1, Fault::Http(400));
        let kept = run(&faulty(vec![refused.clone()]), event()).await.unwrap();
        assert!(kept.last_look_error.is_some());
        // Someone else's deletion, on the page that came.
        let fake = faulty(vec![(List, last, Fault::Foreign(2)), refused]);
        let (undone, detail) = not_kept(run(&fake, event()).await);
        assert!(undone && fake.standing().is_none());
        assert_eq!(detail.text, "invited http-400");
    }

    #[tokio::test(start_paused = true)]
    async fn someone_elses_cancel_takes_everything_back() {
        for hide in [false, true] {
            let shape = mondays();
            // Another occurrence in the window, cancelled by someone else.
            let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::Foreign(2))])
                .with(|s| s.hide_cancelled = hide);
            let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
            let (undone, detail) = not_kept(run(&fake, series(deleted, false)).await);
            assert!(undone, "{hide}");
            assert_eq!(detail.text, "foreign-deletion", "{hide}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_whose_answer_was_lost_is_decided_by_the_occurrence() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::LostAfter)]);
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(Cancel).len(), 1, "no second cancel");
        assert_eq!(fake.requests(GetOccurrence).len(), 1);
        // Lost before it was made: cancelled once more.
        let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::LostBefore)]);
        run(&fake, series(vec![slot_at(&shape, 2)], false))
            .await
            .unwrap();
        assert_eq!(fake.requests(Cancel).len(), 2);
        assert_eq!(fake.cancelled_slots(), [shape[2]]);
    }

    /// A listing the server keeps failing is read again while it fits, but
    /// those waits are no busy provider: the run is out of time (decision
    /// 276).
    #[tokio::test(start_paused = true)]
    async fn a_server_failing_its_listings_is_out_of_time_not_busy() {
        let shape = mondays();
        let faults = (0..60).map(|nth| (List, nth, Fault::Http(500))).collect();
        let fake = Fake::new(shape.clone(), faults);
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, cal_core::OUT_OF_TIME);
        assert!(
            fake.requests(List).len() > 2,
            "{}",
            fake.requests(List).len()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_cancel_is_cut_at_the_budget() {
        let shape = mondays();
        let fake = Fake::new(
            shape.clone(),
            vec![(Cancel, 0, Fault::Slow(Duration::from_secs(5)))],
        );
        let started = Instant::now();
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert!(undone);
        assert_eq!(detail.text, "time");
    }

    #[tokio::test(start_paused = true)]
    async fn a_sign_in_refused_mid_run_takes_everything_back() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::RefreshRefused)]);
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, "http-401");
    }

    #[tokio::test(start_paused = true)]
    async fn the_take_back_decides_what_stands() {
        let shape = mondays();
        // Its answer lost after the delete: the series reads deleted.
        let fake = Fake::new(
            shape.clone(),
            vec![(Cancel, 0, Fault::Http(404)), (Delete, 0, Fault::LostAfter)],
        );
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], false)).await);
        assert!(undone);
        assert_eq!(detail.text, "http-404");
        assert!(fake.standing().is_none());
        // Turned down: it stands, with the invitees told of it (228).
        let fake = Fake::new(
            shape.clone(),
            vec![(Cancel, 0, Fault::Http(404)), (Delete, 0, Fault::Http(403))],
        );
        let (undone, detail) = not_kept(run(&fake, series(vec![slot_at(&shape, 2)], true)).await);
        assert!(!undone);
        assert_eq!(detail.text, "invited http-404");
        assert!(fake.standing().is_some());
    }

    /// Whatever goes wrong with whichever request, the outcome says what
    /// stands: never an error the shells read as "never made" while the series
    /// stands, never "taken back" while it stands.
    #[tokio::test(start_paused = true)]
    async fn every_fault_ends_in_what_stands() {
        let faults = || {
            vec![
                Fault::Busy429(None),
                Fault::Busy403("rateLimitExceeded"),
                Fault::Busy403("quotaExceeded"),
                Fault::Http(400),
                Fault::Http(404),
                Fault::Http(500),
                Fault::LostAfter,
                Fault::LostBefore,
                Fault::Unreached,
                Fault::NotBuilt,
                Fault::Garbled,
                Fault::Pretend,
                Fault::Foreign(2),
                Fault::StaleList,
                Fault::OtherSeries,
                Fault::RefreshRefused,
            ]
        };
        let shape = mondays();
        let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
        for kind in [Insert, List, Cancel, GetSeries, GetOccurrence, Delete] {
            for nth in 0..3 {
                for fault in faults() {
                    for notify in [false, true] {
                        let fake = Fake::new(shape.clone(), vec![(kind, nth, fault.clone())]);
                        let result = run(&fake, series(deleted.clone(), notify)).await;
                        let case = format!("{kind:?} {nth} {fault:?} {notify}");
                        let inserted = !fake.requests(Insert).is_empty();
                        match result {
                            Ok(created) => {
                                let standing = fake.standing().expect(&case);
                                assert!(!standing.deleted, "{case}");
                                // Exactly the deletions, cancelled.
                                assert_eq!(fake.cancelled_slots(), [shape[1], shape[3]], "{case}");
                                assert_eq!(
                                    created.recurrence.unwrap().exceptions,
                                    deleted,
                                    "{case}"
                                );
                            }
                            Err(GoogleError::NotKept {
                                undone, invited, ..
                            }) => {
                                if undone {
                                    assert!(fake.standing().is_none(), "{case}");
                                }
                                // Invited exactly where a create told them.
                                assert_eq!(invited, notify && inserted, "{case}");
                            }
                            Err(err) => {
                                // Only the create's own refusal: nothing stands.
                                assert_eq!(kind, Insert, "{case}: {err:?}");
                                assert!(fake.standing().is_none(), "{case}: {err:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// The requests only another fault sends — the read-back after a lost
    /// create, the read of a cancel whose answer was lost, and the take-back
    /// after a step that failed — each get every fault, at their first turn
    /// and at the second one a failed first turn sends, and each outcome
    /// still says what stands. A 404 is left out:
    /// the fake's does nothing, while Google answers 404 only for an event it
    /// does not hold, which the take-back reads as gone.
    #[tokio::test(start_paused = true)]
    async fn every_fault_after_an_opening_fault_ends_in_what_stands() {
        let faults = || {
            vec![
                Fault::Busy429(None),
                Fault::Busy403("rateLimitExceeded"),
                Fault::Busy403("quotaExceeded"),
                Fault::Http(400),
                Fault::Http(500),
                Fault::LostAfter,
                Fault::LostBefore,
                Fault::Unreached,
                Fault::NotBuilt,
                Fault::Garbled,
                Fault::RefreshRefused,
            ]
        };
        // What opens each path at the request that gets every fault: at its
        // first turn, and at its second, which only a first turn that failed
        // sends.
        let openers = || {
            vec![
                // The read-back after a lost create; read twice.
                (
                    vec![(Insert, 0, Fault::LostAfter)],
                    vec![
                        (Insert, 0, Fault::LostAfter),
                        (GetSeries, 0, Fault::Http(500)),
                    ],
                    GetSeries,
                ),
                // The read of a cancel whose answer was lost; a cancel lost
                // before it landed is sent again, and read again.
                (
                    vec![(Cancel, 0, Fault::LostAfter)],
                    vec![
                        (Cancel, 0, Fault::LostBefore),
                        (Cancel, 1, Fault::LostAfter),
                    ],
                    GetOccurrence,
                ),
                // The take-back's delete; a series still there after a delete
                // the server failed is deleted once more.
                (
                    vec![(Cancel, 0, Fault::Http(400))],
                    vec![(Cancel, 0, Fault::Http(400)), (Delete, 0, Fault::Http(500))],
                    Delete,
                ),
                // The take-back's read, after a delete the server failed; read
                // again after the second delete failed too.
                (
                    vec![(Cancel, 0, Fault::Http(400)), (Delete, 0, Fault::Http(500))],
                    vec![
                        (Cancel, 0, Fault::Http(400)),
                        (Delete, 0, Fault::Http(500)),
                        (Delete, 1, Fault::Http(500)),
                    ],
                    GetSeries,
                ),
            ]
        };
        let shape = mondays();
        let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
        for (first, second, kind) in openers() {
            for (nth, opening) in [first, second].into_iter().enumerate() {
                for fault in faults() {
                    for notify in [false, true] {
                        let mut injected = opening.clone();
                        injected.push((kind, nth, fault.clone()));
                        let fake = Fake::new(shape.clone(), injected);
                        let result = run(&fake, series(deleted.clone(), notify)).await;
                        let case = format!("{opening:?}, {kind:?} {nth} {fault:?} {notify}");
                        // Each case reaches its fault: none passes by never
                        // getting there.
                        assert!(fake.requests(kind).len() > nth, "{case}: never sent");
                        let inserted = !fake.requests(Insert).is_empty();
                        match result {
                            Ok(created) => {
                                let standing = fake.standing().expect(&case);
                                assert!(!standing.deleted, "{case}");
                                assert_eq!(fake.cancelled_slots(), [shape[1], shape[3]], "{case}");
                                assert_eq!(
                                    created.recurrence.unwrap().exceptions,
                                    deleted,
                                    "{case}"
                                );
                            }
                            Err(GoogleError::NotKept {
                                undone, invited, ..
                            }) => {
                                if undone {
                                    assert!(fake.standing().is_none(), "{case}");
                                }
                                assert_eq!(invited, notify && inserted, "{case}");
                            }
                            Err(err) => {
                                assert!(fake.standing().is_none(), "{case}: {err:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    // ── a creation sent again until it is through ───────────────────────

    /// A step Google does not get to leaves the series as far as it got, and
    /// the next try makes what is missing and nothing twice.
    #[tokio::test(start_paused = true)]
    async fn a_busy_step_leaves_the_series_and_the_next_try_ends_it() {
        let shape = mondays();
        let event = || {
            series(
                vec![slot_at(&shape, 1), slot_at(&shape, 3), slot_at(&shape, 4)],
                false,
            )
        };
        let long = Some(Duration::from_secs(600));
        let fake = Fake::new(shape.clone(), vec![(Cancel, 1, Fault::Busy429(long))]);
        let why = unfinished(run(&fake, sent_again(event())).await);
        assert_eq!(why.wait_busy(), Some(CALENDARS_BUSY));
        let wait = why.provider_wait().expect("a wait");
        assert!(wait > Duration::from_secs(590), "{wait:?}");
        assert!(fake.requests(Delete).is_empty());
        assert_eq!(fake.cancelled_slots(), [shape[1]]);

        let fake = fake.later(vec![]);
        let created = run(&fake, resumed(event())).await.unwrap();
        assert_eq!(created.id, OWN_ID);
        assert_eq!(
            created.recurrence.unwrap().exceptions,
            [slot_at(&shape, 1), slot_at(&shape, 3), slot_at(&shape, 4)]
        );
        assert_eq!(fake.cancelled_slots(), [shape[1], shape[3], shape[4]]);
        assert_eq!(fake.requests(Insert).len(), 0);
        assert_eq!(fake.requests(Cancel).len(), 2, "the first is made already");
        assert_eq!(fake.requests(Delete).len(), 0);
    }

    /// Without a key nobody sends the creation again, and with guests Google
    /// told them already: either is taken back as ever.
    #[tokio::test(start_paused = true)]
    async fn a_series_nobody_ends_or_guests_know_of_is_taken_back() {
        let shape = mondays();
        let deleted = || vec![slot_at(&shape, 1)];
        for event in [
            series(deleted(), false),
            sent_again(series(deleted(), true)),
        ] {
            let invited = event.send_invitations;
            let fake = Fake::new(
                shape.clone(),
                vec![(Cancel, 0, Fault::Busy403("quotaExceeded"))],
            );
            let (undone, told) = not_kept(run(&fake, event).await);
            assert!(undone);
            assert_eq!(told.invited, invited);
            assert!(fake.standing().is_none());
        }
    }

    /// Something Google will turn down the next time as well is no reason to
    /// keep half a series.
    #[tokio::test(start_paused = true)]
    async fn a_step_turned_down_for_good_is_taken_back_though_sent_again() {
        let shape = mondays();
        let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::Http(400))]);
        let event = sent_again(series(vec![slot_at(&shape, 1)], false));
        let (undone, told) = not_kept(run(&fake, event).await);
        assert!(undone);
        assert_eq!(told.why, "http-400");
        // On a later try the series may hold what somebody did to it since:
        // it stays, and the refusal says so.
        let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::Unreached)]);
        let event = || series(vec![slot_at(&shape, 1)], false);
        unfinished(run(&fake, sent_again(event())).await);
        let fake = fake.later(vec![(Cancel, 0, Fault::Http(400))]);
        let why = given_up(run(&fake, resumed(event())).await);
        assert_eq!(why.refusal, Some(WriteRefusal::ServerRefused));
        assert!(fake.standing().is_some());
        assert!(fake.requests(Delete).is_empty());
    }

    /// Deleted by somebody since, or not to be read: nothing is written, and
    /// which of the two is said.
    #[tokio::test(start_paused = true)]
    async fn a_series_gone_or_unread_since_is_not_written_into() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1)], false);
        let left = || async {
            let fake = Fake::new(shape.clone(), vec![(Cancel, 0, Fault::Unreached)]);
            unfinished(run(&fake, sent_again(event())).await);
            fake
        };
        let fake = left().await.later(vec![]).with(|state| {
            state.series.as_mut().unwrap().deleted = true;
        });
        let err = crate::core_error(run(&fake, resumed(event())).await.unwrap_err());
        assert!(matches!(err, Error::NotFound(_)), "{err:?}");
        assert_eq!(fake.kinds(), [GetSeries]);

        let fake = left().await.later(vec![(GetSeries, 0, Fault::Unreached)]);
        let err = crate::core_error(run(&fake, resumed(event())).await.unwrap_err());
        assert_eq!(err.class(), ErrorClass::Unreached, "{err:?}");
        assert_eq!(fake.kinds(), [GetSeries]);
    }

    /// The series already lacks what an earlier try deleted. What stands next
    /// to such a gap is another occurrence, not the one to delete.
    #[tokio::test(start_paused = true)]
    async fn a_neighbour_of_a_made_deletion_is_left_alone() {
        let shape: Vec<Slot> = [
            "2026-11-02T09:00:00Z",
            "2026-11-02T09:40:00Z",
            "2026-11-02T13:00:00Z",
            "2026-11-02T13:40:00Z",
        ]
        .into_iter()
        .map(|slot| Slot::At(at(slot)))
        .collect();
        let deleted = [slot_at(&shape, 0), slot_at(&shape, 2)];
        let event = || NewEvent {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=DAILY;BYHOUR=10,14;BYMINUTE=0,40;COUNT=4".into(),
                exceptions: deleted.to_vec(),
            }),
            ..series(vec![], false)
        };
        let fake = Fake::new(shape.clone(), vec![(Cancel, 1, Fault::Unreached)]);
        unfinished(run(&fake, sent_again(event())).await);
        assert_eq!(fake.cancelled_slots(), [shape[0]]);
        for hidden in [false, true] {
            let again = Fake::new(shape.clone(), vec![]).with(|state| {
                state.series = fake.standing();
                state.hide_cancelled = hidden;
            });
            let created = run(&again, resumed(event())).await.unwrap();
            let gone = again.cancelled_slots();
            assert_eq!(gone, [shape[0], shape[2]], "hidden: {hidden}");
            assert_eq!(created.recurrence.unwrap().exceptions, deleted);
        }
    }

    /// A changed occurrence an earlier try moved is found at its slot, and
    /// one still missing is written.
    #[tokio::test(start_paused = true)]
    async fn changes_left_over_are_written_by_the_next_try() {
        let shape = mondays();
        let moved = at("2026-11-12T15:00:00Z");
        let rows = || {
            vec![
                changed(slot_at(&shape, 1), "Runde am Donnerstag", moved),
                changed(slot_at(&shape, 3), "Runde mit Lea", slot_at(&shape, 3)),
            ]
        };
        let event = || with_changed(vec![slot_at(&shape, 2)], rows());
        let fake = Fake::new(
            shape.clone(),
            vec![(Change, 1, Fault::Busy429(Some(Duration::from_secs(600))))],
        );
        unfinished(run(&fake, sent_again(event())).await);
        let fake = fake.later(vec![]);
        run(&fake, resumed(event())).await.unwrap();
        let stands = fake.standing().unwrap();
        assert_eq!(stands.occurrences[1].moved, Some(moved));
        assert_eq!(stands.occurrences[3].moved, Some(slot_at(&shape, 3)));
        assert_eq!(fake.cancelled_slots(), [shape[2]]);
    }

    /// The same creation sent once more meets the series the first try made:
    /// its own, with what was done to it so far.
    #[tokio::test(start_paused = true)]
    async fn a_creation_sent_twice_goes_on_where_the_first_try_stopped() {
        let shape = mondays();
        let event = || sent_again(series(vec![slot_at(&shape, 1), slot_at(&shape, 3)], false));
        let fake = Fake::new(shape.clone(), vec![(Cancel, 1, Fault::Unreached)]);
        unfinished(run(&fake, event()).await);
        let fake = fake.later(vec![]);
        run(&fake, event()).await.unwrap();
        assert_eq!(fake.cancelled_slots(), [shape[1], shape[3]]);
        assert_eq!(fake.requests(Cancel).len(), 1);
        assert!(fake.requests(Delete).is_empty());
    }

    /// Whatever goes wrong with a request of either of two tries, a series left
    /// unfinished stands, and a try without a fault brings it to its end: made
    /// once, never deleted.
    #[tokio::test(start_paused = true)]
    async fn every_fault_leaves_a_series_the_next_try_ends() {
        let kinds = [Insert, List, Cancel, GetSeries, GetOccurrence, Delete];
        let single = |nths: usize| {
            kinds
                .into_iter()
                .flat_map(move |kind| (0..nths).map(move |nth| (kind, nth)))
                .flat_map(|(kind, nth)| faults().into_iter().map(move |f| (kind, nth, f)))
        };
        let mut going = tokio::task::JoinSet::new();
        for (kind, nth, fault) in single(3) {
            // Met once, and by every request of its kind from there on.
            for (notify, lasts) in [(false, 1), (false, 40), (true, 1), (true, 40)] {
                let then: Vec<_> = single(2).collect();
                let met = (nth..nth + lasts).map(|nth| (kind, nth, fault.clone()));
                going.spawn(is_ended_in_the_end(met.collect(), notify, then));
            }
        }
        let (mut left, mut left_again) = (0, 0);
        while let Some(ended) = going.join_next().await {
            let (first, second) = ended.unwrap();
            left += first;
            left_again += second;
        }
        assert!(left > 20 && left_again > 500, "{left}, {left_again}");
    }

    fn faults() -> Vec<Fault> {
        vec![
            Fault::Busy429(None),
            Fault::Busy403("quotaExceeded"),
            Fault::Http(400),
            Fault::Http(404),
            Fault::Http(500),
            Fault::LostAfter,
            Fault::LostBefore,
            Fault::Unreached,
            Fault::Garbled,
            Fault::Pretend,
            Fault::Foreign(2),
            Fault::StaleList,
            Fault::EmptyList,
            Fault::OtherSeries,
            Fault::RefreshRefused,
        ]
    }

    /// Whether the same request may go through later.
    fn passes(fault: &Fault) -> bool {
        matches!(
            fault,
            Fault::Busy429(_)
                | Fault::Http(500)
                | Fault::LostAfter
                | Fault::LostBefore
                | Fault::Unreached
                | Fault::Garbled
                | Fault::RefreshRefused
        )
    }

    /// A create whose answer was lost may be an earlier try's, where there may
    /// be one: what Google turns down for good leaves that series standing.
    /// Without a key it is this run's own and is taken back.
    #[tokio::test(start_paused = true)]
    async fn a_series_no_answer_told_new_is_not_taken_back_under_a_key() {
        let shape = mondays();
        let event = || series(vec![slot_at(&shape, 1)], false);
        let faults = || {
            let refused = (0..9).map(|nth| (Cancel, nth, Fault::Http(400)));
            std::iter::once((Insert, 0, Fault::LostAfter))
                .chain(refused)
                .collect()
        };
        let fake = Fake::new(shape.clone(), faults());
        given_up(run(&fake, sent_again(event())).await);
        assert!(fake.requests(Delete).is_empty());
        assert!(fake.standing().is_some());

        let fake = Fake::new(shape.clone(), faults());
        assert!(not_kept(run(&fake, event()).await).0);
        assert!(fake.standing().is_none());
    }

    /// One first try and every second one of `then` after it: whether the
    /// first left the series unfinished, and how many of the second did.
    async fn is_ended_in_the_end(
        met: Vec<(Kind, usize, Fault)>,
        notify: bool,
        then: Vec<(Kind, usize, Fault)>,
    ) -> (usize, usize) {
        let (kind, nth, fault) = &met[0];
        let case = format!("{kind:?} {nth} {fault:?} {notify} {}", met.len());
        let shape = mondays();
        let deleted = vec![slot_at(&shape, 1), slot_at(&shape, 3)];
        let event = || series(deleted.clone(), notify);
        let may_pass = passes(fault);
        let fake = Fake::new(shape.clone(), met);
        let first = run(&fake, sent_again(event())).await;
        // Taken back for what may pass only where the create invited.
        let taken_back = !fake.requests(Delete).is_empty();
        assert!(!taken_back || notify || !may_pass, "{case}: {first:?}");
        match first {
            // Left as it got, not one whose take-back failed.
            Err(GoogleError::NotKept { undone: false, .. }) if fake.requests(Delete).is_empty() => {
            }
            Err(GoogleError::NotKept { undone: true, .. }) => {
                assert!(fake.standing().is_none(), "{case}");
                return (0, 0);
            }
            _ => return (0, 0),
        }
        let Some(stands) = fake.standing() else {
            return (0, 0); // The create itself went astray.
        };
        let ended = |fake: &Fake, made: Event, case: &str| {
            assert_eq!(made.id, OWN_ID, "{case}");
            let gone = fake.cancelled_slots();
            // The third may be somebody else's deletion (`Foreign`).
            for (nth, is_gone) in [(0, false), (1, true), (3, true), (4, false)] {
                assert_eq!(gone.contains(&shape[nth]), is_gone, "{case}");
            }
            assert_eq!(made.recurrence.unwrap().exceptions, deleted, "{case}");
        };
        let mut left_again = 0;
        for met in then {
            let case = format!("{case}, then {met:?}");
            let again = Fake::new(shape.clone(), vec![met])
                .with(|state| state.series = Some(stands.clone()));
            let result = run(&again, resumed(event())).await;
            assert!(again.requests(Insert).is_empty(), "{case}");
            assert!(again.requests(Delete).is_empty(), "{case}");
            if let Ok(made) = result {
                ended(&again, made, &case);
                continue;
            }
            left_again += 1;
            let last = again.later(vec![]);
            let made = run(&last, resumed(event())).await.expect(&case);
            ended(&last, made, &case);
        }
        (1, left_again)
    }
}
