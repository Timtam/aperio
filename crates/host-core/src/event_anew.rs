//! Moving an event to another calendar, copying it there and duplicating it beside itself
//! (DESIGN-core-frontends.md §3.29): what is asked before, the write, and what is said
//! after. What a new event loses of the old one is decided by [`cal_core::written_anew`].

use cal_core::attendee_notice::NoticeCalendar;
use cal_core::failure_words::{event_write_failed, write_failed_in, Failure, Frame};
use cal_core::message::{key, Message, Sentence};
use cal_core::moved_words::{moved_words, ContainerNames, MovedRow};
use cal_core::operation::Asked;
use cal_core::outcome::Outcome;
use cal_core::question::{Ahead, Halt, Said, Step};
use cal_core::written_anew::{
    ask_anew, moves_itself, on_its_own, on_its_zones, zones_refused, Anew, Here, Series, Target,
    Way,
};
use cal_core::{Error, Event, EventZoneCalendar, WriteLeftover};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::event_actions::refused;
use crate::event_save::{
    create_event, detach_occurrence, update_event, Detach, EventCreate, EventSave, EventWriteHost,
};
use crate::event_write::event_at_target;
use crate::invitation_send::InvitationOffered;
use crate::reads::ReadHost;
use crate::registry::calendar_not_routable;
use crate::reminders::device_clock;
use crate::series_read::{KeptSeries, WholeSeries};
use crate::waiting_words::{SavedItem, WaitingFacts};
use crate::wire::CalendarRow;

/// An event to move, to copy or to duplicate.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct EventToBring {
    /// The event, a series by its own id.
    pub event_id: String,
    pub calendar_id: String,
    /// What it is called where you picked it.
    pub title: String,
    /// The occurrence of the series you picked, by the place it has there.
    #[serde(default)]
    pub occurrence: Option<DateTime<Utc>>,
    /// That occurrence alone goes, as an event of its own; otherwise the whole series.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub only_this: bool,
    pub way: Way,
    /// The calendar it goes to. A duplicate stays in its own.
    #[serde(default)]
    pub into: Option<String>,
    /// The language calendars are named in.
    pub language: String,
}

/// What became of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventBrought {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The event as it stands there, or waits to.
    pub event: Option<Event>,
    /// What its guests are offered to be sent, one after the other: where one invited by a
    /// file went to another time. In another calendar it has nobody invited.
    pub to_send: Vec<InvitationOffered>,
}

/// Takes an event elsewhere: to another calendar, beside itself, or to another time
/// ([`crate::event_drop`]), or wherever its editor put it ([`crate::event_edit`]).
pub struct EventMoves<'a> {
    pub reads: ReadHost<'a>,
    pub writes: EventWriteHost<'a>,
}

/// What is written, and how.
struct Ready {
    anew: Anew,
    /// The occurrence that leaves its series for it.
    leaves: Option<DateTime<Utc>>,
    /// The series as Aperio last read it, where its provider could not be asked.
    kept: Option<KeptSeries>,
}

impl From<Anew> for Ready {
    fn from(anew: Anew) -> Self {
        Self {
            anew,
            leaves: None,
            kept: None,
        }
    }
}

/// The calendars it goes from and to.
pub(crate) struct Between {
    pub from: CalendarRow,
    pub into: CalendarRow,
    pub target: Target,
}

impl Between {
    pub fn new(from: CalendarRow, into: CalendarRow) -> Self {
        let target = target_of(&into);
        Self { from, into, target }
    }

    pub fn source(&self) -> NoticeCalendar {
        NoticeCalendar::from(&self.from.inner)
    }
}

/// What the zones of an event become in `calendar`.
pub(crate) fn zones_of(calendar: &CalendarRow) -> EventZoneCalendar {
    let calendar = &calendar.inner;
    EventZoneCalendar {
        time_zones: calendar.time_zones.clone(),
        end_zone: calendar.end_zone,
        occurrence_zone: calendar.occurrence_zone,
        clears_zone: calendar.clears_zone,
    }
}

/// `calendar` as something is written into it.
pub(crate) fn target_of(calendar: &CalendarRow) -> Target {
    let repeats = &calendar.recurrence_capabilities;
    Target {
        name: calendar.inner.name.clone(),
        zones: zones_of(calendar),
        takes_changed: repeats.takes_changed_occurrences,
        in_steps: repeats.deletions_in_steps,
        takes_no_series: repeats.frequencies.is_empty(),
        reminders: calendar.reminder_capabilities,
        notice: NoticeCalendar::from(&calendar.inner),
    }
}

pub(crate) fn told(why: Sentence) -> Halt {
    Halt::Refused(why.into())
}

