//! Deleting an event the way the user does it (DESIGN-core-frontends.md §3.5): what is
//! asked before, the deletion itself with all that goes along, and what is said after.
//! The questions and their order are the core's ([`cal_core::event_removal`]).

use cal_core::attendee_notice::{NoticeCalendar, NoticeEvent};
use cal_core::event_removal::{
    agreed, ask_meeting, came_back_words, removed_words, Agreed, Leaving, MeetingAlong,
    MeetingGoes, RemovalReach, Settled,
};
use cal_core::failure_words::{event_write_failed, Failure};
use cal_core::message::{key, Message};
use cal_core::operation::PendingMark;
use cal_core::question::{Answers, Choices, Question, Step};
use cal_core::rule_before::{rule_before, RuleFacts};
use cal_core::{occurrence_of, override_id, split_override_id, Error, Event};
use chrono::{DateTime, Duration, Utc};
use rrule::Tz as RruleTz;
use serde::{Deserialize, Serialize};

use crate::accounts::AccountsRepo;
use crate::builtin_adapters::kind_name_for;
use crate::cache::series_rows;
use crate::event_meetings::{EventMeetings, MeetingEvent, MeetingToo};
use crate::event_save::{update_event, EventSave};
use crate::invitation_mail::series_for_invitation;
use crate::registry::LOCAL_ID;
use crate::reminders::{device_clock, expand_occurrences, same_slot};
use crate::waiting_words::{SavedItem, WaitingFacts};

/// An event to delete, and what you said about it so far.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct EventRemoval {
    /// The event, a series by its own id.
    pub event_id: String,
    pub calendar_id: String,
    /// What it is called where you picked it. Some that cannot be deleted are kept
    /// nowhere: a birthday is made up of the contact.
    pub title: String,
    /// The occurrence of the series you picked, by the place it has there.
    #[serde(default)]
    pub occurrence: Option<DateTime<Utc>>,
    /// How much of the series an editor was opened for.
    #[serde(default)]
    pub reach: Option<RemovalReach>,
    /// Whether the guests hear of it, where the menu entry says so.
    #[serde(default)]
    pub tells_guests: Option<bool>,
    /// The language a service is named in.
    pub language: String,
    /// The answers to the questions so far.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Answers>", optional))]
    pub answers: Answers,
    /// Nothing was left to ask ([`Step::Ready`]): delete it.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub go: bool,
}

/// A deletion that went through, or waits.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventRemoved {
    /// What to say of it.
    pub said: Message,
    /// What the guests of a meeting are to be told by mail, as they were invited by it.
    pub to_send: Option<InvitationToOffer>,
    /// The id of a series that ends sooner now: some providers give it another with
    /// every save.
    pub series_id: Option<String>,
}

/// A mail with an invitation file that is offered after a deletion.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(rename_all = "camelCase")]
pub struct InvitationToOffer {
    /// The meeting, a series as a whole.
    pub event: Box<Event>,
    pub offer: OfferedMail,
    /// Only this occurrence of the series is called off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<OccurrenceCalledOff>,
    /// The changed occurrences that went along: their own guests never had the file of
    /// the series, and get the cancellation in the same send.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Vec<Event>>"))]
    pub gone: Vec<Event>,
    /// Those could not be read: their own guests get none.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub gone_unread: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum OfferedMail {
    Cancel,
    /// The series ends sooner.
    Update,
}

/// One occurrence the guests are told is off.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceCalledOff {
    /// Its place in the series.
    pub slot: DateTime<Utc>,
    /// As it stood, with the guests it had.
    pub row: Box<Event>,
}

/// Why a deletion stops for now.
enum Halt {
    Ask(Question),
    Ready,
    Refused(Message),
}

impl From<Error> for Halt {
    fn from(err: Error) -> Self {
        Self::Refused(event_write_failed(&Failure::from(&err)))
    }
}

/// The event to delete, as it is read before anything is asked.
struct Doomed {
    /// The occurrence you picked, or the event itself.
    event: Event,
    /// Its series, where it is one or belongs to one.
    series: Option<Event>,
    slot: Option<DateTime<Utc>>,
    leaving: Leaving,
}

impl Doomed {
    /// What goes, for so much of a series.
    fn of(&self, reach: RemovalReach) -> &Event {
        match (reach, &self.series) {
            (RemovalReach::Occurrence, _) | (_, None) => &self.event,
            (_, Some(series)) => series,
        }
    }
}

/// What "this and all following" does to a series.
enum Cut {
    /// Nothing is left before: it goes as a whole (118).
    Whole,
    /// It ends before the occurrence, with this rule.
    Ends(String),
}

