//! What a save writes of a form, once nothing stands against it.

use super::words::{not_saved, why_not_kept, zone_name, zone_text};
use super::zones::{view_of, DaysKept};
use super::*;
use crate::event_edit::{EditedEvent, EditedRepeat, ZoneAnswer};
use crate::event_zone_form::{
    event_zones_to_save, keep_rule_zone, EdgeClock, EdgePlacement, EventZoneForm, ZoneClockChange,
    ZoneSaveRefusal, ZoneWait,
};
use crate::save_question::OnUtc;
use crate::series_times::EventTimes;
use crate::wall_clock::clock_of;
use crate::Reminder;

/// A form that can be saved.
#[derive(Clone, Debug)]
pub struct FormToSave {
    /// It as the answers left it.
    pub form: EventForm,
    /// The stored row its changes are measured from.
    pub shown: Option<Event>,
    pub edited: EditedEvent,
    /// Nobody chose reminders for something new, so its calendar gives it its own.
    pub use_calendar_defaults: bool,
    /// Those only Aperio knows. None where the stored ones could not be read.
    pub private_reminders: Option<Vec<Reminder>>,
    /// It goes on UTC, as its calendar cannot store the zone of this device.
    pub on_utc: Option<OnUtc>,
    /// How its guests are invited, where that is to be remembered for its calendar.
    pub way: Option<InvitationWay>,
}

/// What became of a form since it was opened.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FormChanged {
    pub is_changed: bool,
    /// Why its invitation cannot go out as a file yet: that says what is saved.
    pub sends_later: Option<Message>,
}

/// `is_guest_typed`: a guest stands in the field and is not entered yet.
#[must_use]
pub fn event_form_changed(
    form: &EventForm,
    opened: &EventForm,
    given: &EventFormGiven,
    is_guest_typed: bool,
) -> FormChanged {
    // Another scope alone is nothing to save: its fields are those of that part.
    let opened = &match form.scope == opened.scope {
        true => opened.clone(),
        false => {
            let held = opened;
            Form { held, given }.in_scope(form.scope).0
        }
    };
    let is_repeat_changed = form.repeat.rrule != opened.repeat.rrule;
    let zones = |held| event_zones_to_save(&Form { held, given }.zone_form());
    let are_zones_changed = zones(form) != zones(opened);
    // By what is in the fields: what was taken back is as it was. A repeat keeps what does not
    // count by now, reminders whose they are, and a zone that somebody chose it.
    let beside_it = |held: &EventForm| EventForm {
        times: held.times.typed(),
        repeat: opened.repeat.clone(),
        zones: EventZoneState::default(),
        set: None,
        reminders_from: RemindersFrom::default(),
        ..held.clone()
    };
    let is_changed = is_guest_typed
        || is_repeat_changed
        || are_zones_changed
        || beside_it(form) != beside_it(opened);
    let way = |held| Form { held, given }.inviting(|inviting| inviting.way());
    // What the file says.
    let is_file_as_it_was = !is_guest_typed
        && form.title == opened.title
        && form.times.typed() == opened.times.typed()
        && form.all_day == opened.all_day
        && form.repeat.rrule == opened.repeat.rrule
        && !are_zones_changed
        && form.location == opened.location
        && form.description == opened.description
        && form.attendees == opened.attendees
        && way(form) == Some(InvitationWay::File);
    // Only where that changed does the save offer to send it.
    let later = match is_file_as_it_was {
        true => is_changed.then_some("dialogs.sendInvitation.saveFirstOnly"),
        false => Some("dialogs.sendInvitation.saveFirst"),
    };
    FormChanged {
        is_changed,
        sends_later: later.map(|why| key(why).into()),
    }
}

/// `form` once nothing of its own stands against saving it, as the answers left it. What
/// becomes of it at its provider is asked by the save.
pub fn event_form_checked(
    form: &EventForm,
    given: &EventFormGiven,
    said: &Said,
) -> Step<EventForm> {
    event_form_to_save(form, given, said)
        .map(|saves| saves.form)
        .into()
}