impl EventMoves<'_> {
    /// Move, copy or duplicate an event, once you agreed to what that loses.
    ///
    /// Nothing is kept from one call to the next: the event is read again to be written, and
    /// where it is another by then, so is the question, and you are asked again.
    pub async fn bring(&self, bring: &EventToBring, said: &Said) -> Step<EventBrought> {
        Box::pin(self.asked_and_brought(bring, said)).await.into()
    }

    async fn asked_and_brought(
        &self,
        bring: &EventToBring,
        said: &Said,
    ) -> Result<EventBrought, Halt> {
        let way = bring.way;
        let calendars = self.reads.calendars(self.writes.plugins, &bring.language);
        let calendars = calendars.await.map_err(refused)?;
        let names = calendars.iter().map(|row| &row.inner);
        let names = names.map(|it| (it.id.clone(), it.name.clone())).collect();
        let Some(between) = between(calendars, bring)? else {
            return Ok(EventBrought {
                outcome: Outcome::whole(Message::default()),
                event: None,
                to_send: Vec::new(),
            });
        };
        let ready = self.ready(bring, &between).await?;
        let question = ask_anew(&ready.anew, way, Some(&between.source()), &between.target);
        let then = Ahead {
            in_steps: ready.anew.in_steps,
        };
        let is_asked = question.is_some();
        if let Some(question) = question.filter(|it| !it.is_agreed(&said.answers)) {
            return Err(Halt::Ask(question));
        }
        if !said.go && (is_asked || then.in_steps) {
            return Err(Halt::Ready(then));
        }
        Ok(self.brought(bring, &between, ready, &names).await)
    }

    /// What is written, read as it stands now.
    ///
    /// What its calendar refuses anyway is said before the provider is asked for a series,
    /// and again of that series as it came.
    async fn ready(&self, bring: &EventToBring, between: &Between) -> Result<Ready, Halt> {
        let EventToBring {
            event_id,
            calendar_id,
            way,
            ..
        } = bring;
        let way = *way;
        let Between { from, target, .. } = between;
        let source = between.source();
        let zones = |event| {
            on_its_zones(event, &target.zones).map_err(|why| told(zones_refused(&why, way)))
        };
        let picked = self.reads.picked(event_id, calendar_id, bring.occurrence);
        let (event, series) = picked.map_err(refused)?;
        if let (true, Some(slot)) = (bring.only_this, bring.occurrence) {
            let event = zones(on_its_own(&event))?;
            return Ok(Ready {
                leaves: (way == Way::Move).then_some(slot),
                ..Anew::single(event, way, Some(&source)).into()
            });
        }
        let stored = series.unwrap_or(event);
        let repeats = stored.recurrence.is_some();
        if repeats && target.takes_no_series {
            return Err(told(key("dialogs.event.writeError.seriesNotStorable")));
        }
        let there = zones(stored.clone())?;
        let is_same_account = from.account_id == between.into.account_id;
        if moves_itself(way, &stored, is_same_account, from.moves_events) {
            return Ok(Anew::as_it_is(there).into());
        }
        if !repeats {
            return Ok(Anew::single(there, way, Some(&source)).into());
        }
        let WholeSeries { series, rows, kept } = self.whole(stored, bring).await?;
        let whole = Series {
            series: &series,
            rows: &rows,
            ends_by_date: from.recurrence_capabilities.ends_by_date,
        };
        let here = Here {
            zone: device_clock(),
            now: Utc::now(),
        };
        let anew = Anew::series(whole, way, Some(&source), target, here);
        Ok(Ready {
            kept,
            ..anew.map_err(|why| told(zones_refused(&why, way)))?.into()
        })
    }

    /// The series, read whole: for a move from its provider, as the original is deleted
    /// afterwards.
    async fn whole(&self, stored: Event, bring: &EventToBring) -> Result<WholeSeries, Halt> {
        let moves_to = bring.into.as_deref().filter(|_| bring.way == Way::Move);
        self.read_whole(stored, moves_to.is_some(), moves_to).await
    }

    /// [`ReadHost::whole_series`]. A provider that is busy says so itself.
    pub(crate) async fn read_whole(
        &self,
        stored: Event,
        live: bool,
        moves_to: Option<&str>,
    ) -> Result<WholeSeries, Halt> {
        let title = stored.title.clone();
        let read = self.reads.whole_series(stored, live, moves_to);
        read.await.map_err(|err| {
            tracing::warn!(%err, "a series could not be read to be written anew");
            match err.is_provider_busy() {
                true => refused(err),
                false => told(key("dialogs.event.seriesLoadFailed").with("title", title)),
            }
        })
    }

    async fn brought(
        &self,
        bring: &EventToBring,
        between: &Between,
        ready: Ready,
        names: &ContainerNames,
    ) -> EventBrought {
        let way = bring.way;
        let title = ready.anew.event.title.clone();
        let repeats = ready.anew.event.recurrence.is_some();
        match self.writes_anew(bring, between, ready).await {
            Ok(event) => {
                let waits = WaitingFacts::read(self.writes.operations, &self.writes.db.shared());
                let waits = waits.of_saved(&[SavedItem::from(&event)], false);
                let stays = moved_words(&[MovedRow::from(&event)], names);
                let outcome = match stays == Message::default() {
                    true => {
                        let done = key(done_word(way, repeats)).with("title", title);
                        Outcome::whole(Message::from(done).then(waits))
                    }
                    // Doing it again would make a second copy.
                    false => Outcome::partly(stays.then(waits)),
                };
                EventBrought {
                    outcome,
                    event: Some(event),
                    to_send: Vec::new(),
                }
            }
            Err(err) => EventBrought {
                outcome: failed(way, &title, &err),
                event: None,
                to_send: Vec::new(),
            },
        }
    }

    async fn writes_anew(
        &self,
        bring: &EventToBring,
        between: &Between,
        ready: Ready,
    ) -> cal_core::Result<Event> {
        let Ready { anew, leaves, kept } = ready;
        let (event, changed) = (anew.event, anew.changed);
        let (from, into) = (bring.calendar_id.clone(), between.into.inner.id.clone());
        if bring.way == Way::Move && leaves.is_none() {
            let save = EventSave {
                event: Event {
                    calendar_id: into,
                    ..event
                },
                previous_calendar_id: Some(from),
                before: None,
                changed_occurrences: changed,
                may_wait: true,
                kept,
            };
            return update_event(&self.writes, save).await;
        }
        let create = EventCreate {
            calendar_id: into,
            event: event_at_target(&event, changed, false),
            use_calendar_defaults: false,
            may_wait: true,
            asked: Asked::default(),
        };
        let Some(occurrence) = leaves else {
            return create_event(&self.writes, create).await;
        };
        let detach = Detach {
            calendar_id: from,
            series: bring.event_id.clone(),
            occurrence,
            event: create,
            private_reminders: None,
        };
        detach_occurrence(&self.writes, detach).await
    }
}

