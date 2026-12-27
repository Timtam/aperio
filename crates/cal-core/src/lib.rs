//! cal-core — Shared types and traits for all Aperio adapters.
//!
//! This crate has no dependency on any concrete adapter. All adapters
//! depend on `cal-core`, never the other way around.

pub mod account_gate;
pub mod adapter;
pub mod attendee;
pub mod booked_meeting;
pub mod calendar_week;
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
pub mod contact_limits;
pub mod day_marker;
pub mod day_parts;
pub mod day_start;
pub mod error;
pub mod event_anchor;
// Which end a waiting cut gives a series is read on that series' clock.
#[cfg(feature = "zones")]
pub mod event_change;
pub mod event_diff;
pub mod event_group;
pub mod event_group_fold;
pub mod event_local_reminders;
// The zone part of an event's form (stage 2, H7). It reads no tzdata: a save
// judges the instants the shell's fields name, so it is in every build.
pub mod event_zone_form;
pub mod extras;
pub mod file_import;
pub mod group_carry;
// The zones a copy takes when a change is carried to it (event zone stage 3,
// 3.6): asked through the event zone form's door.
pub mod group_copy_zones;
pub mod group_suggestion;
// Carrying a series' zone change to its copies (stage 13): moves series on
// tzdata's clocks, so behind `zones` with cal-zone.
#[cfg(feature = "zones")]
pub mod group_zone_carry;
pub mod invitation;
pub mod live_activity;
pub mod meeting_events;
pub mod meeting_link_grouping;
// What becomes of a change that waits for its provider (stage 4 of the pending
// changes).
pub mod operation;
pub mod os_access;
// How far apart the calls of an account begin (stage 4-4 of the pending changes).
pub mod pace;
pub mod recurrence;
pub mod recurrence_summary;
pub mod reminder;
// How an `RRULE` is read, once for the modules that ask. Only the words a
// rule uses (`Weekday`, `Freq`) are public; the reading itself is in-crate.
pub mod rrule_parts;
pub mod signatures;
pub mod spawn;
pub mod suggestion_decline;
pub mod task_assignment;
// The grouping itself is behind the same feature (it orders titles, section
// names and list names, and an adapter never builds a task view); the wire
// types are not, so `cargo xtask ts-types` can generate them.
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
pub mod provider_wait;
pub mod read_refusal;
pub mod series_clock;
// Changing the clock a series repeats on (stage 9): reads tzdata, so behind
// `zones` with cal-zone.
#[cfg(feature = "zones")]
pub mod series_clock_change;
#[cfg(feature = "zones")]
pub mod series_cut;
pub mod series_end;
pub mod series_shift;
pub mod shell_error;
pub mod step_write;
pub mod tail_exceptions;
pub mod task_occurrences;
pub mod task_priority;
pub mod task_settings;
pub mod task_status;
pub mod types;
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
    calendar_week, calendar_weeks, calendar_weeks_json, first_day_of_week, CalendarWeek,
    CalendarWeeksInput, DayCalendarWeek,
};
#[cfg(feature = "collation")]
pub use collation::{compare_names, compare_titles, CollationLanguage};
pub use color::{ColorLabel, ColorLabelId, ColorSource, ContainerColor};
pub use day_marker::{DayLog, DayMarker};
pub use day_parts::{day_parts, day_parts_json, parse_day_key, DayParts, DayPartsError};
pub use day_start::{
    day_start_json, CarryOverDefault, DayStartIdentity, DayStartListSettings, DayStartMoved,
    DayStartPlan, DayStartQuestion, DayStartReminderGroups, DayStartReminderSettings, DayStartTask,
};
pub use error::{
    is_auth_shaped, Carried, Error, Result, ASSIGNEES_STEP, MEMBERS_STEP, PARENT_STEP,
    PARTLY_SAVED_PARTS, PHOTO_STEP, SECTION_STEP, STATUS_STEP,
};
pub use event_anchor::{
    all_day_slot_day, occurrence_of, override_id, plan_repairs, plan_repairs_with,
    series_master_id, slot_spelled, split_override_id, Anchored, Repair, OVERRIDE_ID_MARKER,
};
pub use event_group::{normalized_title, EventGroup, EventGroupMember};
pub use event_group_fold::{
    collapse_event_groups, collapse_event_groups_json, CollapsedRow, FoldableEvent,
};
pub use event_local_reminders::EventLocalReminders;
pub use event_zone_form::{
    choose_event_zone, device_default_zone, event_zone_form, event_zone_form_json, event_zone_view,
    event_zones_to_save, keep_rule_zone, open_event_zones, switch_event_zones, DeviceDefault,
    EdgeClock, EdgeMove, EdgeMoves, EdgePick, EdgePlacement, EdgeState, EdgeView, EditScope,
    EventZoneAnswer, EventZoneCalendar, EventZoneDevice, EventZoneEditor, EventZoneForm,
    EventZoneInstants, EventZoneNow, EventZoneOpened, EventZoneQuestion, EventZoneSituation,
    EventZoneState, EventZoneView, KeepMode, OpenedRule, PickedZone, RepeatClock, SavedZones,
    ZoneAsk, ZoneChanges, ZoneChosen, ZoneClockChange, ZoneEdge, ZoneFormKind, ZoneSaveRefusal,
    ZoneSwitched, ZoneWait,
};
pub use extras::{
    apply_task_extras, decode_payload, encode_payload, extras_for_task, keep_moved,
    recurrence_needs_extras, AperioExtras,
};
pub use file_import::{FileImport, ImportedEvent, InvitationReply, SkippedKind, SkippedPart};
pub use group_carry::{
    carry_onto, carry_onto_json, future_carry_fields, future_carry_fields_json,
    occurrence_carry_fields, occurrence_carry_fields_json, plan_carry, plan_carry_json,
    CarriedZone, CarryField, CarryPlan, CarryTarget, CarryableFields, ZoneCarryRefusal,
};
pub use group_copy_zones::{zones_onto_copy, CopyOccurrence, CopyZones};
pub use group_suggestion::{
    find_group_suggestions, find_group_suggestions_json, is_meeting_calendar, suggest_group_mate,
    suggest_group_mate_json, GroupSuggestion, SuggestibleEvent, MEETINGS_CALENDAR_SUFFIX,
};
#[cfg(feature = "zones")]
pub use group_zone_carry::{
    zone_carry, zone_carry_json, CopyFacts, SeriesFacts, ZoneCarry, ZoneCarryQuestion,
};
pub use invitation::{reply_only_change, reply_only_verdict, ReplyOnlyVerdict};
pub use meeting_events::{
    join_url_of, meeting_join_url, without_duplicate_meetings, without_duplicate_meetings_json,
    MeetingFilterEvent,
};
pub use meeting_link_grouping::{
    find_meeting_link_pairs, find_meeting_link_pairs_json, normalize_join_url, LinkableEvent,
    MeetingLinkPair,
};
pub use provider_wait::{retry_after, NamedWait};
pub use read_refusal::ReadRefusal;
pub use recurrence::{
    rrule_to_task_recurrence, rrule_until_instant, rule_beyond, task_recurrence_to_rrule,
};
pub use recurrence_summary::{
    describe_recurrence, recurrence_summary_json, DaySet, Phrase, RecurrenceSummary,
    RecurrenceSummaryQuestion, RepeatUnit, UndescribedReason, SUMMARY_KEYS,
};
pub use reminder::{Reminder, ReminderKind, SoundConfig, SoundSource};
pub use rrule_parts::{at_most_once_a_day, rule_until_text, with_until};
pub use series_clock::{
    canonical_zone, expansion_clock, listed_zones, named_clock, one_clock, read_edge_zones,
    read_zone, series_clock_zone, tzdata_spelling, written_zone, ExpansionClock, NameKind,
    TZDATA_VERSION,
};
#[cfg(feature = "zones")]
pub use series_clock_change::{
    moved_slots, moved_slots_json, rule_names_day, series_clock_change, series_clock_change_json,
    ClockChangeAnswer, ClockChangeQuestion, ClockChangeRefusal, RuleFit, SeriesClockChange,
    SlotMove, SlotMoveQuestion,
};
pub use series_end::{
    cut_before, last_day_through, read_series_end, utc_until, written_end_day, EndReading,
    SeriesEnd,
};
pub use series_shift::{
    series_shift_json, shift_series, SeriesShift, SeriesShiftQuestion, ShiftRefusal,
};
pub use shell_error::{
    after_landed_json, read_shell_error, shell_error_json, AfterLandedQuestion, HandedError,
    ShellError,
};
pub use signatures::{
    apply_signature, apply_signature_json, signature_in, signature_in_json, strip_signature,
    strip_signature_json, ApplySignatureInput, SignatureTextInput, SIGNATURE_MARKER,
};
pub use spawn::{
    advance, follows_completion, moved_on, next_recurrence_instance, stands_already, RuleDays,
};
pub use step_write::{
    all_day_deletion_day, busy_used_up, deletions_from_today, left_for_later, may_send,
    out_of_time_reason, take_back_wait, DeletionsFromToday, SettleBudget, INVITATION, INVITED,
    NO_CONNECTION, OCCURRENCES_STEP, OUT_OF_TIME, PROVIDER_BUSY, SERIES_WITH_DELETIONS,
};
pub use suggestion_decline::SuggestionDecline;
pub use tail_exceptions::{
    tail_exceptions, tail_exceptions_json, TailCarry, TailExceptions, TailExceptionsQuestion,
    TailSlot,
};
pub use task_assignment::{
    clamp_assignees, clamp_assignees_json, is_mine_or_unassigned, self_assign_on_status_change,
    task_assignment_mode, task_assignment_mode_json, AssignmentCapabilities, AssignmentModeInput,
    ClampAssigneesInput, SelfAssignOutcome,
};
pub use task_cascade::{
    auto_date_on_start, derive_status_from_children, next_status, plan_ancestor_recompute,
    plan_status_cascade, CascadeOptions, CascadeTask, StatusWrite,
};
pub use task_day::{
    backlog_weeks, backlog_weeks_json, end_time_on_day, is_deadline_chip, split_deadlines_by_week,
    split_deadlines_by_week_json, time_on_day, BacklogWeeks, BacklogWeeksInput, DayInput, DayTask,
    DayTaskRow, DeadlineSplit, DeadlineSplitInput,
};
#[cfg(feature = "collation")]
pub use task_day::{tasks_on_days, tasks_on_days_json};
#[cfg(feature = "collation")]
pub use task_grouping::{group_tasks, group_tasks_json};
pub use task_grouping::{
    is_task_deferred, GroupHead, GroupKind, GroupableTask, GroupingInput, GroupingRow, TaskGroupBy,
};
pub use task_occurrences::{
    expand_task_occurrences, expand_task_occurrences_json, next_task_occurrence,
    next_task_occurrence_json, occurrence_move_target, occurrence_move_target_json, MoveTarget,
    MoveTargetInput, NextOccurrenceInput, OccurrenceInput, OccurrenceRow, OccurrenceTask,
    DEFAULT_MAX_PER_TASK,
};
pub use task_priority::{normal_priority, priority_rank, PriorityScale};
pub use task_settings::{
    day_start_trigger, task_settings_json, CheckoffMode, DayViewMode, DayWindowEdge,
    DayWindowEdited, DayWindowMinutes, DayWindowWrite, TaskListEffective, TaskListGlobals,
    TaskListOverride, TaskListOverrideEntry, TaskSettingsQuestion, TaskSettingsRead,
    TaskSettingsStored,
};
pub use task_status::{
    effort_i18n_key, priority_i18n_key, status_i18n_key, subtask_progress, subtask_progress_json,
    task_i18n_keys, task_i18n_keys_json, EffortKeys, PriorityKeys, PriorityKeysByScale,
    ProgressTask, StatusKeys, SubtaskProgress, SubtaskProgressInput, TaskI18nKeys,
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
    instant_of, series_end_instant, series_end_on_clock, until_on, until_through, wall_clock,
    wall_clock_json, wall_of, WallClockAnswer, WallClockQuestion, WallReading,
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
    listed_zone_labels, zone_choice, zone_choice_json, zone_labels_json, zone_search,
    zone_search_json, GroupClock, GroupPick, HeadEntry, HeadKind, ListedOffset, ListedZone,
    ListingKind, MatchField, OffsetSign, PickSource, RegionName, ZoneAlias, ZoneChoice,
    ZoneChoiceAnswer, ZoneChoiceQuestion, ZoneGroup, ZoneGroups, ZoneGroupsQuestion, ZoneHit,
    ZoneOffset, ZoneOffsets, ZoneOffsetsQuestion, ZoneRef, ZoneRefusal, ZoneRegion,
    ZoneSearchAnswer, ZoneSearchError, ZoneSearchQuestion, GROUP_HORIZON_DAYS, NAMED_CITIES,
    STANDARD_YEAR_DAYS,
};
#[cfg(feature = "zones")]
pub use zone_list::{zone_groups, zone_groups_json, zone_offsets, zone_offsets_json};
