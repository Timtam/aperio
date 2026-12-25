//! A new series that keeps its deleted and its changed occurrences
//! (decisions 202-213, 263-269), written in steps.
//!
//! A provider that takes no deleted occurrences with a new series, or was
//! never measured to heed them, and no changed ones, gets the series bare;
//! then its occurrences are listed, each deleted one is deleted by its slot,
//! each changed one is written there, and the listing is checked again. A
//! provider that mails the invitees of whatever it is given gets the series
//! without them, and one request at the end invites them
//! (225, [`Provider::invitation`]). Where a step fails the new series is
//! deleted again (203): nothing stands and the old series is untouched. Where
//! even that fails, the outcome says the series may stand (210). Only a last
//! look that brings no answer, once the deletions are proven and the invitees
//! have heard, takes nothing back: everyone would get a cancellation for it.
//! The series stays, and the event says why nobody looked
//! ([`cal_core::Event::last_look_error`]).
//!
//! A creation somebody will send again ([`cal_core::NewEvent::key`]) is not
//! taken back for something that may pass: a provider that is busy or slow, a
//! server error, a lost answer, a refused sign-in. The series is left as far as it got, the
//! outcome says it may stand, with the wait that was asked for, and the next
//! try names it ([`cal_core::NewEvent::resumes`]) and does what is missing.
//! Not where the create itself invited: the guests would see the deleted
//! occurrences until then. A series an earlier try made is never taken back:
//! it stood before this run, and people may know it by now. What is turned
//! down for good there stays undone, and the outcome says so
//! ([`Stopped::Unfinished`]). Under a key every create is one of several, and
//! nobody tells them apart: a series this run did not get confirmed as new
//! counts as an earlier try's, and so does a deletion of a slot that stands in
//! no listing any more.
//!
//! What the steps may take, which deletions are written again and how the
//! outcome is told are cal-core's ([`cal_core::NewEvent::settle_budget`],
//! [`cal_core::deletions_from_today`], [`cal_core::Error::deletions_not_kept`],
//! [`cal_core::Error::created_may_stand`]). This crate holds the clock, the
//! pacing and the order of the requests. A [`Provider`] spells the requests
//! and reads the answers, and its adapter makes the create itself: what is
//! known about a create whose answer was lost differs per provider.
//!
//! The provider's own listing of the new series says where its rule makes an
//! occurrence (269): a deleted slot with no occurrence there, after a second
//! listing, is skipped and logged (207, 266). A changed one takes the series
//! back: skipped, the change would be lost, and the surface said it is kept.
//! An occurrence counts as the one
//! at a slot when it starts there, or at most an hour off — what an outdated
//! zone table can put between Aperio's slot and the provider's — and never
//! past half the way to its neighbours.
//!
//! Exchange has a run of its own: it deletes an occurrence by its index in
//! the series, which nothing here knows.

mod slots;

use std::collections::HashSet;
use std::future::Future;
use std::time::Duration;

use cal_core::{Busy, ErrorClass, Event, NewEvent, SettleBudget, WriteRefusal};
use chrono::{DateTime, Utc};
use tokio::time::Instant;

pub use http::Method;
pub use slots::{Adjustments, Occurrence, Slot};

use slots::{describe_slot, judge, near_counts, skip_reason, Wanted};

/// One request, as the provider's API takes it: its path and query, or a
/// whole address the provider named.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: Method,
    pub path: String,
    pub body: Option<serde_json::Value>,
}

impl Request {
    /// A request without a body.
    pub fn bare(method: Method, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            body: None,
        }
    }
}

/// What the provider answered, whatever its status.
#[derive(Debug, Clone)]
pub struct Answer {
    pub status: u16,
    /// What it asked to wait, where it said.
    pub retry_after: Option<Duration>,
    pub body: String,
}

impl Answer {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Whether the body is JSON at all, as every provider here answers a read.
    fn is_json(&self) -> bool {
        serde_json::from_str::<serde_json::Value>(&self.body).is_ok()
    }
}

/// A request that brought no answer.
#[derive(Debug, Clone)]
pub struct NoAnswer {
    pub cause: Cause,
    /// Why, as the log and the outcome name it.
    pub why: String,
}

/// What kept a request from an answer.
#[derive(Debug, Clone, Copy)]
pub enum Cause {
    /// It was sent and its answer lost: it may have been carried out.
    Lost,
    /// It never reached the provider; the next one may.
    Unreached,
    /// The token endpoint was busy renewing the sign-in on the way, and asked
    /// for a wait where it said. The request was not carried out.
    Busy(Busy, Option<Duration>),
    /// The sign-in was refused: not carried out, nor would anything else be
    /// until the user signs in again. Says nothing against the step itself.
    SignedOut,
    /// Anything else: not carried out, and the same request would fail the
    /// same way.
    Failed,
}

/// One page of a listing.
#[derive(Debug)]
pub struct Page {
    pub occurrences: Vec<Occurrence>,
    /// What names the next page, where there is one.
    pub next: Option<String>,
}

/// The requests of a run and what their answers say.
pub trait Provider: Sync {
    /// The provider, for the log.
    const NAME: &'static str;

    /// Whether the provider may not find a series it just confirmed, for a
    /// moment. A listing answered 404 is then asked again while the time
    /// lasts, a deleted occurrence still listed is read again more often, and
    /// a 404 while taking the series back proves nothing until a listing has
    /// found the series.
    const MAY_LAG: bool = false;

    /// Whether [`Self::proves_deleted`] tells from the answer to a delete, or
    /// the occurrence read after it, that it was made. The listing after the
    /// deletes then confirms what is proven, and a series whose invitees have
    /// heard of it is kept where that listing cannot be read.
    const PROVES_EACH_DELETION: bool = false;

    /// The longest time between two of these occurrences listed in one window;
    /// `None` where the provider takes any.
    const LONGEST_SPAN: Option<chrono::Duration> = None;