/// `form` as it is saved. It is refused for what is missing, asks what it has to, and leaves
/// the form as the answers have it.
pub fn event_form_to_save(
    form: &EventForm,
    given: &EventFormGiven,
    said: &Said,
) -> Result<FormToSave, Halt> {
    let mut held = form.clone();
    // An answer can put its times on a clock that asks something else.
    for _ in 0..4 {
        match (Form { held: &held, given }).settled(said)? {
            Turn::Saves(saves) => return Ok(*saves),
            Turn::Again(next) => held = *next,
        }
    }
    Err(refused(event_text("dateInvalid")))
}

enum Turn {
    Saves(Box<FormToSave>),
    /// The form as an answer has it.
    Again(Box<EventForm>),
}

/// "Save without the new time zone?"
struct KeepsZone;

impl KeepsZone {
    const QUESTION: &'static str = "keep-zone";
    const YES: &'static str = "yes";
}

fn row_of(row: &PlacedReminder) -> Reminder {
    row.reminder.clone()
}

impl Form<'_> {
    fn settled(&self, said: &Said) -> Result<Turn, Halt> {
        let saves =
            |edited: EditedEvent| Ok(Turn::Saves(Box::new(self.with_its_reminders(edited))));
        // Only what Aperio keeps itself is written, and the reminders of an invitation. A
        // title its provider left empty must not stand in the way of a reminder.
        if let Some(shown) = self.given.shown().filter(|_| self.is_as_received()) {
            let edited = self.edited(EventTimes {
                start: shown.start,
                end: shown.end,
            });
            return saves(EditedEvent {
                tzid: shown.tzid.clone(),
                end_tzid: shown.end_tzid.clone(),
                ..edited
            });
        }
        self.is_complete()?;
        let times = self.times_to_save()?;
        match self.zones_to_save(said)? {
            Some(next) => Ok(Turn::Again(Box::new(next))),
            None => saves(self.edited(times)),
        }
    }

    fn is_complete(&self) -> Result<(), Halt> {
        let is_of_series = self.given.slot().is_some() && !self.is_one_occurrence();
        if is_of_series && self.given.series().is_none() {
            return Err(refused(event_text("seriesLoadFailedOpen")));
        }
        if self.held.title.trim().is_empty() {
            return Err(refused(event_text("titleRequired")));
        }
        let Some(calendar) = self.calendar() else {
            return Err(refused(event_text("calendarRequired")));
        };
        if self.given.file().is_some() && self.held.becomes.is_none() {
            let asks = key("fileImport.held.editorStillChecking");
            return Err(refused(asks.with("calendar", calendar.name.as_str())));
        }
        Ok(())
    }

    fn times_to_save(&self) -> Result<EventTimes, Halt> {
        for edge in [ZoneEdge::Start, ZoneEdge::End] {
            if let Some(gap) = self.gap(edge) {
                return Err(refused(gap));
            }
        }
        let [start, end] = (self.held.times).moments(self.held.all_day, self.given.device());
        let (Some(start), Some(end)) = (start, end) else {
            return Err(refused(event_text("dateInvalid")));
        };
        if end < start {
            return Err(refused(event_text("endBeforeStart")));
        }
        Ok(EventTimes { start, end })
    }

    /// What its zones ask before they are written (H8 to H10): the form with the answer, or
    /// none where there is nothing left to settle.
    fn zones_to_save(&self, said: &Said) -> Result<Option<EventForm>, Halt> {
        let invalid = || refused(event_text("dateInvalid"));
        let zones = self.zone_form();
        let saved = event_zones_to_save(&zones).ok_or_else(invalid)?;
        let is_to_read = self
            .zone_view()
            .is_some_and(|view| view.read_only.is_some());
        let refuse = |why: &ZoneSaveRefusal| Err(refused(not_saved(why, is_to_read)));
        let Some(pending) = &saved.clock_change else {
            return saved.refusal.as_ref().map_or(Ok(None), refuse);
        };
        let kept = keep_rule_zone(&zones).ok_or_else(invalid)?;
        let as_kept = EventForm {
            times: self.held.times.moved(&kept.moves, self.given.device()),
            zones: kept.state.clone(),
            ..self.held.clone()
        };
        let not_kept = event_zones_to_save(&EventZoneForm {
            state: kept.state,
            ..zones
        });
        let not_kept = not_kept.and_then(|saved| saved.refusal);
        // The new zone waits for the moved start (138a). Until that is saved none can be
        // chosen there, so "choose another one" would lead nowhere.
        if pending.wait == Some(ZoneWait::Start) {
            return match not_kept {
                None => self
                    .keeps_zone(pending, saved.refusal.as_ref(), said)
                    .map(|()| Some(as_kept)),
                Some(why) if self.is_met_at_the_end(&why) => refuse(&why),
                Some(why) => Err(refused(self.nor_kept(pending, &why))),
            };
        }
        if let Some(why) = &saved.refusal {
            return refuse(why);
        }
        if pending.wait.is_some() {
            return Err(invalid());
        }
        let change = self.clock_change(&pending.ask).ok_or_else(invalid)?;
        if let Some(changed) = change.decided(&said.answers) {
            let next = EventForm {
                zones: pending.answered.clone(),
                ..self.held.clone()
            };
            return Ok(Some(self.answered(next, &change, changed)));
        }
        let stays = DaysKept::answered(&said.answers) == Some(DaysKept::ZoneStays);
        if stays && not_kept.is_none() {
            return Ok(Some(as_kept));
        }
        let mut question = change.question();
        match not_kept {
            None => {
                let keep = key("dialogs.seriesTimeZone.question.keep");
                question.choices.insert(0, DaysKept::ZoneStays.choice(keep));
            }
            Some(why) => {
                let zone = pending.ask.from_tzid.as_deref();
                let keep = key("dialogs.seriesTimeZone.question.refused.keep")
                    .with("clock", zone_name(zone))
                    .with("why", why_not_kept(&why, zone));
                question.text = question.text.then(keep);
                if question.choices.is_empty() {
                    let other = key("dialogs.seriesTimeZone.question.otherZone");
                    question.text = question.text.then(other);
                }
            }
        }
        Err(Halt::Ask(question))
    }

    /// Asks whether it is saved without its new zone.
    fn keeps_zone(
        &self,
        pending: &ZoneClockChange,
        why: Option<&ZoneSaveRefusal>,
        said: &Said,
    ) -> Result<(), Halt> {
        let taken = said.answers.get(KeepsZone::QUESTION);
        if taken.is_some_and(|choice| choice == KeepsZone::YES) {
            return Ok(());
        }
        let text = |name: &str| zone_text(&format!("keepRuleZone.{name}"));
        let reason = match why {
            Some(ZoneSaveRefusal::NotStorable { zone, .. }) => {
                text("notStorable").with("clock", zone_name(Some(zone)))
            }
            _ => text("reason"),
        };
        let stays = text("stays").with("clock", zone_name(pending.ask.from_tzid.as_deref()));
        Err(Halt::Ask(Question {
            id: KeepsZone::QUESTION.to_owned(),
            title: text("title").into(),
            text: Message::from(reason).then(stays).then(text("ask")),
            choices: vec![crate::question::Choice {
                id: KeepsZone::YES.to_owned(),
                label: text("yes").into(),
                destructive: false,
            }],
            then: None,
            leave: Some(Box::new(text("no").into())),
            left: None,
            leaves_first: false,
        }))
    }

    /// Why it can neither have its new zone now nor keep the one it had.
    fn nor_kept(&self, pending: &ZoneClockChange, why: &ZoneSaveRefusal) -> Message {
        let text = |name: &str| zone_text(&format!("keepRuleZone.{name}"));
        let zone = pending.ask.from_tzid.as_deref();
        let refused = text("refused")
            .with("clock", zone_name(zone))
            .with("why", why_not_kept(why, zone));
        let was_all_day = self.stored_row().is_some_and(|row| row.all_day);
        let undo = match was_all_day {
            true => text("undoAllDay"),
            false => text("undo"),
        };
        Message::from(text("reason")).then(refused).then(undo)
    }

    /// The end has a zone of its own that can be chosen now.
    fn is_met_at_the_end(&self, why: &ZoneSaveRefusal) -> bool {
        let (ZoneSaveRefusal::NotStorable { edge, .. } | ZoneSaveRefusal::KeepsZone { edge }) = why
        else {
            return false;
        };
        let view = self.zone_view();
        let end = view.as_ref().map(|view| view_of(view, ZoneEdge::End));
        *edge == ZoneEdge::End
            && end.is_some_and(|end| end.placement == EdgePlacement::Picker && end.wait.is_none())
    }

    /// The event at `times`, as the form has the rest of it.
    pub(super) fn edited(&self, times: EventTimes) -> EditedEvent {
        let held = self.held;
        let zones = event_zones_to_save(&self.zone_form());
        let typed_in = match held.times.clock(ZoneEdge::Start) {
            EdgeClock::Device => None,
            EdgeClock::Zone { tzid } => Some(clock_of(tzid.as_deref()).0.name().to_owned()),
        };
        // Untouched they are those of its calendar, and stay that.
        let own = held.reminders.iter().filter(|row| row.attach);
        let own = own.filter(|_| held.reminders_from != RemindersFrom::Calendar);
        let answered = held.answered.as_ref();
        let (location, description) = self.texts();
        EditedEvent {
            calendar_id: held.calendar_id.clone(),
            title: held.title.clone(),
            location,
            description,
            start: times.start,
            end: times.end,
            all_day: held.all_day,
            tzid: zones.as_ref().and_then(|zones| zones.tzid.clone()),
            end_tzid: zones.and_then(|zones| zones.end_tzid),
            typed_in,
            repeat: EditedRepeat {
                rrule: held.repeat.rrule.clone(),
                set: held.set,
                exceptions: answered.map(|answered| answered.exceptions.clone()),
                clock: rule_clock(&held.zones).cloned(),
                answer: answered.map(|answered| ZoneAnswer {
                    series: answered.series(),
                    exceptions: answered.exceptions.clone(),
                }),
                occurrence_start: answered.map(|answered| answered.opened),
            },
            color_label: held.color_label.clone(),
            reminders: own.map(row_of).collect(),
            attendees: held.attendees.clone(),
            notify: held.notify,
            by_file: self.inviting(|it| it.is_by_file(&held.attendees)),
        }
    }

    fn with_its_reminders(&self, edited: EditedEvent) -> FormToSave {
        let private = self.held.reminders.iter().filter(|row| !row.attach);
        let private: Vec<_> = private.map(row_of).collect();
        let is_read = match &self.given.on {
            EventFormOn::Stored { knows_private, .. } => *knows_private,
            EventFormOn::New | EventFormOn::File { .. } => true,
        };
        let view = self.zone_view();
        FormToSave {
            form: self.held.clone(),
            shown: self.opened_on(),
            edited,
            use_calendar_defaults: self.given.shown().is_none()
                && self.held.reminders_from == RemindersFrom::Calendar,
            private_reminders: (is_read || !private.is_empty()).then_some(private),
            on_utc: view.and_then(|view| {
                let waits = view.start.wait.is_some();
                Some(OnUtc {
                    zone: view.calendar_refuses?,
                    waits,
                })
            }),
            way: self.inviting(|inviting| inviting.chosen(&self.held.attendees)),
        }
    }
}
