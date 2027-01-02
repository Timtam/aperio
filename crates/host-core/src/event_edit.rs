//! Saving the event an editor holds (DESIGN-core-frontends.md §3.31): what is asked before,
//! the write, and what is said after. What is written of it is decided by
//! [`cal_core::event_edit`], and what that loses by [`cal_core::written_anew`].

use cal_core::attendee_notice::{attendee_notice, invitation_locked, NoticeCalendar, NoticeEvent};
use cal_core::event_edit::{stands_where_it_was, Cut, EditedEvent, Editing, Rewritten};
use cal_core::event_removal::came_back_words;
use cal_core::event_zone_form::EditScope;
use cal_core::expansion::Row;
use cal_core::failure_words::{
    ask_leave, ask_loss, event_write_failed, write_failure_reason, Failure, LeavesSeries,
    LossAccepted,
};
use cal_core::file_import::ImportedEvent;
use cal_core::import_into::FromFile;
use cal_core::message::{key, Message, Sentence};
use cal_core::moved_words::{detached_words, moved_words, ContainerNames, MovedRow};
use cal_core::operation::{is_own_name, Asked};
use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Ahead, Choices, Halt, Said, Step};
use cal_core::save_question::{ask_save, import_reasons, OnUtc, SaveLoses};
use cal_core::series_split::{plan_series_split, rule_from_cut, SeriesSplitPlan, SplitKind};
use cal_core::written_anew::{
    guests_stay, moves_itself, reasons, reminders_lost, Brought, Here, Part, RemindersLost, Way,
};
use cal_core::{
    device_zone, override_id, series_master_id, Error, Event, EventRecurrence, Landed, NewEvent,
    Reminder, WriteError, WriteRefusal, OVERRIDE_ID_MARKER,
};
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::cache::series_rows;
use crate::calendar_facts::give_colour;
use crate::event_actions::{event_failed, refused};
use crate::event_anew::{told, Between, EventMoves};
use crate::event_carry::ChangeToCarry;
use crate::event_save::{
    create_event, detach_occurrence, split_series, update_event, Detach, EventCreate, EventSave,
    SeriesSplit, SeriesSplitOutcome,
};
use crate::event_write::event_at_target;
use crate::invitation_send::{after_save, offered, InvitationOffered};
use crate::registry::calendar_not_routable;
use crate::series_read::{KeptSeries, WholeSeries};
use crate::waiting_words::{SavedItem, WaitingFacts};

/// An event an editor is to save.
#[derive(Clone, Debug)]
pub struct EventToSave {
    /// What was opened; `None` for a new event.
    pub opened: Option<OpenedEvent>,
    pub edited: EditedEvent,
    /// Nobody chose reminders for it, so its calendar gives it its own.
    pub use_calendar_defaults: bool,
    /// Its reminders that only Aperio knows; `None` where they could not be read.
    pub private_reminders: Option<Vec<Reminder>>,
    /// Its calendar cannot store the zone of this device, so it goes on UTC.
    pub on_utc: Option<OnUtc>,
    /// The file it comes from.
    pub from_file: Option<FromFile>,
    /// The time zone of this device.
    pub device: Option<String>,
    /// The language calendars are named in.
    pub language: String,
}

/// What an editor was opened with.
#[derive(Clone, Debug)]
pub struct OpenedEvent {
    /// The row its fields were filled from: an event, a series, or an occurrence of one,
    /// changed on its own or not.
    pub shown: Event,
    /// The place that occurrence has in its series.
    pub occurrence: Option<DateTime<Utc>>,
    /// The series of that occurrence, as the editor read it.
    pub series: Option<Event>,
    /// How much of the series is meant.
    pub scope: EditScope,
}

impl OpenedEvent {
    /// The row as a view has it: an occurrence by an id of its own.
    fn row(&self) -> Event {
        let mut row = self.shown.clone();
        if let Some(slot) = self
            .occurrence
            .filter(|_| !row.id.contains(OVERRIDE_ID_MARKER))
        {
            row.id = override_id(&row.id, slot);
        }
        row
    }
}

/// What became of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventSaved {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// What is said is to be read, not only heard, before the editor goes on.
    pub notice: bool,
    /// It failed, and may stand all the same. Where saving again would make another one,
    /// it counts as done in part, so that the editor closes.
    pub may_stand: bool,
    /// `None` where nothing was written that others are to follow.
    pub written: Option<EventWritten>,
    /// What may go to the other copies of the appointment, where it has any.
    pub carry: Option<ChangeToCarry>,
    /// What its guests are offered to be sent, one after the other.
    pub to_send: Vec<InvitationOffered>,
}

/// What was written.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventWritten {
    pub part: WrittenPart,
    /// As it was sent.
    #[serde(skip)]
    pub sent: Event,
    /// As it stands there now, or waits to.
    pub saved: Event,
    /// What stood there before, from the occurrence on that is meant. `None` for a new event.
    #[serde(skip)]
    pub stood: Option<Event>,
    /// The occurrence that was meant, by its place in the series.
    #[serde(skip)]
    pub occurrence: Option<DateTime<Utc>>,
    /// The part before it that stays, as it stands now, where the rest left it: its provider
    /// may have given it a new id. `None` too where nobody knows how it stands.
    pub head: Option<Event>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum WrittenPart {
    New,
    /// An occurrence, in its series.
    Occurrence,
    /// An occurrence that became an event of its own.
    OfItsOwn,
    /// An occurrence and all that follow: a series of their own.
    Rest,
    /// The same, where nothing came before them: the series itself.
    FromFirst,
    /// An event, or a series.
    Whole,
}