    /// Send a request. Any status comes back as an [`Answer`]; only a request
    /// that failed on its way has none.
    fn send(&self, request: Request) -> impl Future<Output = Result<Answer, NoAnswer>> + Send;

    /// What the provider answered to a request of this method where it asked
    /// to slow down and did nothing; `None` for every other answer, a limit
    /// used up for longer than waiting seconds helps with among them.
    fn busy(&self, method: &Method, answer: &Answer) -> Option<Busy>;

    /// Whether an answer that turns a write down leaves open if it was made:
    /// what stands is then read. A server that failed may have made it.
    fn unsure(&self, answer: &Answer) -> bool {
        answer.status >= 500
    }

    /// The reason an answer gives, for the log and the outcome.
    fn why(&self, answer: &Answer) -> String;

    /// The occurrences of `series` that touch the window, deleted ones too
    /// where the provider lists them; `page` is a [`Page::next`].
    fn list(
        &self,
        series: &str,
        window: (DateTime<Utc>, DateTime<Utc>),
        page: Option<&str>,
    ) -> Request;

    /// One occurrence of `series`, wherever it stands. One [`Self::page`] cannot
    /// place says nothing: the run then takes the series back rather than
    /// reading it as one that ends before its deletions.
    fn list_any(&self, series: &str) -> Request;

    /// A listing's answer, `None` where it cannot be read.
    fn page(&self, body: &str) -> Option<Page>;

    /// Delete one occurrence.
    fn delete_occurrence(&self, id: &str) -> Request;

    /// Whether the answer to a delete proves it (208): this occurrence,
    /// deleted, of this series, at this slot — where the answer names them.
    /// `None` where it cannot be read.
    fn proves_deleted(&self, body: &str, series: &str, occurrence: &Occurrence) -> Option<bool>;

    /// Write `row` in the place of one occurrence of `series`, everything the
    /// series says otherwise with it; `None` where the provider is given no
    /// changed occurrences. Sent again where its answer is lost: it says the
    /// same each time.
    fn change_occurrence(&self, _id: &str, _row: &Event, _series: &NewEvent) -> Option<Request> {
        None
    }

    /// Whether the answer to such a write proves it: this occurrence, standing,
    /// of this series, at this slot. `None` where it cannot be read.
    fn proves_changed(&self, _body: &str, _series: &str, _occurrence: &Occurrence) -> Option<bool> {
        None
    }

    /// Read one occurrence.
    fn read_occurrence(&self, id: &str) -> Request;

    /// Whether an occurrence read back is deleted; `None` where the answer
    /// does not tell.
    fn occurrence_gone(&self, answer: &Answer, occurrence: &Occurrence) -> Option<bool>;

    /// Invite the invitees of a series that was created without them, sent
    /// once its deletions are proven (225); `None` where nobody is to be
    /// invited, or was with the create ([`Run::note_invited`]).
    fn invitation(&self, _series: &str) -> Option<Request> {
        None
    }

    /// Delete the new series, telling the invitees or not.
    fn delete_series(&self, series: &str, notify: bool) -> Request;

    /// Whether the answer to deleting the new series says it is gone.
    fn series_deleted(&self, answer: &Answer) -> bool;

    /// Read the new series.
    fn read_series(&self, series: &str) -> Request;

    /// Whether the new series read back is gone; `None` where the answer does
    /// not tell.
    fn series_gone(&self, answer: &Answer) -> Option<bool>;
}

/// How the steps are paced on the provider's clock.
#[derive(Debug, Clone, Copy)]
pub struct Pacing {
    /// The first wait after an answer that asks to slow down without saying
    /// how long, doubled for each one after it…
    pub first_wait: Duration,
    /// …up to this.
    pub max_wait: Duration,
    /// What the listing that checks the result may take past the budget's
    /// end, out of the time kept to take the series back: a read, no write;
    /// it must not throw finished work away.
    pub proof_borrow: Duration,
    /// The least time the first request of a take-back, and the read that
    /// confirms it, are given, whatever is left (226). No read is cut off
    /// before it either, while that much is left.
    pub undo_floor: Duration,
}

impl Pacing {
    /// 1 s, 2 s, 4 s: Google's own advice for a rate limit, and a back-off
    /// for any provider that names no wait.
    pub const DOUBLING: Self = Self {
        first_wait: Duration::from_secs(1),
        max_wait: Duration::from_secs(4),
        proof_borrow: Duration::from_secs(5),
        undo_floor: Duration::from_secs(5),
    };
}

/// How many times a create the provider asked to slow down is sent, after
/// waits of [`Pacing::first_wait`] doubling, or what it asks for while that is
/// no longer than [`Pacing::max_wait`]: the create is not on the clock (226),
/// and a provider answering so made nothing.
const CREATE_BUSY_TRIES: u32 = 3;

/// How many times the listing that checks the deletions is read while it still
/// shows one of them…
const PROOF_READS: u32 = 2;

/// …and for a provider that may lag ([`Provider::MAY_LAG`]).
const LAGGING_PROOF_READS: u32 = 4;

/// Why the steps stopped, for the log and the outcome.
#[derive(Debug, Clone)]
pub struct Failure {
    pub why: String,
    pub step: &'static str,
    /// A look at the series brought nothing to judge it by: no answer in time,
    /// a refused one, one that cannot be read. Says nothing against the series.
    unseen: bool,
    /// Nothing says the step cannot be done: it may go through later.
    later: bool,
}

