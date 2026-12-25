//! Every new event, and a new series that keeps its deleted and its changed
//! occurrences (decisions 202-213, 225, 263-266).
//!
//! An event nothing follows for is one `CreateItem`, its invitations with it.
//! Where the answer to a create tells nothing, the event is looked for by the
//! key it was created under ([`NewEvent::key`], a named property of the item,
//! [`crate::soap::find_item_by_key`]): found, it is that event, and no second
//! one is made. A create is never sent twice.
//!
//! Exchange's `CreateItem` takes a series' rule but not its deleted and
//! changed occurrences — `DeletedOccurrences` is read-only (decision 140) —,
//! so a series created with deletions showed every one of them again. The
//! adapter now creates the series bare and silently, deletes each deleted
//! occurrence again by its slot, writes each changed one there, proves the
//! result with a read of the series, and only then invites (225). Where a step
//! fails it deletes the new series again (203): nothing stands and the old
//! series is untouched. Where even that fails, it says the series may stand
//! (210). Only a last read that brings no answer, once the invitation is out,
//! takes nothing back: the series stays, and the event says why nobody looked
//! ([`cal_core::Event::last_look_error`]).
//!
//! Where the caller gave the key it sends the same creation again. A step that
//! may get further then ([`may_pass`]) leaves the series as far as it got, and
//! the next request names it ([`NewEvent::resumes`]): what the series holds
//! already is not written twice, its invitees hear of it once
//! (`MeetingRequestWasSent`), and it is never deleted.
//!
//! What the steps may take, which deletions are written again and how the
//! outcome is told are cal-core's ([`NewEvent::settle_budget`],
//! [`cal_core::deletions_from_today`], [`cal_core::Error::deletions_not_kept`],
//! [`cal_core::Error::created_may_stand`]); the clock, the pacing and the
//! requests are the adapter's.
//!
//! An occurrence is found by its slot, never by an index alone: the index
//! Aperio computes from the rule is a guess ([`crate::mapping::nominal_occurrence_index`]
//! expands it in UTC), and only the occurrence Exchange answers at that index
//! says where it stands. A slot Exchange's stored rule makes no occurrence at
//! — before the series' start, after its end, or off its pattern — has nothing
//! to delete and is skipped (207, 266); one it does make, but where no live
//! occurrence is found, takes everything back. So does a changed occurrence
//! without a place: skipped, its change would be lost.
//!
//! Exchange keeps no occurrence that stands on or past a neighbour, or
//! reaches into the next one ([`crosses_a_neighbour`]). One the series held
//! elsewhere becomes an appointment of its own, as one moved there later does
//! ([`crate::api::update_event`]).

use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

use cal_core::{Event, NewEvent, SettleBudget};
use chrono::{DateTime, TimeZone, Utc};
use tokio::time::Instant;

use crate::api::EwsClient;
use crate::error::{EwsError, EwsResult};
use crate::mapping::{EventIdKind, ParsedItem};
use crate::windows_tz::ServerTimeZones;

/// How the adapter sends its requests. [`EwsClient`] posts to the server; the
/// tests post to a mailbox they script. The answer is the raw body: a
/// per-item error is read here, not turned into an error on the way.
pub(crate) trait Mailbox {
    fn post(&self, body: String) -> impl Future<Output = EwsResult<String>> + Send;
}

impl Mailbox for EwsClient {
    fn post(&self, body: String) -> impl Future<Output = EwsResult<String>> + Send {
        self.post_soap_raw(body)
    }
}

/// How the adapter paces the steps on Exchange's clock.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pacing {
    /// The first wait after a busy answer that names no back-off, doubled for
    /// each one after it…
    pub first_wait: Duration,
    /// …up to this.
    pub max_wait: Duration,
    /// What the reads that prove the result may take past the budget's end,
    /// out of the time kept to take the series back (critique 9): the proof
    /// read, and with invitees the read after the invitation; no write. They
    /// must not throw finished work away.
    pub proof_borrow: Duration,
    /// The least time the first request of a take-back, and the read that
    /// confirms it, are given, whatever is left (226).
    pub undo_floor: Duration,
}

impl Pacing {
    pub(crate) const EXCHANGE: Self = Self {
        first_wait: Duration::from_millis(500),
        max_wait: Duration::from_secs(4),
        proof_borrow: Duration::from_secs(5),
        undo_floor: Duration::from_secs(5),
    };
}

/// Two instants this close name the same slot: the tolerance the single
/// occurrence delete has always used ([`crate::api::delete_series_occurrence`]),
/// well under any real gap between two occurrences (daily = 24 h).
const SLOT_TOLERANCE: chrono::Duration = chrono::Duration::hours(6);

/// The SOAP codes that say the server failed, inside the store. A silent
/// `CreateItem` answered so may have saved the series, and a read may be
/// answered the next time. Any other code is Exchange turning the request
/// down, a create before it saved anything. A `SendToNone` create has no send
/// stage that could fail after the save; whether one that invites can be turned
/// down there, with its event saved, is unmeasured. It is told as the refusal
/// it is, and an event that stands after all comes with the next read.
const SERVER_FAILED_CODES: &[&str] = &[
    "ErrorInternalServerError",
    "ErrorInternalServerTransientError",
    "ErrorTimeoutExpired",
    "ErrorMailboxStoreUnavailable",
    "Unknown",
];

/// The codes with which Exchange turns a request down that may do better on the
/// next try: it is busy, the sign-in was refused (not `ErrorAccessDenied`,
/// which to a write means no rights), or the mailbox is being moved. The ones
/// for the mailbox are from Microsoft's list, never seen live.
const PASSING_CODES: &[&str] = &[
    "ErrorServerBusy",
    "ErrorInvalidAccessToken",
    "ErrorPasswordExpired",
    "ErrorADUnavailable",
    "ErrorMailboxMoveInProgress",
    "ErrorConnectionFailed",
    "ErrorInsufficientResources",
];

/// Whether a SOAP code says the server failed: one of those, or a fault
/// without a code of Exchange's own (`soap:Server`).
fn server_failed(code: &str) -> bool {
    let code = bare_code(code);
    SERVER_FAILED_CODES.contains(&code) || !code.starts_with("Error")
}

/// The codes with which Exchange turns down an occurrence its neighbours leave
/// no room for: one on or past a neighbour, and one whose time overlaps
/// another's. The second is documented, and measured only for a series whose
/// occurrences would overlap.
const NEIGHBOUR_CODES: &[&str] = &[
    "ErrorOccurrenceCrossingBoundary",
    "ErrorOccurrenceTimeSpanTooBig",
];

pub(crate) fn crosses_a_neighbour(code: &str) -> bool {
    NEIGHBOUR_CODES.contains(&bare_code(code))
}

/// The codes with which Exchange turns down a write to an item whose
/// ChangeKey moved on: each occurrence delete changes the series' key, and
/// the deletes send none, which Exchange accepted (live round 7); should it
/// ever ask for one, the series is read for its key and the delete sent once
/// more (critique 7).
const CHANGE_KEY_CODES: &[&str] = &[
    "ErrorChangeKeyRequiredForWriteOperations",
    "ErrorStaleObject",
    "ErrorIrresolvableConflict",
];

/// Create `event`. A series with deleted or changed occurrences as Exchange
/// can: bare, then each deletion from today on and each changed occurrence
/// again, proved, then invited. See the module documentation. `keyed`: the
/// caller gave the key and sends the same creation again. `device`, `now`,
/// `budget` and `pacing` are seams for the tests; [`crate::api::create_event`]
/// passes the device's clock, [`NewEvent::settle_budget`] and
/// [`Pacing::EXCHANGE`].
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create<M, D>(
    mailbox: &M,
    calendar_id: &str,
    event: NewEvent,
    keyed: bool,
    server_zones: Option<&ServerTimeZones>,
    device: &D,
    now: DateTime<Utc>,
    budget: SettleBudget,
    pacing: Pacing,
) -> EwsResult<Event>
where
    M: Mailbox + Sync,
    D: TimeZone + Sync,
{
    let asked = event
        .recurrence
        .as_ref()
        .map(|r| r.exceptions.clone())
        .unwrap_or_default();
    let parted = cal_core::deletions_from_today(&asked, event.all_day, now, device);
    let at = |asked: DateTime<Utc>, row| {
        let day = event
            .all_day
            .then(|| cal_core::all_day_deletion_day(asked, device));
        Wanted {
            asked,
            slot: day
                .and_then(|day| crate::mapping::local_midnight_in(day, device))
                .unwrap_or(asked),
            day,
            row,
        }
    };
    let changed = event.changed_occurrences.iter().filter_map(|row| {
        // The host refuses a create whose rows name no slot.
        let (_, slot) = cal_core::split_override_id(&row.id).ok().flatten()?;
        Some(at(slot, Some(row)))
    });
    // One slot per day or instant, in order, as the series' occurrences come.
    let deleted = parted.kept.iter().map(|&asked| at(asked, None));
    let mut wanted: Vec<Wanted> = deleted.chain(changed).collect();
    wanted.sort_by_key(|w| w.slot);
    // The same deletion spelled twice is one; a changed occurrence is never
    // dropped for another.
    wanted.dedup_by(|b, a| a.slot == b.slot && a.row.is_none() && b.row.is_none());

    let (folder_id, folder_change_key) = crate::mapping::split_calendar_id(calendar_id);
    let folder = Folder {
        calendar_id,
        id: folder_id,
        change_key: folder_change_key,
        server_zones,
    };
    let item_xml = crate::mapping::new_event_to_calendar_item_xml_in(&event, server_zones, device)?;
    // The zones it wrote, for the row it returns (3d): the other edge's where
    // an end took the start's on a server without `UTC`.
    let zones = crate::mapping::created_zones(&event, server_zones)?;
    // Invited only where the request names someone to invite: the attendee
    // block the create writes (critique 12).
    let attendees_xml = crate::mapping::required_attendees_xml(&event.attendees);
    // Never where the user sends the invitations as a file (X1).
    let invite = event.send_invitations && !attendees_xml.is_empty() && !event.invites_by_file;

    let mut run = Run::new(
        mailbox,
        &event,
        &wanted,
        &parted.past,
        invite,
        budget,
        pacing,
    );
    run.keyed = keyed;
    if wanted.is_empty() && event.resumes.is_none() {
        let created = run.create_at_once(&folder, &item_xml).await?;
        if !parted.past.is_empty() {
            // Every deletion lies in the past (263): they show again.
            tracing::info!(
                target: "adapter_ews::write",
                past = parted.past.len(),
                "exchange series created; its deleted occurrences all lie in the past and show again"
            );
        }
        return Ok(created_event(
            &event,
            &zones,
            calendar_id,
            &created.id,
            created.change_key,
            Vec::new(),
        ));
    }

    let created = match event.resumes.as_deref() {
        Some(id) => run.standing(id).await?,
        None => run.create(&folder, &item_xml).await?,
    };
    if event.recurrence.is_none() {
        // One that does not repeat was whole with its create.
        let (id, change_key) = (&created.id, created.change_key);
        return Ok(created_event(
            &event,
            &zones,
            calendar_id,
            id,
            change_key,
            Vec::new(),
        ));
    }
    run.master = created.id.clone();
    match run.complete(device, &folder, &attendees_xml).await {
        Ok(finished) => {
            run.log_success();
            let written = run
                .deleted
                .values()
                .map(|done| done.asked)
                .chain(run.held.iter().copied())
                .collect::<Vec<_>>();
            let mut kept = created_event(
                &event,
                &zones,
                calendar_id,
                &created.id,
                finished.change_key,
                written,
            );
            kept.last_look_error = finished.last_look_error;
            Ok(kept)
        }
        Err(failure) => Err(run.stop(failure).await),
    }
}

/// The calendar the event is created in.
struct Folder<'a> {
    calendar_id: &'a str,
    id: String,
    change_key: Option<String>,
    server_zones: Option<&'a ServerTimeZones>,
}

/// An occurrence the series is to keep deleted or changed: its slot as the
/// request spelled it, and the one it is compared by — for an all-day series
/// the device's midnight of the day it names, whichever zone's midnight
/// spelled it.
#[derive(Debug, Clone, Copy)]
struct Wanted<'a> {
    asked: DateTime<Utc>,
    slot: DateTime<Utc>,
    /// The day an all-day one names on the device; `None` for a timed one.
    day: Option<chrono::NaiveDate>,
    /// What the occurrence there becomes; `None` where it is deleted.
    row: Option<&'a Event>,
}

/// A changed occurrence whose place in the new series is found.
#[derive(Clone, Copy)]
struct Placed<'a> {
    index: u32,
    stood: DateTime<Utc>,
    wanted: &'a Wanted<'a>,
    row: &'a Event,
}

impl Placed<'_> {
    /// Whether an occurrence at `at`, as long as the series' own (`length`),
    /// stood in this one's way: on its way, or in the time it takes up at the
    /// end of it. Only once such a one has left may this one fit. Exchange
    /// compares days, so a day more on either side is no miss.
    fn passes(&self, at: DateTime<Utc>, length: chrono::Duration) -> bool {
        let day = chrono::Duration::days(1);
        let from = self.stood.min(self.row.start) - length - day;
        let to = self.stood.max(self.row.start).max(self.row.end) + day;
        (from..=to).contains(&at)
    }

    fn way(&self) -> chrono::Duration {
        (self.row.start - self.stood).abs()
    }
}

/// Which of the blocked ones is to become an appointment of its own: the one
/// in the way of the most others, so that few have to; among equals the one
/// with the longest way, then the last one. A later try picks the same.
fn to_leave(blocked: &[Placed<'_>], length: chrono::Duration) -> Option<usize> {
    let rank = |one: &Placed<'_>| {
        let hindered = blocked
            .iter()
            .filter(|other| other.passes(one.stood, length));
        (hindered.count(), one.way(), one.stood)
    };
    (0..blocked.len()).max_by_key(|&at| rank(&blocked[at]))
}

/// What a write of a changed occurrence came to.
enum Changed {
    /// It stands as asked; whether this run wrote anything for it.
    Stands { written: bool },
    /// Exchange keeps no occurrence there ([`crosses_a_neighbour`]).
    CrossesANeighbour,
}

/// An occurrence this run deleted: where it was asked for, and where Exchange
/// said it stood.
#[derive(Debug, Clone, Copy)]
struct Deleted {
    asked: DateTime<Utc>,
    stood: DateTime<Utc>,
}

/// Why the steps stopped, for the log and the detail.
#[derive(Debug, Clone)]
struct Failure {
    why: String,
    step: &'static str,
    /// A look at the series brought nothing to judge it by. Says nothing
    /// against the series; as in `series_steps`.
    unseen: bool,
    /// Whether it may be gone by the next try.
    later: bool,
}

impl Failure {
    /// One the next try would meet as well.
    fn new(step: &'static str, why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            step,
            unseen: false,
            later: false,
        }
    }

    /// One that may be gone by the next try.
    fn for_now(step: &'static str, why: impl Into<String>) -> Self {
        Self {
            later: true,
            ..Self::new(step, why)
        }
    }

    /// An answer that was an error.
    fn of(step: &'static str, err: &EwsError) -> Self {
        Self {
            later: may_pass(err),
            ..Self::new(step, why_of(err))
        }
    }

    /// The same failure, of a look that showed nothing.
    fn of_a_look(self) -> Self {
        Self {
            unseen: true,
            ..self
        }
    }
}

/// The finished series: the key it was left with, and why the last look at it
/// brought no answer ([`cal_core::Event::last_look_error`]).
struct Finished {
    change_key: Option<String>,
    last_look_error: Option<cal_core::WriteError>,
}

/// What a probe of one occurrence found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    /// An occurrence, at this slot (an exception's `OriginalStart`, else its
    /// `Start`).
    At(DateTime<Utc>),
    /// Exchange says it is deleted from the series.
    Deleted,
    /// The index lies past the series' end.
    PastEnd,
    /// The server is busy; the back-off it names, if any.
    Busy(Option<Duration>),
    /// An answer that says nothing.
    Unreadable,
}

/// [`Answer`] of a GetItem on one occurrence, read from its raw body.
pub(crate) fn probe_answer(xml: &str) -> Answer {
    if let Some((_, back_off)) = busy_in(xml) {
        return Answer::Busy(back_off);
    }
    let start = crate::mapping::parse_get_calendar_items_response(xml)
        .ok()
        .and_then(|items| {
            items
                .into_iter()
                .find_map(|it| it.original_start.or(it.start))
        });
    match start {
        Some(start) => Answer::At(start),
        None if xml.contains(crate::api::DELETED_OCCURRENCE) => Answer::Deleted,
        None if xml.contains("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange") => {
            Answer::PastEnd
        }
        None => Answer::Unreadable,
    }
}

/// Whether an answer says the server is busy (`ErrorServerBusy` as a
/// response code or a fault, or HTTP 429, [`crate::busy_detail`]), what it
/// answered, and the wait it names ([`crate::busy_wait`]):
/// `BackOffMilliseconds`, read from the raw body — a fault sent with HTTP
/// 500 keeps its body as the error's message —, or `Retry-After` on HTTP
/// 429.
pub(crate) fn busy_of(answer: &EwsResult<String>) -> Option<(cal_core::Busy, Option<Duration>)> {
    match answer {
        Ok(xml) => busy_in(xml),
        Err(err) => busy_answer(err),
    }
}

fn busy_in(xml: &str) -> Option<(cal_core::Busy, Option<Duration>)> {
    // The answer's own code says so, never text somebody wrote: a subject, a
    // place or a description may name the code as well.
    match crate::soap::check_for_fault(xml) {
        Err(err) => busy_answer(&err),
        Ok(()) => None,
    }
}

/// A busy error's answer, as far as Exchange's throttle reaches
/// ([`crate::BUSY_REACH`]), and the wait it names.
fn busy_answer(err: &EwsError) -> Option<(cal_core::Busy, Option<Duration>)> {
    let detail = crate::busy_detail(err)?;
    let busy = cal_core::Busy {
        detail,
        reach: crate::BUSY_REACH,
    };
    Some((busy, crate::busy_wait(err)))
}

/// What a write's answer says: done only where a response message says
/// `Success`; a fault or an error message is that error. Anything else — an
/// empty body, a 200 whose body was lost on the way, a proxy's page — proves
/// nothing and reads as a lost answer, which the caller decides by reading.
fn write_outcome(answer: EwsResult<String>) -> EwsResult<()> {
    let xml = answer?;
    match crate::soap::check_for_fault(&xml) {
        // A body no XML reader takes says nothing either.
        Err(EwsError::Protocol(_)) => {
            return Err(EwsError::Network("an answer that says nothing".into()))
        }
        other => other?,
    }
    if xml.contains("ResponseClass=\"Success\"") {
        Ok(())
    } else {
        Err(EwsError::Network("an answer that says nothing".into()))
    }
}

/// A SOAP code without the namespace prefix a fault's `faultcode` carries.
fn bare_code(code: &str) -> &str {
    code.rsplit(':').next().unwrap_or(code)
}

/// The machine word for an error, for the log and the detail.
fn why_of(err: &EwsError) -> String {
    match err {
        EwsError::Http { status, .. } => format!("http-{status}"),
        EwsError::Busy { .. } => "http-429".to_string(),
        EwsError::Soap { code, .. } => format!("ews-{}", bare_code(code)),
        EwsError::Network(_) | EwsError::Unreached(_) | EwsError::NotBuilt(_) => {
            cal_core::NO_CONNECTION.to_string()
        }
        // A refusal was a protocol error's text until stage 2-2c, and keeps
        // its word.
        EwsError::Protocol(_)
        | EwsError::Refused { .. }
        | EwsError::ExceptionsWouldBeLost { .. }
        | EwsError::ZoneNotStorable { .. } => "unreadable".to_string(),
        EwsError::Config(_) | EwsError::DiscoveryFailed(_) => "config".to_string(),
        EwsError::Conflict(_) => "changed".to_string(),
        EwsError::Gone(_) => "gone".to_string(),
        EwsError::NotKept { .. } => "not-kept".to_string(),
        EwsError::PartlySaved { step, .. } => format!("partly-saved-{step}"),
        EwsError::TakenBack { step, .. } => format!("taken-back-{step}"),
        EwsError::Unfinished { .. } => "unfinished".to_string(),
    }
}