impl EventMeetings<'_> {
    /// Delete what `removal` names, once everything about it is answered.
    ///
    /// Nothing is written before the last answer, so whoever asks to delete starts it
    /// anew with one answer more each time, and once more to go ahead.
    pub async fn remove(&self, removal: &EventRemoval) -> Step<EventRemoved> {
        match self.asked_and_removed(removal).await {
            Ok(done) => Step::Done(done),
            Err(Halt::Ask(question)) => Step::Ask(question),
            Err(Halt::Ready) => Step::Ready,
            Err(Halt::Refused(why)) => Step::Refused { why },
        }
    }

    async fn asked_and_removed(&self, removal: &EventRemoval) -> Result<EventRemoved, Halt> {
        let doomed = self.read_doomed(removal).await?;
        let settled = Settled {
            // A series that was not opened from an occurrence has none to cut it at.
            reach: match doomed.slot {
                Some(_) => removal.reach,
                None => Some(RemovalReach::Series),
            },
            tells: removal.tells_guests,
        };
        let agreed = agreed(&doomed.leaving, settled, &removal.answers).map_err(Halt::Ask)?;
        let cut = match (agreed.reach, &doomed.series, doomed.slot) {
            (RemovalReach::ThisAndFuture, Some(series), Some(slot)) => self.cut(series, slot)?,
            _ => Cut::Whole,
        };
        let going = match (agreed.reach, &cut) {
            // The meeting of a series that stands stays with it.
            (RemovalReach::ThisAndFuture, Cut::Ends(_)) => None,
            (reach, _) => self.meeting_along(doomed.of(reach)),
        };
        let goes = match going {
            Some(meeting) => match MeetingGoes::answered(&removal.answers) {
                Some(goes) => goes,
                None => {
                    let title = &doomed.of(agreed.reach).title;
                    return Err(Halt::Ask(self.ask_meeting(&meeting, title, removal)?));
                }
            },
            None => MeetingGoes::Stays,
        };
        if !removal.go {
            return Err(Halt::Ready);
        }
        Ok(self.remove_agreed(&doomed, agreed, cut, goes).await?)
    }

    async fn read_doomed(&self, removal: &EventRemoval) -> Result<Doomed, Halt> {
        let (id, calendar_id) = (&removal.event_id, &removal.calendar_id);
        let calendars = self.reads.calendars(self.writes.plugins).await?;
        let calendar = calendars.into_iter().map(|row| row.inner);
        let calendar = { calendar }.find(|calendar| calendar.id == *calendar_id);
        if calendar.as_ref().is_some_and(|calendar| calendar.read_only) {
            let refused = key("views.readOnlyCalendar.deleteRefused");
            let refused = refused.with("title", removal.title.as_str());
            return Err(Halt::Refused(refused.into()));
        }
        let slot = removal.occurrence;
        let (event, series) = match slot {
            Some(slot) => {
                let series = self.reads.event(id, Some(calendar_id))?;
                let account = self.reads.registry.account_for_calendar(calendar_id);
                let event = match &series {
                    // This device's own store keeps no row for one date of a series.
                    Some(series) if account.is_none_or(|account| account == LOCAL_ID) => {
                        date_of(series, slot)
                    }
                    _ => {
                        let date = override_id(id, slot);
                        self.reads.event_or_date(&date, calendar_id)?
                    }
                };
                (event, series)
            }
            None => (self.reads.event(id, Some(calendar_id))?, None),
        };
        let gone = || Error::NotFound(format!("event {id}"));
        let event = event.ok_or_else(gone)?;
        let repeats = event.recurrence.is_some() && slot.is_none();
        let series = series.or_else(|| repeats.then(|| event.clone()));

        let leaving = Leaving {
            calendar: calendar.as_ref().map(NoticeCalendar::from),
            event: NoticeEvent::from(&event),
            series: series.as_ref().map(NoticeEvent::from),
        };
        Ok(Doomed {
            event,
            series,
            slot,
            leaving,
        })
    }

    /// What ending `series` before its occurrence at `slot` does to it.
    fn cut(&self, series: &Event, slot: DateTime<Utc>) -> cal_core::Result<Cut> {
        let Some(repeat) = &series.recurrence else {
            return Ok(Cut::Whole);
        };
        // It goes as a whole already. One whose deletion you are asked about is not decided
        // here: the write refuses the cut.
        if series.pending == Some(PendingMark::Deleting) {
            return Ok(Cut::Whole);
        }
        let rows = series_rows(
            self.reads.registry,
            self.reads.cache,
            &series.calendar_id,
            &series.id,
        )?;
        if !shows_before(series, &rows.rows, slot, device_clock()) {
            return Ok(Cut::Whole);
        }
        let device_zone = match device_clock() {
            RruleTz::Tz(zone) => Some(zone.name().to_owned()),
            RruleTz::Local(_) => None,
        };
        let facts = RuleFacts {
            start: series.start,
            all_day: series.all_day,
            tzid: series.tzid.clone(),
            device_zone,
        };
        Ok(Cut::Ends(rule_before(&repeat.rrule, slot, &facts)))
    }

    /// The online meeting that can go with `event`. Where that cannot be read nothing is
    /// asked: the event goes, and its meeting stays.
    fn meeting_along(&self, event: &Event) -> Option<MeetingToo> {
        let at = MeetingEvent {
            event_id: event.id.clone(),
            calendar_id: event.calendar_id.clone(),
        };
        self.before_deletion(&at).unwrap_or_else(|err| {
            tracing::warn!(%err, "whether a deleted event has a meeting could not be read");
            None
        })
    }

    fn ask_meeting(
        &self,
        meeting: &MeetingToo,
        title: &str,
        removal: &EventRemoval,
    ) -> cal_core::Result<Question> {
        let shared = self.writes.db.shared();
        let accounts = AccountsRepo::new(&shared).list();
        let accounts = accounts.map_err(|err| Error::Internal(err.to_string()))?;
        let mut accounts = accounts.into_iter();
        let account = accounts.find(|account| account.id == meeting.account_id);
        let service = account.map(|account| {
            kind_name_for(
                self.writes.plugins,
                account.adapter_kind.as_str(),
                &removal.language,
            )
            .1
        });
        let along = MeetingAlong {
            service: service.as_deref().unwrap_or_default(),
            made: meeting.preselected,
            tells_guests: meeting.tells_guests,
            more: meeting.more,
        };
        Ok(ask_meeting(along, title))
    }

    async fn remove_agreed(
        &self,
        doomed: &Doomed,
        agreed: Agreed,
        cut: Cut,
        goes: MeetingGoes,
    ) -> cal_core::Result<EventRemoved> {
        let Agreed { reach, tells } = agreed;
        let with_meeting = goes == MeetingGoes::Too;
        let event = doomed.of(reach);
        let title = &event.title;
        match (reach, cut, doomed.slot) {
            (RemovalReach::Occurrence, _, Some(slot)) => {
                let series_id = match split_override_id(&event.id)? {
                    Some((series, _)) => series,
                    None => &event.id,
                };
                let calendar = &event.calendar_id;
                let skipped = self.skip_occurrence(series_id, slot, calendar, tells, with_meeting);
                let shown = skipped.await?;
                // Such a deletion never waits: it is out, or it was refused.
                let to_send = doomed
                    .series
                    .as_ref()
                    .filter(|series| tells_by_file(series));
                let to_send = to_send.filter(|_| has_address(event));
                Ok(EventRemoved {
                    said: self.said_of(reach, tells, title, shown.as_ref()),
                    to_send: to_send.map(|series| InvitationToOffer {
                        occurrence: Some(OccurrenceCalledOff {
                            slot,
                            row: Box::new(event.clone()),
                        }),
                        ..InvitationToOffer::new(series, OfferedMail::Cancel, (Vec::new(), false))
                    }),
                    series_id: None,
                })
            }
            (RemovalReach::ThisAndFuture, Cut::Ends(rrule), Some(slot)) => {
                self.end_series(event, rrule, slot, tells).await
            }
            _ => {
                // Read before: the cancellation needs what the deletion takes away.
                let gone = self.taken_along(event, None).await;
                let deleted =
                    self.delete_event(&event.id, Some(&event.calendar_id), tells, with_meeting);
                let shown = deleted.await?;
                Ok(EventRemoved {
                    said: self.said_of(reach, tells, title, shown.as_ref()),
                    to_send: gone
                        .map(|gone| InvitationToOffer::new(event, OfferedMail::Cancel, gone)),
                    series_id: None,
                })
            }
        }
    }

    /// `series` ends before its occurrence at `slot`, with the rule `rrule`.
    async fn end_series(
        &self,
        series: &Event,
        rrule: String,
        slot: DateTime<Utc>,
        tells: bool,
    ) -> cal_core::Result<EventRemoved> {
        let gone = self.taken_along(series, Some(slot)).await;
        let mut event = series.clone();
        if let Some(repeat) = &mut event.recurrence {
            repeat.rrule = rrule;
        }
        event.send_invitations = tells;
        // What a provider keeps of single occurrences after the end would go on standing.
        event.truncate_tail_overrides = true;
        let saved = update_event(
            &self.writes,
            EventSave {
                event,
                previous_calendar_id: None,
                before: None,
                changed_occurrences: Vec::new(),
                may_wait: true,
                kept: None,
            },
        )
        .await?;
        let item = SavedItem::from(&saved);
        let told = tells && !item.waits();
        let mut said: Message =
            removed_words(RemovalReach::ThisAndFuture, told, true, &series.title).into();
        if item.waits() {
            said = said.then(self.waiting().of_saved(&[item], false));
        }
        for came_back in came_back_words(&saved) {
            said = said.then(came_back);
        }
        Ok(EventRemoved {
            said,
            to_send: gone.map(|gone| InvitationToOffer::new(&saved, OfferedMail::Update, gone)),
            series_id: Some(saved.id),
        })
    }

    /// What is said of a deletion; `shown` where the event stands still.
    fn said_of(
        &self,
        reach: RemovalReach,
        told: bool,
        title: &str,
        shown: Option<&Event>,
    ) -> Message {
        match shown {
            Some(shown) => self.waiting().of_deletion(&SavedItem::from(shown)),
            None => removed_words(reach, told, false, title).into(),
        }
    }

    fn waiting(&self) -> WaitingFacts {
        WaitingFacts::read(self.writes.operations, &self.writes.db.shared())
    }

    /// Of a meeting whose guests hear of it by mail: the changed occurrences with guests
    /// of their own that go along, from `from` on, read as a send reads them, and whether
    /// that failed. `None` for every other event.
    async fn taken_along(
        &self,
        event: &Event,
        from: Option<DateTime<Utc>>,
    ) -> Option<(Vec<Event>, bool)> {
        if !tells_by_file(event) {
            return None;
        }
        if event.recurrence.is_none() {
            return Some((Vec::new(), false));
        }
        let (registry, cache) = (self.reads.registry, self.reads.cache);
        let mut rows = match series_for_invitation(registry, cache, event.clone()).await {
            Ok((_, rows)) => rows,
            Err(err) => {
                tracing::warn!(%err, "a series' occurrences could not be read before its deletion");
                return Some((Vec::new(), true));
            }
        };
        rows.retain(|row| {
            let slot = split_override_id(&row.id).ok().flatten();
            let goes = slot.is_some_and(|(_, slot)| from.is_none_or(|from| slot >= from));
            goes && !row.cancelled && has_address(row)
        });
        Some((rows, false))
    }
}

