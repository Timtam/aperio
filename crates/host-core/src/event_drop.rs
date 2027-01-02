//! An event let go on another day, or on a time of it (DESIGN-core-frontends.md §3.30):
//! what is asked before, the write, and what is said after. Where it lands is decided by
//! [`cal_core::event_drop`].

use cal_core::attendee_notice::{
    asks_of_move, cancellation_notice, change_notice_words, invitation_locked, tells_of_move,
    AttendeeNotice, NoticeCalendar, NoticeEvent,
};
use cal_core::event_drop::{ask_along, stays_words, Along, DropPlace};
use cal_core::event_removal::came_back_words;
use cal_core::failure_words::{ask_leave, ask_loss, LeavesSeries, LossAccepted};
use cal_core::message::{key, Message};
use cal_core::moved_words::{detached_words, ContainerNames, MovedRow};
use cal_core::occurrence_moves::{occurrences_along, SeriesMove};
use cal_core::operation::Asked;
use cal_core::outcome::Outcome;
use cal_core::question::{Choices, Halt, Said, Step};
use cal_core::written_anew::on_its_own;
use cal_core::{
    device_zone, override_id, series_master_id, split_override_id, Event, NewEvent, WriteRefusal,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::cache::series_rows;
use crate::event_actions::{event_failed, refused};
use crate::event_anew::{EventBrought, EventMoves};
use crate::event_edit::{EventWritten, WrittenPart};
use crate::event_save::{detach_occurrence, update_event, Detach, EventCreate, EventSave};
use crate::event_versions;
use crate::event_write::event_at_target;
use crate::invitation_send::{after_save, offered};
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

impl Write {
    /// What stands there, with the guests it concerns. `shown` is what was picked up.
    fn stood<'a>(&'a self, shown: &'a Event) -> &'a Event {
        match self {
            Self::InPlace { before, .. } => before,
            Self::OfItsOwn { .. } => shown,
        }
    }
}

impl EventMoves<'_> {
    /// Take an event to the day, or the time, it was let go on.
    ///
    /// A series asks how much of it goes along, which a drag cannot say. Then come the
    /// guests of what goes: whether they are told, where you are asked that, or whether it
    /// goes at all where its provider tells them by itself. Where the provider would lose
    /// changed occurrences by it (250), or keeps none of them there, it asks once more,
    /// after the provider turned it away.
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
            to_send: Vec::new(),
        };
        let Some(there) = drop.to.times_of(&shown, device) else {
            return Ok(is_there);
        };
        let dropped = |event: Event| Event {
            start: there.start,
            end: there.end,
            ..event
        };
        let leaves = LeavesSeries::answered(&said.answers).is_some();
        // A changed occurrence by its own row.
        let apart = split_override_id(&shown.id).ok().flatten();
        let apart = apart.map(|(_, slot)| slot);
        let (write, landed) = match series {
            None => {
                let write = match apart.filter(|_| leaves) {
                    Some(leaves) => {
                        let event = dropped(on_its_own(&shown));
                        let event = self.as_it_leaves(&shown.id, event, &shown).await;
                        let event = event.map_err(refused)?;
                        Write::OfItsOwn { event, leaves }
                    }
                    None => Write::InPlace {
                        event: dropped(shown.clone()),
                        before: Box::new(shown.clone()),
                    },
                };
                (write, there.start)
            }
            Some(series) => {
                let by_date = calendar.recurrence_capabilities.ends_by_date;
                let whole = drop.to.moved_series(&series, &shown, by_date, device);
                let title = shown.title.as_str();
                match (drop.occurrence, Along::answered(&said.answers), whole) {
                    (Some(slot), Some(Along::Occurrence), _) => {
                        let mut event = dropped(on_its_own(&shown));
                        let stays = !leaves && self.keeps_apart(&calendar, &series.id, slot)?;
                        if leaves {
                            let id = override_id(&series.id, slot);
                            event = self
                                .as_it_leaves(&id, event, &shown)
                                .await
                                .map_err(refused)?;
                        }
                        let write = match stays {
                            true => Write::InPlace {
                                event,
                                before: Box::new(shown.clone()),
                            },
                            false => Write::OfItsOwn {
                                event,
                                leaves: slot,
                            },
                        };
                        (write, there.start)
                    }
                    (None, _, Ok((event, landed)))
                    | (_, Some(Along::Series), Ok((event, landed))) => {
                        // A changed occurrence can go where its series has it anyway.
                        if event.start == series.start {
                            return Ok(is_there);
                        }
                        let (registry, cache) = (self.writes.registry, self.writes.cache);
                        let rows = series_rows(registry, cache, &series.calendar_id, &series.id);
                        let rows = rows.map_err(refused)?.rows;
                        let moved = SeriesMove {
                            was: &series,
                            on_clock: &series,
                            minutes: None,
                            now: &event,
                            cut: series.start,
                            whole: true,
                            ends_by_date: by_date,
                        };
                        let event = Event {
                            accepts_exception_loss: accepts_loss(said),
                            moved_occurrences: occurrences_along(&moved, &rows, device),
                            ..event
                        };
                        let before = Box::new(series);
                        (Write::InPlace { event, before }, landed)
                    }
                    (None, _, Err(why)) => {
                        return Err(Halt::Refused(stays_words(title, why).into()));
                    }
                    (Some(_), _, whole) => {
                        let mut parts = [&shown, &series].into_iter();
                        let asks_on =
                            parts.any(|it| asks_of_move(Some(&source), &NoticeEvent::from(it)));
                        return Err(Halt::Ask(ask_along(title, whole.err(), !asks_on)));
                    }
                }
            }
        };
        let notice = NoticeEvent::from(write.stood(&shown));
        let tells = tells_of_move(Some(&source), &notice, &said.answers).map_err(Halt::Ask)?;
        said.goes()?;
        let untold = match cancellation_notice(Some(&source), &notice) {
            AttendeeNotice::Silent => change_notice_words(Some(&source), AttendeeNotice::Silent),
            _ => None,
        };
        let written = match self.write_drop(drop, write, &shown, tells).await {
            Ok(written) => written,
            Err(err) => {
                let facts = err.to_write_error();
                let would_lose = facts.refusal == Some(WriteRefusal::ExceptionsWouldBeLost);
                let crosses = facts.refusal == Some(WriteRefusal::OccurrenceCrossesNeighbour);
                let can_leave = drop.occurrence.is_some() || apart.is_some();
                if crosses && can_leave && !leaves {
                    return Err(Halt::Ask(ask_leave(&shown.title, tells)));
                }
                return match facts.loss {
                    Some(loss) if would_lose && !accepts_loss(said) => {
                        Err(Halt::Ask(ask_loss(loss, &shown.title)))
                    }
                    _ => Ok(EventBrought {
                        outcome: event_failed(&err),
                        event: None,
                        to_send: Vec::new(),
                    }),
                };
            }
        };
        let moved = Message::from(drop.to.moved_words(&shown, landed, device));
        let moved = untold.into_iter().fold(moved, Message::then);
        Ok(EventBrought {
            outcome: self.dropped(moved, &written.saved, &names),
            to_send: offered(&self.reads, after_save(&written, Some(&shown))),
            event: Some(written.saved),
        })
    }

    /// Whether a change of the occurrence at `slot` stays in its series (79b): its calendar
    /// keeps changed ones there, or holds this one changed already.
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

    /// `edit` of the occurrence `id`, which leaves its series as that cannot hold it where it
    /// is to go, from it as it was `shown`.
    pub(crate) async fn as_it_leaves(
        &self,
        id: &str,
        edit: Event,
        shown: &Event,
    ) -> cal_core::Result<Event> {
        let account = self.writes.account_of(&shown.calendar_id);
        let Some(adapter) = self.writes.registry.calendar_adapter(&account) else {
            return Ok(edit);
        };
        event_versions::over_what_stands(adapter.as_ref(), id, &edit, shown).await
    }

    /// `tells`: its guests are to be told.
    async fn write_drop(
        &self,
        drop: &EventToDrop,
        write: Write,
        shown: &Event,
        tells: bool,
    ) -> cal_core::Result<EventWritten> {
        let (sent, saved, stood, part) = match write {
            Write::InPlace { event, before } => {
                let event = Event {
                    send_invitations: tells,
                    ..event
                };
                let save = EventSave {
                    event: event.clone(),
                    previous_calendar_id: None,
                    before: Some((*before).clone()),
                    changed_occurrences: Vec::new(),
                    may_wait: true,
                    kept: None,
                };
                let saved = update_event(&self.writes, save).await?;
                let is_one = drop.occurrence.is_some() && before.recurrence.is_none();
                let part = match is_one {
                    true => WrittenPart::Occurrence,
                    false => WrittenPart::Whole,
                };
                (event, saved, *before, part)
            }
            Write::OfItsOwn { event, leaves } => {
                let create = EventCreate {
                    calendar_id: drop.calendar_id.clone(),
                    event: NewEvent {
                        send_invitations: tells,
                        ..event_at_target(&event, Vec::new(), false)
                    },
                    use_calendar_defaults: false,
                    may_wait: true,
                    asked: Asked::default(),
                };
                let detach = Detach {
                    calendar_id: drop.calendar_id.clone(),
                    series: series_master_id(&drop.event_id).to_owned(),
                    occurrence: leaves,
                    event: create,
                    private_reminders: None,
                };
                let saved = detach_occurrence(&self.writes, detach).await?;
                (event, saved, shown.clone(), WrittenPart::OfItsOwn)
            }
        };
        Ok(EventWritten {
            part,
            sent,
            saved,
            stood: Some(stood),
            occurrence: drop.occurrence,
            head: None,
        })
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