/// A request, by what sending it twice would do.
#[derive(Clone, Copy)]
enum Soap<'a> {
    /// It changes nothing: sent again where its answer says nothing.
    Read(&'a str),
    /// It may have been made though its answer is lost: sent again only where
    /// the server was busy.
    Write(&'a str),
}

/// Whether a request got no answer at all.
fn unanswered(answer: &EwsResult<String>) -> bool {
    matches!(answer, Err(EwsError::Network(_) | EwsError::Unreached(_)))
}

/// Whether the answer says the server failed at the request.
fn says_server_failed(answer: &EwsResult<String>) -> bool {
    let (body, http) = match answer {
        Ok(xml) => (xml, false),
        // A fault sent with HTTP 500 keeps its body as the message.
        Err(EwsError::Http { status, message }) if *status >= 500 => (message, true),
        Err(_) => return false,
    };
    match crate::soap::check_for_fault(body) {
        Err(EwsError::Soap { code, .. }) => server_failed(&code),
        _ => http,
    }
}

/// Whether an error says the series or its folder is gone, as a response or a
/// fault sent with HTTP 500.
fn says_gone(err: &EwsError) -> bool {
    let gone = |code: &str| crate::GONE_SOAP_CODES.contains(&bare_code(code));
    match err {
        EwsError::Soap { code, .. } => gone(code),
        EwsError::Http {
            status: 500,
            message,
        } => matches!(
            crate::soap::check_for_fault(message),
            Err(EwsError::Soap { code, .. }) if gone(&code)
        ),
        _ => false,
    }
}

/// Whether an answer holds no SOAP response: a body lost on the way, a
/// proxy's page ([`write_outcome`]).
fn garbled(answer: &EwsResult<String>) -> bool {
    let Ok(xml) = answer else { return false };
    let fault = matches!(
        crate::soap::check_for_fault(xml),
        Err(EwsError::Soap { .. })
    );
    !fault && !xml.contains("ResponseClass=")
}

/// Whether a write that failed so may have been made: its answer was lost, or
/// the server failed at it.
fn write_may_be_made(err: &EwsError) -> bool {
    match err {
        EwsError::Network(_) | EwsError::Http { .. } => true,
        EwsError::Soap { code, .. } => server_failed(code),
        _ => false,
    }
}

/// Whether a request that failed so may do better on the next try: it never
/// got through, its answer was lost or no answer, nothing at the address speaks
/// Exchange just now (404), Exchange was busy or failed at it, the series was
/// changed in between, or the sign-in was refused, which the user can mend.
fn may_pass(err: &EwsError) -> bool {
    match err {
        EwsError::Network(_)
        | EwsError::Unreached(_)
        | EwsError::Busy { .. }
        | EwsError::Protocol(_) => true,
        EwsError::Http { status, .. } => match fault_in(err) {
            Some(fault) => may_pass(&fault),
            None => matches!(*status, 401 | 404) || *status >= 500,
        },
        EwsError::Soap { code, .. } => {
            let bare = bare_code(code);
            server_failed(code) || PASSING_CODES.contains(&bare) || CHANGE_KEY_CODES.contains(&bare)
        }
        _ => false,
    }
}

/// The created event: its id and key.
struct Created {
    id: String,
    change_key: Option<String>,
}

impl From<crate::mapping::ItemRef> for Created {
    fn from(item: crate::mapping::ItemRef) -> Self {
        Self {
            id: item.id,
            change_key: item.change_key,
        }
    }
}

/// What the answer to a create says.
enum Told {
    Made(Created),
    /// Nothing was saved.
    NotMade(EwsError),
    /// It may have been saved.
    Unsure(EwsError),
}

fn told(answer: EwsResult<String>) -> Told {
    let item = answer.and_then(|xml| {
        crate::soap::check_for_fault(&xml)?;
        crate::mapping::parse_first_item_id(&xml)
    });
    match item {
        Ok(item) => Told::Made(item.into()),
        Err(err) if made_nothing(&err) => Told::NotMade(err),
        Err(err) => Told::Unsure(err),
    }
}

/// Whether a create that failed so saved nothing: it never reached the server,
/// was turned away busy or down whole, or the sign-in or the folder failed.
fn made_nothing(err: &EwsError) -> bool {
    match err {
        EwsError::Unreached(_)
        | EwsError::NotBuilt(_)
        | EwsError::Busy { .. }
        | EwsError::Config(_) => true,
        EwsError::Http { status: 500, .. } => {
            matches!(fault_in(err), Some(EwsError::Soap { code, .. }) if !server_failed(&code))
        }
        EwsError::Http { status, .. } => {
            cal_core::WriteRefusal::turned_down_by_status(*status).is_some()
                || matches!(status, 401 | 404)
        }
        EwsError::Soap { code, .. } => !server_failed(code),
        _ => false,
    }
}

/// The fault an HTTP 500 carries as its body.
fn fault_in(err: &EwsError) -> Option<EwsError> {
    let EwsError::Http { message, .. } = err else {
        return None;
    };
    crate::soap::check_for_fault(message)
        .err()
        .filter(|fault| matches!(fault, EwsError::Soap { .. }))
}

/// [`crate::soap::find_item_by_key`]'s answer: the event made under that key.
pub(crate) fn found_item(xml: &str) -> EwsResult<Option<crate::mapping::ItemRef>> {
    crate::soap::check_for_fault(xml)?;
    crate::mapping::parse_found_item(xml)
}

/// The event a create returns, minted from the request (as
/// [`crate::api::create_event`] always has), with the deletions really
/// written and the zones it wrote: one skipped or past shows on the next
/// read, and the series says what Exchange holds.
fn created_event(
    event: &NewEvent,
    zones: &crate::mapping::CreatedZones,
    calendar_id: &str,
    item_id: &str,
    change_key: Option<String>,
    written: Vec<DateTime<Utc>>,
) -> Event {
    let mut written_event = event.clone();
    if let Some(recurrence) = written_event.recurrence.as_mut() {
        recurrence.exceptions = written;
    }
    written_event.tzid = zones.tzid.clone();
    written_event.end_tzid = zones.end_tzid.clone();
    crate::api::build_event_from_new(
        &written_event,
        calendar_id,
        created_kind(event),
        item_id,
        change_key,
    )
}

/// What Exchange makes of a new event: the series' own item where it repeats.
pub(crate) fn created_kind(event: &NewEvent) -> EventIdKind {
    match event.recurrence {
        Some(_) => EventIdKind::RecurringMaster,
        None => EventIdKind::Single,
    }
}

/// One create, from its first request to its outcome.
struct Run<'a, M> {
    mailbox: &'a M,
    event: &'a NewEvent,
    wanted: &'a [Wanted<'a>],
    past: &'a [DateTime<Utc>],
    invite: bool,
    budget: SettleBudget,
    pacing: Pacing,
    master: String,
    /// When Exchange confirmed the create: the budget starts here (226).
    confirmed: Option<Instant>,
    started: Instant,
    /// The occurrences deleted, by index.
    deleted: BTreeMap<u32, Deleted>,
    /// How many occurrences stand changed in place.
    changed: usize,
    /// The slots of those this run wrote, for the proof.
    written: Vec<DateTime<Utc>>,
    /// The changed occurrences that became appointments of their own: their
    /// ids, for the take-back.
    singles: Vec<String>,
    /// The answer to creating one was lost: it may stand, and nothing can take
    /// it back.
    single_lost: bool,
    /// The answers read, by index, in this run.
    answers: BTreeMap<u32, Answer>,
    skipped: usize,
    requests: usize,
    retries: usize,
    waited: Duration,
    /// The part of `waited` spent on answers that asked to wait (276).
    busy_waited: Duration,
    /// The wait Exchange named, kept as the latest end of any wait it named
    /// (DESIGN-write-operations.md §9.4.5a, `cal_core::NamedWait`): what is
    /// left of it goes with the outcome, for the account's gate to honour
    /// from stage 1b-1b on.
    named: cal_core::NamedWait,
    slowest: Duration,
    /// Whether an invitation may have gone out.
    invited: bool,
    /// Whether the caller sends this creation again under the same key.
    keyed: bool,
    /// Whether an earlier try made the series, or may have.
    resumed: bool,
    /// The series as [`Run::standing`] read it.
    stored: Option<ParsedItem>,
    /// Whether an earlier try invited everyone.
    told: bool,
    /// The slots deleted before this run began.
    held: Vec<DateTime<Utc>>,
    /// The occurrences asked for that were among them.
    already: Vec<DateTime<Utc>>,
}

