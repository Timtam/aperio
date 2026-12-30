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

use crate::attendee;
use crate::attendee_notice::{
    attendee_notice, change_notice_words, invitation_locked, AttendeeNotice, NoticeCalendar,
    NoticeEvent,
};
use crate::backlog::{backlog, BacklogSection, BacklogTask};
use crate::color::hex_typed;
use crate::conferencing::{ConferenceLink, ConferenceSourcesInput};
use crate::contact_form::{
    contact_form, photo_refused, ContactForm, ContactFormChange, ContactFormOn,
};
use crate::contact_label::ContactLabel;
use crate::container::{
    container_offers, places_for, ContainerFacts, ContainerOffer, ListPlace, ListPlaces,
};
use crate::day_grid::{day_grid, drop_minute, DayWindow, GridItem, GridSlot};
#[cfg(feature = "zones")]
use crate::event_form::{
    event_form_changed, event_form_checked, event_form_filled, event_form_linked, event_form_shown,
    event_form_with, EventForm, EventFormChange, EventFormFilled, EventFormGiven, EventFormLinked,
    EventFormShown, EventFormTurn, FormChanged,
};
#[cfg(feature = "zones")]
use crate::event_repeat::{
    EndClock, EventRepeat, EventRepeatChange, EventRepeatShown, RepeatGiven,
};
#[cfg(feature = "zones")]
use crate::expansion::{GivenRow, GivenSeries};
use crate::failure_words::{
    event_write_failed, failure_words, read_failed, read_failed_in, read_refused, write_failed,
    write_failed_in, write_failed_said, write_failure_reason, Failure, Frame,
};
#[cfg(feature = "zones")]
use crate::given_series::{GivenClock, GivenRuleMove};
use crate::guests::{enter_guest, GuestEntered};
use crate::home::{home_for_new, homes_offered, Home, NamedHome};
use crate::message::Message;
#[cfg(feature = "zones")]
#[cfg(feature = "zones")]
use crate::question::{Said, Step};
use crate::reminder_rows::{
    defaults_attached, reminders_shown, reminders_with, ReminderNow, RemindersChange, RemindersOf,
    RemindersShown,
};
#[cfg(feature = "zones")]
use crate::reminder_tap::{Carried, Tap};
use crate::row_offers::{sends_by_file, task_offers, TaskOffer, TaskRowFacts};
#[cfg(feature = "zones")]
use crate::series_times::{carried_end, times_from_occurrence, EventTimes};
use crate::settings::{setting_choices, SettingChange, SettingChoices, Settings};
#[cfg(feature = "collation")]
use crate::sources::{source_tree, AccountSources, SourceRows};
use crate::sync_failure::sync_failure;
use crate::task_form::{
    task_form, TaskForm, TaskFormChange, TaskFormFilled, TaskFormGiven, TaskFormOn, TaskFormShown,
};
use crate::task_repeat::number_typed;
use crate::task_words::{task_day_words, DatedTask};
use crate::view_days::{day_offers, other_period, view_days, DatedView, DayOffer, ViewDays};
use crate::visibility::{ListedSource, SourceKind, Visibility};
#[cfg(feature = "zones")]
use crate::zone_list::RegionName;
#[cfg(feature = "zones")]
use crate::zone_picker::{zone_picker, ZonePicker, ZonesAsked};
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
    /// The guests of an event after `entry` was entered.
    enter_guest(guests: Vec<String>, entry: String) -> GuestEntered =
        Ok(enter_guest(guests, &entry));
    /// The whole number `text` is, where it lies between `least` and `most`; the biggest for
    /// one that is too big.
    number_typed(text: String, least: u32, most: u32) -> Option<u32> =
        Ok(number_typed(&text, least, most));
    /// How an event repeats, as an editor holds it. `clock` is that of a series that is stored.
    #[cfg(feature = "zones")]
    event_repeat(rrule: Option<String>, clock: Option<EndClock>) -> EventRepeat =
        Ok(EventRepeat::of(rrule.as_deref(), clock.as_ref()));
    /// The repeat after a change.
    #[cfg(feature = "zones")]
    event_repeat_with(
        repeat: EventRepeat,
        change: EventRepeatChange,
        given: RepeatGiven,
    ) -> EventRepeat = Ok(repeat.with(change, &given));
    /// What an editor shows of the repeat.
    #[cfg(feature = "zones")]
    event_repeat_shown(repeat: EventRepeat, given: RepeatGiven) -> EventRepeatShown =
        Ok(repeat.shown(&given));
    /// Whether the controls of a repeat show all of a rule.
    #[cfg(feature = "zones")]
    event_repeat_is_whole(rrule: Option<String>) -> bool =
        Ok(EventRepeat::of(rrule.as_deref(), None).is_whole());
    /// The form of an event after a change that takes other fields along: the question
    /// before it, or the form and what is said of it.
    #[cfg(feature = "zones")]
    event_form_with(
        form: EventForm,
        change: EventFormChange,
        given: EventFormGiven,
        said: Said,
    ) -> Step<EventFormTurn> = Ok(event_form_with(&form, change, &given, &said));
    /// What the editor of an event shows beside what the form holds.
    #[cfg(feature = "zones")]
    event_form_shown(form: EventForm, given: EventFormGiven) -> EventFormShown =
        Ok(event_form_shown(&form, &given));
    /// The form filled from an earlier event. It `stays` in its calendar where you put it
    /// there.
    #[cfg(feature = "zones")]
    event_form_filled(
        form: EventForm,
        earlier: Event,
        stays: bool,
        given: EventFormGiven,
    ) -> EventFormFilled = Ok(event_form_filled(&form, &earlier, stays, &given));
    /// Before a save: what the form is refused for or has to ask, or the form as the answers
    /// left it.
    #[cfg(feature = "zones")]
    event_form_checked(form: EventForm, given: EventFormGiven, said: Said) -> Step<EventForm> =
        Ok(event_form_checked(&form, &given, &said));
    /// The form once a meeting was made or removed beside it, and `saved` came back.
    #[cfg(feature = "zones")]
    event_form_linked(
        form: EventForm,
        saved: Event,
        of_series: bool,
        given: EventFormGiven,
    ) -> EventFormLinked = Ok(event_form_linked(&form, &saved, of_series, &given));
    /// Whether something was changed since the editor was `opened`, and that saving it sends
    /// your invitations.
    #[cfg(feature = "zones")]
    event_form_changed(
        form: EventForm,
        opened: EventForm,
        given: EventFormGiven,
    ) -> FormChanged = Ok(event_form_changed(&form, &opened, &given));
    /// The form of a task that is opened, or of a new one.
    task_form(on: TaskFormOn) -> TaskForm = Ok(task_form(on));
    /// The form after a change that takes other fields along.
    task_form_with(form: TaskForm, change: TaskFormChange) -> TaskForm = Ok(form.with(change));
    /// The form filled from an earlier task. It `stays` in its list where you put it there.
    task_form_filled(
        form: TaskForm,
        earlier: Task,
        stays: bool,
        lists: Vec<NamedHome>,
    ) -> TaskFormFilled = Ok(form.filled(earlier, stays, &lists));
    /// What an editor shows of the form.
    task_form_shown(form: TaskForm, given: TaskFormGiven) -> TaskFormShown =
        Ok(form.shown(given));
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
    /// The online meeting in an event, `null` when there is none.
    detect_conference(sources: ConferenceSourcesInput) -> Option<ConferenceLink> =
        Ok(sources.detect());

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
    /// The one day of a task that matters today.
    task_day_words(task: DatedTask, today: NaiveDate) -> Message = Ok(task_day_words(&task, today));
    /// The translation keys of every task word.
    task_i18n_keys() -> TaskI18nKeys = Ok(task_i18n_keys());
    /// How many subtasks of each task are done.
    subtask_progress(input: SubtaskProgressInput) -> BTreeMap<String, SubtaskProgress> =
        Ok(subtask_progress(&input.tasks));
    /// The reminders of a form, as they are shown.
    #[cfg(feature = "zones")]
    reminders_shown(
        reminders: Vec<PlacedReminder>,
        of: RemindersOf,
        device: Option<String>,
    ) -> RemindersShown = Ok(reminders_shown(&reminders, &of, device.as_deref()));
    /// The reminders of a form after a change.
    #[cfg(feature = "zones")]
    reminders_with(
        reminders: Vec<PlacedReminder>,
        of: RemindersOf,
        change: RemindersChange,
        at: ReminderNow,
    ) -> Vec<PlacedReminder> = Ok(reminders_with(reminders, &of, change, &at));
    /// Those of a calendar's own reminders that go into a new event of it.
    #[cfg(feature = "zones")]
    defaults_attached(defaults: Vec<PlacedReminder>, all_day: bool) -> Vec<PlacedReminder> =
        Ok(defaults_attached(&defaults, all_day));
    /// What the notification a tap was on carried; `null` for one that is not Aperio's.
    #[cfg(feature = "zones")]
    tap_of(carried: Carried) -> Option<Tap> = Ok(Tap::read(carried));
    /// What the address asks for that opened the app; `null` where it is no tap.
    #[cfg(feature = "zones")]
    tap_of_address(address: String) -> Option<Tap> = Ok(Tap::of_address(&address));
    /// The settings where nothing is set: what a frontend shows until the host told it more.
    unset_settings() -> Settings = Ok(Settings::default());
    /// The settings after a change, to be shown at once; the host stores it.
    settings_with(settings: Settings, change: SettingChange) -> Settings =
        Ok(settings.with(&change));
    /// What the settings offer where they offer a choice.
    setting_choices(settings: Settings) -> SettingChoices = Ok(setting_choices(&settings));

    /// The text of a description's signature block, `null` without one.
    signature_in(input: SignatureTextInput) -> Option<String> =
        Ok(signature_in(&input.description));
    /// The description with the text as its signature block.
    apply_signature(input: ApplySignatureInput) -> String =
        Ok(apply_signature(&input.description, &input.body));

    /// The rule of a series from its new start on.
    #[cfg(feature = "zones")]
    moved_rule(asked: GivenRuleMove) -> SeriesShift =
        Ok(match series_tail::moved_rule(&asked.read()) {
            Ok(rrule) => SeriesShift::Shifted { rrule },
            Err(reason) => SeriesShift::Refused { reason },
        });
    /// The day an instant falls on, on the clock of a series.
    #[cfg(feature = "zones")]
    series_day(at: DateTime<Utc>, clock: GivenClock) -> NaiveDate = Ok(clock.read().day(at));
    /// A stored rule with its end settled on the calendar it is read from.
    #[cfg(feature = "zones")]
    carried_end(
        rrule: String,
        start: DateTime<Utc>,
        clock: GivenClock,
        ends_by_date: bool,
    ) -> String = Ok(carried_end(&rrule, start, &clock.read(), ends_by_date));
    /// The times a whole series, which was `all_day` or not, gets from an edit of one
    /// occurrence. `fields` is the zone the fields stand in, `null` for this device's.
    #[cfg(feature = "zones")]
    times_from_occurrence(
        series: EventTimes,
        all_day: bool,
        occurrence: EventTimes,
        edited: EventTimes,
        clock: GivenClock,
        fields: Option<String>,
    ) -> EventTimes = {
        let clock = clock.read();
        let fields = fields.map_or(clock.device, |zone| device_zone(Some(&zone)));
        Ok(times_from_occurrence(series, all_day, occurrence, edited, &clock, fields))
    };
    /// How a series repeats, in words; empty where it does not.
    repeat_words(question: RecurrenceSummaryQuestion) -> Message = Ok(repeat_words(&question));
    /// Which days a rule repeats on, starting on the day `start` of its own clock; `null`
    /// where it has no words for them.
    repeat_days(rrule: String, start: String) -> Option<Message> = Ok(repeat_days(&rrule, &start));
    /// The form of a contact that is opened, or of a new one.
    contact_form(on: ContactFormOn) -> ContactForm = Ok(contact_form(on));
    /// The form after a change that takes other fields along.
    contact_form_with(form: ContactForm, change: ContactFormChange) -> ContactForm =
        Ok(form.with(change));
    /// Why a picture of `bytes` is not taken for a contact; `null` where it is.
    contact_photo_refused(content_type: String, bytes: u64) -> Option<Message> =
        Ok(photo_refused(&content_type, bytes));
    /// The kind a contact's label names, in whatever way its provider writes that.
    known_contact_label(label: String) -> Option<ContactLabel> = Ok(ContactLabel::known(&label));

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

    /// The list a time zone is chosen from, for what was typed.
    #[cfg(feature = "zones")]
    zone_picker(asked: ZonesAsked, query: String, region_names: Vec<RegionName>) -> ZonePicker =
        zone_picker(&asked, &query, region_names).map_err(|e| e.to_string());

    /// What an error a host handed over says: its code and its facts.
    read_shell_error(handed: HandedError) -> ShellError = Ok(read_shell_error(&handed));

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
        assert_eq!(
            call_rule("normal_priority", "[null]").unwrap(),
            r#""medium""#
        );
        assert_eq!(
            call_rule("is_mail_address", r#"["kim@example.org"]"#).unwrap(),
            "true"
        );
        assert!(call_rule("unset_settings", "null")
            .unwrap()
            .contains("weekStartsOn"));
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