impl Failure {
    /// A step the provider, or what it holds, stands against.
    pub fn new(step: &'static str, why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            step,
            unseen: false,
            later: false,
        }
    }

    /// A step that may go through later.
    fn for_now(step: &'static str, why: impl Into<String>) -> Self {
        Self {
            later: true,
            ..Self::new(step, why)
        }
    }

    /// A step whose request brought no answer. One that fails before it is
    /// sent, the same way every time, stands against the step.
    fn unanswered(step: &'static str, none: NoAnswer) -> Self {
        match none.cause {
            Cause::Failed => Self::new(step, none.why),
            Cause::Lost | Cause::Unreached | Cause::Busy(..) | Cause::SignedOut => {
                Self::for_now(step, none.why)
            }
        }
    }

    /// A listing that does not show what must stand. A provider whose listing
    /// may lag behind ([`Provider::MAY_LAG`]) shows it later.
    fn not_listed<P: Provider>(step: &'static str, why: &str) -> Self {
        match P::MAY_LAG {
            true => Self::for_now(step, why),
            false => Self::new(step, why),
        }
    }

    /// A step answered by something other than success, for the reason `why`.
    fn answered(step: &'static str, answer: &Answer, why: String) -> Self {
        match answer.status {
            401 | 500.. => Self::for_now(step, why),
            _ => Self::new(step, why),
        }
    }

    /// A step answered by success in words nobody here can read. A page of
    /// something on the way is no answer of the provider's.
    fn unreadable(step: &'static str, answer: &Answer) -> Self {
        match answer.is_json() {
            true => Self::new(step, "unreadable"),
            false => Self::for_now(step, "unreadable"),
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

/// A series the steps did not bring to its end: what stands, and what the core
/// is to say of it.
#[derive(Debug, Clone)]
pub struct NotKept {
    /// Deleted again; otherwise it may stand: taking it back failed, or it was
    /// left as far as it got for the same creation, sent again, to go on with.
    pub undone: bool,
    pub why: String,
    /// Whether the invitees may have heard of it.
    pub invited: bool,
    /// What is left of the wait the provider named that ends last…
    pub wait: Option<Duration>,
    /// …and the busy answer that named it.
    pub answer: Option<Busy>,
}

/// How a series whose steps stopped ends.
#[derive(Debug)]
pub enum Stopped {
    NotKept(NotKept),
    /// An earlier try made it, and a step of this one was turned down for
    /// good: it stands as far as it got ([`cal_core::Error::left_unfinished`]).
    Unfinished(cal_core::Error),
}

/// One create in steps, from its first request to its outcome.
pub struct Run<'a, P> {
    provider: &'a P,
    event: &'a NewEvent,
    adjustments: &'a Adjustments,
    budget: SettleBudget,
    pacing: Pacing,
    /// The new series' id, once the provider confirmed it.
    series: String,
    /// Whether a listing has found the series ([`Provider::MAY_LAG`]).
    found: bool,
    /// When the provider confirmed the create: the budget starts here (226).
    confirmed: Option<Instant>,
    started: Instant,
    /// The deletions made, as the request spelled each, with the slot of the
    /// occurrence it deleted.
    deleted: Vec<(DateTime<Utc>, Slot)>,
    /// The slots of the occurrences changed.
    changed: HashSet<Slot>,
    /// The slots nothing was written at.
    skipped: Vec<Slot>,
    requests: usize,
    retries: usize,
    waited: Duration,
    /// The part of `waited` spent on answers that asked to slow down (276).
    busy_waited: Duration,
    /// The wait the provider named, kept as the latest end of any wait it
    /// named (DESIGN-write-operations.md §9.4.5a, `cal_core::NamedWait`):
    /// what is left of it goes with the outcome, for the account's gate to
    /// honour.
    named: cal_core::NamedWait,
    slowest: Duration,
    /// How often the create was asked to slow down.
    create_busy: u32,
    /// Whether the invitees may have heard of the series.
    invited: bool,
    /// Whether they may have before this run's steps began: with the create, or
    /// in an earlier try.
    told: bool,
    /// Whether an earlier try of this creation made the series and left it
    /// unfinished.
    resumed: bool,
}

impl<'a, P: Provider> Run<'a, P> {
    pub fn new(
        provider: &'a P,
        event: &'a NewEvent,
        adjustments: &'a Adjustments,
        budget: SettleBudget,
        pacing: Pacing,
    ) -> Self {
        Self {
            provider,
            event,
            adjustments,
            budget,
            pacing,
            series: String::new(),
            found: false,
            confirmed: None,
            started: Instant::now(),
            deleted: Vec::new(),
            changed: HashSet::new(),
            skipped: Vec::new(),
            requests: 0,
            retries: 0,
            waited: Duration::ZERO,
            busy_waited: Duration::ZERO,
            named: cal_core::NamedWait::default(),
            slowest: Duration::ZERO,
            create_busy: 0,
            invited: false,
            told: false,
            resumed: event.resumes.is_some(),
        }
    }

    // ── the create, made by the adapter ─────────────────────────────────

    /// Count a request the adapter sends itself, off the clock: the create's
    /// own time is not the steps' (226).
    pub fn note_request(&mut self) {
        self.requests += 1;
    }

    /// The invitees may have heard of the series with its create.
    pub fn note_invited(&mut self) {
        self.invited = true;
        self.told = true;
    }

    /// The series is not known to be new: an earlier try of this creation may
    /// have made it. Without a key there was none, and it stays this run's own.
    /// `told` says whether its invitees may have heard of it: they are not
    /// invited again.
    pub fn found_again(&mut self, told: bool) {
        self.resumed |= self.event.key.is_some();
        self.invited |= told;
        self.told |= told;
    }

    /// A wait the provider named, kept with the busy answer that named it:
    /// never shortened by a shorter one (§9.4.5a).
    fn note_wait(&mut self, asked: Duration, busy: Busy) {
        self.named.note(asked, self.started.elapsed(), busy);
    }

    /// One line in the normal log for an answer to a request of `method` that
    /// asks to slow down, with the wait it names — the sentences never say how
    /// long (decision 278) — and that wait kept ([`Self::note_wait`]). Says
    /// whether it asked.
    pub fn heard(&mut self, step: &str, method: &Method, answer: &Answer) -> bool {
        let busy = self.provider.busy(method, answer);
        if let Some(busy) = busy {
            self.asked_to_wait(step, busy, answer.retry_after);
        }
        busy.is_some()
    }

    /// The wait a busy token endpoint named on the way of a request the
    /// adapter sent itself, kept as any other the provider names.
    pub fn named_on_the_way(&mut self, none: &NoAnswer) -> Option<Duration> {
        let Cause::Busy(busy, Some(asked)) = none.cause else {
            return None;
        };
        self.note_wait(asked, busy);
        Some(asked)
    }

    fn asked_to_wait(&mut self, step: &str, busy: Busy, asked: Option<Duration>) {
        tracing::info!(
            target: "series_steps::write",
            provider = P::NAME,
            step,
            retry_after = ?asked,
            "the provider asks to slow down"
        );
        if let Some(asked) = asked {
            self.note_wait(asked, busy);
        }
    }

    /// Wait before a create that was asked to slow down is sent again, a few
    /// times: it made nothing. `false` where it is not to be sent again. A
    /// wait longer than [`Pacing::max_wait`] is not slept through: the save
    /// says the provider is busy at once (270) instead of holding its wait
    /// dialog for minutes.
    pub async fn wait_to_create_again(&mut self, answer: &Answer) -> bool {
        if self.create_busy + 1 >= CREATE_BUSY_TRIES {
            return false;
        }
        let wait = answer
            .retry_after
            .unwrap_or_else(|| self.back_off(self.create_busy));
        if wait > self.pacing.max_wait {
            return false;
        }
        self.create_busy += 1;
        self.retries += 1;
        self.waited += wait;
        tokio::time::sleep(wait).await;
        true
    }

    /// The provider confirmed the series: the budget starts (226).
    pub fn confirm(&mut self, series: &str) {
        self.confirmed = Some(Instant::now());
        self.series = series.to_owned();
    }

    /// The create's answer was lost and the series not found: it may stand.
    /// Nothing is taken back, so the line logged here is the one a "may
    /// stand" is read by.
    pub fn create_lost(&self) -> NotKept {
        let why = "create-answer-lost";
        tracing::warn!(
            target: "series_steps::write",
            provider = P::NAME,
            step = "create",
            why,
            asked = self.adjustments.wanted.len(),
            past = self.adjustments.past,
            requests = self.requests,
            retries = self.retries,
            waited_ms = self.waited.as_millis() as u64,
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            "a new series may stand: the answer to its creation was lost",
        );
        self.not_kept(false, why.to_owned())
    }

    // ── the steps ───────────────────────────────────────────────────────

    /// The steps after the confirmed create: list, judge, delete and change,
    /// check, and invite where the create did not. What it returns beside a failure is
    /// the event's [`cal_core::Event::last_look_error`].
    pub async fn complete(&mut self) -> Result<Option<cal_core::WriteError>, Failure> {
        let confirmed = self.confirmed.unwrap_or(self.started);
        let until = confirmed + self.budget.settle;
        let proof_until = until + self.pacing.proof_borrow;
        let before = self.adjust(until).await?;
        let look = self.check(&before, proof_until).await;
        let invitation = match self.told {
            true => None,
            false => self.provider.invitation(&self.series),
        };
        let Some(request) = invitation else {
            return self.last_look(look, P::PROVES_EACH_DELETION);
        };
        look?;
        // A write that mails the invitees: only inside the steps' own time,
        // never in the time borrowed for the proof's read.
        self.invite(request, until).await?;
        // It wrote only the invitees; read once more that the deletions stand.
        let look = self.check(&before, proof_until).await;
        self.last_look(look, true)
    }

    /// What the last look at the series says. Where it showed nothing, the
    /// deletions are `proven` without it and the invitees have heard of the
    /// series, the series is kept and the user told to check it (Toni,
    /// 2026-12-22): taking it back would mail everyone a cancellation for a
    /// look that was missed, not for anything wrong.
    fn last_look(
        &self,
        look: Result<(), Failure>,
        proven: bool,
    ) -> Result<Option<cal_core::WriteError>, Failure> {
        match look {
            Err(missed) if missed.unseen && proven && self.invited => {
                tracing::warn!(
                    target: "series_steps::write",
                    provider = P::NAME,
                    step = missed.step,
                    why = %missed.why,
                    "a new series was kept though the last look at it brought no answer",
                );
                let wait = self.named.left(self.started.elapsed());
                let told =
                    cal_core::Error::last_look_missed(&missed.why, wait, self.named.answer());
                Ok(Some(told.to_write_error()))
            }
            look => look.map(|()| None),
        }
    }

    /// The series' occurrences before anything is written here. A series just
    /// made has nothing deleted: someone else did it. One an earlier try left
    /// unfinished has what that try deleted, and what people deleted since.
    async fn listed(&mut self, until: Instant) -> Result<Vec<Occurrence>, Failure> {
        let before = self.list(until, "list").await?;
        if !self.resumed && before.iter().any(|o| o.deleted) {
            return Err(Failure::new("list", "foreign-deletion"));
        }
        Ok(before)
    }

    /// Delete each deleted occurrence and write each changed one: list, judge,
    /// write. The occurrences listed before, none where the series ends before
    /// its deletions. In a series an earlier try left unfinished, a deletion
    /// that is listed as made, or whose occurrence is gone, is done. A changed
    /// occurrence is written again: the listing does not say whether that try
    /// got to it. What somebody changed there since is overwritten.
    async fn adjust(&mut self, until: Instant) -> Result<Vec<Occurrence>, Failure> {
        let wanted = &self.adjustments.wanted;
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut before = self.listed(until).await?;
        if before.is_empty() {
            self.pause(until, "list", self.pacing.first_wait).await?;
            before = self.listed(until).await?;
        }
        if before.is_empty() {
            // Nothing in their window: the series ended before them, or the
            // provider lists nothing at all.
            if self.any_occurrence(until).await? {
                for wanted in wanted {
                    self.without_place(wanted, "past-end")?;
                }
                return Ok(before);
            }
            return Err(Failure::not_listed::<P>("list", "control"));
        }
        let near = near_counts(self.event, self.resumed);
        let mut matched = judge(wanted, &before, near);
        if matched.iter().any(Option::is_none) {
            // One listing may lag behind the create (269): once more.
            self.pause(until, "list", self.pacing.first_wait).await?;
            let again = self.listed(until).await?;
            // A second listing that lost an occurrence the first one held
            // says nothing reliable about the series: judged on it, a
            // deletion matched before would be skipped without a word. The
            // run stops.
            if before
                .iter()
                .any(|o| !again.iter().any(|a| a.slot == o.slot))
            {
                return Err(Failure::for_now("list", "control"));
            }
            before = again;
            matched = judge(wanted, &before, near);
        }
        // Before anything is written: a changed one without a place stops the
        // run.
        for (wanted, found) in wanted.iter().zip(&matched) {
            match found.map(|index| &before[index]) {
                None => {
                    let reason = skip_reason(wanted.slot, self.event, &before);
                    self.without_place(wanted, reason)?;
                }
                Some(occurrence) if occurrence.deleted => self.found_deleted(wanted, occurrence),
                Some(_) => {}
            }
        }
        for (wanted, found) in wanted.iter().zip(&matched) {
            let Some(occurrence) = found.map(|index| &before[index]).filter(|o| !o.deleted) else {
                continue;
            };
            if let Some(row) = &wanted.row {
                self.change(occurrence, row, until).await?;
                self.changed.insert(occurrence.slot);
            } else {
                self.delete(occurrence, until).await?;
                self.deleted.push((wanted.asked, occurrence.slot));
            }
        }
        Ok(before)
    }

    /// Write `row` in the place of one occurrence and take the answer as the
    /// proof. It says the same each time, so one whose answer was lost is sent
    /// once more.
    async fn change(
        &mut self,
        occurrence: &Occurrence,
        row: &Event,
        until: Instant,
    ) -> Result<(), Failure> {
        let step = "change";
        let mut unsure = Failure::new(step, "control");
        for _ in 0..2 {
            let provider = self.provider;
            let Some(request) = provider.change_occurrence(&occurrence.id, row, self.event) else {
                return Err(Failure::new(step, "unsupported"));
            };
            unsure = match self.send(request, until, step, false).await? {
                Ok(answer) if answer.is_success() => {
                    match provider.proves_changed(&answer.body, &self.series, occurrence) {
                        Some(true) => return Ok(()),
                        Some(false) => return Err(Failure::new(step, "control")),
                        None => Failure::unreadable(step, &answer),
                    }
                }
                Ok(answer) => {
                    let failure = Failure::answered(step, &answer, provider.why(&answer));
                    if !provider.unsure(&answer) {
                        return Err(failure);
                    }
                    failure
                }
                Err(none) => {
                    let lost = matches!(none.cause, Cause::Lost);
                    let failure = Failure::unanswered(step, none);
                    if !lost {
                        return Err(failure);
                    }
                    failure
                }
            };
        }
        Err(unsure)
    }

    /// Send the request that invites. Turned down or never sent, nothing went
    /// out (264); any other failure may come after the mail left.
    async fn invite(&mut self, request: Request, until: Instant) -> Result<(), Failure> {
        let step = cal_core::INVITATION;
        let (sent, may_have_mailed) = match self.send(request, until, step, false).await? {
            Ok(answer) if answer.is_success() => (Ok(()), true),
            Ok(answer) => {
                let failure = Failure::answered(step, &answer, self.provider.why(&answer));
                (Err(failure), answer.status >= 500)
            }
            Err(none) => {
                let lost = matches!(none.cause, Cause::Lost);
                (Err(Failure::unanswered(step, none)), lost)
            }
        };
        self.invited |= may_have_mailed;
        sent.map_err(|failure| {
            tracing::info!(
                target: "series_steps::write",
                provider = P::NAME,
                why = %failure.why,
                "the invitation of a new series failed"
            );
            match failure.why == cal_core::PROVIDER_BUSY {
                true => failure,
                false => Failure {
                    why: step.to_owned(),
                    ..failure
                },
            }
        })
    }

    /// The finished series as the provider holds it now, `None` where it
    /// cannot be read in a moment: nothing hangs on it.
    pub async fn stored(&mut self) -> Option<Answer> {
        let until = Instant::now() + self.pacing.undo_floor;
        let request = self.provider.read_series(&self.series);
        let answer = self.send(request, until, "read-back", true).await.ok()?;
        answer.ok().filter(Answer::is_success)
    }

    /// The deletions the series keeps, as the request spelled them, in order.
    pub fn kept(&self) -> Vec<DateTime<Utc>> {
        let mut kept: Vec<DateTime<Utc>> = self.deleted.iter().map(|(asked, _)| *asked).collect();
        kept.sort();
        kept
    }

    /// Wait `wait` before a read, where it fits.
    async fn pause(
        &mut self,
        until: Instant,
        step: &'static str,
        wait: Duration,
    ) -> Result<(), Failure> {
        let remaining = until.saturating_duration_since(Instant::now());
        if !cal_core::may_send(remaining, wait, Duration::ZERO) {
            return Err(Failure::for_now(step, self.out_of_time(false)));
        }
        self.waited += wait;
        tokio::time::sleep(wait).await;
        Ok(())
    }

    /// The new series' occurrences in the windows of these, deleted ones
    /// too, every page; one that two windows list, once.
    async fn list(
        &mut self,
        until: Instant,
        step: &'static str,
    ) -> Result<Vec<Occurrence>, Failure> {
        let mut found: Vec<Occurrence> = Vec::new();
        self.list_into(&mut found, until, step).await?;
        found.sort_by_key(|o| o.slot);
        Ok(found)
    }

    /// The same, page by page: where one brings no answer, `found` holds what
    /// the ones before it listed.
    async fn list_into(
        &mut self,
        found: &mut Vec<Occurrence>,
        until: Instant,
        step: &'static str,
    ) -> Result<(), Failure> {
        let mut ids: HashSet<String> = HashSet::new();
        for window in self
            .adjustments
            .windows(self.event, self.resumed, P::LONGEST_SPAN)
        {
            let mut next: Option<String> = None;
            loop {
                let request = self.provider.list(&self.series, window, next.as_deref());
                let page = self.read_page(request, until, step).await?;
                for occurrence in page.occurrences {
                    if ids.insert(occurrence.id.clone()) {
                        found.push(occurrence);
                    }
                }
                match page.next {
                    Some(token) if !token.is_empty() => next = Some(token),
                    _ => break,
                }
            }
        }
        Ok(())
    }

    /// Whether the series has any occurrence at all, wherever it stands.
    async fn any_occurrence(&mut self, until: Instant) -> Result<bool, Failure> {
        let request = self.provider.list_any(&self.series);
        let page = self.read_page(request, until, "list").await?;
        Ok(!page.occurrences.is_empty())
    }

    /// One page of a listing. Never with the series itself, should it be
    /// named: deleting it would delete all of it. A failure says the page was
    /// not seen, except where a 404 or 410 came: the series is gone, whatever
    /// the answers after it say.
    async fn read_page(
        &mut self,
        request: Request,
        until: Instant,
        step: &'static str,
    ) -> Result<Page, Failure> {
        let mut attempt = 0u32;
        // Why the time ran out, where it did waiting for the series to be found.
        let mut not_found: Option<Failure> = None;
        loop {
            let missed = |failure: Failure| match &not_found {
                Some(_) => failure,
                None => failure.of_a_look(),
            };
            let answer = match self.send(request.clone(), until, step, false).await {
                Ok(answer) => answer.map_err(|none| missed(Failure::unanswered(step, none)))?,
                Err(failure) if failure.why == cal_core::OUT_OF_TIME => {
                    return Err(not_found.unwrap_or(failure.of_a_look()));
                }
                Err(failure) => return Err(missed(failure)),
            };
            if answer.is_success() {
                self.found = true;
                let mut page = self
                    .provider
                    .page(&answer.body)
                    .ok_or_else(|| missed(Failure::unreadable(step, &answer)))?;
                page.occurrences.retain(|o| o.id != self.series);
                return Ok(page);
            }
            let failure = Failure::answered(step, &answer, self.provider.why(&answer));
            if !matches!(answer.status, 404 | 410) {
                return Err(missed(failure));
            }
            let not_found_yet = P::MAY_LAG && answer.status == 404;
            let wait = self.back_off(attempt);
            attempt += 1;
            if !not_found_yet || self.pause(until, step, wait).await.is_err() {
                return Err(failure);
            }
            not_found = Some(failure);
        }
    }

    /// Delete one occurrence and take the answer as the proof (208). An
    /// answer lost is decided by reading the occurrence.
    async fn delete(&mut self, occurrence: &Occurrence, until: Instant) -> Result<(), Failure> {
        // What stops the run where the occurrence cannot tell either, or
        // still stands after the last try.
        let mut unsure = Failure::new("cancel", "control");
        for _ in 0..2 {
            let request = self.provider.delete_occurrence(&occurrence.id);
            let answer = self.send(request, until, "cancel", false).await?;
            unsure = match answer {
                Ok(answer) if answer.is_success() => {
                    let proof =
                        self.provider
                            .proves_deleted(&answer.body, &self.series, occurrence);
                    match proof {
                        Some(true) => return Ok(()),
                        Some(false) => return Err(Failure::new("cancel", "control")),
                        None => Failure::unreadable("cancel", &answer),
                    }
                }
                Ok(answer) => {
                    let why = self.provider.why(&answer);
                    let failure = Failure::answered("cancel", &answer, why);
                    if !self.provider.unsure(&answer) {
                        return Err(failure);
                    }
                    failure
                }
                Err(none) => {
                    let lost = matches!(none.cause, Cause::Lost);
                    let failure = Failure::unanswered("cancel", none);
                    if !lost {
                        return Err(failure);
                    }
                    failure
                }
            };
            match self.is_gone(occurrence, until).await? {
                Some(true) => return Ok(()),
                Some(false) => {}
                None => return Err(unsure),
            }
        }
        Err(unsure)
    }

    /// One occurrence as the provider holds it now: `Some(true)` deleted,
    /// `Some(false)` still there, `None` not to be told.
    async fn is_gone(
        &mut self,
        occurrence: &Occurrence,
        until: Instant,
    ) -> Result<Option<bool>, Failure> {
        let request = self.provider.read_occurrence(&occurrence.id);
        let answer = self.send(request, until, "cancel", false).await?;
        Ok(answer
            .ok()
            .and_then(|answer| self.provider.occurrence_gone(&answer, occurrence)))
    }

    /// The listing after the writes (208): every occurrence that stood
    /// `before` and was not deleted here still stands, and each one deleted
    /// here is deleted or gone — by its slot, which stays what it is where an
    /// id may change. One changed here may have left the windows; it is not
    /// deleted. One still standing is read again. Nothing to check where
    /// nothing was listed before.
    async fn check(&mut self, before: &[Occurrence], until: Instant) -> Result<(), Failure> {
        if before.is_empty() {
            return Ok(());
        }
        let reads = if P::MAY_LAG {
            LAGGING_PROOF_READS
        } else {
            PROOF_READS
        };
        let ours: HashSet<Slot> = self.deleted.iter().map(|(_, slot)| *slot).collect();
        let mut attempt = 0u32;
        loop {
            let mut after = Vec::new();
            let listed = self.list_into(&mut after, until, "after-control").await;
            if let Err(failure) = listed {
                // What this look listed before it broke off, or an earlier
                // look of this check, shows something wrong: seen.
                let wrong = after.iter().any(|o| {
                    if ours.contains(&o.slot) {
                        !o.deleted
                    } else {
                        let stood = |b: &Occurrence| !b.deleted && b.slot == o.slot;
                        o.deleted && before.iter().any(stood)
                    }
                });
                return Err(Failure {
                    unseen: failure.unseen && !wrong && attempt == 0,
                    ..failure
                });
            }
            let (gone, standing): (Vec<_>, Vec<_>) = after.into_iter().partition(|o| o.deleted);
            let slots = |of: Vec<Occurrence>| of.into_iter().map(|o| o.slot).collect();
            let (gone, standing): (HashSet<Slot>, HashSet<Slot>) = (slots(gone), slots(standing));
            let foreign = before
                .iter()
                .filter(|o| !o.deleted && !ours.contains(&o.slot))
                .any(|o| match self.changed.contains(&o.slot) {
                    true => gone.contains(&o.slot),
                    false => !standing.contains(&o.slot),
                });
            if foreign {
                return Err(Failure::new("after-control", "foreign-deletion"));
            }
            if ours.is_disjoint(&standing) {
                return Ok(());
            }
            let wait = self.back_off(attempt);
            attempt += 1;
            if attempt >= reads {
                return Err(Failure::not_listed::<P>("after-control", "after-control"));
            }
            self.pause(until, "after-control", wait).await?;
        }
    }

    /// Send one request inside the time left until `until`, waiting out
    /// answers that ask to slow down while they fit; a request that cannot be
    /// sent in time fails with [`cal_core::OUT_OF_TIME`].
    ///
    /// A write cut off halfway may have been made, so it goes out only where
    /// the slowest request so far would fit. A read changes nothing: it goes
    /// out while any time is left, is sent again after a server error, a lost
    /// answer or one that is no JSON (a proxy's page) too, and one that hangs
    /// is cut off at half that time, so that another one fits.
    async fn send(
        &mut self,
        request: Request,
        until: Instant,
        step: &'static str,
        must_send: bool,
    ) -> Result<Result<Answer, NoAnswer>, Failure> {
        let mut attempt = 0u32;
        let mut first = true;
        // Whether the last answer asked to slow down: a server error retried
        // is no busy provider (decision 276).
        let mut throttled = false;
        let read = request.method == Method::GET;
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
            let answer = tokio::time::timeout(window, self.provider.send(request.clone())).await;
            let cut_off = answer.is_err();
            let answer = answer.unwrap_or_else(|_| {
                Err(NoAnswer {
                    cause: Cause::Lost,
                    why: "network".to_owned(),
                })
            });
            // How long a read hung says nothing about the next request.
            if !read || answer.is_ok() {
                self.slowest = self.slowest.max(sent.elapsed());
            }
            // How long to wait before it is sent again, and what the step
            // hears where that does not fit.
            let (wait, last) = match answer {
                Err(none) => {
                    let asked = match none.cause {
                        Cause::Busy(busy, asked) => {
                            self.asked_to_wait(step, busy, asked);
                            throttled = true;
                            asked
                        }
                        Cause::Lost | Cause::Unreached if read => {
                            throttled = false;
                            None
                        }
                        _ => return Ok(Err(none)),
                    };
                    let last = if read && cut_off {
                        Err(Failure::for_now(step, self.out_of_time(false)))
                    } else {
                        Ok(Err(none))
                    };
                    (asked.unwrap_or_else(|| self.back_off(attempt)), last)
                }
                Ok(answer) => {
                    throttled = self.heard(step, &request.method, &answer);
                    let garbled = read && answer.is_success() && !answer.is_json();
                    if !throttled && !garbled && !(read && answer.status >= 500) {
                        return Ok(Ok(answer));
                    }
                    let wait = answer.retry_after.unwrap_or_else(|| self.back_off(attempt));
                    let last = if garbled {
                        Ok(Ok(answer))
                    } else {
                        Err(Failure::for_now(step, self.out_of_time(throttled)))
                    };
                    (wait, last)
                }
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

    /// Why a step that cannot be sent in time stops: the provider kept asking
    /// to wait — right before it, or for half the time to settle or more —,
    /// or the run was slow (decision 276).
    fn out_of_time(&self, after_busy: bool) -> &'static str {
        cal_core::out_of_time_reason(after_busy, self.busy_waited, self.budget)
    }

    /// The wait before the `attempt`th repeat: the first wait, doubled, up
    /// to the longest.
    fn back_off(&self, attempt: u32) -> Duration {
        self.pacing
            .first_wait
            .saturating_mul(1 << attempt.min(8))
            .min(self.pacing.max_wait)
    }

    /// The series shows no occurrence at this slot, `where_` says why. Where
    /// an earlier try may have deleted it (under a key every create may be a
    /// repeat, answered like the first), that counts as made; any other has
    /// nothing to delete and is skipped (207, 266). A changed occurrence is
    /// never skipped: the run stops.
    fn without_place(&mut self, wanted: &Wanted, where_: &str) -> Result<(), Failure> {
        if wanted.row.is_some() {
            tracing::warn!(
                target: "series_steps::write",
                provider = P::NAME,
                slot = %describe_slot(wanted.slot),
                r#where = where_,
                "a changed occurrence has no place in the series",
            );
            return Err(Failure::new("change", "no-occurrence"));
        }
        if self.resumed || self.event.key.is_some() {
            self.deleted.push((wanted.asked, wanted.slot));
            tracing::info!(
                target: "series_steps::write",
                provider = P::NAME,
                slot = %describe_slot(wanted.slot),
                r#where = where_,
                "a deleted occurrence the series does not show counts as deleted by an earlier try",
            );
            return Ok(());
        }
        self.skipped.push(wanted.slot);
        tracing::info!(
            target: "series_steps::write",
            provider = P::NAME,
            slot = %describe_slot(wanted.slot),
            r#where = where_,
            "a deleted occurrence the series makes no occurrence at is skipped",
        );
        Ok(())
    }

    /// The occurrence at this slot is deleted in a series an earlier try left
    /// unfinished: made by that try, or by someone since. One that was to be
    /// changed stays deleted.
    fn found_deleted(&mut self, wanted: &Wanted, occurrence: &Occurrence) {
        if wanted.row.is_none() {
            self.deleted.push((wanted.asked, occurrence.slot));
            return;
        }
        self.skipped.push(wanted.slot);
        tracing::info!(
            target: "series_steps::write",
            provider = P::NAME,
            slot = %describe_slot(wanted.slot),
            "an occurrence to be changed was deleted meanwhile; it stays deleted",
        );
    }

    // ── what a step that failed leaves ──────────────────────────────────

    /// End a series one of whose steps failed. It is taken back, unless the
    /// same creation will be sent again and may get further then, or an
    /// earlier try made the series: then it stays as far as it got.
    pub async fn stop(&mut self, failure: Failure) -> Stopped {
        let goes_on = match self.resumed {
            true => failure.later,
            false => self.event.key.is_some() && failure.later && !self.told,
        };
        if !goes_on && !self.resumed {
            return Stopped::NotKept(self.take_back(failure).await);
        }
        self.log_stopped(&failure, "a new series was left unfinished: a step failed");
        match goes_on {
            true => Stopped::NotKept(self.not_kept(false, failure.why)),
            false => {
                Stopped::Unfinished(cal_core::Error::left_unfinished(cal_core::Error::refused(
                    ErrorClass::Forbidden,
                    WriteRefusal::ServerRefused,
                    failure.why,
                )))
            }
        }
    }

    /// The line a series that was not finished is read by.
    fn log_stopped(&self, failure: &Failure, outcome: &str) {
        tracing::warn!(
            target: "series_steps::write",
            provider = P::NAME,
            asked = self.adjustments.wanted.len(),
            past = self.adjustments.past,
            deleted = self.deleted.len(),
            changed = self.changed.len(),
            skipped = self.skipped.len(),
            step = failure.step,
            why = %failure.why,
            invited = self.invited,
            requests = self.requests,
            retries = self.retries,
            waited_ms = self.waited.as_millis() as u64,
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            "{outcome}",
        );
    }

    /// Sit out what is left of the wait the provider named before a
    /// take-back, where it fits the time until `until`
    /// ([`cal_core::take_back_wait`]).
    async fn sit_out_before_take_back(&mut self, until: Instant) {
        let left = self.named.left(self.started.elapsed());
        let remaining = until.saturating_duration_since(Instant::now());
        let floor = self.pacing.undo_floor;
        if let Some(wait) = cal_core::take_back_wait(left, remaining, self.slowest, floor) {
            self.waited += wait;
            self.busy_waited += wait;
            tokio::time::sleep(wait).await;
        }
    }

    /// Delete the new series again (203), inside the time kept for it, and
    /// say what stands.
    async fn take_back(&mut self, failure: Failure) -> NotKept {
        let failed_at = Instant::now();
        let confirmed = self.confirmed.unwrap_or(self.started);
        let until =
            (failed_at + self.budget.undo).min(confirmed + self.budget.settle + self.budget.undo);
        // The invitees hear of the take-back exactly when they may have heard
        // of the series (212, 264).
        let delete = self.provider.delete_series(&self.series, self.invited);
        let read = self.provider.read_series(&self.series);
        let mut undone = false;
        // A wait the provider named that fits the time kept is sat out first
        // (G4); a longer one is not, and the first delete goes out at once.
        self.sit_out_before_take_back(until).await;
        // The first delete and the first read that confirms it are sent
        // whatever the budget says (226); an answer asking to slow down is
        // waited out inside it.
        let mut first_delete = true;
        let mut first_read = true;
        for _ in 0..3 {
            let Ok(answer) = self
                .send(delete.clone(), until, "take-back", first_delete)
                .await
            else {
                break;
            };
            first_delete = false;
            if let Ok(answer) = &answer {
                if self.provider.series_deleted(answer) {
                    undone = true;
                    break;
                }
                if !self.provider.unsure(answer) {
                    // Turned down: it stands.
                    break;
                }
            }
            // The answer may be lost after the delete was made: the series
            // says.
            let Ok(read) = self
                .send(read.clone(), until, "take-back", first_read)
                .await
            else {
                break;
            };
            first_read = false;
            match read.ok().and_then(|read| self.provider.series_gone(&read)) {
                // Not found, and never was: it may only not be found yet.
                Some(true) if P::MAY_LAG && !self.found => {
                    let wait = self.pacing.first_wait;
                    if self.pause(until, "take-back", wait).await.is_err() {
                        break;
                    }
                }
                Some(true) => {
                    undone = true;
                    break;
                }
                // Still there: delete it once more.
                Some(false) => {}
                None => break,
            }
        }
        self.log_stopped(
            &failure,
            match undone {
                true => "a new series was taken back: a step failed",
                false => "a new series may stand: a step failed, and so did taking it back",
            },
        );
        self.not_kept(undone, failure.why)
    }

    fn not_kept(&self, undone: bool, why: String) -> NotKept {
        NotKept {
            undone,
            why,
            invited: self.invited,
            wait: self.named.left(self.started.elapsed()),
            answer: self.named.answer(),
        }
    }

    /// The line a series written in steps is read by.
    pub fn log_success(&self) {
        let slots = self
            .adjustments
            .wanted
            .iter()
            .map(|w| {
                let what = match w.row {
                    _ if self.skipped.contains(&w.slot) => "skipped",
                    Some(_) => "changed",
                    None => "deleted",
                };
                format!("{} {what}", describe_slot(w.slot))
            })
            .collect::<Vec<_>>()
            .join(", ");
        tracing::info!(
            target: "series_steps::write",
            provider = P::NAME,
            asked = self.adjustments.wanted.len(),
            past = self.adjustments.past,
            deleted = self.deleted.len(),
            changed = self.changed.len(),
            skipped = self.skipped.len(),
            notify = self.invited,
            all_day = self.event.all_day,
            requests = self.requests,
            retries = self.retries,
            waited_ms = self.waited.as_millis() as u64,
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            %slots,
            "a new series was created; its deleted and changed occurrences were written one by one",
        );
    }
}
