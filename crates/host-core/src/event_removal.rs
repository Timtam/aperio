//! Deleting an event the way the user does it (DESIGN-core-frontends.md §3.5): what is
//! asked before, the deletion itself with all that goes along, and what is said after.
//! The questions and their order are the core's ([`cal_core::event_removal`]).

use cal_core::attendee_notice::{NoticeCalendar, NoticeEvent};
use cal_core::event_removal::{
    agreed, ask_meeting, came_back_words, removed_words, Agreed, Leaving, MeetingAlong,
    MeetingGoes, RemovalReach, Settled,
};
use cal_core::message::{key, Message};
use cal_core::operation::PendingMark;
use cal_core::question::{Ahead, Answers, Choices, Halt, Question, Step};
use cal_core::series_split::{plan_series_split, SplitKind};
use cal_core::{split_override_id, Error, Event, Row};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::accounts::AccountsRepo;
use crate::builtin_adapters::kind_name_for;
use crate::cache::series_rows;
use crate::event_actions::refused;
use crate::event_meetings::{EventMeetings, MeetingEvent, MeetingToo};
use crate::event_save::{update_event, EventSave};
use crate::invitation_mail::{addressed, series_for_invitation};
use crate::invitation_send::{
    offered, tells_by_file, InvitationOffered, InvitationToSend, OccurrenceCalledOff, OfferedMail,
};
use crate::reminders::device_clock;
use crate::series_read::live_series;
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
    pub to_send: Vec<InvitationOffered>,
    /// The id of a series that ends sooner now: some providers give it another with
    /// every save.
    pub series_id: Option<String>,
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
        self.asked_and_removed(removal).await.into()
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
            (RemovalReach::ThisAndFuture, Some(series), Some(slot)) => {
                self.cut(series, slot).await.map_err(refused)?
            }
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
                    let question = self.ask_meeting(&meeting, title, removal);
                    return Err(Halt::Ask(question.map_err(refused)?));
                }
            },
            None => MeetingGoes::Stays,
        };
        if !removal.go {
            return Err(Halt::Ready(Ahead::default()));
        }
        let removed = self.remove_agreed(&doomed, agreed, cut, goes).await;
        removed.map_err(refused)
    }

    async fn read_doomed(&self, removal: &EventRemoval) -> Result<Doomed, Halt> {
        let (id, calendar_id) = (&removal.event_id, &removal.calendar_id);
        let (plugins, language) = (self.writes.plugins, &removal.language);
        let calendars = self.reads.calendars(plugins, language).await;
        let calendars = calendars.map_err(refused)?;
        let calendar = calendars.into_iter().map(|row| row.inner);
        let calendar = { calendar }.find(|calendar| calendar.id == *calendar_id);
        if calendar.as_ref().is_some_and(|calendar| calendar.read_only) {
            let refused = key("views.readOnlyCalendar.deleteRefused");
            let refused = refused.with("title", removal.title.as_str());
            return Err(Halt::Refused(refused.into()));
        }
        let slot = removal.occurrence;
        let picked = self.reads.picked(id, calendar_id, slot);
        let (event, series) = picked.map_err(refused)?;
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
    async fn cut(&self, series: &Event, slot: DateTime<Utc>) -> cal_core::Result<Cut> {
        // It goes as a whole already. One whose deletion you are asked about is not decided
        // here: the write refuses the cut.
        if series.pending == Some(PendingMark::Deleting) {
            return Ok(Cut::Whole);
        }
        let (registry, cache) = (self.reads.registry, self.reads.cache);
        let (series, rows) = match series.dates_are_rows() {
            // Its platform alone knows what comes before all that was read.
            true => live_series(registry, cache, series).await?,
            false => {
                let rows = series_rows(registry, cache, &series.calendar_id, &series.id)?;
                (series.clone(), rows.rows)
            }
        };
        let rows: Vec<_> = rows.iter().map(Row::from).collect();
        let plan = plan_series_split(&(&series).into(), slot, &rows, device_clock());
        Ok(match plan.map(|plan| plan.kind) {
            Some(SplitKind::Cut { head_rule }) => Cut::Ends(head_rule),
            Some(SplitKind::Whole) | None => Cut::Whole,
        })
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
                let series = doomed.series.as_ref();
                let is_told =
                    series.is_some_and(|it| it.invites_by_file && !it.organized_elsewhere);
                let series = series.filter(|_| is_told && !addressed(&event.attendees).is_empty());
                let mail = series.map(|series| InvitationToSend {
                    occurrence: Some(OccurrenceCalledOff {
                        slot,
                        row: Box::new(event.clone()),
                    }),
                    ..InvitationToSend::new(series, OfferedMail::Cancel)
                });
                Ok(EventRemoved {
                    said: self.said_of(reach, tells, title, shown.as_ref()),
                    to_send: offered(&self.reads, mail.into_iter().collect()),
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
                    to_send: self.to_send(event, OfferedMail::Cancel, gone),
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
            to_send: self.to_send(&saved, OfferedMail::Update, gone),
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
            goes && !row.cancelled && !addressed(&row.attendees).is_empty()
        });
        Some((rows, false))
    }

    /// What the guests of `event` are offered to be sent, with what [`Self::taken_along`]
    /// read of it.
    fn to_send(
        &self,
        event: &Event,
        offer: OfferedMail,
        gone: Option<(Vec<Event>, bool)>,
    ) -> Vec<InvitationOffered> {
        let Some((gone, is_unread)) = gone else {
            return Vec::new();
        };
        let mail = InvitationToSend {
            gone,
            ..InvitationToSend::new(event, offer)
        };
        let mut mails = offered(&self.reads, vec![mail]);
        if is_unread {
            mails = mails
                .into_iter()
                .map(InvitationOffered::with_some_unread)
                .collect();
        }
        mails
    }
}