/// What is written, and what it loses.
struct Ready {
    write: Write,
    sent: Event,
    stood: Option<Event>,
    brought: Brought,
    /// How the reasons speak of what is written.
    is_rest: bool,
    /// All of it is created in another calendar, with nobody invited. One that was not
    /// created at all yet is as it would have been where it was.
    is_anew: bool,
    in_steps: bool,
}

enum Write {
    New(EventCreate),
    Save(Box<EventSave>, WrittenPart),
    OfItsOwn(Detach),
    Rest(Box<SeriesSplit>),
}

impl Write {
    fn part(&self) -> WrittenPart {
        match self {
            Self::New(_) => WrittenPart::New,
            Self::Save(_, part) => *part,
            Self::OfItsOwn(_) => WrittenPart::OfItsOwn,
            Self::Rest(_) => WrittenPart::Rest,
        }
    }
}

/// An edit of something that stands.
struct Edit<'a> {
    save: &'a EventToSave,
    opened: &'a OpenedEvent,
    editing: Editing<'a>,
    between: &'a Between,
    here: Here,
    /// The series it is of, or the event itself, by its id.
    series_id: &'a str,
}

impl Edit<'_> {
    fn goes_elsewhere(&self) -> bool {
        self.between.from.inner.id != self.between.into.inner.id
    }

    /// The whole of `series` goes to another calendar as a new event there. Its account
    /// moves it itself otherwise, with all that is of it.
    fn goes_anew(&self, series: &Event) -> bool {
        let Between { from, into, .. } = self.between;
        let as_sent = Event {
            invites_by_file: self.save.edited.by_file || series.invites_by_file,
            ..series.clone()
        };
        let is_same_account = from.account_id == into.account_id;
        let goes_itself = moves_itself(Way::Move, &as_sent, is_same_account, from.moves_events);
        self.goes_elsewhere() && !goes_itself
    }

    /// The edit left it where it was opened.
    fn stays(&self) -> bool {
        stands_where_it_was(&self.opened.shown, &self.editing.occurrence())
    }

    fn in_steps(&self, event: &Event, brought: &Brought) -> bool {
        let is_new = self.between.target.in_steps;
        is_new && has_apart(event.recurrence.as_ref(), brought.changed.len())
    }
}

/// Whether a series is written with occurrences that are deleted or changed.
fn has_apart(repeats: Option<&EventRecurrence>, changed: usize) -> bool {
    repeats.is_some_and(|it| !it.exceptions.is_empty() || changed > 0)
}

