//! The rules a frontend asks while it draws, by name.
//!
//! A frontend that is not Rust reaches the core through a binding, and a
//! binding is one function here: a rule's name and its arguments as JSON in,
//! its answer as JSON out. What a rule takes and answers stands in the table
//! below and nowhere else; `shared/generated/CoreRules.ts` is generated from
//! it, so TypeScript calls a rule by the types Rust gives it. A frontend in
//! Rust calls the functions themselves.
//!
//! Comparing two texts has a function of its own in each binding
//! ([`mod@crate::collation`]): it runs inside a sort, many times per list.
//!
//! A rule behind one of this crate's features is in the table only with that
//! feature; every frontend's binding turns them on, and so does generating the
//! TypeScript types.

use std::collections::BTreeMap;
use std::fmt;

use chrono::NaiveDate;
#[cfg(feature = "zones")]
use chrono::{DateTime, Utc};
use serde::{de::DeserializeOwned, Serialize};

use crate::attendee::{self, ParsedAttendee};
use crate::attendee_notice::{
    attendee_notice, change_notice_words, invitation_locked, invitation_move_question,
    AttendeeNotice, NoticeCalendar, NoticeEvent,
};
use crate::backlog::{backlog, BacklogSection, BacklogTask};
use crate::color::hex_typed;
use crate::conferencing::{ConferenceLink, ConferenceSourcesInput};
use crate::contact_label::ContactLabel;
use crate::container::{
    container_offers, places_for, ContainerFacts, ContainerOffer, ListPlace, ListPlaces,
};
use crate::day_grid::{day_grid, drop_minute, DayWindow, GridItem, GridSlot};
use crate::day_start::{self, DayStartListSettings};
#[cfg(feature = "zones")]
use crate::expansion::{GivenRow, GivenSeries};
use crate::failure_words::{
    event_write_failed, failure_words, loss_words, read_failed, read_failed_in, read_refused,
    write_failed, write_failed_in, write_failed_said, write_failure_reason, Failure, Frame,
    LossWords,
};
#[cfg(feature = "zones")]
use crate::given_series::{
    read_rows, GivenClock, GivenRuleMove, GivenTail, GivenTailOnNewClock, TailAnswer,
};
use crate::group_carry::{CarryRowInput, PlanCarryInput};
use crate::home::{home_for_new, homes_offered, Home};
use crate::message::Message;
use crate::moved_words::{detached_words, moved_words, ContainerNames, MovedRow};
#[cfg(feature = "zones")]
use crate::occurrence_pairs::{
    first_occurrence_from, kind_changed_onto, paired_occurrence, PairedOccurrence, Placed,
    TimesOnClock,
};
#[cfg(feature = "zones")]
use crate::reminder_tap::{Carried, Tap};
use crate::reminder_words::reminder_phrase;
use crate::row_offers::{sends_by_file, task_offers, TaskOffer, TaskRowFacts};
#[cfg(feature = "zones")]
#[cfg(feature = "zones")]
use crate::series_split::{
    rule_from_cut, AnsweredTail, ChangedOccurrences, SeriesFromCut, SeriesSplitPlan,
};
#[cfg(feature = "zones")]
use crate::series_tail::new_series_recurrence;
#[cfg(feature = "zones")]
use crate::series_times::{carried_end, exceptions_at_new_time, times_from_occurrence, EventTimes};
use crate::settings::{
    setting_choices, SettingChange, SettingChoices, Settings, TaskListEffective,
};
#[cfg(feature = "collation")]
use crate::sources::{source_tree, AccountSources, SourceRows};
use crate::sync_failure::sync_failure;
use crate::task_words::{task_day_words, DatedTask};
use crate::view_days::{day_offers, other_period, view_days, DatedView, DayOffer, ViewDays};
use crate::visibility::{ListedSource, SourceKind, Visibility};
use crate::*;

/// A call that names no rule, or whose arguments the rule cannot read. Always
/// a frontend out of step with this core, never a fact about the user's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleCallError {
    /// No rule has this name.
    Unknown(String),
    /// The arguments are not the rule's.
    BadArguments { rule: String, detail: String },
}

impl fmt::Display for RuleCallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(rule) => write!(f, "no core rule is called {rule:?}"),
            Self::BadArguments { rule, detail } => {
                write!(
                    f,
                    "the core rule {rule:?} cannot read its arguments: {detail}"
                )
            }
        }
    }
}

impl std::error::Error for RuleCallError {}