impl InvitationToOffer {
    fn new(event: &Event, offer: OfferedMail, (gone, gone_unread): (Vec<Event>, bool)) -> Self {
        Self {
            event: Box::new(event.clone()),
            offer,
            occurrence: None,
            gone,
            gone_unread,
        }
    }
}

/// Whether the guests of `event` hear of it by the mails Aperio offers to send.
fn tells_by_file(event: &Event) -> bool {
    event.invites_by_file && !event.attendees.is_empty() && !event.organized_elsewhere
}

/// The occurrence of `series` at `slot`, as the series gives it; `None` where the
/// series skips it.
fn date_of(series: &Event, slot: DateTime<Utc>) -> Option<Event> {
    let skipped = &series.recurrence.as_ref()?.exceptions;
    (!skipped.contains(&slot)).then(|| occurrence_of(series, slot))
}

fn has_address(event: &Event) -> bool {
    event.attendees.iter().any(|entry| entry.contains('@'))
}

/// Whether the calendar shows anything of `series` before its occurrence at `slot`: one
/// its rule gives, or one of `rows`, which its provider keeps apart (125).
///
/// Such a row counts by the place it has in the series, not by where it was moved: the
/// cut keeps those of the places before it. A series of days names a place by its day,
/// which another program may have spelled hours off (95).
fn shows_before(series: &Event, rows: &[Event], slot: DateTime<Utc>, device: RruleTz) -> bool {
    let Some(repeat) = &series.recurrence else {
        return false;
    };
    let is_before = |at: DateTime<Utc>| at < slot && !same_slot(at, slot, series.all_day);
    let place = |row: &Event| Some(split_override_id(&row.id).ok()??.1);
    let mut apart = Vec::new();
    for row in rows {
        let Some(at) = place(row) else { continue };
        if is_before(at) && !row.cancelled {
            return true;
        }
        apart.push(at);
    }
    let shown = expand_occurrences(
        series.start,
        &repeat.rrule,
        &repeat.exceptions,
        series.tzid.as_deref(),
        series.all_day,
        device,
        series.start,
        slot - Duration::milliseconds(1),
    );
    let stands_in = |at| apart.iter().any(|one| same_slot(*one, at, series.all_day));
    shown.into_iter().any(|at| is_before(at) && !stands_in(at))
}
