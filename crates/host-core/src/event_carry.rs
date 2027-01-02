//! Carrying a change of one copy of an appointment to the others
//! (DESIGN-core-frontends.md §3.32): what is asked before, the writes, and what is said
//! after. What each copy gets is decided by [`cal_core::group_carry`], and how that is told
//! by [`cal_core::group_carry_words`].

use cal_core::attendee_notice::{invitation_locked, NoticeCalendar, NoticeEvent};
use cal_core::event_removal::came_back_words;
use cal_core::failure_words::{write_failure_reason, Failure, LeavesSeries, LossAccepted};
use cal_core::group_carry::{
    Carrying, CopyChange, CopyGets, OtherCopy, Reach, Stays, Write, ZonesTaken,
};
use cal_core::group_carry_words::{
    ask_again, ask_carry, ask_leaves, ask_losses, done_words, regroup_failed_words, tells_guests,
    tied_words, Again, CopySaid, Named, Other,
};
use cal_core::message::Message;
use cal_core::moved_words::{detached_words, ContainerNames, MovedRow};
use cal_core::operation::Asked;
use cal_core::question::{Ahead, Choices, Halt, Question, Said, Step};
use cal_core::written_anew::{Here, Target};
use cal_core::{
    device_zone, override_id, series_master_id, Event, EventGroup, EventRecurrence,
    EventZoneCalendar, EventZoneDevice, Landed, NewEvent, SeriesLoss, WriteError, WriteRefusal,
    OVERRIDE_ID_MARKER,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::cache::series_rows;
use crate::event_actions::refused;
use crate::event_anew::{target_of, zones_of, EventMoves};
use crate::event_edit::{EventToSave, EventWritten, OpenedEvent, WrittenPart};
use crate::event_groups::{EventGroupsError, NewMember, Removal};
use crate::event_save::{
    detach_occurrence, split_series, update_event, Detach, EventCreate, EventSave, SeriesSplit,
    SeriesSplitOutcome,
};
use crate::event_write::event_at_target;
use crate::series_read::KeptSeries;
use crate::waiting_words::{SavedItem, WaitingFacts};
use crate::wire::CalendarRow;

/// A change that may go to the other copies of its appointment. A frontend only hands it
/// back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct ChangeToCarry {
    pub change: CopyChange,
    /// The changed copy, as its group holds it.
    pub anchor: CopyAt,
    /// What is one appointment from here on: what the save made of the changed copy where
    /// that is an event of its own now, and what the others became.
    #[serde(default)]
    pub made: Vec<CopyMade>,
    /// The time zone of this device.
    #[serde(default)]
    pub device: Option<String>,
    /// The language calendars are named in.
    pub language: String,
    /// What was written already.
    #[serde(default)]
    pub so_far: Option<CarriedSoFar>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CopyAt {
    pub calendar_id: String,
    pub event_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CopyMade {
    pub at: CopyAt,
    pub title: String,
    pub start: DateTime<Utc>,
}

impl From<&Event> for CopyMade {
    fn from(event: &Event) -> Self {
        Self {
            at: CopyAt {
                calendar_id: event.calendar_id.clone(),
                event_id: event.id.clone(),
            },
            title: event.title.clone(),
            start: event.start,
        }
    }
}

/// How far it has come, between two questions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CarriedSoFar {
    /// The group the copies are in.
    pub group: String,
    /// Not written yet: they failed.
    pub left: Vec<CopyLeft>,
    /// Not written yet: their provider would lose occurrences by it, or not hold the changed
    /// one in its series.
    pub losing: Vec<CopyLeft>,
    /// The guests that can be told are.
    pub tells: bool,
    /// What nobody was told yet.
    pub untold: Untold,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct CopyLeft {
    pub at: CopyAt,
    /// Its write went out, and no answer came: it may stand.
    pub may_stand: bool,
    /// When it took place before that write, if that moved all of it: once it takes place at
    /// another time it stands, and must not be moved once more.
    #[serde(default)]
    pub took_place: Option<TakesPlace>,
    /// You know that so many of its changed occurrences go.
    pub loses: u32,
    /// Its provider does not hold the occurrence in its series there: it becomes an event of
    /// its own.
    #[serde(default)]
    pub leaves: bool,
}

/// When all of a copy takes place. A move back over deleted dates, or onto another clock, can
/// leave the start of a series as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TakesPlace {
    pub start: DateTime<Utc>,
    pub all_day: bool,
    pub tzid: Option<String>,
    pub recurrence: Option<EventRecurrence>,
}

impl From<&Event> for TakesPlace {
    fn from(event: &Event) -> Self {
        Self {
            start: event.start,
            all_day: event.all_day,
            tzid: event.tzid.clone(),
            recurrence: event.recurrence.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Untold {
    pub written: u32,
    /// What went otherwise.
    pub lines: Message,
    pub waits: Message,
}

/// What became of it so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ChangeCarried {
    /// To announce, where nothing is asked.
    pub said: Message,
    /// To ask, or to have read, next.
    pub next: Option<Question>,
    /// To go on with once that is answered, also where no choice was taken. `None` where
    /// that was the last.
    pub rest: Option<Box<ChangeToCarry>>,
}

/// Another copy, as it was read.
struct Copy {
    left: CopyLeft,
    calendar: CalendarRow,
    target: Target,
    event: Event,
    rows: Vec<Event>,
    /// As Aperio last read it, where its provider could not be asked.
    kept: Option<KeptSeries>,
}

/// A copy, and what is written for it.
struct Planned {
    copy: Copy,
    gets: CopyGets,
}

/// What you agreed to for all copies.
#[derive(Clone, Copy, Default)]
struct Agreed {
    /// A provider may lose occurrences by it.
    loses: bool,
    /// The guests that can be told are.
    tells: bool,
}

/// What the change costs in the calendar of a copy.
enum Cost {
    /// Its provider would lose occurrences by it.
    Loses(SeriesLoss),
    /// The occurrence has to leave its series. `tells`: its guests hear of it.
    Leaves { tells: bool },
}

/// What a write came to.
enum Became {
    Written(Box<Written>),
    /// To be asked about first. Nothing is written.
    Asks(Cost),
    Failed {
        reason: Message,
        may_stand: bool,
    },
    /// It may stand twice now, so it is not tried again.
    Doubt(CopySaid),
}

#[derive(Default)]
struct Written {
    /// To name what waits.
    saved: Vec<Event>,
    /// It is one appointment with what the others became.
    made: Option<Event>,
    said: Message,
}

/// What one pass over the copies comes to.
#[derive(Default)]
struct Pass {
    written: u32,
    lines: Message,
    saved: Vec<Event>,
    left: Vec<CopyLeft>,
    losing: Vec<(CopyLeft, String, Cost)>,
    made: Vec<CopyMade>,
    /// Something went otherwise than you were told.
    is_to_read: bool,
}

impl Pass {
    fn tell(&mut self, said: impl Into<Message>) {
        self.lines = std::mem::take(&mut self.lines).then(said);
        self.is_to_read = true;
    }
}

struct Carry<'a> {
    asked: &'a ChangeToCarry,
    carrying: Carrying<'a>,
    calendars: &'a [CalendarRow],
    names: ContainerNames,
}

impl Carry<'_> {
    fn gets(&self, copy: &Copy) -> CopyGets {
        self.carrying.onto(&OtherCopy {
            event: &copy.event,
            rows: &copy.rows,
            target: &copy.target,
            ends_by_date: copy.calendar.recurrence_capabilities.ends_by_date,
            keeps_changed: copy.calendar.inner.stores_occurrence_exceptions,
            leaves: copy.left.leaves,
        })
    }

    fn is_from_there(&self) -> bool {
        matches!(self.asked.change.reach, Reach::From { .. })
    }
}

/// How a calendar is listed.
fn listed<'a>(calendars: &'a [CalendarRow], id: &str) -> Option<&'a CalendarRow> {
    calendars.iter().find(|row| row.inner.id == id)
}

