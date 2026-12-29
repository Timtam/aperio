//! An event let go on another day, or on a time of it (DESIGN-core-frontends.md §3.30):
//! what is asked before, the write, and what is said after. Where it lands is decided by
//! [`cal_core::event_drop`].

use cal_core::attendee_notice::{invitation_locked, NoticeCalendar, NoticeEvent};
use cal_core::event_drop::{ask_along, stays_words, Along, DropPlace};
use cal_core::event_removal::came_back_words;
use cal_core::failure_words::{ask_loss, LossAccepted};
use cal_core::message::{key, Message};
use cal_core::moved_words::{detached_words, ContainerNames, MovedRow};
use cal_core::operation::Asked;
use cal_core::outcome::Outcome;
use cal_core::question::{Choices, Halt, Said, Step};
use cal_core::written_anew::on_its_own;
use cal_core::{device_zone, override_id, Event, WriteRefusal};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::event_actions::{event_failed, refused};
use crate::event_anew::{EventBrought, EventMoves};
use crate::event_save::{detach_occurrence, update_event, Detach, EventCreate, EventSave};
use crate::event_write::event_at_target;
use crate::registry::calendar_not_routable;
use crate::waiting_words::{SavedItem, WaitingFacts};
use crate::wire::CalendarRow;

/// An event that was let go.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct EventToDrop {
    /// The event, a series by its own id.
    pub event_id: String,
    pub calendar_id: String,
    /// What it is called where you picked it up.
    pub title: String,
    /// The occurrence of the series you picked up, by the place it has there.
    #[serde(default)]
    pub occurrence: Option<DateTime<Utc>>,
    pub to: DropPlace,
    /// The time zone of this device.
    #[serde(default)]
    pub device: Option<String>,
    /// The language calendars are named in.
    pub language: String,
}

/// What is written.
enum Write {
    /// The event, or the series as a whole, from `before` on.
    InPlace { event: Event, before: Box<Event> },
    /// The occurrence at `leaves` as an event of its own.
    OfItsOwn { event: Event, leaves: DateTime<Utc> },
}