impl<'a, M: Mailbox + Sync> Run<'a, M> {
    fn new(
        mailbox: &'a M,
        event: &'a NewEvent,
        wanted: &'a [Wanted<'a>],
        past: &'a [DateTime<Utc>],
        invite: bool,
        budget: SettleBudget,
        pacing: Pacing,
    ) -> Self {
        Self {
            mailbox,
            event,
            wanted,
            past,
            invite,
            budget,
            pacing,
            master: String::new(),
            confirmed: None,
            started: Instant::now(),
            deleted: BTreeMap::new(),
            changed: 0,
            written: Vec::new(),
            singles: Vec::new(),
            single_lost: false,
            answers: BTreeMap::new(),
            skipped: 0,
            requests: 0,
            retries: 0,
            waited: Duration::ZERO,
            busy_waited: Duration::ZERO,
            named: cal_core::NamedWait::default(),
            slowest: Duration::ZERO,
            invited: false,
            keyed: false,
            resumed: false,
            stored: None,
            told: false,
            held: Vec::new(),
            already: Vec::new(),
        }
    }

    /// Keep the wait a busy answer named, with the answer: never shortened
    /// by a shorter one (§9.4.5a).
    fn note_wait(&mut self, asked: Duration, busy: cal_core::Busy) {
        self.named.note(asked, self.started.elapsed(), busy);
    }

    /// What is left of the wait Exchange named, `None` once it has passed.
    fn wait_left(&self) -> Option<Duration> {
        self.named.left(self.started.elapsed())
    }

    /// Sit out what is left of the wait Exchange named before a take-back,
    /// where it fits the time until `until` ([`cal_core::take_back_wait`]).
    async fn sit_out_before_take_back(&mut self, until: Instant) {
        let remaining = until.saturating_duration_since(Instant::now());
        let floor = self.pacing.undo_floor;
        if let Some(wait) =
            cal_core::take_back_wait(self.wait_left(), remaining, self.slowest, floor)
        {
            self.waited += wait;
            self.busy_waited += wait;
            tokio::time::sleep(wait).await;
        }
    }

    /// The one `CreateItem` of an event nothing follows for, its invitations
    /// with it. Where its answer tells nothing and the event is not found, that
    /// is the error.
    async fn create_at_once(&mut self, folder: &Folder<'_>, item_xml: &str) -> EwsResult<Created> {
        match self.send_create(folder, item_xml, self.invite).await {
            Told::Made(created) => Ok(created),
            Told::NotMade(err) => Err(err),
            Told::Unsure(err) => self.look_for(folder).await.ok_or(err),
        }
    }

    /// The series an earlier try made, read before anything is written to it.
    /// Where it is gone or cannot be read, that is the answer, and nothing was
    /// done.
    async fn standing(&mut self, id: &str) -> EwsResult<Created> {
        let item_id = crate::mapping::decode_event_id(id).item_id;
        let body = crate::soap::get_calendar_items_with_recurrence(&[(item_id.clone(), None)]);
        self.requests += 1;
        let xml = self.mailbox.post(body).await?;
        crate::soap::check_for_fault(&xml)?;
        let stored = crate::mapping::parse_get_calendar_items_response(&xml)?
            .into_iter()
            .find(|it| it.item_id == item_id)
            .ok_or_else(|| EwsError::Protocol("the series could not be read".to_owned()))?;
        self.resumed = true;
        self.confirmed = Some(Instant::now());
        let change_key = stored.change_key.clone();
        self.stored = Some(stored);
        Ok(Created {
            id: item_id,
            change_key,
        })
    }

    /// The silent `CreateItem` of a series whose steps follow (225), never cut
    /// short by the clock (226). Turned down before anything was saved, it is
    /// that error; where the series may have been saved and cannot be found,
    /// nothing can be taken back and it may stand.
    async fn create(&mut self, folder: &Folder<'_>, item_xml: &str) -> EwsResult<Created> {
        let created = match self.send_create(folder, item_xml, false).await {
            Told::Made(created) => created,
            Told::NotMade(err) => return Err(err),
            Told::Unsure(err) => match self.look_for(folder).await {
                Some(created) => {
                    // It may be the one an earlier try made.
                    self.resumed = self.keyed;
                    created
                }
                None => {
                    self.log_lost(&why_of(&fault_in(&err).unwrap_or(err)));
                    return Err(EwsError::NotKept {
                        undone: false,
                        why: "create-answer-lost".to_owned(),
                        invited: false,
                        wait: self.wait_left(),
                        answer: self.named.answer(),
                    });
                }
            },
        };
        self.confirmed = Some(Instant::now());
        Ok(created)
    }

    async fn send_create(&mut self, folder: &Folder<'_>, item_xml: &str, invite: bool) -> Told {
        self.requests += 1;
        let request = crate::soap::create_calendar_item(
            &folder.id,
            folder.change_key.as_deref(),
            item_xml,
            invite,
        );
        told(self.mailbox.post(request).await)
    }

    /// The event whose create told nothing, by the key it was sent under:
    /// looked for at once and once more after a wait, as the server may still
    /// be at it.
    async fn look_for(&mut self, folder: &Folder<'_>) -> Option<Created> {
        let key = self.event.key.as_deref()?;
        let mut pause = Duration::ZERO;
        for _ in 0..2 {
            if pause > self.pacing.max_wait {
                break;
            }
            self.waited += pause;
            tokio::time::sleep(pause).await;
            self.requests += 1;
            let request =
                crate::soap::find_item_by_key(&folder.id, folder.change_key.as_deref(), key);
            let answer = self.mailbox.post(request).await;
            pause = self.pacing.first_wait;
            if let Some((busy, Some(asked))) = busy_of(&answer) {
                self.note_wait(asked, busy);
                pause = asked;
            }
            if let Ok(Some(item)) = answer.and_then(|xml| found_item(&xml)) {
                tracing::info!(
                    target: "adapter_ews::write",
                    requests = self.requests,
                    "exchange event found after the answer to its creation was lost",
                );
                return Some(item.into());
            }
        }
        None
    }

    /// When the steps must be done: the budget from the confirmed create.
    fn settle_until(&self) -> Instant {
        self.confirmed.unwrap_or(self.started) + self.budget.settle
    }

    /// Delete, change, prove, invite, prove.
    async fn complete<D: TimeZone + Sync>(
        &mut self,
        device: &D,
        folder: &Folder<'_>,
        attendees_xml: &str,
    ) -> Result<Finished, Failure> {
        let settle_until = self.settle_until();
        // The control before: the series as Exchange stored it.
        let stored = match self.stored.take() {
            Some(stored) => stored,
            None => self.read_master(settle_until, "control").await?,
        };
        let (Some(rule), Some(first)) = (stored.recurrence.clone(), stored.start) else {
            return Err(Failure::new("control", "control"));
        };
        let day_zone = if stored.is_all_day {
            crate::mapping::all_day_zone(&stored)
        } else {
            None
        };
        let slot_of = |at: DateTime<Utc>| match &day_zone {
            Some(zone) => crate::mapping::all_day_anchor_in(at, Some(zone), device),
            None if stored.is_all_day => crate::mapping::all_day_anchor_in(at, None, device),
            None => at,
        };
        if self.resumed {
            // What the earlier try got done.
            let deleted = stored.deleted_occurrence_starts.iter();
            self.held = deleted.map(|&at| slot_of(at)).collect();
            self.told = stored.meeting_request_was_sent == Some(true);
            self.invited = self.told;
        } else if !stored.deleted_occurrence_starts.is_empty() {
            // Nothing is deleted yet in a series just made.
            return Err(Failure::new("control", "control"));
        }
        let first_slot = slot_of(first);
        let mut changes = Vec::new();
        for wanted in self.wanted {
            // Deleted already. A changed occurrence stands as an appointment
            // of its own then, made before its slot went, or somebody deleted
            // it since.
            let near = |&at: &DateTime<Utc>| (at - wanted.slot).abs() <= SLOT_TOLERANCE;
            if self.held.iter().any(near) {
                self.already.push(wanted.asked);
                continue;
            }
            // Before the series' first occurrence: nothing to delete (207).
            if wanted.slot < first_slot - SLOT_TOLERANCE {
                self.skip(wanted, "before-start")?;
                continue;
            }
            let candidate =
                crate::mapping::nominal_occurrence_index(&rule, first, wanted.slot).unwrap_or(1);
            match self
                .find(candidate, wanted.slot, &slot_of, settle_until)
                .await?
            {
                Found::At(index, stood) => match wanted.row {
                    Some(row) => changes.push(Placed {
                        index,
                        stood,
                        wanted,
                        row,
                    }),
                    None => {
                        self.delete(index, wanted, stood, &slot_of, settle_until)
                            .await?
                    }
                },
                Found::NotMade(where_) => self.skip(wanted, where_)?,
                // A slot this close to one deleted already: the same
                // occurrence, spelled apart.
                Found::Already if wanted.row.is_some() => self.skip(wanted, "deleted")?,
                Found::Already => {}
            }
        }
        // After the deletions, so that a deleted neighbour is in nobody's way.
        // One a neighbour blocks is tried again once that one has left. Where
        // none leaves any more, one becomes an appointment of its own
        // ([`to_leave`]), which may make room for the others.
        let length = self.event.end - self.event.start;
        let mut blocked = Vec::new();
        loop {
            let mut left = Vec::new();
            for placed in std::mem::take(&mut changes) {
                match self
                    .change(&placed, &stored, folder, device, settle_until)
                    .await?
                {
                    Changed::Stands { written } => {
                        self.changed += 1;
                        if written {
                            self.written.push(slot_of(placed.stood));
                        }
                        if !placed.way().is_zero() {
                            left.push(placed.stood);
                        }
                    }
                    Changed::CrossesANeighbour => blocked.push(placed),
                }
            }
            if left.is_empty() {
                let Some(at) = to_leave(&blocked, length) else {
                    break;
                };
                let out = blocked.remove(at);
                self.detach(&out, folder, device, settle_until).await?;
                self.delete(out.index, out.wanted, out.stood, &slot_of, settle_until)
                    .await?;
                left.push(out.stood);
            }
            (changes, blocked) = blocked
                .into_iter()
                .partition(|placed| left.iter().any(|&at| placed.passes(at, length)));
        }
        // The proof (208, 230): the series' deletions are exactly the ones
        // this run made, and every occurrence it wrote is a changed one of
        // the series. Silent when invitations follow, so a mismatch is
        // taken back before anyone hears of the series (225).
        let proof_until = settle_until + self.pacing.proof_borrow;
        let proved = self.read_master(proof_until, "after-control").await?;
        self.prove(&proved, &slot_of)?;
        if !self.invite || self.told {
            return Ok(Finished {
                change_key: proved.change_key,
                last_look_error: None,
            });
        }
        // A write that mails the invitees: only inside the steps' own time,
        // never in the time borrowed for the proof's read.
        let invited_key = self.send_invitation(attendees_xml, settle_until).await?;
        // The invitation wrote only the invitees; read once more that it
        // kept the deletions, and for the key it left.
        match self.read_master(proof_until, "after-control").await {
            Ok(last) => {
                self.prove(&last, &slot_of)?;
                Ok(Finished {
                    change_key: last.change_key,
                    last_look_error: None,
                })
            }
            // The deletions are proven and everyone is invited: taken back for
            // a look that was missed, the series would mail them all a
            // cancellation. It is kept, and the user told to check it (Toni,
            // 2026-12-22).
            Err(missed) if missed.unseen => {
                tracing::warn!(
                    target: "adapter_ews::write",
                    step = missed.step,
                    why = %missed.why,
                    "a new series was kept though the last look at it brought no answer",
                );
                let told = cal_core::Error::last_look_missed(
                    &missed.why,
                    self.wait_left(),
                    self.named.answer(),
                );
                Ok(Finished {
                    change_key: invited_key,
                    last_look_error: Some(told.to_write_error()),
                })
            }
            Err(gone) => Err(gone),
        }
    }

    /// Skip a deleted occurrence the series has none for (207, 266). A changed
    /// one is never skipped: the run stops.
    fn skip(&mut self, wanted: &Wanted<'_>, where_: &str) -> Result<(), Failure> {
        if wanted.row.is_some() {
            tracing::warn!(
                target: "adapter_ews::write",
                slot = %describe_slot(wanted),
                r#where = where_,
                "a changed occurrence has no place in the series",
            );
            return Err(Failure::new("change", "no-occurrence"));
        }
        self.skipped += 1;
        tracing::info!(
            target: "adapter_ews::write",
            slot = %describe_slot(wanted),
            r#where = where_,
            "a deleted occurrence the stored rule makes no occurrence at is skipped",
        );
        Ok(())
    }

    /// Post one request inside the time left until `until`, waiting out busy
    /// answers while they fit; a request that cannot be sent in time fails
    /// with [`cal_core::OUT_OF_TIME`].
    ///
    /// A write cut off halfway may have been made, so it goes out only where
    /// the slowest request so far would fit. A read goes out while any time is
    /// left, is sent again where its answer says nothing, and one that hangs is
    /// cut off at half that time, so that another one fits. As
    /// `series_steps::Run` sends its own.
    async fn send(
        &mut self,
        request: Soap<'_>,
        until: Instant,
        step: &'static str,
        must_send: bool,
    ) -> Result<EwsResult<String>, Failure> {
        let (body, read) = match request {
            Soap::Read(body) => (body, true),
            Soap::Write(body) => (body, false),
        };
        let mut attempt = 0u32;
        let mut first = true;
        // Whether the last answer was a busy one.
        let mut throttled = false;
        loop {
            let remaining = until.saturating_duration_since(Instant::now());
            let needed = if read { Duration::ZERO } else { self.slowest };
            let must_go = std::mem::take(&mut first) && must_send;
            let fits =
                !remaining.is_zero() && cal_core::may_send(remaining, Duration::ZERO, needed);
            if !must_go && !fits {
                return Err(Failure::for_now(step, self.out_of_time(throttled)));
            }
            let mut window = remaining;
            if read {
                window = window.min((remaining / 2).max(self.pacing.undo_floor));
            }
            if must_go {
                window = window.max(self.pacing.undo_floor);
            }
            self.requests += 1;
            let sent = Instant::now();
            let answer = tokio::time::timeout(window, self.mailbox.post(body.to_string())).await;
            let cut_off = answer.is_err();
            let answer = answer.unwrap_or_else(|_| Err(EwsError::Network("timed out".into())));
            // How long a read hung says nothing about the next request.
            if !read || !unanswered(&answer) {
                self.slowest = self.slowest.max(sent.elapsed());
            }
            // How long to wait before it is sent again, and what the step
            // hears where that does not fit.
            let busy = busy_of(&answer);
            throttled = busy.is_some();
            let (wait, last) = match busy {
                Some((busy, asked)) => {
                    if let Some(asked) = asked {
                        self.note_wait(asked, busy);
                    }
                    let last = Err(Failure::for_now(step, cal_core::PROVIDER_BUSY));
                    (asked.unwrap_or_else(|| self.back_off(attempt)), last)
                }
                None if read
                    && (unanswered(&answer) || says_server_failed(&answer) || garbled(&answer)) =>
                {
                    let last = if cut_off || says_server_failed(&answer) {
                        Err(Failure::for_now(step, self.out_of_time(false)))
                    } else {
                        Ok(answer)
                    };
                    (self.back_off(attempt), last)
                }
                None => return Ok(answer),
            };
            attempt += 1;
            let remaining = until.saturating_duration_since(Instant::now());
            let needed = if read { Duration::ZERO } else { self.slowest };
            if !cal_core::may_send(remaining, wait, needed) {
                return last;
            }
            self.retries += 1;
            self.waited += wait;
            if throttled {
                self.busy_waited += wait;
            }
            tokio::time::sleep(wait).await;
        }
    }

    /// The wait before the `attempt`th repeat: the first wait, doubled, up
    /// to the longest.
    fn back_off(&self, attempt: u32) -> Duration {
        self.pacing
            .first_wait
            .saturating_mul(1 << attempt.min(8))
            .min(self.pacing.max_wait)
    }

    /// Why a step that cannot be sent in time stops: the provider kept asking
    /// to wait — right before it, or for half the time to settle or more —,
    /// or the run was slow (decision 276).
    fn out_of_time(&self, after_busy: bool) -> &'static str {
        cal_core::out_of_time_reason(after_busy, self.busy_waited, self.budget)
    }

    /// The master as Exchange holds it now. A failure says it was not seen,
    /// except where Exchange says the series is gone.
    async fn read_master(
        &mut self,
        until: Instant,
        step: &'static str,
    ) -> Result<ParsedItem, Failure> {
        let body = crate::soap::get_calendar_items_with_recurrence(&[(self.master.clone(), None)]);
        let failed = |err: EwsError| {
            let failure = Failure::of(step, &err);
            if says_gone(&err) {
                failure
            } else {
                failure.of_a_look()
            }
        };
        let answer = self
            .send(Soap::Read(&body), until, step, false)
            .await
            .map_err(Failure::of_a_look)?;
        let xml = answer.map_err(failed)?;
        crate::soap::check_for_fault(&xml).map_err(failed)?;
        crate::mapping::parse_get_calendar_items_response(&xml)
            .ok()
            .and_then(|items| items.into_iter().find(|it| it.item_id == self.master))
            .ok_or_else(|| Failure::for_now(step, "unreadable").of_a_look())
    }

    /// The answer at `index`, read once per run.
    async fn probe(&mut self, index: u32, until: Instant) -> Result<Answer, Failure> {
        if let Some(&answer) = self.answers.get(&index) {
            return Ok(answer);
        }
        let body = crate::soap::get_occurrence_item(&self.master, None, index);
        let told = self.send(Soap::Read(&body), until, "probe", false).await?;
        let answer = told.as_deref().map_or(Answer::Unreadable, probe_answer);
        if matches!(answer, Answer::Unreadable) {
            // Turned down for good: the next try would hear the same.
            let err = told
                .and_then(|xml| crate::soap::check_for_fault(&xml))
                .err();
            if let Some(err) = err.filter(|err| !may_pass(err)) {
                return Err(Failure::of("probe", &err));
            }
        }
        if !matches!(answer, Answer::Busy(_) | Answer::Unreadable) {
            self.answers.insert(index, answer);
        }
        Ok(answer)
    }

    /// Find the occurrence at `slot`. What every answer of the run says is
    /// kept as two bounds: the last index known to stand before the slot and
    /// the first known to stand after it, or past the series' end. The next
    /// index read lies between them, guessed from the spacing of the
    /// occurrences read so far: the UTC guess `candidate` can be off by a
    /// step, or by many where Exchange's pattern counts occurrences the RFC
    /// expansion skips (a series on the 31st has one on the last day of every
    /// shorter month). Two bounds next to each other with none at the slot, or
    /// the series' first occurrence after it, mean the stored rule makes none
    /// there (207, 266).
    async fn find(
        &mut self,
        candidate: u32,
        slot: DateTime<Utc>,
        slot_of: &impl Fn(DateTime<Utc>) -> DateTime<Utc>,
        until: Instant,
    ) -> Result<Found, Failure> {
        /// The most occurrences one slot reads, besides those deleted before
        /// the run; the budget ends it sooner.
        const MAX_PROBES: usize = 64;
        let mut bounds = Bounds::default();
        // What this run read already, for other slots, counts too.
        let known: Vec<(u32, Answer)> = self.answers.iter().map(|(&i, &a)| (i, a)).collect();
        for (index, answer) in known {
            match self.place_of(index, answer, slot, slot_of)? {
                Place::Match(start) => return Ok(Found::At(index, start)),
                Place::Already => return Ok(Found::Already),
                place => bounds.note(index, place),
            }
        }
        for _ in 0..MAX_PROBES + self.held.len() {
            if let Some(found) = bounds.decided()? {
                return Ok(found);
            }
            let index = bounds.next(candidate, slot);
            let answer = self.probe(index, until).await?;
            match self.place_of(index, answer, slot, slot_of)? {
                Place::Match(start) => return Ok(Found::At(index, start)),
                Place::Already => return Ok(Found::Already),
                place => bounds.note(index, place),
            }
        }
        Err(Failure::new("probe", "no-occurrence"))
    }

    /// Where the occurrence at `index` stands against `slot`, by its answer.
    fn place_of(
        &self,
        index: u32,
        answer: Answer,
        slot: DateTime<Utc>,
        slot_of: &impl Fn(DateTime<Utc>) -> DateTime<Utc>,
    ) -> Result<Place, Failure> {
        let side = |stood: DateTime<Utc>| {
            if stood < slot {
                Place::Before(stood)
            } else {
                Place::After(Some(stood))
            }
        };
        Ok(match answer {
            Answer::At(start) => {
                let stood = slot_of(start);
                if (stood - slot).abs() <= SLOT_TOLERANCE {
                    Place::Match(start)
                } else {
                    side(stood)
                }
            }
            Answer::Deleted => match self.deleted.get(&index) {
                // Deleted by this run, for a slot this close: done already.
                Some(done) if (slot_of(done.stood) - slot).abs() <= SLOT_TOLERANCE => {
                    Place::Already
                }
                // Deleted by this run: it stood where Exchange said.
                Some(done) => side(slot_of(done.stood)),
                // Deleted before this run began: no answer says where it stood.
                None if self.resumed => Place::Blind,
                // A fresh series has no deletion this run did not make.
                None => return Err(Failure::new("probe", "foreign-deletion")),
            },
            Answer::PastEnd => Place::After(None),
            Answer::Busy(_) | Answer::Unreadable => {
                return Err(Failure::for_now("probe", "unreadable"))
            }
        })
    }

    /// The occurrence `row` stands in for, as the new series made it, and what
    /// is left to write for it to be `row`: the update, `None` where nothing.
    async fn plan_change<D: TimeZone + Sync>(
        &mut self,
        placed: &Placed<'_>,
        series: &ParsedItem,
        folder: &Folder<'_>,
        device: &D,
        until: Instant,
    ) -> Result<Option<String>, Failure> {
        let step = "change";
        let body = crate::soap::get_occurrence_content(&self.master, placed.index);
        let failed = |err: EwsError| Failure::of(step, &err);
        // What cannot be written now cannot be next time either.
        let refused = |err: EwsError| Failure::new(step, why_of(&err));
        let xml = self
            .send(Soap::Read(&body), until, step, false)
            .await?
            .map_err(failed)?;
        crate::soap::check_for_fault(&xml).map_err(failed)?;
        let mut item = crate::mapping::parse_get_calendar_items_response(&xml)
            .ok()
            .and_then(|items| items.into_iter().next())
            .ok_or_else(|| Failure::for_now(step, "unreadable"))?;
        // Read and written in its series' zone, as every occurrence is.
        item.take_series_zones(&crate::mapping::SeriesZones::of(series));
        let zones = crate::mapping::StoredZones::of(&item);
        let (id, change_key) = (item.item_id.clone(), item.change_key.clone());
        let holds = crate::mapping::to_event(item, folder.calendar_id).map_err(refused)?;
        // The one reminder Exchange keeps: only another one is a change.
        let reminder = crate::mapping::kept_reminder;
        let reminders = if reminder(&placed.row.reminders) == reminder(&holds.reminders) {
            // The update below never sees the others, so they are named here.
            crate::mapping::name_reminders_left_out(&placed.row.reminders);
            holds.reminders.clone()
        } else {
            placed.row.reminders.clone()
        };
        let row = Event {
            // The whole row is written, not an edit of it; the guests only
            // where they are others.
            keep_fields: Vec::new(),
            reminders,
            keep_attendees: cal_core::attendee::same_invitees(
                &placed.row.attendees,
                &holds.attendees,
            ),
            clear_attendees: placed.row.attendees.is_empty() && !holds.attendees.is_empty(),
            recurrence: None,
            ..placed.row.clone()
        };
        let mut plan = crate::mapping::plan_update_in(
            &row,
            Some(&holds),
            &zones,
            folder.server_zones,
            EventIdKind::Exception,
            device,
        )
        .map_err(refused)?;
        // An update never takes a description away; the series' own is not
        // this occurrence's.
        let blank = |text: &Option<String>| text.as_deref().is_none_or(|t| t.trim().is_empty());
        if blank(&row.description) && !blank(&holds.description) {
            crate::mapping::push_set_body(&mut plan.set, "");
        }
        if plan.set.is_empty() && plan.del.is_empty() {
            return Ok(None);
        }
        Ok(Some(crate::soap::update_calendar_item(
            &id,
            change_key.as_deref(),
            &plan.set,
            &plan.del,
            false,
        )))
    }

    /// Make one occurrence what the request has it as, silently (225). It is
    /// read before each write, so one whose answer was lost is only sent again
    /// where it was not made.
    async fn change<D: TimeZone + Sync>(
        &mut self,
        placed: &Placed<'_>,
        series: &ParsedItem,
        folder: &Folder<'_>,
        device: &D,
        until: Instant,
    ) -> Result<Changed, Failure> {
        let step = "change";
        let mut unsure = Failure::for_now(step, "unsure");
        for sent in 0..3 {
            let Some(body) = self
                .plan_change(placed, series, folder, device, until)
                .await?
            else {
                return Ok(Changed::Stands { written: sent > 0 });
            };
            let answer = self.send(Soap::Write(&body), until, step, false).await?;
            match write_outcome(answer) {
                Ok(()) => return Ok(Changed::Stands { written: true }),
                Err(EwsError::Soap { code, .. }) if crosses_a_neighbour(&code) => {
                    return Ok(Changed::CrossesANeighbour)
                }
                Err(err) => {
                    let key_moved = matches!(&err, EwsError::Soap { code, .. }
                        if CHANGE_KEY_CODES.contains(&bare_code(code)));
                    let failure = Failure::of(step, &err);
                    if !key_moved && !write_may_be_made(&err) {
                        return Err(failure);
                    }
                    self.retries += 1;
                    unsure = failure;
                }
            }
        }
        Err(unsure)
    }

    /// Create a changed occurrence as an appointment of its own, silently: the
    /// series cannot hold it where it stands. It has a key made of the series'
    /// and its slot, by which one an earlier try made, or whose answer was
    /// lost, is found.
    async fn detach<D: TimeZone + Sync>(
        &mut self,
        out: &Placed<'_>,
        folder: &Folder<'_>,
        device: &D,
        until: Instant,
    ) -> Result<(), Failure> {
        let step = "detach";
        let key = self.event.key.as_ref();
        let key = key.map(|key| format!("{key}/{}", describe_slot(out.wanted)));
        // Also a first try may find one: of a try that was taken back, but for this.
        if let (true, Some(key)) = (self.resumed || self.keyed, &key) {
            if let Some(id) = self.single_under(key, folder, until).await? {
                self.singles.push(id);
                return Ok(());
            }
        }
        let mut single = crate::api::single_of(out.row);
        single.key = key.clone();
        let item_xml =
            crate::mapping::new_event_to_calendar_item_xml_in(&single, folder.server_zones, device)
                .map_err(|err| Failure::new(step, why_of(&err)))?;
        let body = crate::soap::create_calendar_item(
            &folder.id,
            folder.change_key.as_deref(),
            &item_xml,
            false,
        );
        let answer = self.send(Soap::Write(&body), until, step, false).await?;
        let made = answer.and_then(|xml| {
            crate::soap::check_for_fault(&xml)?;
            crate::mapping::parse_first_item_id(&xml)
        });
        match made {
            Ok(item) => {
                tracing::info!(
                    target: "adapter_ews::write",
                    "a changed occurrence its neighbours left no room for became an appointment of its own",
                );
                self.singles.push(item.id);
                Ok(())
            }
            Err(err) => {
                let refused = crate::turned_down_whole(&err) || crate::names_sign_in_or_gone(&err);
                let lost =
                    !refused && (write_may_be_made(&err) || matches!(err, EwsError::Protocol(_)));
                if let (true, Some(key)) = (lost, &key) {
                    if let Ok(Some(id)) = self.single_under(key, folder, until).await {
                        self.singles.push(id);
                        return Ok(());
                    }
                }
                self.single_lost = lost;
                Err(Failure::of(step, &err))
            }
        }
    }

    /// The appointment made under `key`; `None` where none stands.
    async fn single_under(
        &mut self,
        key: &str,
        folder: &Folder<'_>,
        until: Instant,
    ) -> Result<Option<String>, Failure> {
        let step = "detach";
        let body = crate::soap::find_item_by_key(&folder.id, folder.change_key.as_deref(), key);
        let answer = self.send(Soap::Read(&body), until, step, false).await?;
        let found = answer.and_then(|xml| found_item(&xml));
        let found = found.map_err(|err| Failure::of(step, &err))?;
        Ok(found.map(|item| item.id))
    }

    /// Delete the occurrence at `index` again, silently (225).
    async fn delete(
        &mut self,
        index: u32,
        wanted: &Wanted<'_>,
        stood: DateTime<Utc>,
        slot_of: &impl Fn(DateTime<Utc>) -> DateTime<Utc>,
        until: Instant,
    ) -> Result<(), Failure> {
        let mut change_key: Option<String> = None;
        let mut resent = false;
        loop {
            let body = crate::soap::delete_occurrence_item(
                &self.master,
                change_key.as_deref(),
                index,
                false,
            );
            let answer = self
                .send(Soap::Write(&body), until, "delete", false)
                .await?;
            match write_outcome(answer) {
                Ok(()) => break,
                Err(EwsError::Soap { code, .. })
                    if CHANGE_KEY_CODES.contains(&bare_code(&code)) && !resent =>
                {
                    // Read the series for its key and send it once more.
                    resent = true;
                    self.retries += 1;
                    let master = self.read_master(until, "delete").await?;
                    change_key = master.change_key;
                }
                Err(err) if write_may_be_made(&err) => {
                    // The answer may be lost after the delete was made: the
                    // occurrence itself says.
                    self.answers.remove(&index);
                    match self.probe(index, until).await? {
                        Answer::Deleted => break,
                        Answer::At(start) if slot_of(start) == slot_of(stood) && !resent => {
                            resent = true;
                            self.retries += 1;
                            self.answers.remove(&index);
                        }
                        _ => return Err(Failure::of("delete", &err)),
                    }
                }
                // Somebody deleted it since it was read: as asked. In a series just
                // made nobody did.
                Err(EwsError::Soap { code, .. })
                    if self.resumed && bare_code(&code) == crate::api::DELETED_OCCURRENCE =>
                {
                    break
                }
                Err(err) => return Err(Failure::of("delete", &err)),
            }
        }
        self.answers.insert(index, Answer::Deleted);
        self.deleted.insert(
            index,
            Deleted {
                asked: wanted.asked,
                stood,
            },
        );
        Ok(())
    }

    /// The series' deletions are exactly the ones this run made, slot for
    /// slot: no more (a wrong date deleted, one someone else made) and no
    /// fewer (a delete Exchange answered but did not make). And every
    /// occurrence this run wrote is among its changed ones; what each says is
    /// not read again. One an earlier try made has stood for a while: somebody
    /// may have deleted more of it.
    fn prove(
        &self,
        master: &ParsedItem,
        slot_of: &impl Fn(DateTime<Utc>) -> DateTime<Utc>,
    ) -> Result<(), Failure> {
        let own = self.deleted.values().map(|d| slot_of(d.stood));
        let mut made: Vec<DateTime<Utc>> = own.chain(self.held.iter().copied()).collect();
        let mut held: Vec<DateTime<Utc>> = master
            .deleted_occurrence_starts
            .iter()
            .map(|&at| slot_of(at))
            .collect();
        made.sort();
        held.sort();
        let near = |a: DateTime<Utc>, b: DateTime<Utc>| (a - b).abs() <= SLOT_TOLERANCE;
        let same = if self.resumed {
            made.iter()
                .all(|&slot| held.iter().any(|&at| near(at, slot)))
        } else {
            made.len() == held.len() && made.iter().zip(&held).all(|(a, b)| near(*a, *b))
        };
        let changed = |slot: DateTime<Utc>| {
            let mut stand = master.modified_occurrences.iter();
            stand.any(|one| near(slot_of(one.original_start), slot))
        };
        let missing = self.written.iter().filter(|&&slot| !changed(slot)).count();
        if same && missing == 0 {
            Ok(())
        } else {
            tracing::warn!(
                target: "adapter_ews::write",
                made = made.len(),
                held = held.len(),
                written = self.written.len(),
                missing,
                "the series' deleted and changed occurrences are not the ones written",
            );
            Err(Failure::new("control", "after-control"))
        }
    }

    /// The one invitation (225): the invitees written again as they are,
    /// sent to all of them. Nothing else is written — a new start and end,
    /// zone or pattern would make Exchange drop the deletions (246-253).
    /// The series' new ChangeKey, where the answer names it.
    async fn send_invitation(
        &mut self,
        attendees_xml: &str,
        until: Instant,
    ) -> Result<Option<String>, Failure> {
        let set = format!(
            "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:RequiredAttendees\"/>\n              <t:CalendarItem>\n{attendees_xml}              </t:CalendarItem>\n            </t:SetItemField>\n"
        );
        let body = crate::soap::update_calendar_item(&self.master, None, &set, "", true);
        // Not sent in time, or only ever answered busy: Exchange processed
        // nothing, and no invitation went out.
        let step = cal_core::INVITATION;
        let answer = self.send(Soap::Write(&body), until, step, false).await?;
        let change_key = answer
            .as_deref()
            .ok()
            .and_then(|xml| crate::mapping::parse_first_item_id(xml).ok())
            .and_then(|item| item.change_key);
        match write_outcome(answer) {
            Ok(()) => {
                self.invited = true;
                Ok(change_key)
            }
            Err(err) => {
                // Turned down whole, never sent, or refused for the sign-in or
                // a gone item: nothing went out (264). Any other failure may
                // come after the mail left — a meeting update can save, send
                // and then fail, and a lost answer says nothing either way.
                self.invited = !(crate::turned_down_whole(&err)
                    || crate::names_sign_in_or_gone(&err)
                    || matches!(err, EwsError::Unreached(_) | EwsError::NotBuilt(_)));
                tracing::info!(
                    target: "adapter_ews::write",
                    why = %why_of(&err),
                    "the invitation of a new series failed"
                );
                Err(Failure {
                    later: may_pass(&err),
                    ..Failure::new(step, step)
                })
            }
        }
    }

    /// End a series one of whose steps failed: it is taken back, or left as
    /// far as it got for a later try ([`cal_core::left_for_later`]). One an
    /// earlier try made is never taken back. Inviting is the last step, and
    /// the series itself says whether it was made.
    async fn stop(&mut self, failure: Failure) -> EwsError {
        let goes_on = cal_core::left_for_later(self.keyed, self.resumed, failure.later, false);
        if !goes_on && !self.resumed {
            return self.take_back(failure).await;
        }
        tracing::warn!(
            target: "adapter_ews::write",
            asked = self.wanted.len(),
            past = self.past.len(),
            already = self.already.len(),
            deleted = self.deleted.len(),
            changed = self.changed,
            skipped = self.skipped,
            step = failure.step,
            why = %failure.why,
            invited = self.invited,
            resumed = self.resumed,
            goes_on,
            requests = self.requests,
            retries = self.retries,
            waited_ms = self.waited.as_millis() as u64,
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            "exchange series left unfinished: a step failed",
        );
        if !goes_on {
            return EwsError::Unfinished { why: failure.why };
        }
        EwsError::NotKept {
            undone: false,
            why: failure.why,
            invited: self.invited,
            wait: self.wait_left(),
            answer: self.named.answer(),
        }
    }

    /// Delete the new series again (203), inside the time kept for it, and
    /// say what stands.
    async fn take_back(&mut self, failure: Failure) -> EwsError {
        let failed_at = Instant::now();
        let confirmed = self.confirmed.unwrap_or(self.started);
        let until =
            (failed_at + self.budget.undo).min(confirmed + self.budget.settle + self.budget.undo);
        // The invitees hear of the take-back exactly when they may have heard
        // of the series (212, 264).
        let body = crate::soap::delete_calendar_item(&self.master, None, self.invited);
        let read = crate::soap::get_calendar_items_with_recurrence(&[(self.master.clone(), None)]);
        let mut undone = false;
        // A wait Exchange named that fits the time kept is sat out first
        // (G4); a longer one is not, and the first delete goes out at once.
        self.sit_out_before_take_back(until).await;
        // The first delete and the first read that confirms it are sent
        // whatever the budget says (226); a busy answer is waited out inside
        // it (critique 6).
        let mut first_delete = true;
        let mut first_read = true;
        for _ in 0..3 {
            let Ok(answer) = self
                .send(Soap::Write(&body), until, "take-back", first_delete)
                .await
            else {
                break;
            };
            first_delete = false;
            match write_outcome(answer) {
                Ok(()) => {
                    undone = true;
                    break;
                }
                Err(EwsError::Soap { code, .. }) if bare_code(&code) == "ErrorItemNotFound" => {
                    undone = true;
                    break;
                }
                Err(_) => {
                    // The answer may be lost after the delete was made: the
                    // series says. Exchange gives a series moved to Deleted
                    // Items a new id, so the old one is not found.
                    let Ok(answer) = self
                        .send(Soap::Read(&read), until, "take-back", first_read)
                        .await
                    else {
                        break;
                    };
                    first_read = false;
                    match answer.and_then(|xml| crate::soap::check_for_fault(&xml)) {
                        Err(EwsError::Soap { code, .. })
                            if bare_code(&code) == "ErrorItemNotFound" =>
                        {
                            undone = true;
                            break;
                        }
                        // Still there: delete it once more.
                        Ok(()) => continue,
                        Err(_) => break,
                    }
                }
            }
        }
        undone &= !self.single_lost;
        for single in std::mem::take(&mut self.singles) {
            let body = crate::soap::delete_calendar_item(&single, None, false);
            let mut gone = false;
            // Sent once more where the answer was lost: one deleted already
            // is answered as not found.
            for _ in 0..2 {
                let sent = self.send(Soap::Write(&body), until, "take-back", false);
                let Ok(answer) = sent.await else { break };
                gone = match write_outcome(answer) {
                    Ok(()) => true,
                    Err(err) => says_gone(&err),
                };
                if gone {
                    break;
                }
            }
            undone &= gone;
        }
        tracing::warn!(
            target: "adapter_ews::write",
            asked = self.wanted.len(),
            past = self.past.len(),
            deleted = self.deleted.len(),
            changed = self.changed,
            skipped = self.skipped,
            step = failure.step,
            why = %failure.why,
            invited = self.invited,
            undo = if undone { "done" } else { "failed" },
            requests = self.requests,
            retries = self.retries,
            waited_ms = self.waited.as_millis() as u64,
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            "exchange series taken back: a step failed",
        );
        EwsError::NotKept {
            undone,
            why: failure.why,
            invited: self.invited,
            wait: self.wait_left(),
            answer: self.named.answer(),
        }
    }

    /// The create's answer was lost: nothing is taken back, so this is the
    /// line a "may stand" is read by. `why` in the grammar of the take-back's.
    fn log_lost(&self, why: &str) {
        tracing::warn!(
            target: "adapter_ews::write",
            step = "create",
            why,
            asked = self.wanted.len(),
            past = self.past.len(),
            requests = self.requests,
            retries = self.retries,
            waited_ms = self.waited.as_millis() as u64,
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            "exchange series may stand: the answer to its creation was lost",
        );
    }

    fn log_success(&self) {
        let slots = self
            .wanted
            .iter()
            .map(|w| {
                let done = self.already.contains(&w.asked)
                    || self.deleted.values().any(|d| d.asked == w.asked);
                let what = match w.row {
                    Some(_) if done => "detached",
                    Some(_) => "changed",
                    None if done => "deleted",
                    None => "skipped",
                };
                format!("{} {what}", describe_slot(w))
            })
            .collect::<Vec<_>>()
            .join(", ");
        tracing::info!(
            target: "adapter_ews::write",
            asked = self.wanted.len(),
            past = self.past.len(),
            deleted = self.deleted.len(),
            changed = self.changed,
            skipped = self.skipped,
            notify = self.invite,
            resumed = self.resumed,
            already = self.already.len(),
            all_day = self.event.all_day,
            requests = self.requests,
            retries = self.retries,
            waited_ms = self.waited.as_millis() as u64,
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            %slots,
            "exchange series created; its deleted and changed occurrences written one by one",
        );
    }
}

