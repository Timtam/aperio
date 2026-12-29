//! cal-core — Shared types and traits for all Aperio adapters.
//!
//! This crate has no dependency on any concrete adapter. All adapters
//! depend on `cal-core`, never the other way around.

/// The version of the core. The devices that sync, and the plugins, compare this one:
/// what they read and write is the core's. A frontend has a version of its own, which
/// only its people see.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod account_gate;
pub mod adapter;
pub mod attendee;
pub mod attendee_notice;
pub mod backlog;
pub mod booked_meeting;
pub mod calendar_week;
// What the days of a view show. It lays series out, so it needs tzdata too.
#[cfg(feature = "zones")]
pub mod calendar_window;
mod calendar_zones;
pub mod change;
// Behind the `collation` feature: it carries about a megabyte of baked ICU
// data, and the twelve adapter repositories that compile this crate never
// sort a list a person reads. Only the two frontend bindings switch it on.
#[cfg(feature = "collation")]
pub mod collation;
pub mod color;
pub mod conferencing;
pub mod contact_diff;
pub mod contact_label;
pub mod contact_limits;
pub mod container;
#[cfg(feature = "zones")]
mod day_drag;
pub mod day_grid;
pub mod day_marker;
pub mod day_parts;
pub mod day_start;
pub mod earlier;
pub mod error;
pub mod event_anchor;
// Which end a waiting cut gives a series is read on that series' clock.
#[cfg(feature = "zones")]
pub mod event_change;
#[cfg(feature = "zones")]
pub mod event_days;
pub mod event_diff;
#[cfg(feature = "zones")]
pub mod event_drop;
#[cfg(feature = "zones")]
pub mod event_edit;
pub mod event_group;
pub mod event_group_fold;
pub mod event_local_reminders;
pub mod event_removal;
// The zone part of an event's form (stage 2, H7). It reads no tzdata: a save
// judges the instants the shell's fields name, so it is in every build.
pub mod event_zone_form;
// Which occurrences a series has: walks its rule on tzdata's clocks.
#[cfg(feature = "zones")]
pub mod expansion;
pub mod extras;
/// What to say of a failure.
pub mod failure_words;
pub mod file_import;
#[cfg(feature = "zones")]
pub mod given_series;
pub mod group_carry;
// The zones a copy takes when a change is carried to it (event zone stage 3,
// 3.6): asked through the event zone form's door.
pub mod group_copy_zones;
#[cfg(feature = "zones")]
pub mod group_suggestion;
// Carrying a series' zone change to its copies (stage 13): moves series on
// tzdata's clocks, so behind `zones` with cal-zone.
#[cfg(feature = "zones")]
pub mod group_zone_carry;
#[cfg(feature = "zones")]
pub mod grouping;
pub mod home;
pub mod invitation;
pub mod live_activity;
pub mod meeting_events;
pub mod meeting_link_grouping;
#[cfg(feature = "zones")]
pub mod new_event;
// What becomes of a change that waits for its provider (stage 4 of the pending
// changes).
#[cfg(feature = "zones")]
pub mod occurrence_pairs;
pub mod operation;
pub mod os_access;
// How far apart the calls of an account begin (stage 4-4 of the pending changes).
pub mod pace;
pub mod recurrence;
pub mod recurrence_summary;
pub mod reminder;
#[cfg(feature = "zones")]
pub mod reminder_tap;
pub mod reminder_words;
// How an `RRULE` is read, once for the modules that ask. Only the words a
// rule uses (`Weekday`, `Freq`) are public; the reading itself is in-crate.
pub mod row_offers;
pub mod rrule_parts;
#[cfg(feature = "zones")]
pub mod rule_before;
/// The rules a frontend asks by name, through one function.
pub mod rule_call;
#[cfg(feature = "zones")]
pub mod save_question;
pub mod signatures;
#[cfg(feature = "collation")]
pub mod sources;
pub mod spawn;
pub mod suggestion_decline;
pub mod task_assignment;
// The grouping itself is behind the same feature (it orders titles, section
// names and list names, and an adapter never builds a task view); the wire
// types are not.
pub mod task_cascade;
pub mod task_day;
pub mod task_diff;
pub mod task_grouping;
// Anti-silence: `cargo test -p cal-core` without the feature compiles the
// grouping out and would report green having run none of its pinned cases.
// Say so instead. (The workspace run has the feature through cal-core-wasm
// and cal-ffi; CI runs that.)
#[cfg(all(test, not(feature = "collation")))]
mod task_grouping_gate {
    #[test]
    fn the_grouping_contract_needs_the_collation_feature() {
        panic!(concat!(
            "cal_core::task_grouping, cal_core::task_day and their fixture contracts ",
            "are behind the `collation` feature and were not compiled: run ",
            "`cargo test -p cal-core --features collation,zones` (or the workspace run, ",
            "which enables it through cal-core-wasm and cal-ffi)"
        ));
    }
}
/// What a frontend says, as keys of the locale files.
pub mod message;
/// What to say of something moved.
pub mod moved_words;
/// What became of something you did.
pub mod outcome;
pub mod provider_wait;
pub mod question;
pub mod read_refusal;
pub mod series_clock;
// Changing the clock a series repeats on (stage 9): reads tzdata, so behind
// `zones` with cal-zone.
#[cfg(feature = "zones")]
pub mod series_clock_change;
#[cfg(feature = "zones")]
pub mod series_cut;
pub mod series_end;
#[cfg(all(test, feature = "zones"))]
mod series_fixture;
pub mod series_shift;
#[cfg(feature = "zones")]
pub mod series_split;
#[cfg(feature = "zones")]
pub mod series_tail;
#[cfg(feature = "zones")]
pub mod series_times;
/// What you set, as one record.
pub mod settings;
pub mod shell_error;
pub mod step_write;
/// What to say of a failure of the sync.
pub mod sync_failure;
pub mod tail_exceptions;
/// Changing one task without its editor.
pub mod task_change;
pub mod task_occurrences;
pub mod task_priority;
/// What is asked before a task is deleted, or loses its times.
pub mod task_questions;
pub mod task_status;
pub mod task_words;
#[cfg(all(feature = "collation", feature = "zones"))]
pub mod tasks_in_view;
pub mod types;
// What a widget shows: it lays out series and orders titles.
#[cfg(all(feature = "collation", feature = "zones"))]
pub mod upcoming;
pub mod view_days;
pub mod visibility;
pub mod windows_zone;
// Dates and times on a series' clock (stage 8): reads tzdata, so behind
// `zones` with cal-zone.
#[cfg(feature = "zones")]
pub mod wall_clock;
pub mod write_error;
pub mod write_leftover;
pub mod write_refusal;
// Which tzdata zone runs a clock a provider defines by its rules; it reads
// offsets, so it is behind the `zones` feature with cal-zone.
#[cfg(feature = "zones")]
pub mod written_anew;
#[cfg(feature = "zones")]
pub mod zone_clock;
// The names and the search are in every build; the offsets are behind the
// `zones` feature, which pulls in cal-zone (jiff and the bundled tzdata).
pub mod zone_list;
// Anti-silence, as for `collation` above: without the feature the offsets and
// their tests are compiled out, and a green run would have run none.
#[cfg(all(test, not(feature = "zones")))]
mod zone_offsets_gate {
    #[test]
    fn the_zone_offsets_contract_needs_the_zones_feature() {
        panic!(concat!(
            "cal_core::zone_list::zone_offsets and its fixture rows are behind the `zones` ",
            "feature and were not compiled: run ",
            "`cargo test -p cal-core --features collation,zones` (or the workspace run, ",
            "which enables it through cal-ffi and the desktop)"
        ));
    }
}