/// The calendars it goes from and to; `None` where it is there already.
fn between(calendars: Vec<CalendarRow>, bring: &EventToBring) -> Result<Option<Between>, Halt> {
    let find = |id: &str| {
        let row = calendars.iter().find(|row| row.inner.id == id).cloned();
        row.ok_or_else(|| refused(calendar_not_routable(id)))
    };
    let title = bring.title.as_str();
    let from = find(&bring.calendar_id)?;
    let is_read_only = |word: &str| {
        let refused = key(format!("views.readOnlyCalendar.{word}"));
        told(refused.with("title", title))
    };
    let into = match (bring.way, &bring.into) {
        (Way::Duplicate, _) | (_, None) => &bring.calendar_id,
        (_, Some(into)) => into,
    };
    match bring.way {
        Way::Move if *into == bring.calendar_id => return Ok(None),
        // A copy would stay behind there.
        Way::Move if from.inner.read_only => return Err(is_read_only("moveRefused")),
        Way::Duplicate if from.inner.read_only => return Err(is_read_only("duplicateRefused")),
        _ => {}
    }
    let into = find(into)?;
    if into.inner.read_only {
        let word = match bring.way {
            Way::Move => "dropRefused",
            Way::Copy | Way::Duplicate => "copyRefused",
        };
        let refused = key(format!("views.readOnlyCalendar.{word}")).with("title", title);
        return Err(told(refused.with("calendar", into.inner.name.as_str())));
    }
    Ok(Some(Between::new(from, into)))
}

fn done_word(way: Way, repeats: bool) -> &'static str {
    match (way, repeats) {
        (Way::Move, false) => "dialogs.moveCopy.moved",
        (Way::Move, true) => "dialogs.moveCopy.movedSeries",
        (Way::Copy, false) => "dialogs.moveCopy.copied",
        (Way::Copy, true) => "dialogs.moveCopy.copiedSeries",
        (Way::Duplicate, false) => "actions.duplicated",
        (Way::Duplicate, true) => "actions.duplicatedSeries",
    }
}

fn failed(way: Way, title: &str, err: &Error) -> Outcome {
    let facts = err.to_write_error();
    let failure = Failure::from(err);
    let named = |word: &str| Message::from(key(word).with("title", title));
    Outcome {
        said: match (way, facts.leftover) {
            // Not to be done again.
            (Way::Move, Some(WriteLeftover::CreatedMayStand)) => named("actions.moveMayStand"),
            (_, Some(WriteLeftover::CreatedMayStand)) => named("actions.copyMayStand"),
            (Way::Duplicate, None) => {
                let frame = Frame {
                    key: "actions.duplicateFailed".into(),
                    reason: "reason".into(),
                    slots: [("title".to_owned(), title.into())].into(),
                };
                write_failed_in(frame, &failure)
            }
            _ => event_write_failed(&failure),
        },
        ..Outcome::of_failure(&facts)
    }
}