/// What one rule takes and answers, for TypeScript.
#[cfg(feature = "ts-export")]
#[derive(ts_rs::TS)]
#[ts(export)]
#[allow(dead_code)]
pub struct RuleShape<Arguments, Answer> {
    arguments: Arguments,
    answer: Answer,
}

macro_rules! rules {
    ($(
        $(#[doc = $doc:literal])*
        $(#[cfg(feature = $feature:literal)])?
        $name:ident($($argument:ident: $type:ty),* $(,)?) -> $answer:ty = $body:expr;
    )*) => {
        /// Ask the rule `name`: its arguments as a JSON array (`null` for a
        /// rule that takes none) in, its answer as JSON out.
        pub fn call_rule(name: &str, arguments: &str) -> Result<String, RuleCallError> {
            let bad = |detail: String| RuleCallError::BadArguments {
                rule: name.to_owned(),
                detail,
            };
            match name {
                $(
                    $(#[cfg(feature = $feature)])?
                    stringify!($name) => {
                        let ($($argument,)*): ($($type,)*) = read(arguments).map_err(bad)?;
                        let answer: Result<$answer, String> = $body;
                        Ok(write(&answer.map_err(bad)?))
                    }
                )*
                _ => Err(RuleCallError::Unknown(name.to_owned())),
            }
        }

        /// Every rule a frontend asks by name, with what it takes and answers.
        #[cfg(feature = "ts-export")]
        #[derive(ts_rs::TS)]
        #[ts(export)]
        #[allow(dead_code)]
        pub struct CoreRules {
            $(
                $(#[doc = $doc])*
                $(#[cfg(feature = $feature)])?
                $name: RuleShape<($($type,)*), $answer>,
            )*
        }
    };
}

fn read<T: DeserializeOwned>(arguments: &str) -> Result<T, String> {
    serde_json::from_str(arguments).map_err(|e| e.to_string())
}

fn write<T: Serialize>(answer: &T) -> String {
    serde_json::to_string(answer).expect("a rule's answer serializes")
}

rules! {
    /// Whether a priority is the top one, "important" in the two-level system.
    is_important(priority: TaskPriority) -> bool = Ok(priority.is_important());
    /// What "important" clears to: what the task had, unless that was the top.
    normal_priority(previous: Option<TaskPriority>) -> TaskPriority =
        Ok(normal_priority(previous));

    /// The name and the address of an attendee entry, `Name <address>` or a
    /// bare address.
    parse_attendee(entry: String) -> ParsedAttendee = Ok({
        let (name, email) = attendee::parse(&entry);
        ParsedAttendee { name, email }
    });
    /// Which of these titles of earlier items are shown under what is typed now.
    titles_shown(titles: Vec<String>, typed: String) -> Vec<bool> =
        Ok(earlier::shown(&titles, &typed));
    /// Whether a text is one mail address, and nothing else.
    is_mail_address(text: String) -> bool = Ok(attendee::is_mail_address(&text));
    /// Whether an event can be sent to its guests as a file. `calendar` is the one it is
    /// in, `null` where that is not listed.
    sends_by_file(event: NoticeEvent, calendar: Option<NoticeCalendar>) -> bool =
        Ok(sends_by_file(&event, calendar.as_ref()));
    /// What the row of a task offers, in the order of a menu.
    task_offers(row: TaskRowFacts) -> Vec<TaskOffer> = Ok(task_offers(row));
    /// What the menu of a calendar, a task list or an address book offers, in its order.
    container_offers(row: ContainerFacts) -> Vec<ContainerOffer> = Ok(container_offers(row));
    /// The colour `text` stands for, as `#rrggbb`; none where it is not one.
    hex_typed(text: String) -> Option<String> = Ok(hex_typed(&text));
    /// Where the task list `id` can go among `lists`, all of them.
    places_for(id: String, lists: Vec<ListPlace>) -> ListPlaces = Ok(places_for(&id, &lists));
    /// Who tells the guests of a save with these attendees. `original` is the
    /// event as it was opened, `null` for a new one.
    attendee_notice(
        calendar: Option<NoticeCalendar>,
        attendees: Vec<String>,
        original: Option<NoticeEvent>,
        by_file: bool,
    ) -> AttendeeNotice =
        Ok(attendee_notice(calendar.as_ref(), &attendees, original.as_ref(), by_file));
    /// What an editor says of who tells the guests; `null` where there is a
    /// choice, or nobody to tell.
    change_notice_words(calendar: Option<NoticeCalendar>, notice: AttendeeNotice) -> Option<Message> =
        Ok(change_notice_words(calendar.as_ref(), notice));
    /// Whether the provider keeps the event as somebody else's.
    invitation_locked(calendar: Option<NoticeCalendar>, event: NoticeEvent) -> bool =
        Ok(invitation_locked(calendar.as_ref(), &event));
    /// The question before somebody else's meeting is moved out of the calendar.
    invitation_move_question(
        calendar: Option<NoticeCalendar>,
        event: NoticeEvent,
    ) -> Option<Message> =
        Ok(invitation_move_question(calendar.as_ref(), &event));
    /// The online meeting in an event, `null` when there is none.
    detect_conference(sources: ConferenceSourcesInput) -> Option<ConferenceLink> =
        Ok(sources.detect());

    /// Which copies of a group an edit goes to, and what each would lose.
    plan_carry(input: PlanCarryInput) -> CarryPlan = Ok(plan_carry(
        &input.members,
        (&input.anchor_calendar_id, &input.anchor_event_id),
        &input.before,
        &input.after,
    ));
    /// What a copy's occurrence takes from an edit of one occurrence.
    occurrence_carry_fields(input: CarryRowInput) -> Option<CarryableFields> =
        Ok(occurrence_carry_fields(&input.master, &input.at, &input.after, &input.changed));
    /// What a copy takes from an edit of this and all following.
    future_carry_fields(input: CarryRowInput) -> Option<CarryableFields> =
        Ok(future_carry_fields(
            &input.master,
            &input.at,
            &input.before,
            &input.after,
            &input.changed,
        ));
    /// What a copy takes from an edit of the whole event.
    carry_onto(input: CarryRowInput) -> CarryableFields =
        Ok(carry_onto(&input.master, &input.after, &input.changed));
    /// What one copy gets when a series' change of zone is carried to it.
    #[cfg(feature = "zones")]
    zone_carry(question: ZoneCarryQuestion) -> ZoneCarry = Ok(zone_carry(&question));

    /// The accounts with their calendars, task lists and address books, in order.
    #[cfg(feature = "collation")]
    source_tree(rows: SourceRows) -> Vec<AccountSources> = Ok(source_tree(&rows));
    /// The ids of those that this device shows.
    shown_ids(visibility: Visibility, kind: SourceKind, listed: Vec<ListedSource>) -> Vec<String> =
        Ok(visibility.shown(kind, listed));
    /// The ids of those a form offers for its item, which is in `current` now.
    homes_offered(listed: Vec<Home>, hidden_too: bool, current: Option<String>) -> Vec<String> =
        Ok(homes_offered(&listed, hidden_too, current.as_deref()));
    /// Where something new goes unless you choose.
    home_for_new(
        listed: Vec<Home>,
        hidden_too: bool,
        asked: Option<String>,
        last_used: Option<String>,
    ) -> Option<String> =
        Ok(home_for_new(&listed, hidden_too, asked.as_deref(), last_used.as_deref()));
    /// The task list as it is shown: headers and rows in order.
    #[cfg(feature = "collation")]
    group_tasks(input: GroupingInput) -> Vec<GroupingRow> = Ok(group_tasks(&input));
    /// The backlog's sections, each with its tasks and its name.
    backlog(
        tasks: Vec<BacklogTask>,
        today: NaiveDate,
        week_starts_on: u32,
        scale: PriorityScale,
        names_weeks: bool,
    ) -> Vec<BacklogSection> = Ok(backlog(&tasks, today, week_starts_on, scale, names_weeks));
    /// What an event, a task, a calendar or a list is drawn in.
    shown_color(sources: ColorSources, labels: Vec<ColorLabel>) -> ShownColor =
        Ok(shown_color(&sources, &labels));
    /// What a move says beyond that it was done, `names` by the ids of the places.
    moved_words(rows: Vec<MovedRow>, names: ContainerNames) -> Message =
        Ok(moved_words(&rows, &names));
    /// What is said where an occurrence made an event of its own is in its series still.
    detached_words(detached: MovedRow, names: ContainerNames) -> Message =
        Ok(detached_words(&detached, &names));
    /// The one day of a task that matters today.
    task_day_words(task: DatedTask, today: NaiveDate) -> Message = Ok(task_day_words(&task, today));
    /// The translation keys of every task word.
    task_i18n_keys() -> TaskI18nKeys = Ok(task_i18n_keys());
    /// How many subtasks of each task are done.
    subtask_progress(input: SubtaskProgressInput) -> BTreeMap<String, SubtaskProgress> =
        Ok(subtask_progress(&input.tasks));
    /// The day a repeating task comes back after `scheduled`.
    next_task_occurrence(input: NextOccurrenceInput) -> Option<NaiveDate> =
        Ok(next_task_occurrence(input.scheduled, input.rule.as_ref()));
    /// The day an occurrence dropped on another day lands on.
    occurrence_move_target(input: MoveTargetInput) -> MoveTarget = Ok(occurrence_move_target(
        input.scheduled_date,
        input.recurrence.as_ref(),
        input.date,
        input.can_reschedule_occurrence,
    ));
    /// How many people a list's tasks can have.
    task_assignment_mode(input: AssignmentModeInput) -> TaskAssignment =
        Ok(task_assignment_mode(input.capabilities.as_ref()));
    /// The positions of the assignees a list keeps.
    clamp_assignees(input: ClampAssigneesInput) -> Vec<usize> =
        Ok(clamp_assignees(input.mode, input.assignees.len()));
    /// Open tasks whose deadline lies before the day, as positions.
    overdue(tasks: Vec<DayStartTask>, today: String, identities: Vec<DayStartIdentity>)
        -> Vec<usize> = Ok(day_start::overdue(&tasks, &today, &identities));
    /// Tasks whose plan lapsed, as positions. `coupled_lists` are the lists
    /// whose status coupling is on.
    carried_over(
        tasks: Vec<DayStartTask>,
        today: String,
        identities: Vec<DayStartIdentity>,
        coupled_lists: Vec<String>,
    ) -> Vec<usize> =
        Ok(day_start::carried_over(&tasks, &today, &identities, &coupled_lists));
    /// The tasks below one that are still open, as positions.
    actionable_descendants(tasks: Vec<DayStartTask>, root_id: String) -> Vec<usize> =
        Ok(day_start::actionable_descendants(&tasks, &root_id));
    /// The same for several roots, one answer each. With identities, only
    /// tasks that are mine or nobody's come along.
    actionable_descendants_of(
        tasks: Vec<DayStartTask>,
        root_ids: Vec<String>,
        identities: Vec<DayStartIdentity>,
    ) -> Vec<Vec<usize>> =
        Ok(day_start::actionable_descendants_of(&tasks, &root_ids, &identities));
    /// The dates of a task whose lapsed deadline moves to today.
    moved_to_today(today: String, scheduled_date: Option<String>) -> DayStartMoved =
        Ok(day_start::moved_to_today(&today, scheduled_date.as_deref()));
    /// Tasks due on the day and not planned for it, as positions.
    deadline_pin_targets(
        tasks: Vec<DayStartTask>,
        today: String,
        identities: Vec<DayStartIdentity>,
    ) -> Vec<usize> = Ok(day_start::deadline_pin_targets(&tasks, &today, &identities));
    /// Whole days until a deadline, `null` without one.
    days_until_deadline(deadline_date: Option<String>, from: String) -> Option<i32> =
        Ok(day_start::days_until_deadline(deadline_date.as_deref(), &from));
    /// A reminder in words, for a row that is read and not edited.
    reminder_phrase(kind: ReminderKind, of: ItemKind, all_day: bool) -> Message =
        Ok(reminder_phrase(&kind, of, all_day));
    /// What the notification a tap was on carried; `null` for one that is not Aperio's.
    #[cfg(feature = "zones")]
    tap_of(carried: Carried) -> Option<Tap> = Ok(Tap::read(carried));
    /// What the address asks for that opened the app; `null` where it is no tap.
    #[cfg(feature = "zones")]
    tap_of_address(address: String) -> Option<Tap> = Ok(Tap::of_address(&address));
    /// The three groups of the day's task reminders.
    reminder_groups(
        tasks: Vec<DayStartTask>,
        today: String,
        identities: Vec<DayStartIdentity>,
        settings: DayStartReminderSettings,
    ) -> DayStartReminderGroups =
        Ok(day_start::reminder_groups(&tasks, &today, &identities, &settings));
    /// Whether the start of the day fires now. `trigger` is `app-start` or
    /// `HH:MM`, `last_fired` the day it last fired; the time is local.
    should_fire_today(
        trigger: String,
        last_fired: Option<String>,
        today: String,
        now_hour: u32,
        now_minute: u32,
    ) -> bool = Ok(day_start::should_fire_today(
        &trigger,
        last_fired.as_deref(),
        &today,
        now_hour,
        now_minute,
    ));
    /// The whole morning: what is overdue, asked about, carried and reminded.
    day_start_plan(
        tasks: Vec<DayStartTask>,
        today: String,
        identities: Vec<DayStartIdentity>,
        lists: Vec<DayStartListSettings>,
        settings: DayStartReminderSettings,
    ) -> DayStartPlan =
        Ok(day_start::plan(&tasks, &today, &identities, &lists, &settings));
    /// The settings where nothing is set: what a frontend shows until the host told it more.
    unset_settings() -> Settings = Ok(Settings::default());
    /// The settings after a change, to be shown at once; the host stores it.
    settings_with(settings: Settings, change: SettingChange) -> Settings =
        Ok(settings.with(&change));
    /// What the settings offer where they offer a choice.
    setting_choices(settings: Settings) -> SettingChoices = Ok(setting_choices(&settings));
    /// What is in effect for the tasks of one list.
    settings_of_list(settings: Settings, list_id: String) -> TaskListEffective =
        Ok(settings.of_list(&list_id));

    /// The text of a description's signature block, `null` without one.
    signature_in(input: SignatureTextInput) -> Option<String> =
        Ok(signature_in(&input.description));
    /// The description with the text as its signature block.
    apply_signature(input: ApplySignatureInput) -> String =
        Ok(apply_signature(&input.description, &input.body));

    /// A series' rule moved by whole days.
    series_shift(question: SeriesShiftQuestion) -> SeriesShift = Ok(series_shift(&question));
    /// What ending a series before one of its occurrences does, and what repeats from there
    /// on; `null` for an event that does not repeat. `rows` are the ones its provider keeps
    /// beside it.
    #[cfg(feature = "zones")]
    plan_series_split(
        master: GivenRow,
        cut: DateTime<Utc>,
        rows: Vec<GivenRow>,
        device: Option<String>,
    ) -> Option<SeriesSplitPlan> = {
        let device = device_zone(device.as_deref());
        Ok(series_split::plan_series_split(&master.read(), cut, &read_rows(&rows), device))
    };
    /// The series as it stands from a cut on, before anything is changed.
    #[cfg(feature = "zones")]
    series_from_cut(master: GivenRow, plan: SeriesSplitPlan, cut: DateTime<Utc>) -> SeriesFromCut =
        Ok(SeriesFromCut::of(&master.read(), &plan, cut));
    /// The rest of a series after its zone was changed; `null` where it cannot be planned.
    #[cfg(feature = "zones")]
    answered_tail(asked: GivenTailOnNewClock, device: Option<String>) -> Option<AnsweredTail> =
        Ok(asked.answer(device.as_deref()));
    /// What a series is written with from its cut on.
    #[cfg(feature = "zones")]
    tail_series(asked: GivenTail, device: Option<String>) -> TailAnswer =
        Ok(series_tail::tail_series(&asked.read(), device_zone(device.as_deref())).into());
    /// The rule of a series from its new start on.
    #[cfg(feature = "zones")]
    moved_rule(asked: GivenRuleMove) -> SeriesShift =
        Ok(match series_tail::moved_rule(&asked.read()) {
            Ok(rrule) => SeriesShift::Shifted { rrule },
            Err(reason) => SeriesShift::Refused { reason },
        });
    /// What a whole series is written with as a new one; `null` where it does not repeat.
    #[cfg(feature = "zones")]
    new_series_recurrence(
        master: GivenRow,
        rows: Vec<GivenRow>,
        ends_by_date: bool,
        device: Option<String>,
    ) -> Option<EventRecurrence> = {
        let device = device_zone(device.as_deref());
        Ok(new_series_recurrence(&master.read(), &read_rows(&rows), ends_by_date, device))
    };
    /// The occurrences of a series that were changed on their own, as which rows they are.
    #[cfg(feature = "zones")]
    changed_occurrences(
        master: GivenRow,
        rows: Vec<GivenRow>,
        device: Option<String>,
    ) -> ChangedOccurrences = {
        let device = device_zone(device.as_deref());
        Ok(series_split::changed_occurrences(&master.read(), &read_rows(&rows), device))
    };
    /// A rule read from a cut on, `before` occurrences later.
    #[cfg(feature = "zones")]
    rule_from_cut(rrule: String, before: u32) -> String = Ok(rule_from_cut(&rrule, before));
    /// When the first occurrence of an event starts that is not over at `from`; `null` where
    /// nothing is left of it.
    #[cfg(feature = "zones")]
    first_occurrence_from(
        master: GivenRow,
        from: DateTime<Utc>,
        rows: Vec<GivenRow>,
        device: Option<String>,
    ) -> Option<DateTime<Utc>> = {
        let device = device_zone(device.as_deref());
        Ok(first_occurrence_from(&master.read(), from, &read_rows(&rows), device))
    };
    /// The occurrence of a copy that stands for the one of another at `slot`.
    #[cfg(feature = "zones")]
    paired_occurrence(
        master: GivenRow,
        slot: Placed,
        rows: Vec<GivenRow>,
        device: Option<String>,
    ) -> Option<PairedOccurrence> = {
        let device = device_zone(device.as_deref());
        Ok(paired_occurrence(&master.read(), slot, &read_rows(&rows), device))
    };
    /// Whether two occurrences stand for one appointment.
    #[cfg(feature = "zones")]
    placed_alike(one: Placed, other: Placed, device: Option<String>) -> bool =
        Ok(one.pairs_with(&other, device_zone(device.as_deref())));
    /// Something put on the day that something else names, in its own kind.
    #[cfg(feature = "zones")]
    on_day_named_by(own: TimesOnClock, by: Placed, device: Option<String>) -> EventTimes = {
        let device = device_zone(device.as_deref());
        Ok(own.on_day(by.day(device), device))
    };
    /// Where a copy goes when the changed event became all-day, or got a time of day.
    #[cfg(feature = "zones")]
    kind_changed_onto(
        cut: Placed,
        before: Placed,
        after: TimesOnClock,
        device: Option<String>,
    ) -> EventTimes = Ok(kind_changed_onto(cut, before, &after, device_zone(device.as_deref())));
    /// An appointment put on another day of this device.
    #[cfg(feature = "zones")]
    dropped_on_day(own: TimesOnClock, target: NaiveDate, device: Option<String>) -> EventTimes = {
        let device = device_zone(device.as_deref());
        let tzid = own.tzid.as_deref();
        Ok(day_drag::dropped_on_day(own.times, own.all_day, tzid, target, device))
    };
    /// The day an instant falls on, on the clock of a series.
    #[cfg(feature = "zones")]
    series_day(at: DateTime<Utc>, clock: GivenClock) -> NaiveDate = Ok(clock.read().day(at));
    /// An instant of a series moved by days on its clock, to the time of day of `time_of`
    /// where that is given.
    #[cfg(feature = "zones")]
    moved_instant(
        at: DateTime<Utc>,
        clock: GivenClock,
        days: i32,
        time_of: Option<DateTime<Utc>>,
    ) -> DateTime<Utc> = Ok(clock.read().moved(at, days.into(), time_of));
    /// The `UNTIL` of a rule moved as the start of the series moved; `null` where it names
    /// no moment, or moving it by days gives the same.
    #[cfg(feature = "zones")]
    moved_until(
        rrule: String,
        clock: GivenClock,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Option<String> = Ok(clock.read().moved_until(&rrule, from, to));
    /// A stored rule with its end settled on the calendar it is read from.
    #[cfg(feature = "zones")]
    carried_end(
        rrule: String,
        start: DateTime<Utc>,
        clock: GivenClock,
        ends_by_date: bool,
    ) -> String = Ok(carried_end(&rrule, start, &clock.read(), ends_by_date));
    /// The times a whole series gets from an edit of one occurrence. `fields` is the zone
    /// the fields stand in, `null` for this device's.
    #[cfg(feature = "zones")]
    times_from_occurrence(
        series: EventTimes,
        occurrence: EventTimes,
        edited: EventTimes,
        clock: GivenClock,
        fields: Option<String>,
    ) -> EventTimes = {
        let clock = clock.read();
        let fields = fields.map_or(clock.device, |zone| device_zone(Some(&zone)));
        Ok(times_from_occurrence(series, occurrence, edited, &clock, fields))
    };
    /// The exceptions of a series whose start moved from `was` to `now`.
    #[cfg(feature = "zones")]
    exceptions_at_new_time(
        recurrence: EventRecurrence,
        was: DateTime<Utc>,
        now: DateTime<Utc>,
        clock: GivenClock,
    ) -> Vec<DateTime<Utc>> = {
        let EventRecurrence { rrule, exceptions } = &recurrence;
        Ok(exceptions_at_new_time(rrule, exceptions, was, now, &clock.read()))
    };
    /// How a series repeats, in words; empty where it does not.
    repeat_words(question: RecurrenceSummaryQuestion) -> Message = Ok(repeat_words(&question));
    /// Which days a rule repeats on, starting on the day `start` of its own clock; `null`
    /// where it has no words for them.
    repeat_days(rrule: String, start: String) -> Option<Message> = Ok(repeat_days(&rrule, &start));
    /// The kind a contact's label names, in whatever way its provider writes that.
    known_contact_label(label: String) -> Option<ContactLabel> = Ok(ContactLabel::known(&label));

    /// The parts of a day key, `null` for a key that names no day.
    day_parts(day_key: String) -> Option<DayParts> = Ok(parse_day_key(&day_key).ok().map(day_parts));
    /// The calendar week of each day.
    calendar_weeks(input: CalendarWeeksInput) -> Vec<DayCalendarWeek> =
        Ok(calendar_weeks(&input.days, input.week_starts_on));

    /// The days a calendar view shows around a day.
    view_days(view: DatedView, day: NaiveDate, week_starts_on: u32) -> ViewDays =
        Ok(view_days(view, day, week_starts_on));
    /// The day a view stands on after a step to the next period, or the one before.
    other_period(view: DatedView, day: NaiveDate, back: bool) -> NaiveDate =
        Ok(other_period(view, day, back));
    /// The days offered by name instead of by date: today, tomorrow and so on.
    day_offers(today: NaiveDate, week_starts_on: u32) -> Vec<DayOffer> =
        Ok(day_offers(today, week_starts_on));

    /// Where the timed items of a day stand on an hour grid, in their order.
    day_grid(items: Vec<GridItem>, window: DayWindow) -> Vec<GridSlot> =
        Ok(day_grid(&items, window));
    /// The minute of the day at which something dropped on the grid begins.
    drop_minute(fraction: f64, window: DayWindow) -> i32 = Ok(drop_minute(fraction, window));

    /// One question about a wall clock; `null` for text that names no instant,
    /// date or time.
    #[cfg(feature = "zones")]
    wall_clock(question: WallClockQuestion) -> Option<WallClockAnswer> = Ok(wall_clock(&question));
    /// The stored name of the zone a series repeats on, `null` when on UTC.
    series_clock_zone(tzid: Option<String>) -> Option<String> =
        Ok(series_clock_zone(tzid.as_deref()).map(str::to_owned));
    /// tzdata's spelling of the zone a name resolves to, `null` for an unknown
    /// name.
    canonical_zone(name: String) -> Option<String> =
        Ok(canonical_zone(&name).map(str::to_owned));
    /// Which clock a series is read on.
    expansion_clock(all_day: bool, tzid: Option<String>) -> ExpansionClock =
        Ok(expansion_clock(all_day, tzid.as_deref()));
    /// What rows show between two instants, in the order it starts.
    #[cfg(feature = "zones")]
    expand(
        rows: Vec<GivenRow>,
        device: Option<String>,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Vec<Shown> = {
        let rows: Vec<_> = rows.iter().map(GivenRow::read).collect();
        Ok(expand(&rows, device_zone(device.as_deref()), from, to))
    };
    /// When the nth occurrence of a series' rule starts, counted from 1.
    #[cfg(feature = "zones")]
    nth_occurrence(
        series: GivenSeries,
        device: Option<String>,
        nth: usize,
    ) -> Option<DateTime<Utc>> =
        Ok(nth_occurrence(&series.read(), device_zone(device.as_deref()), nth));
    /// The day the last occurrence of a series with an end falls on.
    #[cfg(feature = "zones")]
    last_occurrence_day(series: GivenSeries, device: Option<String>) -> Option<NaiveDate> =
        Ok(last_occurrence_day(&series.read(), device_zone(device.as_deref())));
    /// The occurrence a slot names, where the series takes place there.
    #[cfg(feature = "zones")]
    occurrence_named(
        series: GivenSeries,
        device: Option<String>,
        slot: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> =
        Ok(occurrence_named(&series.read(), device_zone(device.as_deref()), slot));

    /// Changing the clock a series repeats on; `null` for a start that names no
    /// instant.
    #[cfg(feature = "zones")]
    series_clock_change(question: ClockChangeQuestion) -> Option<SeriesClockChange> =
        Ok(series_clock_change(&question));
    /// Where a series' changed occurrences stand on its new clock; `null` for a
    /// start that names no instant.
    #[cfg(feature = "zones")]
    moved_slots(question: SlotMoveQuestion) -> Option<Vec<SlotMove>> = Ok(moved_slots(&question));
    /// One question to the zone part of an event's form; `null` where an
    /// instant is not RFC 3339, or a pick does not go through.
    event_zone_form(question: EventZoneQuestion) -> Option<EventZoneAnswer> =
        Ok(event_zone_form(&question));

    /// The zones of the world list, by position.
    listed_zone_labels() -> Vec<ListedZone> = Ok(listed_zone_labels());
    /// The zones a search finds.
    zone_search(question: ZoneSearchQuestion) -> ZoneSearchAnswer =
        zone_search(&question).map_err(|e| e.to_string());
    /// The rows above the list: what is stored, and the device's zone.
    zone_choice(question: ZoneChoiceQuestion) -> ZoneChoiceAnswer = Ok(zone_choice(&question));
    /// The offsets of the listed zones at a time.
    #[cfg(feature = "zones")]
    zone_offsets(question: ZoneOffsetsQuestion) -> ZoneOffsets = Ok(zone_offsets(&question));
    /// The listed zones that share a clock.
    #[cfg(feature = "zones")]
    zone_groups(question: ZoneGroupsQuestion) -> ZoneGroups = Ok(zone_groups(&question));

    /// What an error a host handed over says: its code and its facts.
    read_shell_error(handed: HandedError) -> ShellError = Ok(read_shell_error(&handed));
    /// An error of a later write after an earlier one landed.
    after_landed(question: AfterLandedQuestion) -> HandedError =
        Ok(shell_error::after_landed(
            &HandedError {
                code: question.code,
                message: question.message,
            },
            &question.step,
            question.others,
        ));

    /// What to say of a write of an event that failed.
    event_write_failed(failure: Failure) -> Message = Ok(event_write_failed(&failure));
    /// What to say of any other write that failed.
    write_failed(failure: Failure) -> Message = Ok(write_failed(&failure));
    /// The same where it is said on its own.
    write_failed_said(failure: Failure) -> Message = Ok(write_failed_said(&failure));
    /// The same in the caller's own sentence, or what stands where part landed.
    write_failed_in(frame: Frame, failure: Failure) -> Message =
        Ok(write_failed_in(frame, &failure));
    /// Why a write failed, for a sentence of the caller's.
    write_failure_reason(failure: Failure) -> Message = Ok(write_failure_reason(&failure));
    /// What to say of a read that failed.
    read_failed(failure: Failure) -> Message = Ok(read_failed(&failure));
    /// The same in the caller's own sentence.
    read_failed_in(frame: Frame, failure: Failure) -> Message =
        Ok(read_failed_in(frame, &failure));
    /// Why a read was refused; `null` where the error does not say.
    read_refused(failure: Failure) -> Option<Message> = Ok(read_refused(&failure));
    /// Why the sync failed, or a place for it was refused: by its code, else as it came.
    sync_failure(code: Option<String>, message: String) -> Message =
        Ok(sync_failure(code.as_deref(), &message));
    /// Any failure, as it came.
    failure_words(failure: Failure) -> Message = Ok(failure_words(&failure));
    /// What a save would write anew, and what that loses.
    loss_words(loss: SeriesLoss) -> LossWords = Ok(loss_words(loss));
}

/// One rule with one argument, for the contract tests.
#[cfg(test)]
pub(crate) fn ask(name: &str, argument: &str) -> Result<String, RuleCallError> {
    call_rule(name, &format!("[{argument}]"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_answers_by_its_name() {
        const TOMORROW: &str = r#"["2026-05-21","2026-05-20"]"#;
        assert_eq!(call_rule("days_until_deadline", TOMORROW).unwrap(), "1");
        assert_eq!(
            call_rule("normal_priority", "[null]").unwrap(),
            r#""medium""#
        );
        assert_eq!(
            call_rule("parse_attendee", r#"["Kim <kim@example.org>"]"#).unwrap(),
            r#"{"name":"Kim","email":"kim@example.org"}"#
        );
        assert!(call_rule("listed_zone_labels", "null")
            .unwrap()
            .contains("Europe/Berlin"));
    }

    /// A value nobody wrote is an error, not a default.
    #[test]
    fn a_call_out_of_step_is_refused() {
        assert_eq!(
            call_rule("prioritise", "[]"),
            Err(RuleCallError::Unknown("prioritise".into()))
        );
        for arguments in [r#"["soon",1]"#, r#"["2026-05-20"]"#, "{", "null"] {
            let refused = call_rule("day_offers", arguments).unwrap_err();
            assert!(refused.to_string().contains("day_offers"), "{refused}");
        }
    }
}