impl EventMoves<'_> {
    /// Carry a change to the other copies of its appointment, once you want that.
    ///
    /// The question names what each copy gets of it that is not simply the change. Before
    /// the first write each series that is cut is read from its provider, and where that
    /// makes another question of it, you are asked again.
    ///
    /// Nothing is kept here: what is left to do goes back with [`ChangeCarried::rest`].
    pub async fn carry(&self, asked: &ChangeToCarry, said: &Said) -> Step<ChangeCarried> {
        Box::pin(self.asked_and_carried(asked, said)).await.into()
    }

    /// What of `written`, which came of `save`, may go to the other copies of its
    /// appointment; `None` where there are none, or nothing may.
    pub(crate) fn to_carry(
        &self,
        save: &EventToSave,
        written: &EventWritten,
    ) -> Option<ChangeToCarry> {
        let opened = save.opened.as_ref()?;
        let stood = written.stood.as_ref()?;
        let EventWritten { part, saved, .. } = written;
        let slot = written.occurrence.unwrap_or(stood.start);
        let (reach, before) = match part {
            WrittenPart::New => return None,
            WrittenPart::Occurrence | WrittenPart::OfItsOwn => {
                let by_day = self.repeats_by_day(opened).unwrap_or(stood.all_day);
                (Reach::Occurrence { slot, by_day }, stood)
            }
            // Against what the editor showed: its provider may have moved that occurrence.
            WrittenPart::Rest => (Reach::From { slot }, &opened.shown),
            WrittenPart::FromFirst => (Reach::From { slot }, stood),
            WrittenPart::Whole => (Reach::Whole, stood),
        };
        let at = |event: &Event| CopyAt {
            calendar_id: event.calendar_id.clone(),
            event_id: series_master_id(&event.id).to_owned(),
        };
        let anchor = match (part, &written.head) {
            (WrittenPart::Whole | WrittenPart::FromFirst, _) => at(saved),
            (_, Some(head)) => at(head),
            _ => at(&opened.shown),
        };
        let others = self.others(&anchor);
        let others = others.inspect_err(|err| tracing::warn!(%err, "no copies are looked for"));
        others.ok()??;
        let repeat = &save.edited.repeat;
        let answer = repeat.answer.as_ref().map(|answer| &answer.series);
        // A new series without one was in a calendar that keeps no zones.
        let needs_one = *part != WrittenPart::Rest || repeat.clock.is_some();
        let around = (before.clone(), written.sent.clone());
        let change = CopyChange::new(reach, around, stood, answer, needs_one)?;
        let is_new = reach != Reach::Whole && !saved.id.contains(OVERRIDE_ID_MARKER);
        Some(ChangeToCarry {
            change,
            anchor,
            made: is_new.then(|| CopyMade::from(saved)).into_iter().collect(),
            device: save.device.clone(),
            language: save.language.clone(),
            so_far: None,
        })
    }

    /// Whether the series of the open occurrence is one of days. A changed one can be of the
    /// other kind, and its slot is read as its series has it.
    fn repeats_by_day(&self, opened: &OpenedEvent) -> Option<bool> {
        let OpenedEvent { shown, series, .. } = opened;
        if let Some(series) = series {
            return Some(series.all_day);
        }
        let series = series_master_id(&shown.id);
        let series = self.reads.event(series, Some(&shown.calendar_id));
        Some(series.ok()??.all_day)
    }

    /// The group of the copy `at`, and the others in it; `None` where it is alone.
    fn others(&self, at: &CopyAt) -> Result<Option<(EventGroup, Vec<CopyAt>)>, EventGroupsError> {
        let links = self.writes.links();
        let Some((group, held)) = links.holding(&at.calendar_id, &at.event_id)? else {
            return Ok(None);
        };
        let is_other = |it: &CopyAt| it.calendar_id != at.calendar_id || it.event_id != held;
        let members = group.members.iter().map(|member| CopyAt {
            calendar_id: member.calendar_id.clone(),
            event_id: member.event_id.clone(),
        });
        let others: Vec<CopyAt> = members.filter(is_other).collect();
        Ok((!others.is_empty()).then_some((group, others)))
    }

    async fn asked_and_carried(
        &self,
        asked: &ChangeToCarry,
        said: &Said,
    ) -> Result<ChangeCarried, Halt> {
        let calendars = self.reads.calendars(self.writes.plugins, &asked.language);
        let calendars = calendars.await.map_err(refused)?;
        let zones = |id: &str| -> EventZoneCalendar {
            listed(&calendars, id).map(zones_of).unwrap_or_default()
        };
        let device = EventZoneDevice {
            zone: asked.device.clone(),
        };
        let here = Here {
            zone: device_zone(asked.device.as_deref()),
            now: Utc::now(),
        };
        let change = &asked.change;
        let around = (
            &zones(&change.before.calendar_id),
            &zones(&change.after.calendar_id),
        );
        let names = calendars.iter().map(|row| &row.inner);
        let carry = Carry {
            asked,
            carrying: Carrying::new(change, around, &device, here),
            names: names.map(|it| (it.id.clone(), it.name.clone())).collect(),
            calendars: &calendars,
        };
        match &asked.so_far {
            None => Box::pin(self.first_pass(&carry, said)).await,
            Some(so_far) => Box::pin(self.next_pass(&carry, so_far, said)).await,
        }
    }

    async fn first_pass(&self, carry: &Carry<'_>, said: &Said) -> Result<ChangeCarried, Halt> {
        let others = self.others(&carry.asked.anchor);
        let others = others.map_err(|err| refused(cal_core::Error::Internal(err.to_string())))?;
        let Some((group, others)) = others else {
            return Ok(ChangeCarried::default());
        };
        let mut named = Vec::new();
        let mut planned = Vec::new();
        for at in others {
            let Some(calendar) = listed(carry.calendars, &at.calendar_id) else {
                // It is shown nowhere on this device either.
                tracing::info!("a copy is in a calendar that is not open here, and is left");
                continue;
            };
            let left = CopyLeft {
                at,
                may_stand: false,
                took_place: None,
                loses: 0,
                leaves: false,
            };
            let other = match self.read_copy(left, calendar)? {
                Found::ReadOnly => Other::ReadOnly,
                Found::Theirs => Other::Theirs,
                Found::Gone => Other::Gets(Box::new(CopyGets {
                    write: Write::Stays(Stays::Unreadable),
                    zones: ZonesTaken::AsItIs,
                })),
                Found::Copy(copy) => {
                    let gets = carry.gets(&copy);
                    let at = named.len();
                    planned.push((at, Planned { copy: *copy, gets }));
                    Other::Gets(Box::new(planned[planned.len() - 1].1.gets.clone()))
                }
            };
            named.push(Named {
                calendar: calendar.inner.name.clone(),
                told_by: NoticeCalendar::from(&calendar.inner),
                other,
            });
        }
        // A cut is held against the series as it stands at its provider, before what you
        // agreed to is: that may have made another question of it.
        let mut unread = Vec::new();
        for (at, it) in &mut planned {
            if !said.go || !matches!(it.gets.write, Write::Rest { .. }) {
                continue;
            }
            match self.read_live(&mut it.copy).await {
                Ok(()) => {
                    it.gets = carry.gets(&it.copy);
                    named[*at].other = Other::Gets(Box::new(it.gets.clone()));
                }
                Err(err) => unread.push((*at, err)),
            }
        }
        let then = Ahead {
            in_steps: planned.iter().any(|(_, it)| is_in_steps(it)),
        };
        let Some(question) = ask_carry(&carry.carrying, &named, then) else {
            return Ok(ChangeCarried::default());
        };
        if !question.is_agreed(&said.answers) {
            return Err(Halt::Ask(question));
        }
        if !said.go {
            return Err(Halt::Ready(then));
        }
        let agreed = Agreed {
            loses: false,
            tells: tells_guests(&question, &said.answers),
        };
        let mut pass = Pass::default();
        for (at, mut it) in planned {
            if !named[at].is_target() {
                continue;
            }
            // The question named them.
            if let Write::Rest { lost, .. } = it.gets.write {
                it.copy.left.loses = lost;
            }
            match unread.iter().position(|(which, _)| *which == at) {
                Some(which) => {
                    let (_, err) = unread.swap_remove(which);
                    let name = it.copy.calendar.inner.name.clone();
                    pass.failed(it.copy.left, &name, reason_of(&err));
                }
                None => self.write_one(carry, it, agreed, &mut pass).await,
            }
        }
        let told = (Untold::default(), agreed.tells);
        Ok(self.told(carry, &group.id, told, pass))
    }

    /// After a question about copies the change costs something, or what failed again.
    async fn next_pass(
        &self,
        carry: &Carry<'_>,
        so_far: &CarriedSoFar,
        said: &Said,
    ) -> Result<ChangeCarried, Halt> {
        let agreed = Agreed {
            loses: LossAccepted::answered(&said.answers).is_some(),
            tells: so_far.tells,
        };
        let goes = agreed.loses || LeavesSeries::answered(&said.answers).is_some();
        let mut pass = Pass::default();
        let list: &[CopyLeft] = if !so_far.losing.is_empty() {
            pass.left.clone_from(&so_far.left);
            match goes {
                true => &so_far.losing,
                false => {
                    for copy in &so_far.losing {
                        let name = carry.names.get(&copy.at.calendar_id);
                        let name = name.map_or("", String::as_str);
                        // You know that already: it is only said, not to be read.
                        pass.lines =
                            std::mem::take(&mut pass.lines).then(CopySaid::Kept.words(name));
                    }
                    &[]
                }
            }
        } else if Again::answered(&said.answers).is_some() {
            &so_far.left
        } else {
            return Ok(ChangeCarried::default());
        };
        let mut planned = Vec::new();
        for left in list {
            let Some(calendar) = listed(carry.calendars, &left.at.calendar_id) else {
                pass.left.push(left.clone());
                continue;
            };
            let name = calendar.inner.name.as_str();
            let mut copy = match self.read_copy(left.clone(), calendar)? {
                Found::Copy(copy) => *copy,
                // It cannot be written any more.
                _ => {
                    pass.tell(CopySaid::Kept.words(name));
                    continue;
                }
            };
            let mut gets = carry.gets(&copy);
            if matches!(gets.write, Write::Rest { .. }) {
                if let Err(err) = self.read_live(&mut copy).await {
                    pass.failed(copy.left, name, reason_of(&err));
                    continue;
                }
                gets = carry.gets(&copy);
            }
            planned.push(Planned { copy, gets });
        }
        let then = Ahead {
            in_steps: planned.iter().any(is_in_steps),
        };
        if !said.go && then.in_steps {
            return Err(Halt::Ready(then));
        }
        for it in planned {
            self.write_one(carry, it, agreed, &mut pass).await;
        }
        let told = (so_far.untold.clone(), agreed.tells);
        Ok(self.told(carry, &so_far.group, told, pass))
    }

    fn read_copy(&self, left: CopyLeft, calendar: &CalendarRow) -> Result<Found, Halt> {
        if calendar.inner.read_only {
            return Ok(Found::ReadOnly);
        }
        let CopyAt {
            calendar_id,
            event_id,
        } = &left.at;
        let event = self.reads.event(event_id, Some(calendar_id));
        let Some(event) = event.map_err(refused)? else {
            return Ok(Found::Gone);
        };
        let notice = NoticeCalendar::from(&calendar.inner);
        if invitation_locked(Some(&notice), &NoticeEvent::from(&event)) {
            return Ok(Found::Theirs);
        }
        let rows = match event.recurrence {
            Some(_) => {
                let (registry, cache) = (self.writes.registry, self.writes.cache);
                let rows = series_rows(registry, cache, &event.calendar_id, &event.id);
                rows.map_err(refused)?.rows
            }
            None => Vec::new(),
        };
        Ok(Found::Copy(Box::new(Copy {
            left,
            target: target_of(calendar),
            calendar: calendar.clone(),
            event,
            rows,
            kept: None,
        })))
    }

    /// The series as its provider has it now, or as Aperio last read it where that cannot be
    /// asked and the cut can wait.
    async fn read_live(&self, copy: &mut Copy) -> cal_core::Result<()> {
        let event = copy.event.clone();
        let stays_in = event.calendar_id.clone();
        let whole = self.reads.whole_series(event, true, Some(&stays_in));
        let whole = whole.await?;
        copy.event = whole.series;
        copy.rows = whole.rows;
        copy.kept = whole.kept;
        Ok(())
    }

    /// Write what a copy gets, and note what became of it.
    async fn write_one(&self, carry: &Carry<'_>, it: Planned, agreed: Agreed, pass: &mut Pass) {
        let Planned { copy, gets } = it;
        let agreed = Agreed {
            tells: gets.notice(&copy.target.notice).tells(agreed.tells),
            ..agreed
        };
        let name = copy.calendar.inner.name.clone();
        let mut left = copy.left.clone();
        // It moved ahead with the write whose answer was lost.
        let took_place = left.took_place.as_ref();
        let went_ahead = left.may_stand
            && (matches!(gets.write, Write::Stays(Stays::NoOccurrence))
                || took_place.is_some_and(|it| *it != TakesPlace::from(&copy.event)));
        if went_ahead {
            pass.written += 1;
            if carry.is_from_there() {
                pass.made.push(CopyMade::from(&copy.event));
            }
            return;
        }
        let write = match gets.write {
            Write::Nothing => {
                pass.written += 1;
                return;
            }
            Write::Stays(why) => {
                pass.tell(carry.carrying.stays_words(&name, why));
                return;
            }
            Write::Rest { lost, .. } if lost > left.loses => {
                left.loses = lost;
                pass.tell(CopySaid::LosesMore(lost).words(&name));
                pass.left.push(left);
                return;
            }
            write => write,
        };
        // One occurrence gets its time, not a move: once more changes nothing there.
        let took_place = match &write {
            Write::Over { before, event } if before.id == copy.event.id => {
                let before = TakesPlace::from(&**before);
                (before != TakesPlace::from(&**event)).then_some(before)
            }
            _ => None,
        };
        match Box::pin(self.write_copy(carry, copy, write, agreed)).await {
            Became::Written(written) => {
                let Written { saved, made, said } = *written;
                pass.written += 1;
                pass.saved.extend(saved);
                pass.made.extend(made.as_ref().map(CopyMade::from));
                if said != Message::default() {
                    pass.tell(said);
                }
            }
            Became::Asks(cost) => {
                left.leaves = matches!(cost, Cost::Leaves { .. });
                pass.losing.push((left, name, cost));
            }
            Became::Failed { reason, may_stand } => {
                left.may_stand |= may_stand;
                // One that surely did not arrive says nothing of the one before it.
                left.took_place = took_place.filter(|_| may_stand).or(left.took_place);
                pass.failed(left, &name, reason);
            }
            Became::Doubt(doubt) => pass.tell(doubt.words(&name)),
        }
    }

    async fn write_copy(
        &self,
        carry: &Carry<'_>,
        copy: Copy,
        write: Write,
        agreed: Agreed,
    ) -> Became {
        let Agreed { loses, tells } = agreed;
        let name = copy.calendar.inner.name.as_str();
        let of_its_own = |event: &Event, changed| EventCreate {
            calendar_id: copy.event.calendar_id.clone(),
            event: NewEvent {
                send_invitations: tells,
                ..event_at_target(event, changed, false)
            },
            use_calendar_defaults: false,
            may_wait: true,
            asked: Asked::default(),
        };
        let kept = |saved: &Event| detached_words(&MovedRow::from(saved), &carry.names);
        let back = |saved: &Event| {
            let back = came_back_words(saved).into_iter();
            back.fold(Message::default(), |said, back| {
                said.then(CopySaid::Also(back).words(name))
            })
        };
        match write {
            Write::Nothing | Write::Stays(_) => Became::Written(Box::default()),
            Write::Over { before, event } => {
                let may_ask = event.recurrence.is_some();
                let hear = tells && !event.attendees.is_empty() && !event.invites_by_file;
                let save = EventSave {
                    event: Event {
                        send_invitations: tells,
                        accepts_exception_loss: may_ask && loses,
                        ..*event
                    },
                    previous_calendar_id: None,
                    before: Some(*before),
                    changed_occurrences: Vec::new(),
                    may_wait: true,
                    kept: None,
                };
                let saved = match update_event(&self.writes, save).await {
                    Ok(saved) => saved,
                    Err(err) => {
                        let failure = err.to_write_error();
                        if failure.refusal == Some(WriteRefusal::OccurrenceCrossesNeighbour) {
                            return Became::Asks(Cost::Leaves { tells: hear });
                        }
                        return not_written(&failure, may_ask && !loses);
                    }
                };
                Became::Written(Box::new(Written {
                    said: back(&saved),
                    made: carry.is_from_there().then(|| saved.clone()),
                    saved: vec![saved],
                }))
            }
            Write::OfItsOwn {
                slot,
                before,
                event,
            } => {
                let mut event = *event;
                if copy.left.leaves {
                    // Its provider may hold more of it than was read.
                    let id = override_id(&copy.event.id, slot);
                    event = match self.as_it_leaves(&id, event, &before).await {
                        Ok(event) => event,
                        Err(err) => return not_written(&err.to_write_error(), false),
                    };
                }
                let detach = Detach {
                    calendar_id: copy.event.calendar_id.clone(),
                    series: copy.event.id.clone(),
                    occurrence: slot,
                    event: of_its_own(&event, Vec::new()),
                    private_reminders: None,
                };
                match detach_occurrence(&self.writes, detach).await {
                    Ok(saved) => Became::Written(Box::new(Written {
                        said: kept(&saved),
                        made: Some(saved.clone()),
                        saved: vec![saved],
                    })),
                    Err(err) if err.landed() != Landed::Never => {
                        Became::Doubt(CopySaid::OwnUnsure(slot, reason_of(&err)))
                    }
                    Err(err) => not_written(&err.to_write_error(), false),
                }
            }
            Write::Rest {
                cut,
                head_rule,
                event,
                changed,
                ..
            } => {
                let split = SeriesSplit {
                    head_rule,
                    cut_at: cut,
                    tells,
                    tail: of_its_own(&event, changed),
                    private_reminders: None,
                    kept: copy.kept,
                    opened: copy.event.clone(),
                };
                let outcome = match split_series(&self.writes, split).await {
                    Ok(outcome) => outcome,
                    Err(err) => return not_written(&err.to_write_error(), false),
                };
                match outcome {
                    SeriesSplitOutcome::Done { head, tail } => {
                        let said = back(&head);
                        // The new part, and the old one's end with it, or only that.
                        let waits = match tail.pending {
                            None if head.pending.is_some() => *head,
                            _ => (*tail).clone(),
                        };
                        Became::Written(Box::new(Written {
                            said,
                            saved: vec![waits],
                            made: Some(*tail),
                        }))
                    }
                    SeriesSplitOutcome::Unsure { tail, .. } => Became::Written(Box::new(Written {
                        said: CopySaid::CutUnsure(cut).words(name).into(),
                        saved: Vec::new(),
                        made: Some(*tail),
                    })),
                    SeriesSplitOutcome::TailUnsure { failure } => {
                        Became::Doubt(match failure.leftover {
                            Some(_) => CopySaid::RestMayStand(cut),
                            None => {
                                let reason = write_failure_reason(&Failure::from(&*failure));
                                CopySaid::RestUnsure(cut, reason)
                            }
                        })
                    }
                    SeriesSplitOutcome::Twice { .. } => Became::Doubt(CopySaid::Twice(cut)),
                    SeriesSplitOutcome::TakenBack { failure } => not_written(&failure, false),
                }
            }
        }
    }

    /// Tie together what is one appointment from here on, and say what became of it all, or
    /// ask about the copies it costs something first.
    fn told(
        &self,
        carry: &Carry<'_>,
        group: &str,
        (untold, tells): (Untold, bool),
        pass: Pass,
    ) -> ChangeCarried {
        let Pass {
            written,
            lines,
            saved,
            left,
            losing,
            made,
            mut is_to_read,
        } = pass;
        is_to_read |= untold.lines != Message::default();
        let written = untold.written + written;
        let mut lines = untold.lines.then(lines);
        let waits = WaitingFacts::read(self.writes.operations, &self.writes.db.shared());
        let saved: Vec<SavedItem> = saved.iter().map(SavedItem::from).collect();
        let waits = untold.waits.then(waits.of_saved(&saved, saved.len() > 1));

        let mut asked = carry.asked.clone();
        asked.made.extend(made);
        let is_tied = self.tie(group, &asked.made).is_ok();
        let so_far = |left, losing, untold| CarriedSoFar {
            group: group.to_owned(),
            left,
            losing,
            tells,
            untold,
        };
        if !losing.is_empty() {
            // One change brings up only the one or the other: occurrences are lost where the
            // series changes, and one alone leaves it.
            let mut losses = Vec::new();
            let (mut leaving, mut hear) = (Vec::new(), false);
            for (_, name, cost) in &losing {
                match cost {
                    Cost::Loses(loss) => losses.push((name.clone(), *loss)),
                    Cost::Leaves { tells } => {
                        leaving.push(name.clone());
                        hear |= tells;
                    }
                }
            }
            let question = match losses.is_empty() {
                true => ask_leaves(&leaving, hear),
                false => ask_losses(&losses),
            };
            let losing = losing.into_iter().map(|(copy, ..)| copy).collect();
            let untold = Untold {
                written,
                lines,
                waits,
            };
            asked.so_far = Some(so_far(left, losing, untold));
            return ChangeCarried {
                said: Message::default(),
                next: Some(question),
                rest: Some(Box::new(asked)),
            };
        }
        if !is_tied {
            lines = lines.then(regroup_failed_words());
        }
        let is_left = !left.is_empty() || !is_tied;
        let mut said = done_words(written).then(lines).then(waits);
        if !is_left && !is_to_read {
            if said == Message::default() && asked.so_far.is_some() {
                // Only that was left to do.
                let title = asked.made.first().map_or("", |made| made.title.as_str());
                said = tied_words(title).into();
            }
            return ChangeCarried {
                said,
                ..ChangeCarried::default()
            };
        }
        asked.so_far = Some(so_far(left, Vec::new(), Untold::default()));
        ChangeCarried {
            next: Some(ask_again(said.clone(), is_left)),
            rest: is_left.then(|| Box::new(asked)),
            said,
        }
    }

    /// `made` is one appointment from here on, and none with what was before. A copy
    /// rewritten where it stands is still in the old group: nobody ruled that it does not
    /// belong there, so no refusal stays behind.
    fn tie(&self, old: &str, made: &[CopyMade]) -> Result<(), EventGroupsError> {
        if made.len() < 2 {
            return Ok(());
        }
        let links = self.writes.links();
        for CopyMade { at, .. } in made {
            let (calendar, event) = (at.calendar_id.as_str(), at.event_id.as_str());
            let held = links.holding(calendar, event)?;
            if held.is_some_and(|(group, _)| group.id == old) {
                links.ungroup(calendar, event, Removal::Bookkeeping)?;
            }
        }
        let members = made.iter().map(|it| NewMember {
            calendar_id: it.at.calendar_id.clone(),
            event_id: it.at.event_id.clone(),
            title: it.title.clone(),
            starts_at: it.start.to_rfc3339(),
        });
        let tied = links.group(&members.collect::<Vec<_>>());
        tied.inspect_err(|err| tracing::warn!(%err, "the copies were not tied together"))?;
        Ok(())
    }
}