impl EventMoves<'_> {
    /// Take an event to the day, or the time, it was let go on.
    ///
    /// A series asks how much of it goes along, which a drag cannot say. Where its provider
    /// would lose changed occurrences by that, it asks once more, after the provider turned
    /// it away (250).
    pub async fn drop(&self, drop: &EventToDrop, said: &Said) -> Step<EventBrought> {
        Box::pin(self.asked_and_dropped(drop, said)).await.into()
    }

    async fn asked_and_dropped(
        &self,
        drop: &EventToDrop,
        said: &Said,
    ) -> Result<EventBrought, Halt> {
        let calendars = self.reads.calendars(self.writes.plugins, &drop.language);
        let calendars = calendars.await.map_err(refused)?;
        let names = calendars.iter().map(|row| &row.inner);
        let names = names.map(|it| (it.id.clone(), it.name.clone())).collect();
        let mut calendars = calendars.into_iter();
        let calendar = calendars.find(|row| row.inner.id == drop.calendar_id);
        let calendar = calendar.ok_or_else(|| refused(calendar_not_routable(&drop.calendar_id)))?;

        let stays = |word: &str| Halt::Refused(key(word).with("title", &*drop.title).into());
        if calendar.inner.read_only {
            return Err(stays("views.readOnlyCalendar.moveRefused"));
        }
        let picked = self
            .reads
            .picked(&drop.event_id, &drop.calendar_id, drop.occurrence);
        let (shown, series) = picked.map_err(refused)?;
        // Only its organizer moves a meeting (77a). An occurrence that became an event of its
        // own would be no change its provider could refuse.
        let source = NoticeCalendar::from(&calendar.inner);
        if invitation_locked(Some(&source), &NoticeEvent::from(&shown)) {
            return Err(stays("dialogs.event.invitation.moveRefused"));
        }
        let device = device_zone(drop.device.as_deref());
        let is_there = EventBrought {
            outcome: Outcome::whole(Message::default()),
            event: None,
        };
        let Some(there) = drop.to.times_of(&shown, device) else {
            return Ok(is_there);
        };
        let dropped = |event: Event| Event {
            start: there.start,
            end: there.end,
            ..event
        };
        let (write, landed) = match series {
            None => {
                let event = dropped(shown.clone());
                let before = Box::new(shown.clone());
                (Write::InPlace { event, before }, there.start)
            }
            Some(series) => {
                let by_date = calendar.recurrence_capabilities.ends_by_date;
                let whole = drop.to.moved_series(&series, &shown, by_date, device);
                let title = shown.title.as_str();
                match (drop.occurrence, Along::answered(&said.answers), whole) {
                    (Some(slot), Some(Along::Occurrence), _) => {
                        let event = dropped(on_its_own(&shown));
                        let write = self.one(&calendar, event, &shown, &series, slot)?;
                        (write, there.start)
                    }
                    (None, _, Ok((event, landed)))
                    | (_, Some(Along::Series), Ok((event, landed))) => {
                        // A changed occurrence can go where its series has it anyway.
                        if event.start == series.start {
                            return Ok(is_there);
                        }
                        let event = Event {
                            accepts_exception_loss: accepts_loss(said),
                            ..event
                        };
                        let before = Box::new(series);
                        (Write::InPlace { event, before }, landed)
                    }
                    (None, _, Err(why)) => {
                        return Err(Halt::Refused(stays_words(title, why).into()));
                    }
                    (Some(_), _, whole) => {
                        return Err(Halt::Ask(ask_along(title, whole.err())));
                    }
                }
            }
        };
        said.goes()?;
        let saved = match self.write_drop(drop, write).await {
            Ok(saved) => saved,
            Err(err) => {
                let facts = err.to_write_error();
                let would_lose = facts.refusal == Some(WriteRefusal::ExceptionsWouldBeLost);
                return match facts.loss {
                    Some(loss) if would_lose && !accepts_loss(said) => {
                        Err(Halt::Ask(ask_loss(loss, &shown.title)))
                    }
                    _ => Ok(EventBrought {
                        outcome: event_failed(&err),
                        event: None,
                    }),
                };
            }
        };
        let moved = drop.to.moved_words(&shown, landed, device);
        Ok(EventBrought {
            outcome: self.dropped(moved.into(), &saved, &names),
            event: Some(saved),
        })
    }

    /// The occurrence of `series` at `slot`, changed to `event`: in its series where the
    /// calendar keeps it there, or holds it changed already (79b); otherwise it leaves that.
    fn one(
        &self,
        calendar: &CalendarRow,
        event: Event,
        shown: &Event,
        series: &Event,
        slot: DateTime<Utc>,
    ) -> Result<Write, Halt> {
        Ok(match self.keeps_apart(calendar, &series.id, slot)? {
            true => Write::InPlace {
                event,
                before: Box::new(shown.clone()),
            },
            false => Write::OfItsOwn {
                event,
                leaves: slot,
            },
        })
    }

    /// Whether a change of the occurrence at `slot` stays in its series: its calendar keeps
    /// changed ones there, or holds this one changed already.
    pub(crate) fn keeps_apart(
        &self,
        calendar: &CalendarRow,
        series: &str,
        slot: DateTime<Utc>,
    ) -> Result<bool, Halt> {
        let calendar = &calendar.inner;
        if calendar.stores_occurrence_exceptions {
            return Ok(true);
        }
        let row = self
            .reads
            .event(&override_id(series, slot), Some(&calendar.id));
        // One without a version is only here: a change of it waits, or was turned away.
        let is_there = |row: Event| row.etag.is_some() || row.pending.is_none();
        Ok(row.map_err(refused)?.is_some_and(is_there))
    }

    async fn write_drop(&self, drop: &EventToDrop, write: Write) -> cal_core::Result<Event> {
        match write {
            Write::InPlace { event, before } => {
                let save = EventSave {
                    event,
                    previous_calendar_id: None,
                    before: Some(*before),
                    changed_occurrences: Vec::new(),
                    may_wait: true,
                    kept: None,
                };
                update_event(&self.writes, save).await
            }
            Write::OfItsOwn { event, leaves } => {
                let create = EventCreate {
                    calendar_id: drop.calendar_id.clone(),
                    event: event_at_target(&event, Vec::new(), false),
                    use_calendar_defaults: false,
                    may_wait: true,
                    asked: Asked::default(),
                };
                let detach = Detach {
                    calendar_id: drop.calendar_id.clone(),
                    series: drop.event_id.clone(),
                    occurrence: leaves,
                    event: create,
                    private_reminders: None,
                };
                detach_occurrence(&self.writes, detach).await
            }
        }
    }

    /// `moved`, and what else came of it: deleted occurrences that are back (253), an
    /// occurrence that stands in its series still (277), and that it waits.
    fn dropped(&self, moved: Message, saved: &Event, names: &ContainerNames) -> Outcome {
        let back = came_back_words(saved).into_iter();
        let said = back.fold(moved, |said, back| said.then(back));
        let stays = detached_words(&MovedRow::from(saved), names);
        let waits = WaitingFacts::read(self.writes.operations, &self.writes.db.shared());
        let waits = waits.of_saved(&[SavedItem::from(saved)], false);
        let is_whole = stays == Message::default();
        let said = said.then(stays).then(waits);
        match is_whole {
            true => Outcome::whole(said),
            false => Outcome::partly(said),
        }
    }
}

fn accepts_loss(said: &Said) -> bool {
    LossAccepted::answered(&said.answers).is_some()
}