impl EventMoves<'_> {
    /// Save what an editor holds, once you agreed to what that loses.
    ///
    /// Nothing is kept from one call to the next, as in [`Self::bring`]. Where its provider
    /// would lose changed occurrences of the series by it (243-253), or keeps none of them
    /// where this one goes, it asks once more, after the provider turned it away.
    pub async fn save(&self, save: &EventToSave, said: &Said) -> Step<EventSaved> {
        Box::pin(self.asked_and_saved(save, said)).await.into()
    }

    async fn asked_and_saved(&self, save: &EventToSave, said: &Said) -> Result<EventSaved, Halt> {
        let calendars = self.reads.calendars(self.writes.plugins, &save.language);
        let calendars = calendars.await.map_err(refused)?;
        let names = calendars.iter().map(|row| &row.inner);
        let names: ContainerNames = names.map(|it| (it.id.clone(), it.name.clone())).collect();
        let find = |id: &str| {
            let row = calendars.iter().find(|row| row.inner.id == id).cloned();
            row.ok_or_else(|| refused(calendar_not_routable(id)))
        };
        let into = find(&save.edited.calendar_id)?;
        let from = match &save.opened {
            Some(opened) => find(&opened.shown.calendar_id)?,
            None => into.clone(),
        };
        if let Some(opened) = &save.opened {
            let source = NoticeCalendar::from(&from.inner);
            let shown = NoticeEvent::from(&opened.shown);
            let is_view_only = from.inner.read_only;
            if is_view_only || invitation_locked(Some(&source), &shown) {
                let between = Between::new(from, into);
                return self.saved_as_received(save, opened, &between, said).await;
            }
        }
        let title = save.edited.title.trim();
        if into.inner.read_only {
            let refused = key("views.readOnlyCalendar.saveRefused").with("title", title);
            return Err(told(refused.with("calendar", into.inner.name.as_str())));
        }
        let between = Between::new(from, into);
        let ready = match &save.opened {
            None => self.a_new(save, &between),
            Some(opened) => self.edited(save, opened, &between, said).await?,
        };
        let repeats = ready.sent.recurrence.is_some();
        let stood = ready.stood.as_ref();
        let is_new_there = between.from.inner.id != between.into.inner.id
            || stood.is_none_or(|it| it.recurrence.is_none());
        if repeats && is_new_there && between.target.takes_no_series {
            return Err(told(key("dialogs.event.writeError.seriesNotStorable")));
        }
        self.agreed(self.loses(save, &ready, &between), ready.in_steps, said)?;
        let mut saved = self.written(save, &between, ready, said, &names).await?;
        if let Some(written) = &saved.written {
            let row = save.opened.as_ref().map(OpenedEvent::row);
            saved.to_send = offered(&self.reads, after_save(written, row.as_ref()));
            saved.carry = self.to_carry(save, written);
        }
        Ok(saved)
    }

    /// Whether you agreed to what the save loses, where it loses anything.
    fn agreed(&self, loses: SaveLoses<'_>, in_steps: bool, said: &Said) -> Result<(), Halt> {
        let then = Ahead { in_steps };
        let question = ask_save(loses, then);
        let is_asked = question.is_some();
        if let Some(question) = question.filter(|it| !it.is_agreed(&said.answers)) {
            return Err(Halt::Ask(question));
        }
        match !said.go && (is_asked || in_steps) {
            true => Err(Halt::Ready(then)),
            false => Ok(()),
        }
    }

    fn loses<'a>(
        &self,
        save: &'a EventToSave,
        ready: &Ready,
        between: &'a Between,
    ) -> SaveLoses<'a> {
        let (target, loss) = (&between.target, &ready.brought.loss);
        let calendar = target.name.as_str();
        let part = match ready.is_rest {
            true => Part::Rest,
            false => Part::Moved(calendar),
        };
        let import = save.from_file.as_ref().map(|file| {
            let ImportedEvent { organizer, uid, .. } = &file.event;
            import_reasons(
                organizer.as_deref(),
                uid.is_some(),
                file.into,
                file.held,
                calendar,
            )
        });
        let repeats = ready.sent.recurrence.is_some();
        let mut anew = reasons(loss, repeats, part, Some(&between.source()));
        // All of it goes there, and nobody is invited with it. Where that is said of the
        // calendar it leaves, it is said.
        if ready.is_anew && !loss.guests {
            anew.extend(guests_stay(
                &ready.sent,
                &ready.brought.changed,
                part,
                target,
            ));
        }
        let lost = |of: &[Event]| {
            reminders_lost(
                of.iter().map(|it| it.reminders.as_slice()),
                target.reminders,
            )
        };
        // What its calendar holds of it already it keeps.
        let stays = between.from.inner.id == between.into.inner.id;
        let stood = ready.stood.as_slice();
        let (had, of_changed) = match stays {
            true => (lost(stood), RemindersLost::default()),
            false => (RemindersLost::default(), lost(&ready.brought.changed)),
        };
        SaveLoses {
            calendar,
            import: import.unwrap_or_default(),
            anew,
            on_utc: save.on_utc.as_ref(),
            reminders: lost(std::slice::from_ref(&ready.sent)).beyond(had),
            of_changed,
            can_keep_reminders: between.into.can_stay_here(),
            takes_away: loss.guests || loss.changed + loss.outside > 0,
        }
    }

    /// An event that is only shown, as its calendar can only be read or somebody else
    /// organizes it: what is written are its reminders, those Aperio keeps, and its colour
    /// here. No other field reaches its provider (77a).
    async fn saved_as_received(
        &self,
        save: &EventToSave,
        opened: &OpenedEvent,
        between: &Between,
        said: &Said,
    ) -> Result<EventSaved, Halt> {
        let (edited, shown) = (&save.edited, &opened.shown);
        let calendar = &between.from.inner;
        let loaded = match shown.id.contains(OVERRIDE_ID_MARKER) {
            true => Some(shown.clone()),
            false => {
                let row = self
                    .reads
                    .event(series_master_id(&shown.id), Some(&calendar.id));
                // A birthday is in no store.
                row.map_err(refused)?
                    .or_else(|| calendar.read_only.then(|| shown.clone()))
            }
        };
        let title = shown.title.as_str();
        let loaded = loaded.ok_or_else(|| told(not_loaded(title)))?;
        let mut saved = None;
        if !calendar.read_only {
            let target = &between.target;
            let lost = |of: &[Reminder]| reminders_lost([of], target.reminders);
            let loses = SaveLoses {
                calendar: &target.name,
                reminders: lost(&edited.reminders).beyond(lost(&shown.reminders)),
                can_keep_reminders: between.into.can_stay_here(),
                ..SaveLoses::default()
            };
            self.agreed(loses, false, said)?;
            let save = EventSave {
                event: Event {
                    reminders: edited.reminders.clone(),
                    send_invitations: false,
                    ..loaded.clone()
                },
                previous_calendar_id: Some(calendar.id.clone()),
                before: Some(loaded.clone()),
                changed_occurrences: Vec::new(),
                may_wait: true,
                kept: None,
            };
            match update_event(&self.writes, save).await {
                Ok(event) => saved = Some(event),
                Err(err) => return Ok(failed(&err)),
            }
        }
        if let Some(chosen) = &save.private_reminders {
            let left = (loaded.calendar_id.as_str(), loaded.id.as_str());
            self.writes
                .keep_private(saved.as_ref().unwrap_or(&loaded), chosen, Some(left));
        }
        if edited.color_label != shown.color_label {
            let label = edited.color_label.as_ref().map(|label| label.as_str());
            let (registry, cache) = (self.writes.registry, self.writes.cache);
            let shared = self.writes.db.shared();
            // Under its own id: a changed occurrence wears a colour of its own.
            let given = give_colour(registry, cache, &shared, &loaded.id, &calendar.id, label);
            if let Err(err) = given {
                return Ok(failed(&Error::Internal(err.to_string())));
            }
            self.writes.notice.changed();
        }
        let done = key("actions.saved").with("title", title);
        Ok(EventSaved {
            outcome: Outcome::whole(Message::from(done).then(self.waits(saved.as_slice()))),
            notice: false,
            may_stand: false,
            written: None,
            carry: None,
            to_send: Vec::new(),
        })
    }

    /// A new event, of a file or not.
    fn a_new(&self, save: &EventToSave, between: &Between) -> Ready {
        let edited = &save.edited;
        let file = save.from_file.as_ref();
        let is_theirs = file.is_some_and(FromFile::is_theirs);
        let original = NoticeEvent {
            organized_elsewhere: true,
            ..NoticeEvent::default()
        };
        let invites = between.tells(
            &edited.attendees,
            is_theirs.then_some(&original),
            edited.by_file,
            edited.notify,
        );
        let gone = file.and_then(|file| file.event.recurrence.as_ref());
        let gone = gone.map(|repeats| repeats.exceptions.clone());
        let mut event = NewEvent {
            send_invitations: invites,
            ..edited.as_new(gone.unwrap_or_default())
        };
        if let Some(file) = file {
            file.settle(&mut event);
        }
        let is_yours = file.is_none_or(|file| self.may_be_yours(file, &edited.calendar_id));
        let has_apart = has_apart(event.recurrence.as_ref(), 0);
        let now = Utc::now();
        Ready {
            sent: event.clone().not_yet_created(&edited.calendar_id, now),
            write: Write::New(EventCreate {
                calendar_id: edited.calendar_id.clone(),
                event,
                use_calendar_defaults: save.use_calendar_defaults && edited.reminders.is_empty(),
                // Only its provider knows whether it has that UID.
                may_wait: file.is_none(),
                asked: Asked::default(),
            }),
            stood: None,
            brought: Brought::default(),
            is_anew: false,
            is_rest: false,
            in_steps: between.target.in_steps && has_apart && is_yours,
        }
    }

    /// An edit of what stands, as it is written.
    async fn edited(
        &self,
        save: &EventToSave,
        opened: &OpenedEvent,
        between: &Between,
        said: &Said,
    ) -> Result<Ready, Halt> {
        let edited = &save.edited;
        let device = device_zone(save.device.as_deref());
        let original = NoticeEvent::from(&opened.shown);
        let edit = Edit {
            save,
            opened,
            editing: Editing {
                edited,
                shown: &opened.shown,
                slot: opened.occurrence,
                invites: between.tells(
                    &edited.attendees,
                    Some(&original),
                    edited.by_file,
                    edited.notify,
                ),
                ends_by_date: between.from.recurrence_capabilities.ends_by_date,
                device,
            },
            between,
            here: Here {
                zone: device,
                now: Utc::now(),
            },
            series_id: series_master_id(&opened.shown.id),
        };
        match (opened.occurrence, opened.scope) {
            (Some(slot), EditScope::Occurrence) => {
                let leaves = LeavesSeries::answered(&said.answers).is_some();
                self.one_occurrence(&edit, slot, leaves).await
            }
            (Some(slot), EditScope::ThisAndFuture) => self.rest_from(&edit, slot).await,
            _ => self.all_of_it(&edit).await,
        }
    }

    /// The open occurrence alone: in its series where that keeps it, otherwise, or where it
    /// `leaves` that, as an event of its own (79b). In another calendar it always is one.
    async fn one_occurrence(
        &self,
        edit: &Edit<'_>,
        slot: DateTime<Utc>,
        leaves: bool,
    ) -> Result<Ready, Halt> {
        let Edit {
            opened: OpenedEvent { shown, .. },
            between,
            ..
        } = edit;
        let mut event = edit.editing.occurrence();
        if leaves {
            let id = override_id(edit.series_id, slot);
            let over = self.as_it_leaves(&id, event, shown).await;
            event = over.map_err(refused)?;
        }
        let may_stay = !leaves && !edit.goes_elsewhere();
        let is_kept = may_stay && self.keeps_apart(&between.from, edit.series_id, slot)?;
        if is_kept {
            let id = match shown.id.contains(OVERRIDE_ID_MARKER) {
                true => shown.id.clone(),
                false => override_id(&shown.id, slot),
            };
            let event = Event { id, ..event };
            let save = edit.saves(event.clone(), shown.clone(), Vec::new(), None);
            return Ok(Ready {
                write: Write::Save(Box::new(save), WrittenPart::Occurrence),
                sent: event,
                stood: Some(shown.clone()),
                brought: Brought::default(),
                is_rest: false,
                is_anew: false,
                in_steps: false,
            });
        }
        let mut brought = Brought::default();
        if edit.goes_elsewhere() {
            let source = between.source();
            let alone = Event {
                recurrence: None,
                ..shown.clone()
            };
            let (source, target) = (Some(&source), &between.target);
            brought = Brought::elsewhere((&alone, &[]), None, true, source, target, edit.here);
            // Who is invited anew is not told that it is off.
            brought.loss.guests &= !edit.save.edited.by_file && !edit.editing.invites;
        }
        let detach = Detach {
            calendar_id: shown.calendar_id.clone(),
            series: edit.series_id.to_owned(),
            occurrence: slot,
            event: edit.creates(&event, Vec::new()),
            private_reminders: edit.save.private_reminders.clone(),
        };
        Ok(Ready {
            write: Write::OfItsOwn(detach),
            sent: event,
            stood: Some(shown.clone()),
            brought,
            is_rest: false,
            is_anew: false,
            in_steps: false,
        })
    }

    /// The open occurrence and all that follow. Where nothing is shown before it, that is
    /// the series itself (118).
    async fn rest_from(&self, edit: &Edit<'_>, slot: DateTime<Utc>) -> Result<Ready, Halt> {
        let edited = &edit.save.edited;
        let shown = &edit.opened.shown;
        let stored = self.series_of(edit)?;
        let title = shown.title.as_str();
        if stored.recurrence.is_none() {
            let gone = key("dialogs.event.thisAndFutureNotRepeating");
            return Err(told(gone.with("title", title)));
        }
        let into = edited.calendar_id.as_str();
        let mut read = self.live(&stored, Some(into)).await?;
        let mut plan = self.planned(edit, &read, slot)?;
        // The whole of it is made anew there then, and that does not wait.
        let is_anew = edit.goes_anew(&stored);
        if plan.kind == SplitKind::Whole && is_anew && read.kept.is_some() {
            read = self.live(&stored, None).await?;
            plan = self.planned(edit, &read, slot)?;
        }
        let WholeSeries { series, rows, kept } = read;
        let stands = edit.stays() && stands_where_it_was(&stored, &series);
        if plan.kind == SplitKind::Whole {
            let cut = Cut {
                series: &series,
                rows: &rows,
                at: slot,
                plan: &plan,
            };
            let rewritten = edit.editing.from_its_first(&cut).map_err(told)?;
            if !is_anew {
                return Ok(edit.keeps(rewritten, &series, WrittenPart::FromFirst));
            }
            let whole = (&series, rows.as_slice());
            return Ok(edit.rewrites(rewritten, whole, stands, None, WrittenPart::FromFirst));
        }
        // Held against the series as the editor read it: what somebody changed since would
        // be missing in the new part. What is deleted of it is judged with the rows.
        let as_opened = Event {
            id: series.id.clone(),
            recurrence: with_deleted(&stored, &series),
            ..stored.clone()
        };
        let cut = Cut {
            series: &as_opened,
            rows: &rows,
            at: slot,
            plan: &plan,
        };
        let rest = edit.editing.rest(&cut).map_err(told)?;
        let repeat = &edited.repeat;
        let set = repeat.rrule.as_deref().map(str::trim);
        let set = set.filter(|rule| !rule.is_empty());
        let own = as_opened.recurrence.as_ref().map(|it| it.rrule.as_str());
        let set = match set {
            _ if set == own => None,
            Some(rule) => Some(Some(rule_from_cut(rule, plan.occurrences_before))),
            None => Some(None),
        };
        let is_set_here = repeat.set.is_none_or(|set| set.at == slot);
        // Opened at another time than its series has it, the whole new part takes that.
        let stands = stands && is_set_here && repeat.answer.is_none() && shown.start == slot;
        let rule = set.as_ref().map(Option::as_deref);
        let brought = Brought::rest(&cut, rule, stands, &edit.between.target, edit.here);
        let mut tail = edit.creates(&rest, brought.changed.clone());
        tail.event.send_invitations = edit.editing.invites;
        let split = SeriesSplit {
            head_rule: plan.head_rule().unwrap_or_default().to_owned(),
            cut_at: slot,
            tells: edit.tells_of_its_end(&stored),
            tail,
            private_reminders: edit.save.private_reminders.clone(),
            kept,
            opened: stored,
        };
        Ok(Ready {
            write: Write::Rest(Box::new(split)),
            in_steps: edit.in_steps(&rest, &brought),
            sent: rest,
            stood: Some(cut.stored(edit.editing.device)),
            brought,
            is_rest: true,
            is_anew: false,
        })
    }

    /// An event, or a series as a whole.
    async fn all_of_it(&self, edit: &Edit<'_>) -> Result<Ready, Halt> {
        let shown = &edit.opened.shown;
        let is_of_series = edit.opened.occurrence.is_some();
        let stored = match is_of_series {
            true => self.series_of(edit)?,
            false => shown.clone(),
        };
        let repeats = stored.recurrence.is_some();
        if edit.goes_anew(&stored) && repeats {
            let into = edit.save.edited.calendar_id.as_str();
            let WholeSeries { series, rows, kept } = self.live(&stored, Some(into)).await?;
            let loaded = match is_of_series {
                true => series.clone(),
                false => Event {
                    recurrence: with_deleted(&stored, &series),
                    ..stored.clone()
                },
            };
            let rewritten = edit.editing.whole(&loaded, &rows).map_err(told)?;
            let stands = edit.stays() && stands_where_it_was(&stored, &series);
            let whole = (&series, rows.as_slice());
            return Ok(edit.rewrites(rewritten, whole, stands, kept, WrittenPart::Whole));
        }
        let rows = match repeats {
            true => {
                let (registry, cache) = (self.writes.registry, self.writes.cache);
                let rows = series_rows(registry, cache, &stored.calendar_id, &stored.id);
                rows.map_err(refused)?.rows
            }
            false => Vec::new(),
        };
        let rewritten = edit.editing.whole(&stored, &rows).map_err(told)?;
        Ok(edit.keeps(rewritten, &stored, WrittenPart::Whole))
    }

    /// The series the open occurrence is of, as the editor read it.
    fn series_of(&self, edit: &Edit<'_>) -> Result<Event, Halt> {
        if let Some(series) = &edit.opened.series {
            return Ok(series.clone());
        }
        let shown = &edit.opened.shown;
        let row = self.reads.event(edit.series_id, Some(&shown.calendar_id));
        let row = row.map_err(refused)?;
        row.ok_or_else(|| told(not_loaded(&shown.title)))
    }

    /// The series as its provider has it, or where that cannot be asked and the save can
    /// wait for it, as Aperio last read it.
    async fn live(&self, stored: &Event, moves_to: Option<&str>) -> Result<WholeSeries, Halt> {
        self.read_whole(stored.clone(), true, moves_to).await
    }

    fn planned(
        &self,
        edit: &Edit<'_>,
        read: &WholeSeries,
        slot: DateTime<Utc>,
    ) -> Result<SeriesSplitPlan, Halt> {
        let rows: Vec<_> = read.rows.iter().map(Row::from).collect();
        let plan = plan_series_split(&(&read.series).into(), slot, &rows, edit.editing.device);
        plan.ok_or_else(|| {
            let failed = key("dialogs.event.thisAndFutureLoadFailed");
            told(failed.with("title", edit.opened.shown.title.as_str()))
        })
    }

    async fn written(
        &self,
        save: &EventToSave,
        between: &Between,
        ready: Ready,
        said: &Said,
        names: &ContainerNames,
    ) -> Result<EventSaved, Halt> {
        let Ready {
            write, sent, stood, ..
        } = ready;
        let part = write.part();
        let accepts = LossAccepted::answered(&said.answers).is_some();
        let mut asks_loss = false;
        let mut occurrence = None;
        let makes_another = match &write {
            Write::New(_) | Write::OfItsOwn(_) => true,
            Write::Rest(_) => false,
            Write::Save(save, _) => {
                let from = save.previous_calendar_id.as_ref();
                from.is_some_and(|from| *from != save.event.calendar_id)
            }
        };
        let saved = match write {
            Write::New(create) => create_event(&self.writes, create).await,
            Write::OfItsOwn(detach) => {
                occurrence = Some(detach.occurrence);
                detach_occurrence(&self.writes, detach).await
            }
            Write::Rest(split) => {
                return Ok(self.split(*split, sent, stood).await);
            }
            Write::Save(mut save, _) => {
                asks_loss = part != WrittenPart::Occurrence && !accepts;
                save.event.accepts_exception_loss = part != WrittenPart::Occurrence && accepts;
                update_event(&self.writes, *save).await
            }
        };
        let saved = match saved {
            Ok(saved) => saved,
            Err(err) => {
                let facts = err.to_write_error();
                let would_lose = facts.refusal == Some(WriteRefusal::ExceptionsWouldBeLost);
                let crosses = facts.refusal == Some(WriteRefusal::OccurrenceCrossesNeighbour);
                if crosses && part == WrittenPart::Occurrence {
                    let tells = sent.send_invitations && !sent.attendees.is_empty();
                    let tells = tells && !sent.invites_by_file;
                    return Err(Halt::Ask(ask_leave(&sent.title, tells)));
                }
                return match facts.loss {
                    Some(loss) if would_lose && asks_loss => {
                        Err(Halt::Ask(ask_loss(loss, &sent.title)))
                    }
                    _ if makes_another && self.is_unclear(&facts, &sent.calendar_id) => {
                        let unclear = key("dialogs.event.arrivalUnclear");
                        let why = write_failure_reason(&Failure::from(&facts));
                        let unclear = unclear.with("title", sent.title.as_str());
                        Ok(may_stand(unclear.with("detail", why)))
                    }
                    _ => Ok(failed(&err)),
                };
            }
        };
        let opened = save.opened.as_ref();
        // The other parts got theirs with them.
        let chosen = save.private_reminders.as_ref();
        if let Some(chosen) = chosen.filter(|_| part != WrittenPart::OfItsOwn) {
            let left = opened.filter(|_| part != WrittenPart::Occurrence);
            let left = left.map(|opened| {
                let id = series_master_id(&opened.shown.id);
                (between.from.inner.id.as_str(), id)
            });
            self.writes.keep_private(&saved, chosen, left);
        }
        if part != WrittenPart::New && part != WrittenPart::Whole {
            occurrence = opened.and_then(|opened| opened.occurrence);
        }
        let row = MovedRow::from(&saved);
        let stays = match part {
            WrittenPart::Occurrence | WrittenPart::OfItsOwn => detached_words(&row, names),
            _ => moved_words(&[row], names),
        };
        let done = match part {
            WrittenPart::New => "actions.added",
            WrittenPart::FromFirst => "dialogs.event.thisAndFutureUpdatedWhole",
            _ => "actions.saved",
        };
        let done = key(done).with("title", sent.title.as_str());
        let written = EventWritten {
            part,
            sent,
            saved,
            stood,
            occurrence,
            head: None,
        };
        Ok(self.landed(done, stays, written))
    }

    /// What is said of `written`, which stands: what came back or stayed with it is to be
    /// read before anything else opens.
    fn landed(&self, done: Sentence, stays: Message, written: EventWritten) -> EventSaved {
        let saved = &written.saved;
        let mut back = came_back_words(saved);
        if saved.last_look_error.is_some() {
            // It says itself that the series is saved.
            back.push(last_look_missed(&written.sent.title));
        }
        let is_whole = stays == Message::default();
        let notice = !is_whole || !back.is_empty();
        let names_it = saved.last_look_error.is_some() || !is_whole && back.is_empty();
        let done = match names_it {
            true => Message::default(),
            false => done.into(),
        };
        let said = back.into_iter().fold(done, |said, back| said.then(back));
        let waits = self.waits(std::slice::from_ref(saved));
        let said = said.then(stays).then(waits);
        EventSaved {
            outcome: match is_whole {
                true => Outcome::whole(said),
                false => Outcome::partly(said),
            },
            notice,
            may_stand: false,
            written: Some(written),
            carry: None,
            to_send: Vec::new(),
        }
    }

    fn waits(&self, saved: &[Event]) -> Message {
        let waits = WaitingFacts::read(self.writes.operations, &self.writes.db.shared());
        let saved: Vec<_> = saved.iter().map(SavedItem::from).collect();
        waits.of_saved(&saved, false)
    }

    /// Whether nobody knows if what failed with `facts` reached the provider of `calendar`.
    fn is_unclear(&self, facts: &WriteError, calendar: &str) -> bool {
        let account = self.writes.account_of(calendar);
        facts.leftover.is_none()
            && facts.landed() == Landed::Maybe
            && self.writes.has_provider(&account)
    }

    /// Cut a series, and say what became of both parts (136, 144-146, 203, 210, 212, 253).
    async fn split(&self, split: SeriesSplit, sent: Event, stood: Option<Event>) -> EventSaved {
        let title = sent.title.clone();
        let calendar = sent.calendar_id.clone();
        let cut_at = split.cut_at;
        let invited = split.tail.event.send_invitations;
        let on_day = |word: &str| {
            let said = key(format!("dialogs.event.{word}")).with("title", title.as_str());
            said.with("date", vec![cut_at])
        };
        let reason = |failure: &WriteError| write_failure_reason(&Failure::from(failure));
        let error = |word: &str| key(format!("dialogs.event.writeError.{word}"));
        let outcome = match split_series(&self.writes, split).await {
            Ok(outcome) => outcome,
            Err(err) => return failed(&err),
        };
        let written = |saved: Event, head: Option<Event>| EventWritten {
            part: WrittenPart::Rest,
            sent,
            saved,
            stood,
            occurrence: Some(cut_at),
            head,
        };
        match outcome {
            SeriesSplitOutcome::Done { head, tail } => {
                let done = key("actions.saved").with("title", title.as_str());
                let missed = tail.last_look_error.is_some();
                let missed = missed.then(|| last_look_missed(&title));
                let back: Vec<_> = came_back_words(&head).into_iter().chain(missed).collect();
                let notice = !back.is_empty();
                let said = back.into_iter().fold(done.into(), Message::then);
                // The new part, and the old one's end with it, or only that.
                let waiting = [&tail, &head].into_iter().find(|it| it.pending.is_some());
                let waits = self.waits(std::slice::from_ref(waiting.unwrap_or(&tail)));
                EventSaved {
                    outcome: Outcome::whole(said.then(waits)),
                    notice,
                    may_stand: false,
                    written: Some(written(*tail, Some(*head))),
                    carry: None,
                    to_send: Vec::new(),
                }
            }
            SeriesSplitOutcome::Unsure { tail, failure } => {
                let doubt = on_day("thisAndFutureUpdatedMaybeTwice");
                let mut said = Message::from(doubt.with("detail", reason(&failure)));
                if tail.last_look_error.is_some() {
                    said = said.then(last_look_missed(&title));
                }
                EventSaved {
                    outcome: Outcome::partly(said),
                    notice: true,
                    may_stand: false,
                    written: Some(written(*tail, None)),
                    carry: None,
                    to_send: Vec::new(),
                }
            }
            SeriesSplitOutcome::TailUnsure { failure } => match failure.leftover {
                None if self.is_unclear(&failure, &calendar) => {
                    let doubt = on_day("thisAndFutureNewUnclear").with("detail", reason(&failure));
                    may_stand(match invited {
                        true => Message::from(doubt).then(error("invitationsMayHaveGone")),
                        false => doubt.into(),
                    })
                }
                None => failed_as(&failure),
                Some(_) => {
                    let said = Message::from(on_day("thisAndFutureNewMayStand"));
                    may_stand(match failure.invited {
                        true => said.then(error("invitationsMayHaveGone")),
                        false => said,
                    })
                }
            },
            SeriesSplitOutcome::Twice { failure } => {
                let doubt = on_day("thisAndFutureMaybeTwice").with("detail", reason(&failure));
                may_stand(match invited {
                    true => Message::from(doubt).then(error("invitationsMayHaveGone")),
                    false => doubt.into(),
                })
            }
            SeriesSplitOutcome::TakenBack { failure } => {
                let mut saved = failed_as(&failure);
                if invited {
                    let said = saved.outcome.said;
                    saved.outcome.said = said.then(error("invitationsCancelledToo"));
                }
                saved
            }
        }
    }
}