/// Where [`Run::find`] found an occurrence, or why there is none.
enum Found {
    At(u32, DateTime<Utc>),
    NotMade(&'static str),
    /// Deleted already in this run, for another slot as close.
    Already,
}

/// Where an occurrence stands against the slot [`Run::find`] looks for.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// At the slot: this is it.
    Match(DateTime<Utc>),
    /// Deleted by this run already, for a slot as close.
    Already,
    Before(DateTime<Utc>),
    /// After the slot, or past the series' end (`None`).
    After(Option<DateTime<Utc>>),
    /// Deleted before this run began: no answer says where it stood.
    Blind,
}

/// What [`Run::find`] knows of the occurrences around a slot.
#[derive(Debug, Default)]
struct Bounds {
    /// The last index known to stand before the slot, and where.
    before: Option<(u32, DateTime<Utc>)>,
    /// The first index known to stand after it, and where (`None`: past the
    /// series' end).
    after: Option<(u32, Option<DateTime<Utc>>)>,
    /// Every occurrence read and where it stood, for the spacing.
    points: Vec<(u32, DateTime<Utc>)>,
    /// Every index answered, past the end included.
    read: std::collections::BTreeSet<u32>,
    /// Those deleted before this run began ([`Place::Blind`]).
    blind: std::collections::BTreeSet<u32>,
}

impl Bounds {
    fn note(&mut self, index: u32, place: Place) {
        self.read.insert(index);
        match place {
            Place::Before(stood) => {
                self.points.push((index, stood));
                if self.before.is_none_or(|(at, _)| index > at) {
                    self.before = Some((index, stood));
                }
            }
            Place::After(stood) => {
                if let Some(stood) = stood {
                    self.points.push((index, stood));
                }
                if self.after.is_none_or(|(at, _)| index < at) {
                    self.after = Some((index, stood));
                }
            }
            Place::Blind => {
                self.blind.insert(index);
            }
            Place::Match(_) | Place::Already => {}
        }
    }

    /// The answer, where the bounds give one: next to each other, or with
    /// only occurrences deleted earlier between them, and none at the slot,
    /// the rule makes none there.
    fn decided(&self) -> Result<Option<Found>, Failure> {
        let low = self.before.map_or(0, |(at, _)| at);
        let Some((high, stood)) = self.after else {
            return Ok(None);
        };
        if high <= low {
            // Answers that contradict each other: nothing can be trusted.
            return Err(Failure::new("probe", "no-occurrence"));
        }
        if !(low + 1..high).all(|at| self.blind.contains(&at)) {
            return Ok(None);
        }
        Ok(Some(Found::NotMade(if low == 0 {
            "before-start"
        } else if stood.is_none() {
            "after-end"
        } else {
            "off-pattern"
        })))
    }

    /// The average time between occurrences around `index`, from the points
    /// read: between the two nearest on one side of it.
    fn spacing_near(&self, index: u32, upward: bool) -> Option<i64> {
        let mut side: Vec<&(u32, DateTime<Utc>)> = self
            .points
            .iter()
            .filter(|(at, _)| if upward { *at <= index } else { *at >= index })
            .collect();
        side.sort_by_key(|(at, _)| if upward { u32::MAX - *at } else { *at });
        let [(a, sa), (b, sb), ..] = side.as_slice() else {
            return None;
        };
        let steps = i64::from(a.abs_diff(*b));
        let seconds = (*sa - *sb).num_seconds().abs();
        (steps > 0 && seconds > 0).then(|| seconds / steps)
    }

    /// The index to read next: the guess, or the nearest one between the
    /// bounds that was not deleted earlier.
    fn next(&self, candidate: u32, slot: DateTime<Utc>) -> u32 {
        let guess = self.guess(candidate, slot);
        if !self.blind.contains(&guess) {
            return guess;
        }
        let low = self.before.map_or(0, |(at, _)| at);
        let high = self.after.map_or(u32::MAX, |(at, _)| at);
        let free = |at: &u32| !self.blind.contains(at);
        let up = (guess.saturating_add(1)..high).find(free);
        up.or_else(|| (low + 1..guess).rev().find(free))
            .unwrap_or(guess)
    }

    /// Strictly between the bounds, from the spacing of the occurrences read;
    /// `candidate` while nothing is known.
    fn guess(&self, candidate: u32, slot: DateTime<Utc>) -> u32 {
        let low = self.before.map_or(0, |(at, _)| at);
        let high = self.after.map(|(at, _)| at);
        let clamp = |index: i64| -> u32 {
            let floor = i64::from(low) + 1;
            let ceiling = high.map_or(i64::from(u32::MAX), |h| i64::from(h) - 1);
            u32::try_from(index.clamp(floor, ceiling.max(floor))).unwrap_or(u32::MAX)
        };
        // The guess for this slot first, while it lies between the bounds and
        // no answer said anything about it yet.
        let candidate = candidate.max(1);
        if candidate > low && high.is_none_or(|h| candidate < h) && !self.read.contains(&candidate)
        {
            return candidate;
        }
        match (self.before, self.after) {
            (None, None) => candidate,
            // Only what comes before is known: on from the last one, by as
            // many occurrences as fit between it and the slot.
            (Some((at, stood)), None) => {
                let gap = self
                    .spacing_near(at, true)
                    .map_or(1, |spacing| ((slot - stood).num_seconds() / spacing).max(1));
                clamp(i64::from(at) + gap)
            }
            // Only what comes after is known: back from the first one.
            (None, Some((at, Some(stood)))) => {
                let gap = self
                    .spacing_near(at, false)
                    .map_or(1, |spacing| ((stood - slot).num_seconds() / spacing).max(1));
                clamp(i64::from(at) - gap)
            }
            // The end is past, nothing before known: halfway back.
            (None, Some((at, None))) => clamp(i64::from(at / 2)),
            // Both known: where the slot falls between them, by their times.
            (Some((lo, lo_at)), Some((hi, Some(hi_at)))) => {
                let span = (hi_at - lo_at).num_seconds().max(1);
                let into = (slot - lo_at).num_seconds().max(0);
                clamp(i64::from(lo) + (i64::from(hi - lo) * into / span).max(1))
            }
            // The end is past and the last one before known: halfway between
            // them. The spacing put the read past the end in the first place,
            // and from there it would only step back one at a time.
            (Some((lo, _)), Some((hi, None))) => clamp(i64::from(lo + (hi - lo) / 2)),
        }
    }
}

/// A slot as the log names it: an instant, or for an all-day series the day
/// the run read it as, on the device. No id ever: the log is the user's to
/// share.
fn describe_slot(wanted: &Wanted) -> String {
    match wanted.day {
        Some(day) => day.to_string(),
        None => wanted
            .asked
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    }
}