/// What reading another copy came to.
enum Found {
    ReadOnly,
    Theirs,
    Gone,
    Copy(Box<Copy>),
}

impl Pass {
    fn failed(&mut self, copy: CopyLeft, calendar: &str, reason: Message) {
        self.tell(CopySaid::Failed(reason).words(calendar));
        self.left.push(copy);
    }
}

fn reason_of(err: &cal_core::Error) -> Message {
    write_failure_reason(&Failure::from(err))
}

fn not_written(failure: &WriteError, may_ask: bool) -> Became {
    let would_lose = failure.refusal == Some(WriteRefusal::ExceptionsWouldBeLost);
    match failure.loss {
        Some(loss) if would_lose && may_ask => Became::Asks(Cost::Loses(loss)),
        _ => Became::Failed {
            reason: write_failure_reason(&Failure::from(failure)),
            may_stand: failure.landed() != Landed::Never,
        },
    }
}

/// Its rest is made, and its occurrences after it, one by one.
fn is_in_steps(it: &Planned) -> bool {
    let Write::Rest { event, changed, .. } = &it.gets.write else {
        return false;
    };
    let deleted = event.recurrence.as_ref().map(|it| it.exceptions.len());
    it.copy.target.in_steps && (deleted.unwrap_or(0) > 0 || !changed.is_empty())
}