impl Edit<'_> {
    fn saves(
        &self,
        event: Event,
        before: Event,
        changed_occurrences: Vec<Event>,
        kept: Option<KeptSeries>,
    ) -> EventSave {
        EventSave {
            event,
            previous_calendar_id: Some(self.opened.shown.calendar_id.clone()),
            before: Some(before),
            changed_occurrences,
            may_wait: true,
            kept,
        }
    }

    fn creates(&self, event: &Event, changed: Vec<Event>) -> EventCreate {
        EventCreate {
            calendar_id: event.calendar_id.clone(),
            event: NewEvent {
                send_invitations: self.editing.invites,
                ..event_at_target(event, changed, false)
            },
            use_calendar_defaults: false,
            may_wait: true,
            asked: Asked::default(),
        }
    }

    /// What is written of a whole event that stays the one it is, also where its account
    /// moves it.
    fn keeps(&self, rewritten: Rewritten, stored: &Event, part: WrittenPart) -> Ready {
        let ready = self.rewrites(rewritten, (stored, &[]), true, None, part);
        match self.goes_anew(stored) {
            true => ready,
            false => Ready {
                brought: Brought::default(),
                in_steps: false,
                ..ready
            },
        }
    }

    /// A series, or an event, is written over what stands. `whole`: it and its changed
    /// occurrences as they were read, which it takes along into another calendar where it
    /// `stands` as it is stored.
    fn rewrites(
        &self,
        rewritten: Rewritten,
        whole: (&Event, &[Event]),
        stands: bool,
        kept: Option<KeptSeries>,
        part: WrittenPart,
    ) -> Ready {
        let Rewritten {
            mut event,
            opened,
            was,
            moved,
        } = rewritten;
        let mut brought = Brought::default();
        if self.goes_elsewhere() {
            let repeat = &self.save.edited.repeat;
            let set_elsewhere = repeat.set.is_some_and(|set| set.at != whole.0.start);
            // On another clock, or set at another start, a rule does not fit the series as it
            // is stored: all of it moves there, so its occurrences count by the stored one.
            let moves = repeat.answer.is_some() || set_elsewhere;
            let own = whole.0.recurrence.as_ref().map(|it| it.rrule.as_str());
            let typed = repeat.rrule.as_deref().map(str::trim);
            let rule = typed.filter(|rule| !rule.is_empty());
            let rule = rule.and_then(|rule| if moves { own } else { Some(rule) });
            let (source, target) = (self.between.source(), &self.between.target);
            let stays = stands && !moves;
            brought = Brought::elsewhere(whole, rule, stays, Some(&source), target, self.here);
            // Who is invited anew is not told that it is off.
            brought.loss.guests &= !self.save.edited.by_file;
        }
        let in_steps = self.goes_elsewhere() && self.in_steps(&event, &brought);
        event.moved_occurrences = moved;
        let save = self.saves(event.clone(), opened, brought.changed.clone(), kept);
        event.moved_occurrences.clear();
        Ready {
            write: Write::Save(Box::new(save), part),
            sent: event,
            stood: Some(was),
            brought,
            is_rest: false,
            is_anew: self.goes_anew(whole.0) && !is_own_name(&whole.0.id),
            in_steps,
        }
    }

    /// Whether the guests of the old part hear that it ends early, as its own way tells
    /// them: they would keep its occurrences beside the new invitation.
    fn tells_of_its_end(&self, series: &Event) -> bool {
        let edited = &self.save.edited;
        let goes_by_file = edited.by_file && !series.invites_by_file;
        self.between.tells(
            &series.attendees,
            Some(&NoticeEvent::from(series)),
            series.invites_by_file,
            // No switch asks where the new part goes by file: as a provider tells any change.
            goes_by_file || edited.notify,
        )
    }
}