#[cfg(test)]
mod tests {
    //! The flow against a scripted mailbox: a model of one series that
    //! answers each request as Exchange would, and faults a test injects by
    //! the kind of request and how many of that kind came before.
    use super::*;
    use cal_core::{BusyDetail, EventRecurrence};
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    /// What one request does instead of being answered.
    #[derive(Debug, Clone)]
    enum Fault {
        /// Answer that the server is busy, with this back-off in ms.
        Busy(Option<u64>),
        /// The same, as a SOAP fault sent with HTTP 500.
        BusyAs500(Option<u64>),
        /// Answer HTTP 429, with this `Retry-After` in ms: the client turns
        /// it into [`EwsError::Busy`] before the step sees it.
        TooMany(Option<u64>),
        /// Make the change, then lose the answer.
        LostAfter,
        /// Never reach the server.
        Unreached,
        /// Never be built.
        NotBuilt,
        /// Answer a per-item SOAP error with this code.
        Soap(&'static str),
        /// Answer this HTTP status, without making the change.
        Http(u16),
        /// Answer HTTP 500 with a SOAP fault of this code, without making the
        /// change.
        SoapIn500(&'static str),
        /// Answer this HTTP status after a while, without making the change.
        SlowHttp(u16, Duration),
        /// Answer only after this long.
        Slow(Duration),
        /// Answer success, but delete or change nothing.
        Pretend,
        /// Answer HTTP 200 with an empty body, without making the change: a
        /// body lost on the way.
        Empty,
        /// Make the change, then answer HTTP 200 with a body no XML reader
        /// takes: a proxy's page.
        Garbled,
        /// Delete this index instead of the one asked.
        Other(u32),
        /// Somebody deleted the occurrence just before.
        DeletedBefore,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Create,
        Read,
        Probe,
        DeleteOccurrence,
        /// Reads what an occurrence holds, before it is changed.
        Content,
        Change,
        /// Creates an appointment of its own.
        Single,
        DeleteSingle,
        Invite,
        DeleteSeries,
        /// Looks for what was created under a key.
        Find,
    }

    fn kind_of(body: &str) -> Kind {
        if body.contains("<m:FindItem") {
            Kind::Find
        } else if body.contains("<m:CreateItem") {
            if body.contains("<t:Recurrence>") {
                Kind::Create
            } else {
                Kind::Single
            }
        } else if body.contains("<m:UpdateItem") {
            if body.contains("Id=\"OCC") {
                Kind::Change
            } else {
                Kind::Invite
            }
        } else if body.contains("<m:DeleteItem") && body.contains("OccurrenceItemId") {
            Kind::DeleteOccurrence
        } else if body.contains("<m:DeleteItem") && body.contains("Id=\"SINGLE") {
            Kind::DeleteSingle
        } else if body.contains("<m:DeleteItem") {
            Kind::DeleteSeries
        } else if body.contains("OccurrenceItemId") && body.contains("item:Body") {
            Kind::Content
        } else if body.contains("OccurrenceItemId") {
            Kind::Probe
        } else {
            Kind::Read
        }
    }

    /// The series Exchange stores, as a GetItem shows it.
    #[derive(Debug, Clone)]
    struct Shape {
        /// Its occurrences' slots, InstanceIndex 1 first.
        slots: Vec<DateTime<Utc>>,
        length: chrono::Duration,
        all_day: bool,
        pattern: &'static str,
        start_date: &'static str,
        start_zone: &'static str,
        end_zone: &'static str,
    }

    /// Mondays at 09:00 UTC from 2 November 2026, six of them, in W. Europe.
    fn mondays() -> Shape {
        Shape {
            slots: weekly(at("2026-11-02T09:00:00Z"), 6),
            length: chrono::Duration::hours(1),
            all_day: false,
            pattern: "<t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek><t:FirstDayOfWeek>Monday</t:FirstDayOfWeek></t:WeeklyRecurrence>",
            start_date: "2026-11-02+01:00",
            start_zone: "W. Europe Standard Time",
            end_zone: "W. Europe Standard Time",
        }
    }

    fn weekly(first: DateTime<Utc>, count: usize) -> Vec<DateTime<Utc>> {
        (0..count)
            .map(|i| first + chrono::Duration::weeks(i as i64))
            .collect()
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn between(body: &str, from: &str, to: &str) -> Option<String> {
        let start = body.find(from)? + from.len();
        Some(body[start..].split(to).next()?.to_owned())
    }

    fn zulu(at: DateTime<Utc>) -> String {
        at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
    }

    fn envelope(inner: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>{inner}</s:Body>
</s:Envelope>"#
        )
    }

    fn item_error(response: &str, code: &str) -> String {
        envelope(&format!(
            r#"<m:{response}><m:ResponseMessages>
    <m:{response}Message ResponseClass="Error">
      <m:MessageText>{code}</m:MessageText>
      <m:ResponseCode>{code}</m:ResponseCode>
    </m:{response}Message>
  </m:ResponseMessages></m:{response}>"#
        ))
    }

    fn busy(back_off: Option<u64>) -> String {
        let detail = back_off
            .map(|ms| {
                format!(r#"<m:MessageXml><t:Value Name="BackOffMilliseconds">{ms}</t:Value></m:MessageXml>"#)
            })
            .unwrap_or_default();
        envelope(&format!(
            r#"<m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Error">
      <m:MessageText>The server cannot service this request right now.</m:MessageText>
      <m:ResponseCode>ErrorServerBusy</m:ResponseCode>{detail}
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse>"#
        ))
    }

    fn busy_fault(back_off: Option<u64>) -> String {
        let detail = back_off
            .map(|ms| format!(r#"<t:Value Name="BackOffMilliseconds">{ms}</t:Value>"#))
            .unwrap_or_default();
        envelope(&format!(
            r#"<s:Fault><faultcode xmlns:a="http://schemas.microsoft.com/exchange/services/2006/types">a:ErrorServerBusy</faultcode>
      <faultstring>The server cannot service this request right now.</faultstring>
      <detail><e:ResponseCode xmlns:e="http://schemas.microsoft.com/exchange/services/2006/errors">ErrorServerBusy</e:ResponseCode>
      <e:MessageXml xmlns:e="http://schemas.microsoft.com/exchange/services/2006/errors">{detail}</e:MessageXml></detail></s:Fault>"#
        ))
    }

    fn success(response: &str, items: &str) -> String {
        envelope(&format!(
            r#"<m:{response}><m:ResponseMessages>
    <m:{response}Message ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>{items}
    </m:{response}Message>
  </m:ResponseMessages></m:{response}>"#
        ))
    }

    struct State {
        shape: Shape,
        exists: bool,
        /// Bumped by every change, as Exchange bumps the ChangeKey.
        version: u32,
        deleted: BTreeSet<u32>,
        /// The occurrences changed, by index: title, description, start, end.
        /// The series lists them as `ModifiedOccurrences`.
        changed: BTreeMap<u32, (String, String, DateTime<Utc>, DateTime<Utc>)>,
        /// How many appointments of their own stand, and were ever created.
        singles: (u32, u32),
        /// The guests the series was created with, as sent.
        guests: Option<String>,
        /// What stands under a key: the key, the item's id and ChangeKey.
        keyed: Vec<(String, String, String)>,
        /// How often the guests of the series were invited.
        invitations: u32,
        faults: Vec<(Kind, usize, Fault)>,
        seen: Vec<(Kind, String)>,
        /// When each request went out, in order.
        sent: Vec<(Kind, Instant)>,
    }

    struct Fake {
        state: Mutex<State>,
    }

    impl Fake {
        fn new(shape: Shape, faults: Vec<(Kind, usize, Fault)>) -> Self {
            Self {
                state: Mutex::new(State {
                    shape,
                    exists: false,
                    version: 0,
                    deleted: BTreeSet::new(),
                    changed: BTreeMap::new(),
                    singles: (0, 0),
                    guests: None,
                    keyed: Vec::new(),
                    invitations: 0,
                    faults,
                    seen: Vec::new(),
                    sent: Vec::new(),
                }),
            }
        }

        /// The mailbox as an earlier try left it, with other faults ahead and
        /// nothing asked of it yet.
        fn later(self, faults: Vec<(Kind, usize, Fault)>) -> Self {
            let mut state = self.state.into_inner().unwrap();
            state.faults = faults;
            state.seen.clear();
            state.sent.clear();
            if !state.exists {
                // The next one has nothing of it.
                state.deleted.clear();
                state.changed.clear();
            }
            Self {
                state: Mutex::new(state),
            }
        }

        /// A series an earlier try made, with these occurrences deleted.
        fn begun(shape: Shape, deleted: &[u32], faults: Vec<(Kind, usize, Fault)>) -> Self {
            let fake = Self::new(shape, faults);
            {
                let mut state = fake.state.lock().unwrap();
                state.exists = true;
                state.version = 1;
                state.deleted.extend(deleted);
                state
                    .keyed
                    .push(("key-1".into(), "NEW".into(), "CK1".into()));
            }
            fake
        }

        /// What stands: the series, its deleted and changed occurrences, the
        /// appointments of their own, and how often the guests were invited.
        #[allow(clippy::type_complexity)]
        fn stands(&self) -> (bool, Vec<u32>, Vec<(u32, String, DateTime<Utc>)>, u32, u32) {
            let (deleted, mut changed) = (self.deleted(), self.changed());
            // A deleted occurrence is no changed one.
            changed.retain(|(index, ..)| !deleted.contains(index));
            let state = self.state.lock().unwrap();
            let (singles, invited) = (state.singles.0, state.invitations);
            (state.exists, deleted, changed, singles, invited)
        }

        fn kinds(&self) -> Vec<Kind> {
            self.state
                .lock()
                .unwrap()
                .seen
                .iter()
                .map(|(k, _)| *k)
                .collect()
        }

        /// When each request of `kind` went out.
        fn sent_at(&self, kind: Kind) -> Vec<Instant> {
            let state = self.state.lock().unwrap();
            let sent = state.sent.iter().filter(|(k, _)| *k == kind);
            sent.map(|(_, at)| *at).collect()
        }

        fn bodies(&self, kind: Kind) -> Vec<String> {
            self.state
                .lock()
                .unwrap()
                .seen
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, b)| b.clone())
                .collect()
        }

        fn deleted(&self) -> Vec<u32> {
            self.state.lock().unwrap().deleted.iter().copied().collect()
        }

        /// The titles and starts of the changed occurrences, by index.
        fn changed(&self) -> Vec<(u32, String, DateTime<Utc>)> {
            let state = self.state.lock().unwrap();
            let changed = state.changed.iter();
            changed
                .map(|(index, (title, _, start, _))| (*index, title.clone(), *start))
                .collect()
        }

        /// What an occurrence holds: its own, or what the series gave it.
        fn held(state: &State, index: u32) -> (String, String, DateTime<Utc>, DateTime<Utc>) {
            let slot = state.shape.slots[index as usize - 1];
            state.changed.get(&index).cloned().unwrap_or_else(|| {
                let end = slot + state.shape.length;
                ("Weekly".into(), "Agenda".into(), slot, end)
            })
        }

        /// The code that turns down an occurrence from `start` to `end`: on the
        /// day of the one before or after it or past it, or overlapping one.
        fn crosses(
            state: &State,
            index: u32,
            start: DateTime<Utc>,
            end: DateTime<Utc>,
        ) -> Option<&'static str> {
            let others: Vec<_> = (1..=state.shape.slots.len() as u32)
                .filter(|at| *at != index && !state.deleted.contains(at))
                .map(|at| (at, Self::held(state, at)))
                .collect();
            let past = others.iter().any(|(at, other)| match *at < index {
                true => other.2.date_naive() >= start.date_naive(),
                false => other.2.date_naive() <= start.date_naive(),
            });
            let overlaps = others
                .iter()
                .any(|(_, other)| other.2 < end && start < other.3);
            match (past, overlaps) {
                (true, _) => Some("ErrorOccurrenceCrossingBoundary"),
                (false, true) => Some("ErrorOccurrenceTimeSpanTooBig"),
                (false, false) => None,
            }
        }

        /// The ChangeKey the series has now.
        fn key(&self) -> String {
            format!("CK{}", self.state.lock().unwrap().version)
        }

        fn exists(&self) -> bool {
            self.state.lock().unwrap().exists
        }

        fn master(state: &State, body: &str) -> String {
            // Exchange answers only what it is asked for.
            let asked = body.contains("calendar:MeetingRequestWasSent");
            let told = match (asked, state.invitations > 0) {
                (false, _) => String::new(),
                (true, told) => {
                    format!("<t:MeetingRequestWasSent>{told}</t:MeetingRequestWasSent>")
                }
            };
            let shape = &state.shape;
            let start = shape.slots[0];
            let deleted: String = state
                .deleted
                .iter()
                .map(|i| {
                    format!(
                        "<t:DeletedOccurrence><t:Start>{}</t:Start></t:DeletedOccurrence>",
                        zulu(shape.slots[*i as usize - 1])
                    )
                })
                .collect();
            let deleted = if deleted.is_empty() {
                String::new()
            } else {
                format!("<t:DeletedOccurrences>{deleted}</t:DeletedOccurrences>")
            };
            let changed: String = state
                .changed
                .iter()
                .filter(|(index, _)| !state.deleted.contains(index))
                .map(|(index, (_, _, start, end))| {
                    format!(
                        r#"<t:Occurrence><t:ItemId Id="OCC{index}" ChangeKey="OCK"/><t:Start>{}</t:Start><t:End>{}</t:End><t:OriginalStart>{}</t:OriginalStart></t:Occurrence>"#,
                        zulu(*start),
                        zulu(*end),
                        zulu(shape.slots[*index as usize - 1]),
                    )
                })
                .collect();
            let deleted = match changed.is_empty() {
                true => deleted,
                false => {
                    format!("<t:ModifiedOccurrences>{changed}</t:ModifiedOccurrences>{deleted}")
                }
            };
            success(
                "GetItemResponse",
                &format!(
                    r#"<m:Items><t:CalendarItem>
        <t:ItemId Id="NEW" ChangeKey="CK{version}"/>
        <t:Subject>Weekly</t:Subject>
        <t:Start>{start}</t:Start>
        <t:End>{end}</t:End>
        <t:IsAllDayEvent>{all_day}</t:IsAllDayEvent>{told}
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>{pattern}<t:NumberedRecurrence><t:StartDate>{start_date}</t:StartDate><t:NumberOfOccurrences>{count}</t:NumberOfOccurrences></t:NumberedRecurrence></t:Recurrence>{deleted}
        <t:StartTimeZone Id="{start_zone}"/>
        <t:EndTimeZone Id="{end_zone}"/>
      </t:CalendarItem></m:Items>"#,
                    version = state.version,
                    start = zulu(start),
                    end = zulu(start + shape.length),
                    all_day = shape.all_day,
                    pattern = shape.pattern,
                    start_date = shape.start_date,
                    count = shape.slots.len(),
                    start_zone = shape.start_zone,
                    end_zone = shape.end_zone,
                ),
            )
        }

        /// Keep the key an item is created under, where it has one.
        fn note_key(state: &mut State, body: &str, id: &str, change_key: &str) {
            let value = r#"AperioKey" PropertyType="String"/><t:Value>"#;
            if let Some(key) = between(body, value, "<") {
                let item = (key, id.to_owned(), change_key.to_owned());
                state.keyed.push(item);
            }
        }

        fn index_of(body: &str) -> u32 {
            let at = body.find("InstanceIndex=\"").unwrap() + "InstanceIndex=\"".len();
            body[at..].split('"').next().unwrap().parse().unwrap()
        }

        /// Make the change a request asks for, and the answer it gets.
        fn apply(
            state: &mut State,
            kind: Kind,
            body: &str,
            other: Option<u32>,
            pretend: bool,
        ) -> String {
            match kind {
                Kind::Create => {
                    state.guests = between(body, "<t:RequiredAttendees>", "</t:RequiredAttendees>");
                    state.exists = true;
                    state.version += 1;
                    let change_key = format!("CK{}", state.version);
                    Self::note_key(state, body, "NEW", &change_key);
                    success(
                        "CreateItemResponse",
                        &format!(
                            r#"<m:Items><t:CalendarItem><t:ItemId Id="NEW" ChangeKey="CK{}"/></t:CalendarItem></m:Items>"#,
                            state.version
                        ),
                    )
                }
                Kind::Find => {
                    let asked = between(body, r#"<t:Constant Value=""#, "\"");
                    let mut keyed = state.keyed.iter();
                    let found = keyed.find(|(key, ..)| Some(key) == asked.as_ref());
                    let (count, item) = found.map_or((0, String::new()), |(_, id, change_key)| {
                        let id = format!(r#"<t:ItemId Id="{id}" ChangeKey="{change_key}"/>"#);
                        (1, format!("<t:CalendarItem>{id}</t:CalendarItem>"))
                    });
                    success(
                        "FindItemResponse",
                        &format!(
                            r#"<m:RootFolder TotalItemsInView="{count}" IncludesLastItemInRange="true"><t:Items>{item}</t:Items></m:RootFolder>"#
                        ),
                    )
                }
                _ if !state.exists && !matches!(kind, Kind::Single | Kind::DeleteSingle) => {
                    item_error("GetItemResponse", "ErrorItemNotFound")
                }
                Kind::Read => Self::master(state, body),
                Kind::Probe => {
                    let index = Self::index_of(body);
                    if index as usize > state.shape.slots.len() {
                        item_error(
                            "GetItemResponse",
                            "ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange",
                        )
                    } else if state.deleted.contains(&index) {
                        item_error(
                            "GetItemResponse",
                            "ErrorCalendarOccurrenceIsDeletedFromRecurrence",
                        )
                    } else {
                        let start = state.shape.slots[index as usize - 1];
                        success(
                            "GetItemResponse",
                            &format!(
                                r#"<m:Items><t:CalendarItem>
        <t:ItemId Id="OCC{index}" ChangeKey="OCK"/>
        <t:Subject>Weekly</t:Subject>
        <t:Start>{}</t:Start>
        <t:End>{}</t:End>
        <t:CalendarItemType>Occurrence</t:CalendarItemType>
      </t:CalendarItem></m:Items>"#,
                                zulu(start),
                                zulu(start + state.shape.length),
                            ),
                        )
                    }
                }
                Kind::Content => {
                    let index = Self::index_of(body);
                    let (title, text, start, end) = Self::held(state, index);
                    success(
                        "GetItemResponse",
                        &format!(
                            r#"<m:Items><t:CalendarItem>
        <t:ItemId Id="OCC{index}" ChangeKey="OCK"/>
        <t:Subject>{title}</t:Subject>
        <t:Body BodyType="Text">{text}</t:Body>
        <t:Start>{}</t:Start>
        <t:End>{}</t:End>
        <t:IsAllDayEvent>{}</t:IsAllDayEvent>
        <t:CalendarItemType>Exception</t:CalendarItemType>
        <t:RequiredAttendees>{}</t:RequiredAttendees>
      </t:CalendarItem></m:Items>"#,
                            zulu(start),
                            zulu(end),
                            state.shape.all_day,
                            state.guests.as_deref().unwrap_or_default(),
                        ),
                    )
                }
                Kind::Change => {
                    let index = between(body, "Id=\"OCC", "\"").unwrap().parse().unwrap();
                    let mut held = Self::held(state, index);
                    if let Some(title) = between(body, "<t:Subject>", "<") {
                        held.0 = title;
                    }
                    if let Some(text) = between(body, "<t:Body BodyType=\"Text\">", "<") {
                        held.1 = text;
                    }
                    let time = |tag: &str| {
                        let text = between(body, tag, "<")?;
                        Some(text.parse::<DateTime<Utc>>().unwrap())
                    };
                    held.2 = time("<t:Start>").unwrap_or(held.2);
                    held.3 = time("<t:End>").unwrap_or(held.3);
                    if let Some(code) = Self::crosses(state, index, held.2, held.3) {
                        return item_error("UpdateItemResponse", code);
                    }
                    if !pretend {
                        state.changed.insert(index, held);
                        state.version += 1;
                    }
                    success("UpdateItemResponse", "")
                }
                Kind::Single => {
                    state.singles.0 += 1;
                    state.singles.1 += 1;
                    let id = format!("SINGLE{}", state.singles.1);
                    Self::note_key(state, body, &id, "SCK");
                    success(
                        "CreateItemResponse",
                        &format!(
                            r#"<m:Items><t:CalendarItem><t:ItemId Id="SINGLE{}" ChangeKey="SCK"/></t:CalendarItem></m:Items>"#,
                            state.singles.1
                        ),
                    )
                }
                Kind::DeleteSingle if state.singles.0 == 0 => {
                    item_error("DeleteItemResponse", "ErrorItemNotFound")
                }
                Kind::DeleteSingle => {
                    state.singles.0 -= 1;
                    state.keyed.retain(|(_, id, _)| !body.contains(id.as_str()));
                    success("DeleteItemResponse", "")
                }
                Kind::DeleteOccurrence => {
                    let index = other.unwrap_or_else(|| Self::index_of(body));
                    if !pretend {
                        state.deleted.insert(index);
                        state.version += 1;
                    }
                    success("DeleteItemResponse", "")
                }
                Kind::Invite => {
                    state.invitations += 1;
                    state.version += 1;
                    success(
                        "UpdateItemResponse",
                        &format!(
                            r#"<m:Items><t:CalendarItem><t:ItemId Id="NEW" ChangeKey="CK{}"/></t:CalendarItem></m:Items>"#,
                            state.version
                        ),
                    )
                }
                Kind::DeleteSeries => {
                    state.exists = false;
                    state.keyed.retain(|(_, id, _)| id != "NEW");
                    success("DeleteItemResponse", "")
                }
            }
        }
    }

    impl Mailbox for Fake {
        fn post(&self, body: String) -> impl Future<Output = EwsResult<String>> + Send {
            let (answer, delay) = {
                let mut state = self.state.lock().unwrap();
                let kind = kind_of(&body);
                let nth = state.seen.iter().filter(|(k, _)| *k == kind).count();
                state.seen.push((kind, body.clone()));
                state.sent.push((kind, Instant::now()));
                let fault = state
                    .faults
                    .iter()
                    .find(|(k, n, _)| *k == kind && *n == nth)
                    .map(|(_, _, f)| f.clone());
                match fault {
                    None => (Ok(Fake::apply(&mut state, kind, &body, None, false)), None),
                    Some(Fault::Busy(ms)) => (Ok(busy(ms)), None),
                    Some(Fault::BusyAs500(ms)) => (
                        Err(EwsError::Http {
                            status: 500,
                            message: busy_fault(ms),
                        }),
                        None,
                    ),
                    Some(Fault::TooMany(ms)) => (
                        Err(EwsError::Busy {
                            wait: ms.map(Duration::from_millis),
                        }),
                        None,
                    ),
                    Some(Fault::LostAfter) => {
                        Fake::apply(&mut state, kind, &body, None, false);
                        (Err(EwsError::Network("connection reset".into())), None)
                    }
                    Some(Fault::Unreached) => {
                        (Err(EwsError::Unreached("connection refused".into())), None)
                    }
                    Some(Fault::NotBuilt) => (
                        Err(EwsError::NotBuilt("relative URL without a base".into())),
                        None,
                    ),
                    Some(Fault::Soap(code)) => (Ok(item_error("GetItemResponse", code)), None),
                    Some(Fault::Http(status)) => (
                        Err(EwsError::Http {
                            status,
                            message: "server error".into(),
                        }),
                        None,
                    ),
                    Some(Fault::SlowHttp(status, delay)) => (
                        Err(EwsError::Http {
                            status,
                            message: "server".into(),
                        }),
                        Some(delay),
                    ),
                    Some(Fault::SoapIn500(code)) => (
                        Err(EwsError::Http {
                            status: 500,
                            message: envelope(&format!(
                                "<s:Fault><faultcode>{code}</faultcode>\
                                 <faultstring>No.</faultstring></s:Fault>"
                            )),
                        }),
                        None,
                    ),
                    Some(Fault::Slow(delay)) => (
                        Ok(Fake::apply(&mut state, kind, &body, None, false)),
                        Some(delay),
                    ),
                    Some(Fault::Empty) => (Ok(String::new()), None),
                    Some(Fault::Garbled) => {
                        Fake::apply(&mut state, kind, &body, None, false);
                        (Ok("<html><body>gateway</head></html>".to_string()), None)
                    }
                    Some(Fault::Pretend) => {
                        (Ok(Fake::apply(&mut state, kind, &body, None, true)), None)
                    }
                    Some(Fault::Other(index)) => (
                        Ok(Fake::apply(&mut state, kind, &body, Some(index), false)),
                        None,
                    ),
                    Some(Fault::DeletedBefore) => {
                        Fake::apply(&mut state, kind, &body, None, false);
                        let code = crate::api::DELETED_OCCURRENCE;
                        (Ok(item_error("DeleteItemResponse", code)), None)
                    }
                }
            };
            async move {
                if let Some(delay) = delay {
                    tokio::time::sleep(delay).await;
                }
                answer
            }
        }
    }

    const BUDGET: SettleBudget = SettleBudget {
        settle: Duration::from_secs(5),
        undo: Duration::from_secs(5),
    };

    const PACING: Pacing = Pacing {
        first_wait: Duration::from_millis(1),
        max_wait: Duration::from_millis(5),
        proof_borrow: Duration::from_millis(500),
        undo_floor: Duration::from_millis(500),
    };

    /// 18 October 2026, before every slot of [`mondays`].
    fn today() -> DateTime<Utc> {
        at("2026-10-18T10:00:00Z")
    }

    fn series(deleted: Vec<DateTime<Utc>>, all_day: bool) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Weekly".into(),
            description: None,
            location: None,
            start: if all_day {
                at("2026-11-02T00:00:00Z")
            } else {
                at("2026-11-02T09:00:00Z")
            },
            end: if all_day {
                at("2026-11-03T00:00:00Z")
            } else {
                at("2026-11-02T10:00:00Z")
            },
            all_day,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO;COUNT=6".into(),
                exceptions: deleted,
            }),
            tzid: if all_day {
                None
            } else {
                Some("Europe/Berlin".into())
            },
            end_tzid: if all_day {
                None
            } else {
                Some("Europe/Berlin".into())
            },
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: Some("key-1".into()),
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    /// The occurrence at `slot` as the old series held it: its own title, and
    /// moved to `start`.
    fn changed(slot: DateTime<Utc>, title: &str, start: DateTime<Utc>) -> Event {
        serde_json::from_value(serde_json::json!({
            "id": format!("old::rid::{}", zulu(slot)),
            "calendar_id": "old",
            "title": title,
            "description": "Agenda",
            "start": zulu(start),
            "end": zulu(start + chrono::Duration::hours(1)),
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

    /// [`series`] with these changed occurrences.
    fn with_changed(deleted: Vec<DateTime<Utc>>, rows: Vec<Event>) -> NewEvent {
        NewEvent {
            description: Some("Agenda".into()),
            changed_occurrences: rows,
            ..series(deleted, false)
        }
    }

    fn invited(mut event: NewEvent) -> NewEvent {
        event.attendees = vec!["Bob <bob@example.org>".into()];
        event.send_invitations = true;
        event
    }

    async fn run_on<D: TimeZone + Sync>(
        fake: &Fake,
        event: NewEvent,
        device: &D,
        now: DateTime<Utc>,
        budget: SettleBudget,
    ) -> EwsResult<Event> {
        create(
            fake,
            "FOLDER|FCK",
            event,
            false,
            None,
            device,
            now,
            budget,
            PACING,
        )
        .await
    }

    /// [`run`] of a request that is sent again under its key where it fails.
    async fn run_keyed(fake: &Fake, event: NewEvent, budget: SettleBudget) -> EwsResult<Event> {
        let folder = "FOLDER|FCK";
        create(
            fake,
            folder,
            event,
            true,
            None,
            &Utc,
            today(),
            budget,
            PACING,
        )
        .await
    }

    /// The same creation sent again, naming the series that stands.
    fn resumed(event: NewEvent) -> NewEvent {
        NewEvent {
            resumes: Some("M:NEW|CK1".into()),
            ..event
        }
    }

    async fn run_paced(
        fake: &Fake,
        event: NewEvent,
        budget: SettleBudget,
        pacing: Pacing,
    ) -> EwsResult<Event> {
        let folder = "FOLDER|FCK";
        create(
            fake,
            folder,
            event,
            false,
            None,
            &Utc,
            today(),
            budget,
            pacing,
        )
        .await
    }

    async fn run(fake: &Fake, event: NewEvent) -> EwsResult<Event> {
        run_on(fake, event, &Utc, today(), BUDGET).await
    }

    /// A busy answer as Exchange's throttle reaches: the whole account.
    fn mailbox(detail: BusyDetail) -> cal_core::Busy {
        cal_core::Busy {
            detail,
            reach: cal_core::BusyReach::Account,
        }
    }

    /// A series not kept: whether it was taken back, and the error the
    /// shells read of it.
    fn not_kept(result: EwsResult<Event>) -> (bool, cal_core::Error) {
        let err = result.expect_err("expected NotKept");
        let EwsError::NotKept { undone, .. } = &err else {
            panic!("expected NotKept, got {err:?}");
        };
        (*undone, crate::to_core_error_for_tests(err))
    }

    use Kind::*;

    #[tokio::test]
    async fn a_series_with_deletions_is_created_bare_then_each_slot_deleted() {
        let shape = mondays();
        let (second, fourth) = (shape.slots[1], shape.slots[3]);
        let fake = Fake::new(shape, Vec::new());
        let created = run(&fake, series(vec![fourth, second], false))
            .await
            .unwrap();
        assert_eq!(
            fake.kinds(),
            vec![
                Create,
                Read,
                Probe,
                DeleteOccurrence,
                Probe,
                DeleteOccurrence,
                Read
            ],
        );
        assert_eq!(fake.deleted(), vec![2, 4]);
        // Silent throughout, and no delete carries a key (225, live round 7).
        assert!(fake.bodies(Create)[0].contains(r#"SendMeetingInvitations="SendToNone""#));
        for body in fake.bodies(DeleteOccurrence) {
            assert!(
                body.contains(r#"SendMeetingCancellations="SendToNone""#),
                "{body}"
            );
            assert!(!body.contains("ChangeKey"), "{body}");
        }
        // What Exchange now holds, and the key the proof read.
        assert_eq!(created.recurrence.unwrap().exceptions, vec![second, fourth]);
        assert_eq!(created.etag.as_deref(), Some("CK3"));
    }

    /// Each changed occurrence is written at its slot once the deletions are
    /// made: what it says otherwise, and nothing else.
    #[tokio::test]
    async fn a_changed_occurrence_is_written_at_its_slot() {
        let shape = mondays();
        let slots = shape.slots.clone();
        let day = chrono::Duration::days(1);
        let fake = Fake::new(shape, Vec::new());
        let rows = vec![
            changed(slots[4], "Weekly", slots[4] + day),
            Event {
                description: None,
                ..changed(slots[1], "Review", slots[1])
            },
        ];
        let created = run(&fake, with_changed(vec![slots[2]], rows))
            .await
            .unwrap();
        assert_eq!(
            fake.kinds(),
            vec![
                Create,
                Read,
                Probe,
                Probe,
                DeleteOccurrence,
                Probe,
                Content,
                Change,
                Content,
                Change,
                Read
            ],
        );
        assert_eq!(
            fake.changed(),
            vec![
                (2, "Review".into(), slots[1]),
                (5, "Weekly".into(), slots[4] + day)
            ],
        );
        let bodies = fake.bodies(Change);
        for body in &bodies {
            assert!(
                body.contains(r#"SendMeetingInvitationsOrCancellations="SendToNone""#),
                "{body}"
            );
        }
        // Renamed, and without the series' description: no time is written.
        assert!(!bodies[0].contains("<t:Start>"), "{}", bodies[0]);
        assert!(bodies[0].contains("item:Body"), "{}", bodies[0]);
        // Moved: neither a title nor a description.
        assert!(!bodies[1].contains("<t:Subject>"), "{}", bodies[1]);
        assert!(!bodies[1].contains("item:Body"), "{}", bodies[1]);
        assert_eq!(fake.deleted(), vec![3]);
        // A changed occurrence is no deletion.
        assert_eq!(created.recurrence.unwrap().exceptions, vec![slots[2]]);
    }

    /// An occurrence names no zone of its own: it is read and written in the
    /// one its series is stored in, wherever the device stands.
    #[tokio::test]
    async fn an_all_day_occurrence_is_changed_in_its_series_zone() {
        /// The second one renamed, the fourth a day on, as `device` has them.
        async fn changes<D: TimeZone + Sync>(device: &D) -> Fake {
            let midnight = |day: &str| {
                crate::mapping::local_midnight_in(day.parse().unwrap(), device).unwrap()
            };
            let on = |slot: &str, title: &str, day: &str, next: &str| Event {
                end: midnight(next),
                all_day: true,
                tzid: None,
                end_tzid: None,
                ..changed(midnight(slot), title, midnight(day))
            };
            let event = NewEvent {
                description: Some("Agenda".into()),
                changed_occurrences: vec![
                    on("2026-11-09", "Review", "2026-11-09", "2026-11-10"),
                    on("2026-11-23", "Weekly", "2026-11-24", "2026-11-25"),
                ],
                ..series(Vec::new(), true)
            };
            let fake = Fake::new(
                Shape {
                    slots: weekly(at("2026-11-02T00:00:00Z"), 6),
                    length: chrono::Duration::days(1),
                    all_day: true,
                    start_zone: "Greenwich Standard Time",
                    end_zone: "tzone://Microsoft/Utc",
                    ..mondays()
                },
                Vec::new(),
            );
            run_on(&fake, event, device, today(), BUDGET).await.unwrap();
            assert_eq!(
                fake.changed(),
                vec![
                    (2, "Review".into(), at("2026-11-09T00:00:00Z")),
                    (4, "Weekly".into(), at("2026-11-24T00:00:00Z")),
                ],
            );
            fake
        }
        for hours in [-11, -5, 1, 9, 14] {
            changes(&chrono::FixedOffset::east_opt(hours * 3600).unwrap()).await;
        }
        // Read on the device that writes it, one only renamed keeps its day:
        // no time is written.
        let renamed = &changes(&chrono::Local).await.bodies(Change)[0];
        assert!(!renamed.contains("<t:Start>"), "{renamed}");
    }

    /// One the stored rule makes no occurrence for is never dropped: the
    /// series goes again.
    #[tokio::test]
    async fn a_changed_occurrence_without_a_place_takes_the_series_back() {
        let shape = mondays();
        let last = *shape.slots.last().unwrap();
        for slot in [
            last + chrono::Duration::weeks(1),
            last - chrono::Duration::days(3),
            shape.slots[0] - chrono::Duration::weeks(1),
        ] {
            let fake = Fake::new(shape.clone(), Vec::new());
            let rows = vec![changed(slot, "Review", slot)];
            let (undone, err) = not_kept(run(&fake, with_changed(Vec::new(), rows)).await);
            assert!(undone);
            assert!(err.to_string().contains("no-occurrence"), "{err}");
            assert!(!fake.exists());
            assert!(fake.bodies(Change).is_empty());
        }
    }

    /// A change whose answer was lost is read, and sent again only where it
    /// was not made.
    #[tokio::test]
    async fn a_lost_answer_to_a_change_is_decided_by_the_occurrence() {
        for (fault, sent) in [
            (Fault::LostAfter, 1),
            (Fault::Http(502), 2),
            (Fault::Soap("ErrorIrresolvableConflict"), 2),
            (Fault::Busy(None), 2),
        ] {
            let shape = mondays();
            let slot = shape.slots[1];
            let fake = Fake::new(shape, vec![(Change, 0, fault.clone())]);
            let rows = vec![changed(slot, "Review", slot)];
            run(&fake, with_changed(Vec::new(), rows)).await.unwrap();
            assert_eq!(fake.bodies(Change).len(), sent, "{fault:?}");
            assert_eq!(fake.changed(), vec![(2, "Review".into(), slot)]);
        }
        // Turned down: the series goes again.
        let shape = mondays();
        let slot = shape.slots[1];
        let fake = Fake::new(shape, vec![(Change, 0, Fault::Soap("ErrorAccessDenied"))]);
        let rows = vec![changed(slot, "Review", slot)];
        let (undone, err) = not_kept(run(&fake, with_changed(Vec::new(), rows)).await);
        assert!(undone && !fake.exists());
        assert!(err.to_string().contains("ews-ErrorAccessDenied"), "{err}");
    }

    /// The guests are written only where they are others, so an occurrence
    /// that stands is not written again for them.
    #[tokio::test]
    async fn the_guests_of_an_occurrence_are_written_only_where_they_differ() {
        for (guest, others, sent) in [("bob", false, 1), ("eva", true, 1)] {
            let shape = mondays();
            let slot = shape.slots[1];
            let faults = match others {
                true => Vec::new(),
                false => vec![(Change, 0, Fault::LostAfter)],
            };
            let fake = Fake::new(shape, faults);
            let row = Event {
                attendees: vec![format!("{guest}@example.org")],
                ..changed(slot, "Review", slot)
            };
            let event = NewEvent {
                attendees: vec!["Bob <bob@example.org>".into()],
                ..with_changed(Vec::new(), vec![row])
            };
            run(&fake, event).await.unwrap();
            let bodies = fake.bodies(Change);
            assert_eq!(bodies.len(), sent, "{guest}");
            assert_eq!(bodies[0].contains("RequiredAttendees"), others, "{guest}");
        }
    }

    /// A change Exchange answered but did not make is no change of the series:
    /// it goes again.
    #[tokio::test]
    async fn a_change_that_does_not_stand_takes_the_series_back() {
        let shape = mondays();
        let slot = shape.slots[1];
        let fake = Fake::new(shape, vec![(Change, 0, Fault::Pretend)]);
        let rows = vec![changed(slot, "Review", slot)];
        let (undone, err) = not_kept(run(&fake, with_changed(Vec::new(), rows)).await);
        assert!(undone && !fake.exists());
        assert!(err.to_string().contains("after-control"), "{err}");
    }

    /// Two in each other's way: only the one that hinders the other leaves the
    /// series, whichever has the longer way.
    #[tokio::test]
    async fn only_as_many_leave_the_series_as_have_to() {
        let shape = mondays();
        let slots = shape.slots.clone();
        let day = chrono::Duration::days(1);
        let fake = Fake::new(shape, Vec::new());
        // The second onto the third's day, the third past the two after it.
        let rows = vec![
            changed(slots[1], "Review", slots[2]),
            changed(slots[2], "Planning", slots[4] + day),
        ];
        run(&fake, with_changed(Vec::new(), rows)).await.unwrap();
        let singles = fake.bodies(Single);
        assert_eq!(singles.len(), 1);
        assert!(singles[0].contains("<t:Subject>Planning</t:Subject>"));
        assert_eq!(fake.deleted(), vec![3]);
        assert_eq!(fake.changed(), vec![(2, "Review".into(), slots[2])]);

        // The first between the second and the third, the second onto the
        // third, which stays: without the second the first fits.
        let fake = Fake::new(mondays(), Vec::new());
        let rows = vec![
            changed(slots[0], "Review", slots[1] + day * 3),
            changed(slots[1], "Planning", slots[2]),
        ];
        run(&fake, with_changed(Vec::new(), rows)).await.unwrap();
        let singles = fake.bodies(Single);
        assert_eq!(singles.len(), 1);
        assert!(singles[0].contains("<t:Subject>Planning</t:Subject>"));
        assert_eq!(fake.deleted(), vec![2]);
        let first = (1, "Review".into(), slots[1] + day * 3);
        assert_eq!(fake.changed(), vec![first]);
    }

    /// One whose time reaches into the next stands in the series only where
    /// that one makes room. Otherwise it is an appointment of its own.
    #[tokio::test]
    async fn an_occurrence_that_reaches_into_the_next_waits_for_room() {
        let shape = Shape {
            slots: (2..8)
                .map(|day| at(&format!("2026-11-{day:02}T18:00:00Z")))
                .collect(),
            length: chrono::Duration::hours(14),
            pattern: "<t:DailyRecurrence><t:Interval>1</t:Interval></t:DailyRecurrence>",
            ..mondays()
        };
        let slots = shape.slots.clone();
        let hours = chrono::Duration::hours;
        let lasting = |slot: DateTime<Utc>, from: i64, to: i64| Event {
            end: slot + hours(to),
            ..changed(slot, "Shift", slot + hours(from))
        };
        // The third until 20:00 the next day, into the fourth's first hours.
        let long = lasting(slots[2], 0, 26);
        // The third until 08:00 three days on, into the fifth.
        let longer = lasting(slots[2], 0, 62);
        for (deleted, long, next, alone) in [
            (vec![], &long, None, true),
            // Only renamed: it stays where it is.
            (vec![], &long, Some(lasting(slots[3], 0, 14)), true),
            (vec![], &long, Some(lasting(slots[3], 3, 14)), false),
            (
                vec![slots[3], slots[5]],
                &longer,
                Some(lasting(slots[4], 15, 20)),
                false,
            ),
        ] {
            let fake = Fake::new(shape.clone(), Vec::new());
            let rows = [Some(long.clone()), next.clone()];
            let event = NewEvent {
                start: slots[0],
                end: slots[0] + hours(14),
                recurrence: Some(EventRecurrence {
                    rrule: "FREQ=DAILY;COUNT=6".into(),
                    exceptions: deleted.clone(),
                }),
                ..with_changed(deleted, rows.into_iter().flatten().collect())
            };
            run(&fake, event).await.unwrap();
            assert_eq!(fake.bodies(Single).len(), usize::from(alone), "{next:?}");
            assert_eq!(fake.deleted().contains(&3), alone, "{next:?}");
            let kept = fake.changed().iter().any(|(index, ..)| *index == 3);
            assert_eq!(kept, !alone, "{next:?}");
        }
    }

    /// Exchange keeps one reminder, so an occurrence whose others alone are
    /// more is as asked already, and nothing is written for it.
    #[tokio::test]
    async fn reminders_exchange_cannot_keep_are_no_change() {
        let shape = mondays();
        let slot = shape.slots[1];
        let minutes = |minutes_before| cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before },
            sound: None,
        };
        for (reminders, writes) in [
            (vec![minutes(-10)], 0),
            (vec![minutes(-10), minutes(15)], 1),
        ] {
            let fake = Fake::new(shape.clone(), Vec::new());
            let row = Event {
                reminders,
                ..changed(slot, "Weekly", slot)
            };
            run(&fake, with_changed(Vec::new(), vec![row]))
                .await
                .unwrap();
            assert_eq!(fake.bodies(Change).len(), writes);
        }
    }

    /// Exchange keeps no occurrence on or past a neighbour. Where that one
    /// moves out of the way later, it is only tried again.
    #[tokio::test]
    async fn a_blocked_occurrence_fits_once_its_neighbour_has_moved() {
        let shape = mondays();
        let slots = shape.slots.clone();
        let day = chrono::Duration::days(1);
        let fake = Fake::new(shape, Vec::new());
        // The second one onto the third's day, the third a day on.
        let rows = vec![
            changed(slots[1], "Weekly", slots[2]),
            changed(slots[2], "Weekly", slots[2] + day),
        ];
        run(&fake, with_changed(Vec::new(), rows)).await.unwrap();
        assert_eq!(fake.bodies(Change).len(), 3);
        assert_eq!(
            fake.changed(),
            vec![
                (2, "Weekly".into(), slots[2]),
                (3, "Weekly".into(), slots[2] + day)
            ],
        );
        assert!(fake.bodies(Single).is_empty());
        assert!(fake.deleted().is_empty());
    }

    /// Where none moves out of the way, it becomes an appointment of its own
    /// and leaves the series, silently.
    #[tokio::test]
    async fn an_occurrence_past_its_neighbour_becomes_an_appointment_of_its_own() {
        let shape = mondays();
        let slots = shape.slots.clone();
        let past = slots[2] + chrono::Duration::days(1);
        let rows = || {
            vec![
                changed(slots[1], "Review", past),
                changed(slots[4], "Planning", slots[4]),
            ]
        };
        let fake = Fake::new(shape.clone(), Vec::new());
        let created = run(&fake, with_changed(Vec::new(), rows())).await.unwrap();
        let single = &fake.bodies(Single)[0];
        assert!(single.contains("<t:Subject>Review</t:Subject>"), "{single}");
        assert!(single.contains(r#"SendMeetingInvitations="SendToNone""#));
        assert_eq!(fake.deleted(), vec![2]);
        assert_eq!(fake.changed(), vec![(5, "Planning".into(), slots[4])]);
        assert_eq!(created.recurrence.unwrap().exceptions, vec![slots[1]]);

        // Taken back, the series takes that appointment with it.
        let faults = vec![(DeleteOccurrence, 0, Fault::Soap("ErrorAccessDenied"))];
        let fake = Fake::new(shape.clone(), faults);
        let (undone, _) = not_kept(run(&fake, with_changed(Vec::new(), rows())).await);
        assert!(undone && !fake.exists());
        assert_eq!(fake.state.lock().unwrap().singles, (0, 1));

        // Also where the answer to deleting it was lost.
        let faults = vec![
            (DeleteOccurrence, 0, Fault::Soap("ErrorAccessDenied")),
            (DeleteSingle, 0, Fault::LostAfter),
        ];
        let fake = Fake::new(shape.clone(), faults);
        let (undone, _) = not_kept(run(&fake, with_changed(Vec::new(), rows())).await);
        assert!(undone && !fake.exists());
        assert_eq!(fake.state.lock().unwrap().singles, (0, 1));

        // Where the answer to creating it was lost, it is found by its key.
        let fake = Fake::new(shape.clone(), vec![(Single, 0, Fault::LostAfter)]);
        run(&fake, with_changed(Vec::new(), rows())).await.unwrap();
        assert_eq!(fake.state.lock().unwrap().singles, (1, 1));
        assert_eq!(fake.deleted(), vec![2]);

        // Not found, nothing can be proven gone; turned down, there is
        // nothing.
        for (fault, gone) in [
            (Fault::Http(502), false),
            (Fault::Http(400), true),
            (Fault::Http(403), true),
            (Fault::SoapIn500("ErrorSchemaValidation"), true),
        ] {
            let fake = Fake::new(shape.clone(), vec![(Single, 0, fault.clone())]);
            let (undone, _) = not_kept(run(&fake, with_changed(Vec::new(), rows())).await);
            assert_eq!(undone, gone, "{fault:?}");
            assert!(!fake.exists());
            assert_eq!(fake.bodies(Single).len(), 1);
        }
    }

    #[tokio::test]
    async fn deletions_before_today_are_not_written_again_and_none_left_is_one_create() {
        let shape = mondays();
        let (first, second) = (shape.slots[0], shape.slots[1]);
        let fake = Fake::new(shape, Vec::new());
        // On 10 November the first two Mondays lie in the past (263).
        let created = run_on(
            &fake,
            invited(series(vec![first, second], false)),
            &Utc,
            at("2026-11-10T08:00:00Z"),
            BUDGET,
        )
        .await
        .unwrap();
        assert_eq!(fake.kinds(), vec![Create]);
        // Nothing to complete: the invitation goes with the create, as for
        // every series.
        assert!(fake.bodies(Create)[0].contains(r#"SendMeetingInvitations="SendToAllAndSaveCopy""#));
        assert!(created.recurrence.unwrap().exceptions.is_empty());
    }

    #[tokio::test]
    async fn invitations_go_out_once_after_the_proof_and_only_where_there_are_invitees() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(shape.clone(), Vec::new());
        let created = run(&fake, invited(series(vec![second], false)))
            .await
            .unwrap();
        assert_eq!(
            fake.kinds(),
            vec![Create, Read, Probe, DeleteOccurrence, Read, Invite, Read],
        );
        assert!(fake.bodies(Create)[0].contains("SendToNone"));
        assert!(fake.bodies(DeleteOccurrence)[0].contains("SendToNone"));
        let invite = &fake.bodies(Invite)[0];
        assert!(invite.contains(r#"SendMeetingInvitationsOrCancellations="SendToAllAndSaveCopy""#));
        assert!(invite.contains("calendar:RequiredAttendees"), "{invite}");
        assert!(invite.contains("bob@example.org"), "{invite}");
        // Nothing that would make Exchange drop the deletions (246-253).
        for field in [
            "calendar:Start",
            "calendar:End",
            "calendar:Recurrence",
            "TimeZone",
        ] {
            assert!(!invite.contains(field), "{field}: {invite}");
        }
        assert_eq!(created.etag.as_deref(), Some("CK3"));

        // Asked to invite, but nobody to invite: silent, no update.
        let fake = Fake::new(shape, Vec::new());
        let mut nobody = series(vec![second], false);
        nobody.send_invitations = true;
        nobody.attendees = vec!["".into()];
        run(&fake, nobody).await.unwrap();
        assert!(!fake.kinds().contains(&Invite));
    }

    #[tokio::test]
    async fn the_slot_decides_not_the_index() {
        // Mondays and Wednesdays at 00:30 in Berlin: Sunday and Tuesday 23:30
        // UTC. The rule's UTC expansion puts every one a day later, a whole
        // day from every real occurrence — so a skip judged by it would skip
        // them all (266 allows a skip only where Exchange makes none), and the
        // index it guesses for the Tuesday is the Sunday's. The occurrences
        // Exchange answers say which it is.
        let first = at("2026-11-01T23:30:00Z");
        let shape = Shape {
            slots: [0i64, 2, 7, 9, 14, 16]
                .iter()
                .map(|days| first + chrono::Duration::days(*days))
                .collect(),
            pattern: "<t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday Wednesday</t:DaysOfWeek><t:FirstDayOfWeek>Monday</t:FirstDayOfWeek></t:WeeklyRecurrence>",
            ..mondays()
        };
        let (tuesday, sunday) = (shape.slots[1], shape.slots[4]);
        let fake = Fake::new(shape, Vec::new());
        let mut event = series(vec![tuesday, sunday], false);
        event.start = first;
        event.end = first + chrono::Duration::hours(1);
        event.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=6".into();
        run(&fake, event).await.unwrap();
        assert_eq!(fake.deleted(), vec![2, 5]);
    }

    #[tokio::test]
    async fn an_occurrence_read_for_a_stray_slot_is_still_found_for_its_own() {
        // Mondays and Wednesdays at 00:30 in Berlin. A stray Tuesday 00:30 is
        // bracketed by the Sunday and Tuesday UTC occurrences, which the walk
        // reads and keeps; the real Wednesday's walk then meets the Tuesday
        // UTC occurrence as its neighbour. It is the occurrence, not a bound.
        let first = at("2026-11-01T23:30:00Z");
        let shape = Shape {
            slots: [0i64, 2, 7, 9, 14, 16]
                .iter()
                .map(|days| first + chrono::Duration::days(*days))
                .collect(),
            pattern: "<t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday Wednesday</t:DaysOfWeek><t:FirstDayOfWeek>Monday</t:FirstDayOfWeek></t:WeeklyRecurrence>",
            ..mondays()
        };
        let stray = at("2026-11-02T23:30:00Z");
        let wednesday = shape.slots[1];
        let fake = Fake::new(shape, Vec::new());
        let mut event = series(vec![stray, wednesday], false);
        event.start = first;
        event.end = first + chrono::Duration::hours(1);
        event.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=6".into();
        let created = run(&fake, event).await.unwrap();
        assert_eq!(fake.deleted(), vec![2]);
        assert_eq!(created.recurrence.unwrap().exceptions, vec![wednesday]);
    }

    #[tokio::test]
    async fn a_series_on_the_31st_is_walked_past_its_short_months() {
        // Exchange puts a 31st series' occurrence on the last day of each
        // shorter month; the RFC expansion has none there, so its guess for
        // December is five occurrences short.
        let days = [
            "2027-01-31",
            "2027-02-28",
            "2027-03-31",
            "2027-04-30",
            "2027-05-31",
            "2027-06-30",
            "2027-07-31",
            "2027-08-31",
            "2027-09-30",
            "2027-10-31",
            "2027-11-30",
            "2027-12-31",
        ];
        let shape = Shape {
            slots: days.iter().map(|d| at(&format!("{d}T09:00:00Z"))).collect(),
            pattern: "<t:AbsoluteMonthlyRecurrence><t:Interval>1</t:Interval><t:DayOfMonth>31</t:DayOfMonth></t:AbsoluteMonthlyRecurrence>",
            start_date: "2027-01-31+01:00",
            ..mondays()
        };
        let december = shape.slots[11];
        let fake = Fake::new(shape, Vec::new());
        let mut event = series(vec![december], false);
        event.start = at("2027-01-31T09:00:00Z");
        event.end = at("2027-01-31T10:00:00Z");
        event.recurrence.as_mut().unwrap().rrule = "FREQ=MONTHLY;BYMONTHDAY=31;COUNT=12".into();
        run(&fake, event).await.unwrap();
        assert_eq!(fake.deleted(), vec![12]);
    }

    #[tokio::test]
    async fn a_31st_series_years_old_is_found_by_its_spacing() {
        // Seven years of a series on the 31st: the RFC expansion's guess for
        // its last December is about 35 occurrences short.
        let mut slots = Vec::new();
        for year in 2020..2027 {
            for month in 1..=12u32 {
                let last = (28..=31)
                    .rev()
                    .find(|d| chrono::NaiveDate::from_ymd_opt(year, month, *d).is_some())
                    .unwrap();
                slots.push(at(&format!("{year}-{month:02}-{last:02}T09:00:00Z")));
            }
        }
        let december = *slots.last().unwrap();
        let count = slots.len();
        let shape = Shape {
            slots,
            pattern: "<t:AbsoluteMonthlyRecurrence><t:Interval>1</t:Interval><t:DayOfMonth>31</t:DayOfMonth></t:AbsoluteMonthlyRecurrence>",
            start_date: "2020-01-31+01:00",
            ..mondays()
        };
        let fake = Fake::new(shape, Vec::new());
        let mut event = series(vec![december], false);
        event.start = at("2020-01-31T09:00:00Z");
        event.end = at("2020-01-31T10:00:00Z");
        event.recurrence.as_mut().unwrap().rrule =
            format!("FREQ=MONTHLY;BYMONTHDAY=31;COUNT={count}");
        run(&fake, event).await.unwrap();
        assert_eq!(fake.deleted(), vec![count as u32]);
        // Found by its spacing, not one occurrence at a time.
        assert!(
            fake.bodies(Probe).len() < 10,
            "{} probes",
            fake.bodies(Probe).len()
        );
    }

    #[tokio::test]
    async fn an_unreadable_answer_to_a_delete_is_decided_by_the_occurrence() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(shape.clone(), vec![(DeleteOccurrence, 0, Fault::Garbled)]);
        run(&fake, series(vec![second], false)).await.unwrap();
        // Read again, found deleted: no second delete.
        assert_eq!(fake.bodies(Probe).len(), 2);
        assert_eq!(fake.bodies(DeleteOccurrence).len(), 1);
        assert_eq!(fake.deleted(), vec![2]);

        // An empty answer before the delete was made: read again, it stands,
        // and the delete goes once more.
        let fake = Fake::new(shape, vec![(DeleteOccurrence, 0, Fault::Empty)]);
        run(&fake, series(vec![second], false)).await.unwrap();
        assert_eq!(fake.bodies(Probe).len(), 2);
        assert_eq!(fake.bodies(DeleteOccurrence).len(), 2);
        assert_eq!(fake.deleted(), vec![2]);
    }

    #[tokio::test]
    async fn a_slot_past_the_stored_end_is_skipped_in_a_few_reads() {
        // Monthly on the 31st, 120 times: Exchange's 120 occurrences end in
        // December 2036, the RFC expansion's 31sts run to 2044. A deletion
        // on its 110th, August 2042, lies past Exchange's end.
        let mut slots = Vec::new();
        for year in 2027..2037 {
            for month in 1..=12u32 {
                let last = (28..=31)
                    .rev()
                    .find(|d| chrono::NaiveDate::from_ymd_opt(year, month, *d).is_some())
                    .unwrap();
                slots.push(at(&format!("{year}-{month:02}-{last:02}T09:00:00Z")));
            }
        }
        let march = slots[2];
        let shape = Shape {
            slots,
            pattern: "<t:AbsoluteMonthlyRecurrence><t:Interval>1</t:Interval><t:DayOfMonth>31</t:DayOfMonth></t:AbsoluteMonthlyRecurrence>",
            start_date: "2027-01-31+01:00",
            ..mondays()
        };
        let fake = Fake::new(shape, Vec::new());
        let far = at("2042-08-31T09:00:00Z");
        let mut event = series(vec![march, far], false);
        event.start = at("2027-01-31T09:00:00Z");
        event.end = at("2027-01-31T10:00:00Z");
        event.recurrence.as_mut().unwrap().rrule = "FREQ=MONTHLY;BYMONTHDAY=31;COUNT=120".into();
        let created = run(&fake, event).await.unwrap();
        assert_eq!(fake.deleted(), vec![3]);
        assert_eq!(created.recurrence.unwrap().exceptions, vec![march]);
        assert!(
            fake.bodies(Probe).len() < 16,
            "{} probes",
            fake.bodies(Probe).len()
        );
    }

    /// Daily 19:00 New York through 10 November, as READ_RULE 7 reads it
    /// back (`…T045959Z` of the 11th): the create writes EndDate 10 November,
    /// and a deletion on the 10th's occurrence, 00:00 UTC on the 11th, lies
    /// within the series and is deleted, not skipped past its end.
    #[tokio::test]
    async fn a_deletion_on_the_last_day_of_a_blind_spot_remainder_is_placed() {
        let first = at("2026-11-03T00:00:00Z");
        let slots: Vec<DateTime<Utc>> = (0..9).map(|i| first + chrono::Duration::days(i)).collect();
        let last = at("2026-11-11T00:00:00Z");
        assert_eq!(slots.last(), Some(&last));
        let shape = Shape {
            slots,
            pattern: "<t:DailyRecurrence><t:Interval>1</t:Interval></t:DailyRecurrence>",
            start_date: "2026-11-02-05:00",
            start_zone: "Eastern Standard Time",
            end_zone: "Eastern Standard Time",
            ..mondays()
        };
        let fake = Fake::new(shape, Vec::new());
        let mut event = series(vec![last], false);
        event.start = first;
        event.end = first + chrono::Duration::hours(1);
        event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;UNTIL=20261111T045959Z".into();
        event.tzid = Some("America/New_York".into());
        event.end_tzid = event.tzid.clone();
        let created = run(&fake, event).await.unwrap();
        let creates = fake.bodies(Create);
        assert_eq!(creates.len(), 1);
        assert!(
            creates[0].contains("<t:EndDate>2026-11-10</t:EndDate>"),
            "{}",
            creates[0]
        );
        assert_eq!(fake.deleted(), vec![9]);
        assert_eq!(created.recurrence.unwrap().exceptions, vec![last]);
    }

    /// 3d: the series a create returns names the zones it wrote, not the
    /// ones it was asked for: on a server without `UTC`, an end without a
    /// zone took the start's.
    #[tokio::test]
    async fn the_created_series_names_the_zones_it_wrote() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(shape, Vec::new());
        let mut event = series(vec![second], false);
        event.end_tzid = None;
        let without_utc = ServerTimeZones::new(["W. Europe Standard Time"]);
        let created = create(
            &fake,
            "FOLDER|FCK",
            event,
            false,
            Some(&without_utc),
            &Utc,
            today(),
            BUDGET,
            PACING,
        )
        .await
        .unwrap();
        assert_eq!(
            (created.tzid.as_deref(), created.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
        assert!(
            fake.bodies(Create)[0].contains(r#"<t:EndTimeZone Id="W. Europe Standard Time""#),
            "{}",
            fake.bodies(Create)[0]
        );
        // An end in its own zone keeps it.
        let fake = Fake::new(mondays(), Vec::new());
        let mut flight = series(vec![second], false);
        flight.end_tzid = Some("America/New_York".into());
        let created = run(&fake, flight).await.unwrap();
        assert_eq!(created.end_tzid.as_deref(), Some("America/New_York"));
    }

    #[tokio::test]
    async fn a_slot_the_stored_rule_makes_no_occurrence_at_is_skipped() {
        let shape = mondays();
        let second = shape.slots[1];
        let before = at("2026-10-26T09:00:00Z");
        let tuesday = at("2026-11-10T09:00:00Z");
        let after = at("2026-12-14T09:00:00Z");
        let fake = Fake::new(shape, Vec::new());
        let created = run(&fake, series(vec![before, second, tuesday, after], false))
            .await
            .unwrap();
        // Only the Monday was deleted; the others cost a probe or nothing.
        assert_eq!(fake.deleted(), vec![2]);
        assert_eq!(fake.bodies(DeleteOccurrence).len(), 1);
        assert_eq!(created.recurrence.unwrap().exceptions, vec![second]);
        assert!(fake.exists());
    }

    #[tokio::test]
    async fn an_occurrence_that_cannot_be_read_or_was_deleted_by_another_takes_everything_back() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape.clone(),
            vec![(Probe, 0, Fault::Soap("ErrorAccessDenied"))],
        );
        let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone);
        assert_eq!(core.message(), "deletions-not-kept: ews-ErrorAccessDenied");
        assert!(fake.bodies(DeleteOccurrence).is_empty());
        assert_eq!(fake.bodies(DeleteSeries).len(), 1);
        assert!(!fake.exists());

        // An occurrence a fresh series shows deleted, which this run did not
        // delete: something else is writing to it.
        let fake = Fake::new(shape, Vec::new());
        fake.state.lock().unwrap().deleted.insert(2);
        let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone);
        assert_eq!(core.message(), "deletions-not-kept: control");
    }

    #[tokio::test]
    async fn the_proof_catches_a_delete_that_was_not_made_or_hit_another_date() {
        let shape = mondays();
        let second = shape.slots[1];
        for fault in [Fault::Pretend, Fault::Other(3)] {
            let fake = Fake::new(shape.clone(), vec![(DeleteOccurrence, 0, fault.clone())]);
            let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
            assert!(undone, "{fault:?}");
            assert_eq!(
                core.message(),
                "deletions-not-kept: after-control",
                "{fault:?}"
            );
            assert!(!fake.exists(), "{fault:?}");
        }
    }

    #[tokio::test]
    async fn a_busy_server_is_waited_out_in_all_its_shapes() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::Busy(Some(2))),
                (DeleteOccurrence, 0, Fault::BusyAs500(None)),
                (Read, 1, Fault::Busy(None)),
            ],
        );
        run(&fake, series(vec![second], false)).await.unwrap();
        assert_eq!(fake.deleted(), vec![2]);
        assert_eq!(fake.bodies(Probe).len(), 2);
        assert_eq!(fake.bodies(DeleteOccurrence).len(), 2);
    }

    /// HTTP 429 is a busy server too (decision 270): the step waits it out
    /// as it waits out `ErrorServerBusy`, and the run completes.
    #[tokio::test]
    async fn a_429_is_waited_out_as_a_busy_server() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(shape, vec![(DeleteOccurrence, 0, Fault::TooMany(Some(5)))]);
        run(&fake, series(vec![second], false)).await.unwrap();
        assert_eq!(fake.deleted(), vec![2]);
        assert_eq!(fake.bodies(DeleteOccurrence).len(), 2);
        // Sent again after the wait: never read as a lost answer and probed.
        assert_eq!(fake.bodies(Probe).len(), 1);
    }

    #[tokio::test]
    async fn a_back_off_beyond_the_budget_takes_back_at_once_waiting_out_its_own() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::Busy(Some(60_000))),
                // The take-back meets the same throttle, and waits it out.
                (DeleteSeries, 0, Fault::Busy(Some(5))),
            ],
        );
        let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone);
        // The provider was busy, not the run slow (276).
        assert!(
            core.message().starts_with(&format!(
                "deletions-not-kept: {} wait=",
                cal_core::PROVIDER_BUSY
            )),
            "{core:?}"
        );
        assert_eq!(
            core.facts().and_then(|facts| facts.why.as_deref()),
            Some(cal_core::PROVIDER_BUSY)
        );
        // What is left of the longest wait Exchange named goes along, for the
        // account (DESIGN-write-operations.md §9.4.5a); the take-back's own
        // shorter one never shortens it.
        let left = core.provider_wait().expect("a wait");
        assert!(
            left > Duration::from_secs(55) && left <= Duration::from_secs(60),
            "{core:?}"
        );
        // With the answer that named it, which holds the whole account.
        assert_eq!(core.wait_busy(), Some(mailbox(BusyDetail::ServerBusy)));
        assert_eq!(fake.bodies(DeleteSeries).len(), 2);
        assert!(!fake.exists());
    }