pub use adapter::{CalendarFeature, ChangeSet, ContactsFeature, ItemRef, MovedEvent, TasksFeature};
pub use calendar_week::{
    calendar_week, calendar_weeks, first_day_of_week, CalendarWeek, CalendarWeeksInput,
    DayCalendarWeek,
};
#[cfg(feature = "zones")]
pub use calendar_window::{
    CalendarWindow, DayRow, EventsInView, ShownEvent, ShownTask, TaskRow, WindowDay,
};
#[cfg(feature = "collation")]
pub use collation::{compare_names, compare_titles, CollationLanguage};
pub use color::{
    shown_color, ColorLabel, ColorLabelId, ColorSource, ColorSources, ContainerColor, ShownColor,
};
pub use day_marker::{day_note, moved as moved_day_marker, DayLog, DayMarker, DayNote};
pub use day_parts::{day_parts, parse_day_key, DayParts, DayPartsError};
pub use day_start::{
    CarryOverDefault, DayStartIdentity, DayStartListSettings, DayStartMoved, DayStartPlan,
    DayStartReminderGroups, DayStartReminderSettings, DayStartTask,
};
pub use error::{
    is_auth_shaped, Carried, Error, Result, ASSIGNEES_STEP, MEMBERS_STEP, PARENT_STEP,
    PARTLY_SAVED_PARTS, PHOTO_STEP, SECTION_COLOUR_STEP, SECTION_STEP, STATUS_STEP,
};
pub use event_anchor::{
    all_day_slot_day, occurrence_of, override_id, plan_repairs, plan_repairs_with,
    series_master_id, slot_spelled, split_override_id, Anchored, Repair, OVERRIDE_ID_MARKER,
};
pub use event_group::{normalized_title, EventGroup, EventGroupMember};
pub use event_group_fold::{collapse_event_groups, CollapsedRow, FoldableEvent};
pub use event_local_reminders::EventLocalReminders;
pub use event_zone_form::{
    choose_event_zone, device_default_zone, event_zone_form, event_zone_view, event_zones_to_save,
    keep_rule_zone, open_event_zones, switch_event_zones, DeviceDefault, EdgeClock, EdgeMove,
    EdgeMoves, EdgePick, EdgePlacement, EdgeState, EdgeView, EditScope, EventZoneAnswer,
    EventZoneCalendar, EventZoneDevice, EventZoneEditor, EventZoneForm, EventZoneInstants,
    EventZoneNow, EventZoneOpened, EventZoneQuestion, EventZoneSituation, EventZoneState,
    EventZoneView, KeepMode, OpenedRule, PickedZone, RepeatClock, SavedZones, ZoneAsk, ZoneChanges,
    ZoneChosen, ZoneClockChange, ZoneEdge, ZoneFormKind, ZoneSaveRefusal, ZoneSwitched, ZoneWait,
};
#[cfg(feature = "zones")]
pub use expansion::{
    device_zone, expand, last_occurrence_day, nth_occurrence, occurrence_count, occurrence_named,
    occurrences_between, Row, Series, Shown, ShownOccurrence, MOST_OCCURRENCES,
};
pub use extras::{
    apply_task_extras, decode_payload, encode_payload, extras_for_task, keep_moved,
    recurrence_needs_extras, AperioExtras,
};
pub use file_import::{FileImport, ImportedEvent, InvitationReply, SkippedKind, SkippedPart};
pub use group_carry::{
    carry_onto, future_carry_fields, occurrence_carry_fields, plan_carry, CarriedZone, CarryField,
    CarryPlan, CarryTarget, CarryableFields, ZoneCarryRefusal,
};
pub use group_copy_zones::{zones_onto_copy, CopyOccurrence, CopyZones};
#[cfg(feature = "zones")]
pub use group_zone_carry::{zone_carry, CopyFacts, SeriesFacts, ZoneCarry, ZoneCarryQuestion};
pub use invitation::{reply_only_change, reply_only_verdict, ReplyOnlyVerdict};
pub use meeting_events::{is_meeting_calendar, join_url_of, MEETINGS_CALENDAR_SUFFIX};
pub use meeting_link_grouping::{
    find_meeting_link_pairs, normalize_join_url, LinkableEvent, MeetingLinkPair,
};
pub use provider_wait::{retry_after, NamedWait};
pub use read_refusal::ReadRefusal;
pub use recurrence::{
    rrule_to_task_recurrence, rrule_until_instant, rule_beyond, task_recurrence_to_rrule,
};
pub use recurrence_summary::{
    repeat_days, repeat_words, task_repeat_words, RecurrenceSummaryQuestion,
};
pub use reminder::{Reminder, ReminderKind, SoundConfig, SoundSource};
pub use reminder_words::ItemKind;
pub use rrule_parts::{at_most_once_a_day, rule_until_text, with_until};
pub use rule_call::{call_rule, RuleCallError};
pub use series_clock::{
    canonical_zone, expansion_clock, listed_zones, named_clock, one_clock, read_edge_zones,
    read_zone, same_slot, series_clock_zone, tzdata_spelling, written_zone, ExpansionClock,
    NameKind, TZDATA_VERSION,
};
#[cfg(feature = "zones")]
pub use series_clock_change::{
    moved_slots, rule_names_day, series_clock_change, ClockChangeAnswer, ClockChangeQuestion,
    ClockChangeRefusal, RuleFit, SeriesClockChange, SlotMove, SlotMoveQuestion,
};
pub use series_end::{
    cut_before, last_day_through, read_series_end, utc_until, written_end_day, EndReading,
    SeriesEnd,
};
pub use series_shift::{shift_series, SeriesShift, ShiftRefusal};
pub use shell_error::{read_shell_error, AfterLandedQuestion, HandedError, ShellError};
pub use signatures::{
    apply_signature, signature_in, strip_signature, ApplySignatureInput, SignatureTextInput,
    SIGNATURE_MARKER,
};
pub use spawn::{
    advance, follows_completion, moved_on, next_recurrence_instance, stands_already, RuleDays,
};
pub use step_write::{
    all_day_deletion_day, busy_used_up, deletions_from_today, left_for_later, may_send,
    out_of_time_reason, take_back_wait, DeletionsFromToday, NotKept, SettleBudget, INVITATION,
    INVITED, NO_CONNECTION, OCCURRENCES_STEP, OUT_OF_TIME, PROVIDER_BUSY, SERIES_WITH_DELETIONS,
};
pub use suggestion_decline::SuggestionDecline;
pub use task_assignment::{
    clamp_assignees, is_mine_or_unassigned, self_assign_on_status_change, task_assignment_mode,
    AssignmentCapabilities, AssignmentModeInput, ClampAssigneesInput, SelfAssignOutcome,
};
pub use task_cascade::{
    auto_date_on_start, derive_status_from_children, next_status, plan_ancestor_recompute,
    plan_status_cascade, CascadeOptions, CascadeTask, StatusWrite,
};
#[cfg(feature = "collation")]
pub use task_grouping::group_tasks;
pub use task_grouping::{
    is_task_deferred, GroupHead, GroupKind, GroupableTask, GroupingInput, GroupingRow, TaskGroupBy,
};
pub use task_occurrences::{
    expand_task_occurrences, next_task_occurrence, occurrence_move_target, MoveTarget,
    MoveTargetInput, NextOccurrenceInput, OccurrenceRow, OccurrenceTask, DEFAULT_MAX_PER_TASK,
};
pub use task_priority::{normal_priority, priority_rank, PriorityScale};
pub use task_status::{
    effort_i18n_key, priority_i18n_key, status_i18n_key, subtask_progress, task_i18n_keys,
    EffortKeys, PriorityKeys, PriorityKeysByScale, ProgressTask, StatusKeys, SubtaskProgress,
    SubtaskProgressInput, TaskI18nKeys,
};
pub use types::{
    has_no_year, AttendeeResponse, AttendeeStatus, Calendar, Contact, ContactAddress, ContactList,
    ContactPhoto, ContactValue, DateRange, Event, EventRecurrence, FreeBusy, FreeBusySlot,
    GroupMember, InvitationImport, LeftOut, MemberRight, MonthDay, MovedDay, MovedFrom, NewContact,
    NewEvent, NewTask, OriginalDeletion, OriginalLeft, RecurrenceAnchor, RecurrenceEnd,
    RecurrenceFrequency, RecurrencePlacement, Section, Task, TaskAssignment, TaskEffort, TaskList,
    TaskListShare, TaskPart, TaskPriority, TaskRecurrence, TaskStatus, TaskUser, Weekday,
    YEAR_UNSAID,
};
#[cfg(feature = "zones")]
pub use wall_clock::{
    instant_of, series_end_instant, series_end_on_clock, until_through, wall_clock, wall_of,
    WallClockAnswer, WallClockQuestion, WallReading,
};
pub use write_error::{Busy, BusyReach, ErrorClass, Landed, WriteError};
pub use write_leftover::WriteLeftover;
pub use write_refusal::{BusyDetail, SeriesLoss, SeriesRewrite, WriteRefusal};
#[cfg(feature = "zones")]
pub use zone_clock::{
    clock_window, first_clock_difference, zone_of, zone_with_clock, Clock, ClockDifference,
    ClockMatch, TzClock, CLOCK_WINDOW_MONTHS,
};
// The zones themselves, for every crate that reads one: one door, so adapters
// ask only for the core. cal_zone::ZonedOffset (the chrono offset of a Zone)
// is not re-exported under its name: `ZoneOffset` here is the zone list's.
#[cfg(feature = "zones")]
pub use cal_zone::{
    tzdata_version, OffsetChange, OffsetInfo, Reading, UnknownZone, WallPolicy, Zone, COVERED_YEARS,
};
pub use calendar_zones::CalendarZones;
pub use zone_list::{
    listed_zone_labels, zone_choice, zone_search, GroupClock, GroupPick, HeadEntry, HeadKind,
    ListedOffset, ListedZone, ListingKind, MatchField, OffsetSign, PickSource, RegionName,
    ZoneAlias, ZoneChoice, ZoneChoiceAnswer, ZoneChoiceQuestion, ZoneGroup, ZoneGroups,
    ZoneGroupsQuestion, ZoneHit, ZoneOffset, ZoneOffsets, ZoneOffsetsQuestion, ZoneRef,
    ZoneRefusal, ZoneRegion, ZoneSearchAnswer, ZoneSearchError, ZoneSearchQuestion,
    GROUP_HORIZON_DAYS, NAMED_CITIES, STANDARD_YEAR_DAYS,
};
#[cfg(feature = "zones")]
pub use zone_list::{zone_groups, zone_offsets};