impl Between {
    /// Whether the calendar it goes to tells the guests, where `chosen` answers it if that
    /// is a choice.
    fn tells(
        &self,
        guests: &[String],
        original: Option<&NoticeEvent>,
        by_file: bool,
        chosen: bool,
    ) -> bool {
        let target = NoticeCalendar::from(&self.into.inner);
        attendee_notice(Some(&target), guests, original, by_file).tells(chosen)
    }
}

/// How `opened` repeats, with what is deleted of it by now, as `read` says: one deleted
/// elsewhere since would come back.
fn with_deleted(opened: &Event, read: &Event) -> Option<EventRecurrence> {
    let mut repeats = opened.recurrence.clone()?;
    if let Some(read) = &read.recurrence {
        repeats.exceptions.clone_from(&read.exceptions);
    }
    Some(repeats)
}

fn not_loaded(title: &str) -> Sentence {
    key("dialogs.event.seriesLoadFailed").with("title", title)
}

fn last_look_missed(title: &str) -> Sentence {
    key("dialogs.event.lastLookMissed").with("title", title)
}

/// Something new may stand: saving again would make another one, so the form closes.
fn may_stand(said: impl Into<Message>) -> EventSaved {
    EventSaved {
        outcome: Outcome::partly(said),
        notice: true,
        may_stand: true,
        written: None,
        carry: None,
        to_send: Vec::new(),
    }
}

fn failed(err: &Error) -> EventSaved {
    let outcome = event_failed(err);
    EventSaved {
        notice: outcome.stands == Stands::Partly,
        may_stand: err.landed() != Landed::Never,
        outcome,
        written: None,
        carry: None,
        to_send: Vec::new(),
    }
}

fn failed_as(facts: &WriteError) -> EventSaved {
    let outcome = Outcome {
        said: event_write_failed(&Failure::from(facts)),
        ..Outcome::of_failure(facts)
    };
    EventSaved {
        notice: outcome.stands == Stands::Partly,
        may_stand: facts.landed() != Landed::Never,
        outcome,
        written: None,
        carry: None,
        to_send: Vec::new(),
    }
}