    /// The same with HTTP 429 and the `Retry-After` it names: the wait goes
    /// along, and the take-back's own 429 is waited out, never read as lost.
    #[tokio::test]
    async fn a_429_beyond_the_budget_takes_back_naming_its_wait() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::TooMany(Some(60_000))),
                (DeleteSeries, 0, Fault::TooMany(Some(5))),
            ],
        );
        let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone);
        assert!(
            core.message().starts_with(&format!(
                "deletions-not-kept: {} wait=",
                cal_core::PROVIDER_BUSY
            )),
            "{core:?}"
        );
        assert_eq!(
            core.facts().and_then(|facts| facts.why.as_deref()),
            Some(cal_core::PROVIDER_BUSY)
        );
        let left = core.provider_wait().expect("a wait");
        assert!(
            left > Duration::from_secs(55) && left <= Duration::from_secs(60),
            "{core:?}"
        );
        assert_eq!(core.wait_busy(), Some(mailbox(BusyDetail::TooManyRequests)));
        assert_eq!(fake.bodies(DeleteSeries).len(), 2);
        assert!(!fake.exists());
    }

    /// A busy answer whose wait no longer fits the time to settle stops the
    /// run; the take-back's time holds it, so it is sat out before the
    /// delete (G4), and by the outcome it has passed.
    #[tokio::test]
    async fn a_take_back_sits_out_a_short_wait_first() {
        // Exchange backs off 200 ms on both probes: the second does not fit
        // what is left to settle, so the step stops busy. The time kept to
        // take back holds the rest of the wait and the first delete's floor,
        // so the wait is sat out before the delete goes out (G4).
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::Busy(Some(200))),
                (Probe, 1, Fault::Busy(Some(200))),
            ],
        );
        let budget = SettleBudget {
            settle: Duration::from_millis(300),
            undo: Duration::from_secs(1),
        };
        let event = series(vec![second], false);
        let result = run_on(&fake, event, &Utc, today(), budget).await;
        let (undone, core) = not_kept(result);
        assert!(undone);
        assert_eq!(
            core.facts().and_then(|facts| facts.why.as_deref()),
            Some(cal_core::PROVIDER_BUSY)
        );
        assert_eq!(core.provider_wait(), None, "{core:?}");
        assert_eq!(fake.bodies(DeleteSeries).len(), 1);
        assert!(!fake.exists());
        let last_busy = *fake.sent_at(Probe).last().expect("a probe");
        let delete = fake.sent_at(DeleteSeries)[0];
        assert!(
            delete >= last_busy + Duration::from_millis(200),
            "the delete went out while Exchange's back-off ran"
        );
    }

    /// A wait that fits the take-back's time beside the quick answers so far
    /// but not beside the first delete's floor is not sat out: the delete
    /// goes out at once, and the rest of the wait goes with the outcome.
    #[tokio::test]
    async fn a_take_back_keeps_room_for_its_first_deletes_floor() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::Busy(Some(200))),
                (Probe, 1, Fault::Busy(Some(200))),
            ],
        );
        let budget = SettleBudget {
            settle: Duration::from_millis(300),
            undo: Duration::from_millis(550),
        };
        let event = series(vec![second], false);
        let result = run_on(&fake, event, &Utc, today(), budget).await;
        let (undone, core) = not_kept(result);
        assert!(undone);
        assert!(core.provider_wait().is_some(), "{core:?}");
        assert_eq!(fake.bodies(DeleteSeries).len(), 1);
        assert!(!fake.exists());
        let last_busy = *fake.sent_at(Probe).last().expect("a probe");
        let delete = fake.sent_at(DeleteSeries)[0];
        assert!(
            delete < last_busy + Duration::from_millis(200),
            "the delete sat out a back-off that left no room for its floor"
        );
    }

    /// A wait Exchange named that the run waited out is not named with the
    /// outcome: by then it has passed.
    #[tokio::test]
    async fn a_wait_already_waited_out_is_not_named() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::Busy(Some(30))),
                (DeleteOccurrence, 0, Fault::Pretend),
            ],
        );
        let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone);
        assert_eq!(core.message(), "deletions-not-kept: after-control");
        assert_eq!(core.provider_wait(), None, "{core:?}");
        assert_eq!(core.wait_busy(), None, "{core:?}");
    }

    #[tokio::test]
    async fn a_lost_delete_answer_is_decided_by_the_occurrence() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(shape, vec![(DeleteOccurrence, 0, Fault::LostAfter)]);
        run(&fake, series(vec![second], false)).await.unwrap();
        // The occurrence, read again, said it was deleted: no second delete.
        assert_eq!(fake.bodies(Probe).len(), 2);
        assert_eq!(fake.bodies(DeleteOccurrence).len(), 1);
        assert_eq!(fake.deleted(), vec![2]);
    }

    #[tokio::test]
    async fn a_delete_the_server_failed_at_is_decided_by_the_occurrence() {
        let shape = mondays();
        let second = shape.slots[1];
        for fault in [
            Fault::Soap("ErrorMailboxStoreUnavailable"),
            Fault::SoapIn500("ErrorInternalServerError"),
        ] {
            let fake = Fake::new(shape.clone(), vec![(DeleteOccurrence, 0, fault.clone())]);
            run(&fake, series(vec![second], false))
                .await
                .unwrap_or_else(|err| panic!("{fault:?}: {err:?}"));
            assert_eq!(fake.bodies(DeleteOccurrence).len(), 2, "{fault:?}");
            assert_eq!(fake.deleted(), vec![2], "{fault:?}");
        }
    }

    /// Reads the server keeps failing at end as time run out, as in
    /// `series_steps`; answered slowly, they count for the write after them.
    #[tokio::test]
    async fn a_server_failing_its_reads_is_out_of_time_and_counted() {
        let shape = mondays();
        let second = shape.slots[1];
        let budget = SettleBudget {
            settle: Duration::from_millis(400),
            undo: Duration::from_secs(5),
        };
        for fault in [
            Fault::Http(503),
            Fault::Soap("ErrorInternalServerTransientError"),
        ] {
            let faults = (0..500).map(|n| (Probe, n, fault.clone())).collect();
            let fake = Fake::new(shape.clone(), faults);
            let event = series(vec![second], false);
            // The second wait does not fit any more.
            let long = Duration::from_millis(250);
            let pacing = Pacing {
                first_wait: long,
                max_wait: long,
                ..PACING
            };
            let (undone, core) = not_kept(run_paced(&fake, event, budget, pacing).await);
            assert!(undone, "{fault:?}");
            assert_eq!(
                core.message(),
                format!("deletions-not-kept: {}", cal_core::OUT_OF_TIME),
                "{fault:?}"
            );
        }
        let slow = Fault::SlowHttp(503, Duration::from_millis(250));
        let fake = Fake::new(shape, vec![(Read, 1, slow)]);
        let event = invited(series(vec![second], false));
        let (undone, core) = not_kept(run_on(&fake, event, &Utc, today(), budget).await);
        assert!(undone);
        assert_eq!(
            core.message(),
            format!("deletions-not-kept: {}", cal_core::OUT_OF_TIME)
        );
        assert_eq!(fake.bodies(Invite).len(), 0);
    }

    #[tokio::test]
    async fn a_series_whose_create_answer_was_lost_is_found_and_completed() {
        let shape = mondays();
        let second = shape.slots[1];
        for fault in [Fault::LostAfter, Fault::Garbled] {
            let fake = Fake::new(shape.clone(), vec![(Create, 0, fault.clone())]);
            let created = run(&fake, series(vec![second], false)).await.unwrap();
            assert!(created.id.contains("NEW|"), "{fault:?}: {}", created.id);
            assert_eq!(
                fake.kinds(),
                vec![Create, Find, Read, Probe, DeleteOccurrence, Read],
                "{fault:?}"
            );
            assert_eq!(fake.deleted(), vec![2]);
        }
    }

    /// An event nothing follows for: a single one or a series, its invitations
    /// with the create.
    #[tokio::test]
    async fn an_event_whose_create_answer_was_lost_is_found_by_its_key() {
        let single = || NewEvent {
            recurrence: None,
            ..invited(series(Vec::new(), false))
        };
        for (kind, event, id) in [
            (Single, single(), "S:SINGLE1|SCK"),
            (Create, invited(series(Vec::new(), false)), "M:NEW|CK1"),
        ] {
            for fault in [Fault::LostAfter, Fault::Garbled] {
                let fake = Fake::new(mondays(), vec![(kind, 0, fault.clone())]);
                let created = run(&fake, event.clone()).await.unwrap();
                assert_eq!(created.id, id, "{fault:?}");
                assert_eq!(fake.kinds(), vec![kind, Find], "{fault:?}");
                assert!(fake.bodies(kind)[0].contains(r#""SendToAllAndSaveCopy""#));
            }
            // Found by the second look only, after a busy server's own wait.
            let faults = vec![(kind, 0, Fault::LostAfter), (Find, 0, Fault::Busy(Some(3)))];
            let fake = Fake::new(mondays(), faults);
            assert_eq!(run(&fake, event.clone()).await.unwrap().id, id);
            assert_eq!(fake.kinds(), vec![kind, Find, Find]);
        }
    }

    #[tokio::test]
    async fn an_event_that_is_not_found_is_the_error_its_create_ended_with() {
        let plain = || series(Vec::new(), false);
        // Not there after two looks, or after one where the server asks for a
        // longer wait than a create may take, or never read.
        for (second_look, finds) in [
            (None, 2),
            (Some(Fault::Busy(Some(60_000))), 1),
            (Some(Fault::Soap("ErrorAccessDenied")), 2),
            (Some(Fault::Empty), 2),
        ] {
            let mut faults = vec![(Create, 0, Fault::Http(502))];
            faults.extend(second_look.clone().map(|fault| (Find, 0, fault)));
            let fake = Fake::new(mondays(), faults);
            let err = run(&fake, plain()).await.unwrap_err();
            assert!(
                matches!(err, EwsError::Http { status: 502, .. }),
                "{second_look:?}: {err:?}"
            );
            assert_eq!(fake.bodies(Create).len(), 1);
            assert_eq!(fake.bodies(Find).len(), finds, "{second_look:?}");
        }
        // Another event's key is not this one's, and without one nothing is
        // looked for.
        let fake = Fake::new(mondays(), vec![(Create, 1, Fault::Http(502))]);
        run(&fake, plain()).await.unwrap();
        let other = NewEvent {
            key: Some("key-2".into()),
            resumes: None,
            ..plain()
        };
        run(&fake, other).await.unwrap_err();
        assert_eq!(fake.kinds(), vec![Create, Create, Find, Find]);
        let fake = Fake::new(mondays(), vec![(Create, 0, Fault::LostAfter)]);
        let unkeyed = NewEvent {
            key: None,
            resumes: None,
            ..plain()
        };
        run(&fake, unkeyed).await.unwrap_err();
        assert_eq!(fake.kinds(), vec![Create]);
        // Turned down before anything was saved: nothing to look for.
        for fault in [
            Fault::Unreached,
            Fault::NotBuilt,
            Fault::TooMany(Some(5)),
            Fault::Http(422),
            Fault::Soap("ErrorAccessDenied"),
            Fault::SoapIn500("ErrorSchemaValidation"),
        ] {
            let fake = Fake::new(mondays(), vec![(Create, 0, fault.clone())]);
            run(&fake, plain()).await.unwrap_err();
            assert_eq!(fake.kinds(), vec![Create], "{fault:?}");
        }
    }

    #[tokio::test]
    async fn the_create_is_never_sent_twice_and_a_lost_answer_may_stand() {
        let shape = mondays();
        let second = shape.slots[1];
        for fault in [
            Fault::Http(502),
            Fault::Soap("ErrorInternalServerError"),
            Fault::SoapIn500("ErrorInternalServerError"),
            Fault::Empty,
        ] {
            let fake = Fake::new(shape.clone(), vec![(Create, 0, fault.clone())]);
            let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
            assert!(!undone, "{fault:?}");
            assert_eq!(
                core.message(),
                "created-may-stand: create-answer-lost",
                "{fault:?}"
            );
            assert_eq!(fake.kinds(), vec![Create, Find, Find], "{fault:?}");
        }
        // Never sent, or turned down before saving: that error, nothing stands.
        for fault in [
            Fault::Unreached,
            Fault::NotBuilt,
            Fault::TooMany(Some(5)),
            Fault::Http(422),
            Fault::Soap("ErrorQuotaExceeded"),
        ] {
            let fake = Fake::new(shape.clone(), vec![(Create, 0, fault.clone())]);
            let result = run(&fake, series(vec![second], false)).await;
            assert!(
                matches!(
                    result,
                    Err(EwsError::Unreached(_)
                        | EwsError::NotBuilt(_)
                        | EwsError::Busy { .. }
                        | EwsError::Http { .. }
                        | EwsError::Soap { .. })
                ),
                "{fault:?}: {result:?}"
            );
            assert_eq!(fake.kinds(), vec![Create], "{fault:?}");
        }
    }

    #[tokio::test]
    async fn an_empty_answer_is_no_proof_a_series_was_deleted() {
        // The take-back's delete is answered 200 with nothing in it: the
        // series is read, still stands, and is deleted once more.
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::Soap("ErrorAccessDenied")),
                (DeleteSeries, 0, Fault::Empty),
            ],
        );
        let (undone, _) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone);
        assert_eq!(fake.bodies(DeleteSeries).len(), 2);
        assert!(!fake.exists());
    }

    #[tokio::test]
    async fn an_invitation_that_never_left_takes_back_silently() {
        let shape = mondays();
        let second = shape.slots[1];
        for fault in [Fault::Unreached, Fault::NotBuilt] {
            let fake = Fake::new(shape.clone(), vec![(Invite, 0, fault.clone())]);
            let (undone, core) = not_kept(run(&fake, invited(series(vec![second], false))).await);
            assert!(undone, "{fault:?}");
            assert_eq!(
                core.message(),
                "deletions-not-kept: invitation",
                "{fault:?}"
            );
            assert!(
                fake.bodies(DeleteSeries)[0].contains(r#"SendMeetingCancellations="SendToNone""#),
                "{fault:?}"
            );
        }
    }

    /// A series of every kind of step: one occurrence deleted, one changed
    /// where it stands, one moved past its neighbour, and a guest.
    fn of_every_kind() -> (Shape, NewEvent) {
        let shape = mondays();
        let slots = shape.slots.clone();
        let past = slots[2] + chrono::Duration::days(1);
        let rows = vec![
            changed(slots[1], "Review", past),
            changed(slots[4], "Planning", slots[4] + chrono::Duration::hours(2)),
        ];
        (shape, invited(with_changed(vec![slots[3]], rows)))
    }

    /// The time a try gets that meets a fault that lasts.
    const SHORT: SettleBudget = SettleBudget {
        settle: Duration::from_millis(150),
        undo: Duration::from_millis(150),
    };

    /// Every request `fake` was asked, as its kind and which of them it was.
    fn asked(fake: &Fake) -> Vec<(Kind, usize)> {
        let mut requests: Vec<(Kind, usize)> = Vec::new();
        for kind in fake.kinds() {
            let nth = requests.iter().filter(|(k, _)| *k == kind).count();
            requests.push((kind, nth));
        }
        requests
    }

    /// `fault` on every request of `kind` from the `nth` on.
    fn from_then_on(kind: Kind, nth: usize, fault: &Fault) -> Vec<(Kind, usize, Fault)> {
        (nth..nth + 200)
            .map(|nth| (kind, nth, fault.clone()))
            .collect()
    }

    /// Whichever request a try ends at because of something that may pass:
    /// what is sent again makes the series whole, writes nothing twice, and
    /// invites everyone once.
    #[tokio::test]
    async fn a_series_left_at_any_step_is_brought_to_its_end() {
        let (shape, event) = of_every_kind();
        let clean = Fake::new(shape.clone(), Vec::new());
        run(&clean, event.clone()).await.unwrap();
        let whole = clean.stands();
        assert_eq!((whole.0, whole.3, whole.4), (true, 1, 1));
        assert_eq!(whole.1, vec![2, 4]);
        let mut left = 0;
        for (kind, nth) in asked(&clean) {
            for fault in [
                Fault::Busy(Some(60_000)),
                Fault::LostAfter,
                Fault::Unreached,
                Fault::Http(503),
                Fault::Http(401),
                Fault::Http(404),
                Fault::Soap("ErrorPasswordExpired"),
            ] {
                let label = format!("{kind:?} {nth} {fault:?}");
                let faults = from_then_on(kind, nth, &fault);
                let fake = Fake::new(shape.clone(), faults);
                let first = run_keyed(&fake, event.clone(), SHORT).await;
                assert!(fake.bodies(DeleteSeries).is_empty(), "{label}");
                if first.is_ok() {
                    assert_eq!(fake.stands(), whole, "{label}");
                    continue;
                }
                // The key says what stands, as the caller looks it up.
                let again = match fake.exists() {
                    true => resumed(event.clone()),
                    false => event.clone(),
                };
                if fake.exists() && kind != Create {
                    left += 1;
                    let (undone, core) = not_kept(first);
                    assert!(!undone, "{label}");
                    assert_eq!(core.landed(), cal_core::Landed::Maybe, "{label}");
                }
                let fake = fake.later(Vec::new());
                run_keyed(&fake, again, BUDGET).await.expect(&label);
                assert_eq!(fake.stands(), whole, "{label}");
            }
        }
        assert!(left > 20, "{left}");
    }

    /// What Exchange turns down for good ends a first try with nothing left
    /// of it. A later try leaves the series as it found it or further.
    #[tokio::test]
    async fn a_refusal_takes_back_a_first_try_and_leaves_what_an_earlier_one_made() {
        let (shape, event) = of_every_kind();
        let refused = Fault::Soap("ErrorAccessDenied");
        let clean = Fake::new(shape.clone(), Vec::new());
        run(&clean, event.clone()).await.unwrap();
        let whole = clean.stands();
        for (kind, nth) in asked(&clean) {
            let label = format!("{kind:?} {nth}");
            let fake = Fake::new(shape.clone(), from_then_on(kind, nth, &refused));
            if run_keyed(&fake, event.clone(), SHORT).await.is_err() {
                let (exists, .., singles, _) = fake.stands();
                assert!(!exists && singles == 0, "{label}");
            }
        }

        let begin = || async {
            // The appointment is made, the occurrence it comes from still stands.
            let faults = vec![(DeleteOccurrence, 1, Fault::Busy(Some(60_000)))];
            let fake = Fake::new(shape.clone(), faults);
            let (undone, _) = not_kept(run_keyed(&fake, event.clone(), BUDGET).await);
            assert!(!undone);
            assert_eq!(fake.stands().3, 1);
            fake
        };
        let clean = begin().await.later(Vec::new());
        run_keyed(&clean, resumed(event.clone()), BUDGET)
            .await
            .unwrap();
        assert_eq!(clean.stands(), whole);
        // The appointment made in the first try is found, not made again.
        assert!(clean.bodies(Single).is_empty());
        let mut unfinished = 0;
        for (kind, nth) in asked(&clean) {
            let label = format!("{kind:?} {nth}");
            let fake = begin().await.later(from_then_on(kind, nth, &refused));
            let result = run_keyed(&fake, resumed(event.clone()), SHORT).await;
            assert!(fake.exists(), "{label}");
            assert!(fake.bodies(DeleteSeries).is_empty(), "{label}");
            assert!(fake.bodies(DeleteSingle).is_empty(), "{label}");
            if let Err(err @ EwsError::Unfinished { .. }) = result {
                unfinished += 1;
                let core = crate::to_core_error_for_tests(err);
                assert_eq!(core.landed(), cal_core::Landed::Partly, "{label}");
            }
            let fake = fake.later(Vec::new());
            run_keyed(&fake, resumed(event.clone()), BUDGET)
                .await
                .expect(&label);
            assert_eq!(fake.stands(), whole, "{label}");
        }
        assert!(unfinished > 4, "{unfinished}");
    }

    /// What was deleted before a try began stands in the way of nothing: no
    /// answer says where such an occurrence stood, and what the user deleted
    /// meanwhile stays deleted.
    #[tokio::test]
    async fn a_later_try_finds_its_slots_between_those_deleted_already() {
        let shape = mondays();
        let slots = shape.slots.clone();
        let stray = slots[2] + chrono::Duration::days(1);
        // The second and third deleted by the earlier try, the fifth by
        // somebody since; the rule makes no occurrence at the stray slot.
        let fake = Fake::begun(shape, &[2, 3, 5], Vec::new());
        let wanted = vec![slots[1], slots[2], stray, slots[3]];
        let event = resumed(series(wanted, false));
        let created = run_keyed(&fake, event, BUDGET).await.unwrap();
        assert_eq!(fake.deleted(), vec![2, 3, 4, 5]);
        assert_eq!(fake.bodies(DeleteOccurrence).len(), 1);
        assert!(fake.bodies(Create).is_empty());
        let kept = created.recurrence.unwrap().exceptions;
        // With the one somebody deleted.
        for slot in &slots[1..5] {
            assert!(kept.contains(slot), "{slot}: {kept:?}");
        }
        assert!(!kept.contains(&stray));
    }

    /// Somebody deletes an occurrence between the look at it and its delete: a
    /// series gone on with has it as asked, one just made is nobody else's.
    #[tokio::test]
    async fn an_occurrence_somebody_deleted_first_is_deleted_as_asked() {
        let shape = mondays();
        let event = series(vec![shape.slots[1], shape.slots[3]], false);
        let faults = || vec![(DeleteOccurrence, 0, Fault::DeletedBefore)];
        let fake = Fake::begun(shape.clone(), &[], faults());
        run_keyed(&fake, resumed(event.clone()), BUDGET)
            .await
            .unwrap();
        assert_eq!(fake.deleted(), vec![2, 4]);

        let fake = Fake::new(shape, faults());
        let (undone, _) = not_kept(run_keyed(&fake, event, BUDGET).await);
        assert!(undone);
    }

    /// The appointment a changed occurrence became outlives its series where
    /// Exchange is busy as it is taken back. The next try finds it.
    #[tokio::test]
    async fn an_appointment_left_by_a_series_taken_back_is_found() {
        let (shape, event) = of_every_kind();
        let clean = Fake::new(shape.clone(), Vec::new());
        run(&clean, event.clone()).await.unwrap();
        let mut faults = from_then_on(DeleteSingle, 0, &Fault::Busy(Some(60_000)));
        faults.push((DeleteOccurrence, 1, Fault::Soap("ErrorAccessDenied")));
        let fake = Fake::new(shape, faults);
        let (undone, _) = not_kept(run_keyed(&fake, event.clone(), SHORT).await);
        assert!(!undone && !fake.exists());
        assert_eq!(fake.stands().3, 1);
        let fake = fake.later(Vec::new());
        run_keyed(&fake, event, BUDGET).await.unwrap();
        assert_eq!(fake.stands(), clean.stands());
    }

    /// An event that does not repeat was whole with its create.
    #[tokio::test]
    async fn an_event_that_does_not_repeat_is_whole_when_it_is_gone_on_with() {
        let shape = mondays();
        let event = NewEvent {
            recurrence: None,
            ..series(Vec::new(), false)
        };
        let fake = Fake::begun(shape, &[], Vec::new());
        run_keyed(&fake, resumed(event), BUDGET).await.unwrap();
        assert_eq!(fake.kinds(), vec![Read]);
    }

    /// A series that is gone by the next try is not made again by it, and
    /// nothing is written.
    #[tokio::test]
    async fn a_series_gone_by_the_next_try_is_said_to_be_gone() {
        let shape = mondays();
        let event = resumed(series(vec![shape.slots[1]], false));
        let fake = Fake::new(shape, Vec::new());
        let err = run_keyed(&fake, event, BUDGET).await.unwrap_err();
        let core = crate::to_core_error_for_tests(err);
        assert_eq!(core.class(), cal_core::ErrorClass::NotFound);
        assert_eq!(fake.kinds(), vec![Read]);
    }

    /// The answer to a create sent again is lost, and the key finds the
    /// series an earlier try made: that one is gone on with, never deleted.
    #[tokio::test]
    async fn a_series_the_key_finds_may_be_an_earlier_trys() {
        let shape = mondays();
        let slots = shape.slots.clone();
        let event = || series(vec![slots[1], slots[3]], false);
        let lost = (Create, 0, Fault::Http(502));
        let fake = Fake::begun(shape.clone(), &[2], vec![lost.clone()]);
        run_keyed(&fake, event(), BUDGET).await.unwrap();
        assert_eq!(fake.deleted(), vec![2, 4]);

        let refused = (DeleteOccurrence, 0, Fault::Soap("ErrorAccessDenied"));
        let fake = Fake::begun(shape, &[2], vec![lost, refused]);
        let err = run_keyed(&fake, event(), BUDGET).await.unwrap_err();
        assert!(matches!(err, EwsError::Unfinished { .. }), "{err:?}");
        assert!(fake.exists());
    }

    /// Past the invitation, a series taken back mails everyone a
    /// cancellation: a read whose answer is lost is no reason for one.
    #[tokio::test]
    async fn an_invited_series_is_read_again_before_it_is_given_up() {
        let shape = mondays();
        let second = shape.slots[1];
        for faults in [
            vec![(Read, 2, Fault::LostAfter)],
            vec![(Read, 2, Fault::Unreached), (Read, 3, Fault::Http(502))],
            vec![(Read, 2, Fault::Soap("ErrorInternalServerTransientError"))],
            vec![(Read, 2, Fault::SoapIn500("soap:Server"))],
            // A body lost on the way, a proxy's page.
            vec![(Read, 2, Fault::Empty), (Read, 3, Fault::Garbled)],
            // It hangs: cut off with time left for another one.
            vec![(Read, 2, Fault::Slow(Duration::from_secs(60)))],
            // Slower than what is left for the read.
            vec![(Invite, 0, Fault::Slow(Duration::from_millis(1250)))],
        ] {
            let label = format!("{faults:?}");
            let fake = Fake::new(shape.clone(), faults);
            let budget = SettleBudget {
                settle: Duration::from_millis(1500),
                undo: Duration::from_secs(2),
            };
            let event = invited(series(vec![second], false));
            let kept = run_on(&fake, event, &Utc, today(), budget)
                .await
                .unwrap_or_else(|err| panic!("{label}: {err:?}"));
            // The look brought its answer in the end: nothing to check by hand.
            assert_eq!(kept.last_look_error, None, "{label}");
            assert!(fake.exists(), "{label}");
            assert_eq!(fake.deleted(), [2], "{label}");
            assert_eq!(fake.bodies(Invite).len(), 1, "{label}");
        }
    }

    /// The deletions are proven and the invitation is out: a last look that
    /// brings no answer is told, and no reason to cancel the meeting (Toni,
    /// 2026-12-22).
    #[tokio::test]
    async fn an_invited_series_is_kept_where_the_last_look_brings_no_answer() {
        let shape = mondays();
        let second = shape.slots[1];
        let budget = SettleBudget {
            settle: Duration::from_millis(500),
            undo: Duration::from_secs(5),
        };
        let network = |why: &str| cal_core::Error::Network(why.into()).to_write_error();
        let from_then_on = |fault: Fault| (2..500).map(|n| (Read, n, fault.clone())).collect();
        for (faults, told) in [
            // A refusal says what it says: not asked again.
            (
                vec![(Read, 2, Fault::Soap("ErrorAccessDenied"))],
                vec![network("ews-ErrorAccessDenied")],
            ),
            (
                vec![(Read, 2, Fault::SoapIn500("a:ErrorAccessDenied"))],
                vec![network("http-500")],
            ),
            (
                from_then_on(Fault::Http(503)),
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
            let event = invited(series(vec![second], false));
            let kept = run_on(&fake, event, &Utc, today(), budget)
                .await
                .unwrap_or_else(|err| panic!("{label}: {err:?}"));
            let missed = kept.last_look_error.expect("told");
            assert!(told.contains(&missed), "{label}: {missed:?}");
            assert!(fake.exists() && fake.bodies(DeleteSeries).is_empty());
            assert_eq!(fake.bodies(Invite).len(), 1, "{label}");
            assert_eq!(fake.deleted(), [2], "{label}");
            // The key the invitation left, not the one read before it.
            assert_eq!(kept.id, format!("M:NEW|{}", fake.key()), "{label}");
        }
        // Exchange named a wait: it is told, for the account's gate.
        let fake = Fake::new(shape.clone(), from_then_on(Fault::Busy(Some(600_000))));
        let event = invited(series(vec![second], false));
        let kept = run_on(&fake, event, &Utc, today(), budget).await.unwrap();
        let told = kept.last_look_error.expect("told");
        assert_eq!(told.refusal, Some(cal_core::WriteRefusal::ProviderBusy));
        assert!(told.wait_ms.is_some(), "{told:?}");
        // The look before the invitation is the proof, and a series that is
        // gone is not kept.
        for faults in [
            vec![(Read, 1, Fault::Soap("ErrorAccessDenied"))],
            vec![(Read, 2, Fault::Soap("ErrorItemNotFound"))],
            vec![(Read, 2, Fault::SoapIn500("a:ErrorItemNotFound"))],
        ] {
            let label = format!("{faults:?}");
            let fake = Fake::new(shape.clone(), faults);
            let (undone, _) = not_kept(run(&fake, invited(series(vec![second], false))).await);
            assert!(undone && !fake.exists(), "{label}");
        }
    }

    /// A probe of an occurrence changes nothing either.
    #[tokio::test]
    async fn a_lost_probe_is_sent_again() {
        let shape = mondays();
        let (second, fourth) = (shape.slots[1], shape.slots[3]);
        for faults in [
            vec![(Probe, 1, Fault::LostAfter)],
            vec![(Probe, 0, Fault::Http(502)), (Probe, 1, Fault::Empty)],
            // It hangs: cut off, and how long it hung keeps no write back.
            vec![(Probe, 0, Fault::Slow(Duration::from_secs(60)))],
            // The one that says what a lost delete did.
            vec![
                (DeleteOccurrence, 0, Fault::LostAfter),
                (Probe, 1, Fault::LostAfter),
            ],
        ] {
            let label = format!("{faults:?}");
            let fake = Fake::new(shape.clone(), faults);
            run(&fake, series(vec![second, fourth], false))
                .await
                .unwrap_or_else(|err| panic!("{label}: {err:?}"));
            assert_eq!(fake.deleted(), [2, 4], "{label}");
        }
    }

    #[tokio::test]
    async fn no_invitation_goes_out_once_the_steps_time_is_spent() {
        // The proof's read may borrow time past the budget; the invitation,
        // which mails the invitees, may not.
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![(Read, 1, Fault::Slow(Duration::from_millis(300)))],
        );
        let budget = SettleBudget {
            settle: Duration::from_millis(200),
            undo: Duration::from_secs(2),
        };
        let (undone, core) = not_kept(
            run_on(
                &fake,
                invited(series(vec![second], false)),
                &Utc,
                today(),
                budget,
            )
            .await,
        );
        assert!(undone);
        assert_eq!(
            core.message(),
            format!("deletions-not-kept: {}", cal_core::OUT_OF_TIME)
        );
        assert!(!fake.kinds().contains(&Invite));
        assert!(fake.bodies(DeleteSeries)[0].contains(r#"SendMeetingCancellations="SendToNone""#));
    }

    /// A take-back turned away busy for longer than it may wait: the series
    /// may stand, and the outcome names what is left of the longest wait
    /// Exchange named, the take-back's own included (§9.4.5a).
    #[tokio::test]
    async fn a_take_back_turned_away_busy_names_its_wait_where_the_series_may_stand() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![
                (Probe, 0, Fault::Busy(Some(60_000))),
                (DeleteSeries, 0, Fault::Busy(Some(600_000))),
            ],
        );
        let (undone, core) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(!undone, "{core:?}");
        assert!(
            core.message().starts_with(&format!(
                "created-may-stand: {} wait=",
                cal_core::PROVIDER_BUSY
            )),
            "{core:?}"
        );
        assert_eq!(
            core.facts().and_then(|facts| facts.why.as_deref()),
            Some(cal_core::PROVIDER_BUSY)
        );
        let left = core.provider_wait().expect("a wait");
        assert!(
            left > Duration::from_secs(590) && left <= Duration::from_secs(600),
            "{core:?}"
        );
        assert_eq!(core.wait_busy(), Some(mailbox(BusyDetail::ServerBusy)));
        assert!(fake.exists());
    }

    #[tokio::test]
    async fn the_take_back_decides_what_stands() {
        let shape = mondays();
        let second = shape.slots[1];
        // Its answer lost after it was made: the series is gone.
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Probe, 0, Fault::Soap("ErrorAccessDenied")),
                (DeleteSeries, 0, Fault::LostAfter),
            ],
        );
        let (undone, _) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone);
        // Not made, and the read that says so lost once: deleted once more.
        let fake = Fake::new(
            shape.clone(),
            vec![
                (Probe, 0, Fault::Soap("ErrorAccessDenied")),
                (DeleteSeries, 0, Fault::Http(503)),
                (Read, 1, Fault::LostAfter),
            ],
        );
        let (undone, _) = not_kept(run(&fake, series(vec![second], false)).await);
        assert!(undone && !fake.exists());
        // The server fails throughout: it may stand.
        let mut faults = vec![
            (Probe, 0, Fault::Soap("ErrorAccessDenied")),
            (DeleteSeries, 0, Fault::Http(500)),
        ];
        faults.extend((1..500).map(|n| (Read, n, Fault::Http(500))));
        let fake = Fake::new(shape, faults);
        let budget = SettleBudget {
            settle: Duration::from_secs(5),
            undo: Duration::from_millis(300),
        };
        let event = series(vec![second], false);
        let (undone, core) = not_kept(run_on(&fake, event, &Utc, today(), budget).await);
        assert!(!undone);
        assert_eq!(core.message(), "created-may-stand: ews-ErrorAccessDenied");
        assert!(fake.exists());
    }

    #[tokio::test]
    async fn the_clock_counts_the_time_requests_take() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(shape, vec![(Probe, 0, Fault::Slow(Duration::from_secs(5)))]);
        let budget = SettleBudget {
            settle: Duration::from_millis(150),
            undo: Duration::from_secs(2),
        };
        let started = std::time::Instant::now();
        let (undone, core) =
            not_kept(run_on(&fake, series(vec![second], false), &Utc, today(), budget).await);
        assert!(undone);
        // The probe was cut off at the budget, long before its answer would
        // have come.
        assert_eq!(
            core.message(),
            format!("deletions-not-kept: {}", cal_core::OUT_OF_TIME)
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn an_all_day_series_is_matched_by_its_day_east_and_west() {
        // Aperio writes an all-day series without a zone: Exchange stores UTC
        // midnights (ews.md). The views send the device's midnights.
        let shape = Shape {
            slots: weekly(at("2026-11-02T00:00:00Z"), 6),
            length: chrono::Duration::days(1),
            all_day: true,
            start_zone: "Greenwich Standard Time",
            end_zone: "tzone://Microsoft/Utc",
            ..mondays()
        };
        for hours in [-11, -8, -5, 1, 9, 12, 14] {
            let device = chrono::FixedOffset::east_opt(hours * 3600).unwrap();
            let midnight = |day: &str| {
                chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_local_timezone(device)
                    .unwrap()
                    .with_timezone(&Utc)
            };
            let fake = Fake::new(shape.clone(), Vec::new());
            let deleted = vec![midnight("2026-11-09"), at("2026-11-23T00:00:00Z")];
            run_on(&fake, series(deleted, true), &device, today(), BUDGET)
                .await
                .unwrap_or_else(|err| panic!("UTC{hours:+}: {err}"));
            assert_eq!(fake.deleted(), vec![2, 4], "UTC{hours:+}");
        }
    }

    #[tokio::test]
    async fn an_invitation_that_may_have_gone_out_is_cancelled_with_the_take_back() {
        let shape = mondays();
        let second = shape.slots[1];
        // Lost: it may have gone out. The take-back cancels.
        let fake = Fake::new(shape.clone(), vec![(Invite, 0, Fault::Http(503))]);
        let (undone, core) = not_kept(run(&fake, invited(series(vec![second], false))).await);
        assert!(undone);
        assert_eq!(core.message(), "deletions-not-kept: invited invitation");
        assert!(fake.bodies(DeleteSeries)[0]
            .contains(r#"SendMeetingCancellations="SendToAllAndSaveCopy""#));
        // Turned down whole: nothing went out, the take-back is silent.
        let fake = Fake::new(
            shape,
            vec![(Invite, 0, Fault::Soap("ErrorSchemaValidation"))],
        );
        let (undone, core) = not_kept(run(&fake, invited(series(vec![second], false))).await);
        assert!(undone);
        assert_eq!(core.message(), "deletions-not-kept: invitation");
        assert!(fake.bodies(DeleteSeries)[0].contains(r#"SendMeetingCancellations="SendToNone""#));
    }

    #[tokio::test]
    async fn a_delete_refused_for_its_key_is_sent_once_more_with_the_series_key() {
        let shape = mondays();
        let second = shape.slots[1];
        let fake = Fake::new(
            shape,
            vec![(
                DeleteOccurrence,
                0,
                Fault::Soap("ErrorChangeKeyRequiredForWriteOperations"),
            )],
        );
        run(&fake, series(vec![second], false)).await.unwrap();
        let deletes = fake.bodies(DeleteOccurrence);
        assert_eq!(deletes.len(), 2);
        assert!(!deletes[0].contains("ChangeKey"));
        assert!(deletes[1].contains(r#"ChangeKey="CK1""#), "{}", deletes[1]);
    }

    #[test]
    fn answers_are_read_as_exchange_gives_them() {
        assert_eq!(
            probe_answer(&item_error(
                "GetItemResponse",
                "ErrorCalendarOccurrenceIsDeletedFromRecurrence"
            )),
            Answer::Deleted
        );
        assert_eq!(
            probe_answer(&item_error(
                "GetItemResponse",
                "ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange"
            )),
            Answer::PastEnd
        );
        assert_eq!(
            probe_answer(&item_error("GetItemResponse", "ErrorAccessDenied")),
            Answer::Unreadable
        );
        assert_eq!(
            probe_answer(&busy(Some(1500))),
            Answer::Busy(Some(Duration::from_millis(1500)))
        );
        // Every busy answer reaches the whole account: Exchange throttles
        // per mailbox.
        let answered = |detail, wait| {
            let reach = cal_core::BusyReach::Account;
            Some((cal_core::Busy { detail, reach }, wait))
        };
        let server_busy = |wait| answered(cal_core::BusyDetail::ServerBusy, wait);
        assert_eq!(busy_of(&Ok(busy(None))), server_busy(None));
        assert_eq!(
            busy_of(&Err(EwsError::Http {
                status: 500,
                message: busy_fault(Some(250)),
            })),
            server_busy(Some(Duration::from_millis(250)))
        );
        assert_eq!(
            busy_of(&Err(EwsError::Soap {
                code: "a:ErrorServerBusy".into(),
                message: String::new(),
                back_off: None,
            })),
            server_busy(None)
        );
        assert_eq!(busy_of(&Err(EwsError::Network("reset".into()))), None);
        // HTTP 429 without a `Retry-After` names no wait.
        assert_eq!(
            busy_of(&Err(EwsError::Busy { wait: None })),
            answered(cal_core::BusyDetail::TooManyRequests, None)
        );
        // A subject that names the code is no busy answer.
        let named = success(
            "GetItemResponse",
            "<m:Items><t:CalendarItem><t:ItemId Id=\"NEW\"/><t:Subject>ErrorServerBusy BackOffMilliseconds 60000</t:Subject></t:CalendarItem></m:Items>",
        );
        assert_eq!(busy_of(&Ok(named.clone())), None);
        assert!(matches!(
            probe_answer(&named),
            Answer::Unreadable | Answer::At(_)
        ));
    }

    #[test]
    fn a_slot_is_logged_as_an_instant_or_a_day_never_with_an_id() {
        let timed = at("2026-11-09T09:00:00Z");
        assert_eq!(
            describe_slot(&Wanted {
                asked: timed,
                slot: timed,
                day: None,
                row: None,
            }),
            "2026-11-09T09:00:00Z"
        );
        // Pago Pago's midnight of the 9th, 11:00 UTC: the day the run reads.
        let asked = at("2026-11-09T11:00:00Z");
        let device = chrono::FixedOffset::east_opt(-11 * 3600).unwrap();
        let day = cal_core::all_day_deletion_day(asked, &device);
        assert_eq!(
            describe_slot(&Wanted {
                asked,
                slot: asked,
                day: Some(day),
                row: None,
            }),
            "2026-11-09"
        );
    }
}
