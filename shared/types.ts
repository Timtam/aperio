// The task domain, shared by the desktop frontend and the mobile app.
//
// These types are NOT written by hand any more. `shared/generated/` is produced
// from the Rust definitions by ts-rs (`cargo xtask ts-types`), so a field that
// changes in `cal-core` / `plugin-core` / `host-core` changes here in the same
// commit or CI fails. This file is only the door: it decides which of the
// generated declarations are part of `@aperio/shared`'s public surface.
//
// The generated shapes describe what the backend SERIALISES — Tauri commands on
// the desktop, the cal-ffi `Host` on mobile. Both go through serde, so
// both produce the same JSON, and a field with `#[serde(default)]` is therefore
// always PRESENT here even though Rust would accept its absence.
//
// One path does not go through serde at all: a stored user pref that the
// frontend `JSON.parse`s itself. There a value written before a field existed
// really has no key, and the Rust declaration says so with `#[ts(optional)]` —
// `DefaultReminder.attach` is the only one today.

// Colors
export type { ContainerColor } from './generated/ContainerColor';
export type { ColorSource } from './generated/ColorSource';
export type { ColorLabel } from './generated/ColorLabel';
export type { ColorLabelId } from './generated/ColorLabelId';

// Adapter capabilities, declared in each plugin's manifest
export type { RecurrenceCapabilities } from './generated/RecurrenceCapabilities';
export type { ReminderCapabilities } from './generated/ReminderCapabilities';
export type { RecurrenceFreq } from './generated/RecurrenceFreq';
export type { TaskCapabilities } from './generated/TaskCapabilities';
export type { MemberAddMethod } from './generated/MemberAddMethod';
export type { TaskAssignment } from './generated/TaskAssignment';

// Task lists and their people
export type { Section } from './generated/Section';
export type { TaskUser } from './generated/TaskUser';
export type { LeftOut } from './generated/LeftOut';
export type { OriginalLeft } from './generated/OriginalLeft';
export type { TaskPart } from './generated/TaskPart';
export type { MemberRight } from './generated/MemberRight';
export type { TaskListShare } from './generated/TaskListShare';

// A core error as the hosts hand it to the shells and the core reads it
// (stage 2-3d of DESIGN-write-operations.md)
export type { AfterLandedQuestion } from './generated/AfterLandedQuestion';
export type { Busy } from './generated/Busy';
export type { BusyDetail } from './generated/BusyDetail';
export type { BusyReach } from './generated/BusyReach';
export type { ErrorClass } from './generated/ErrorClass';
export type { HandedError } from './generated/HandedError';
export type { Landed } from './generated/Landed';
export type { ReadRefusal } from './generated/ReadRefusal';
export type { ShellError } from './generated/ShellError';
export type { WriteError } from './generated/WriteError';
export type { WriteLeftover } from './generated/WriteLeftover';
export type { WriteRefusal } from './generated/WriteRefusal';

// The pending changes (DESIGN-write-operations.md §9.4.7). The words for them
// are in `shared/pendingChanges.ts`.
export type { Answered } from './generated/Answered';
export type { OperationKind } from './generated/OperationKind';
export type { OperationState } from './generated/OperationState';
export type { SavedBy } from './generated/SavedBy';
export type { PendingAccount } from './generated/PendingAccount';
export type { PendingChange } from './generated/PendingChange';
export type { PendingChanges } from './generated/PendingChanges';
export type { PendingEdit } from './generated/PendingEdit';
export type { PendingMark } from './generated/PendingMark';
export type { PendingLeft } from './generated/PendingLeft';
export type { PendingNews } from './generated/PendingNews';
export type { PendingWhat } from './generated/PendingWhat';
export type { TaskField } from './generated/TaskField';
export type { BookedMeeting } from './generated/BookedMeeting';
export type { MeetingField } from './generated/MeetingField';

// Contacts
export type { Contact } from './generated/Contact';
export type { ContactAddress } from './generated/ContactAddress';
export type { ContactField } from './generated/ContactField';
export type { ContactLoss } from './generated/ContactLoss';
export type { ContactPart } from './generated/ContactPart';
export type { EventPart } from './generated/EventPart';
export type { GroupMember } from './generated/GroupMember';
export type { WireContactValue } from './generated/WireContactValue';

// Reminders and sounds
export type { Reminder } from './generated/Reminder';
export type { ReminderKind } from './generated/ReminderKind';
export type { SoundConfig } from './generated/SoundConfig';
export type { SoundSource } from './generated/SoundSource';
export type { DefaultReminder } from './generated/DefaultReminder';

// Tasks
export type { Task } from './generated/Task';
export type { TaskStatus } from './generated/TaskStatus';
export type { TaskPriority } from './generated/TaskPriority';
export type { TaskEffort } from './generated/TaskEffort';

// Task recurrence (DESIGN §9.12)
export type { TaskRecurrence } from './generated/TaskRecurrence';
export type { RecurrenceFrequency } from './generated/RecurrenceFrequency';
export type { RecurrenceEnd } from './generated/RecurrenceEnd';
export type { RecurrenceAnchor } from './generated/RecurrenceAnchor';
export type { RecurrencePlacement } from './generated/RecurrencePlacement';
export type { MonthDay } from './generated/MonthDay';
export type { Weekday } from './generated/Weekday';

// Grouping
export type { SuggestionDecline } from './generated/SuggestionDecline';
// The task view's grouping, `cal_core::task_grouping` — what it is asked
// with and what it answers. The shell in `shared/taskGrouping.ts`
// speaks these; nothing else builds them by hand.
export type { GroupableTask } from './generated/GroupableTask';
export type { GroupingInput } from './generated/GroupingInput';
export type { GroupingRow } from './generated/GroupingRow';
export type { GroupHead } from './generated/GroupHead';
export type { GroupKind } from './generated/GroupKind';
export type { TaskGroupBy } from './generated/TaskGroupBy';
// The calendar-day task rules, `cal_core::task_day`. The shell in
// `shared/taskDay.ts` speaks these; nothing else builds them by hand.
export type { DayTask } from './generated/DayTask';
export type { DayInput } from './generated/DayInput';
export type { DayTaskRow } from './generated/DayTaskRow';
export type { BacklogWeeks } from './generated/BacklogWeeks';
export type { BacklogWeeksInput } from './generated/BacklogWeeksInput';
export type { DeadlineSplitInput } from './generated/DeadlineSplitInput';
export type { DeadlineSplit } from './generated/DeadlineSplit';
// The task vocabulary's i18n keys and the subtask progress,
// `cal_core::task_status`. The shell in `shared/taskStatus.ts` speaks these.
export type { TaskI18nKeys } from './generated/TaskI18nKeys';
export type { StatusKeys } from './generated/StatusKeys';
export type { EffortKeys } from './generated/EffortKeys';
export type { PriorityKeys } from './generated/PriorityKeys';
export type { PriorityKeysByScale } from './generated/PriorityKeysByScale';
export type { ProgressTask } from './generated/ProgressTask';
export type { SubtaskProgressInput } from './generated/SubtaskProgressInput';
export type { SubtaskProgress } from './generated/SubtaskProgress';
// The recurring-task projection, `cal_core::task_occurrences`. The shell in
// `shared/expandTaskOccurrences.ts` speaks these.
export type { OccurrenceTask } from './generated/OccurrenceTask';
export type { OccurrenceInput } from './generated/OccurrenceInput';
export type { OccurrenceRow } from './generated/OccurrenceRow';
export type { NextOccurrenceInput } from './generated/NextOccurrenceInput';
export type { MoveTargetInput } from './generated/MoveTargetInput';
export type { MoveTarget } from './generated/MoveTarget';
// The assignment rules, `cal_core::task_assignment`. The shell in
// `shared/taskAssignment.ts` speaks these.
export type { AssignmentCapabilities } from './generated/AssignmentCapabilities';
export type { AssignmentModeInput } from './generated/AssignmentModeInput';
export type { ClampAssigneesInput } from './generated/ClampAssigneesInput';
// The signature block, `cal_core::signatures`. The shell in
// `shared/signatures.ts` speaks these.
export type { SignatureTextInput } from './generated/SignatureTextInput';
export type { ApplySignatureInput } from './generated/ApplySignatureInput';
// The day-start rules, `cal_core::day_start`. The shell in `shared/dayStart.ts`
// speaks these.
export type { DayStartTask } from './generated/DayStartTask';
export type { DayStartIdentity } from './generated/DayStartIdentity';
export type { DayStartReminderSettings } from './generated/DayStartReminderSettings';
export type { DayStartMoved } from './generated/DayStartMoved';
export type { DayStartReminderGroups } from './generated/DayStartReminderGroups';
export type { CarryOverDefault } from './generated/CarryOverDefault';
export type { DayStartListSettings } from './generated/DayStartListSettings';
// The task settings, `cal_core::task_settings`. The shell in
// `shared/taskSettings.ts` speaks these.
export type { DayWindowEdge } from './generated/DayWindowEdge';
export type { DayWindowEdited } from './generated/DayWindowEdited';
export type { DayWindowWrite } from './generated/DayWindowWrite';
export type { TaskListEffective } from './generated/TaskListEffective';
export type { TaskListGlobals } from './generated/TaskListGlobals';
export type { TaskListOverride } from './generated/TaskListOverride';
export type { TaskListOverrideEntry } from './generated/TaskListOverrideEntry';
export type { TaskSettingsRead } from './generated/TaskSettingsRead';
export type { TaskSettingsStored } from './generated/TaskSettingsStored';
export type { SeriesShift } from './generated/SeriesShift';
export type { SeriesShiftQuestion } from './generated/SeriesShiftQuestion';
export type { ShiftRefusal } from './generated/ShiftRefusal';
export type { TailCarry } from './generated/TailCarry';
export type { TailExceptions } from './generated/TailExceptions';
export type { TailExceptionsQuestion } from './generated/TailExceptionsQuestion';
export type { TailSlot } from './generated/TailSlot';
export type { NameKind } from './generated/NameKind';
export type { ListedZone } from './generated/ListedZone';
export type { ListedOffset } from './generated/ListedOffset';
export type { MatchField } from './generated/MatchField';
export type { OffsetSign } from './generated/OffsetSign';
export type { RegionName } from './generated/RegionName';
export type { ZoneAlias } from './generated/ZoneAlias';
export type { ZoneChoice } from './generated/ZoneChoice';
export type { ZoneChoiceAnswer } from './generated/ZoneChoiceAnswer';
export type { ZoneChoiceQuestion } from './generated/ZoneChoiceQuestion';
export type { ZoneHit } from './generated/ZoneHit';
export type { ZoneOffset } from './generated/ZoneOffset';
export type { ZoneOffsets } from './generated/ZoneOffsets';
export type { ZoneOffsetsQuestion } from './generated/ZoneOffsetsQuestion';
export type { ZoneRef } from './generated/ZoneRef';
export type { ZoneRegion } from './generated/ZoneRegion';
export type { ZoneSearchAnswer } from './generated/ZoneSearchAnswer';
export type { ZoneSearchQuestion } from './generated/ZoneSearchQuestion';
export type { GroupClock } from './generated/GroupClock';
export type { GroupPick } from './generated/GroupPick';
export type { HeadEntry } from './generated/HeadEntry';
export type { HeadKind } from './generated/HeadKind';
export type { ListingKind } from './generated/ListingKind';
export type { PickSource } from './generated/PickSource';
export type { ZoneGroup } from './generated/ZoneGroup';
export type { ZoneGroups } from './generated/ZoneGroups';
export type { ZoneGroupsQuestion } from './generated/ZoneGroupsQuestion';
export type { ZoneRefusal } from './generated/ZoneRefusal';

/**
 * A calendar as the frontends receive it when they LIST them: the
 * `cal_core::Calendar` fields plus what the host stamps on while listing —
 * the owning account, the recurrence shapes it can store, and, on a
 * synthesised birthday calendar only, the `birthdays` layer it shows.
 *
 * Generated from `host_core::wire::CalendarRow`, the one declaration the
 * desktop's Tauri command and the mobile bridge both answer with. Both
 * surfaces kept a hand-written copy of it until the birthday layer was added,
 * which is the arrangement that once let the task-list rows drift apart.
 */
export type { CalendarRow as Calendar } from './generated/CalendarRow';
export type { BirthdayLayer } from './generated/BirthdayLayer';

/**
 * A task list as the frontends receive it when they LIST them: the
 * `cal_core::TaskList` fields plus what the host stamps on while listing.
 *
 * Generated, like everything else here, from `host_core::wire::TaskListRow` —
 * ONE Rust declaration used by the desktop's Tauri command and the mobile
 * bridge alike, so the two cannot answer with different fields. They used to,
 * and it cost something: see that module's docs.
 */
export type { TaskListRow as TaskList } from './generated/TaskListRow';

// An event as the host lists it, and a create: `cal_core::Event` (named
// `CalendarEvent` here, as `Event` is the DOM's) and `cal_core::NewEvent`. One
// declaration for both surfaces, so a field the core adds reaches every
// literal that builds one, or the type check fails.
export type { CalendarEvent } from './generated/CalendarEvent';
export type { NewEvent } from './generated/NewEvent';
export type { EventRecurrence } from './generated/EventRecurrence';
export type { AttendeeResponse } from './generated/AttendeeResponse';
export type { AttendeeStatus } from './generated/AttendeeStatus';
// What comes next, for the widgets of the phone (`cal_core::upcoming`).
export type { Upcoming } from './generated/Upcoming';
export type { UpcomingItem } from './generated/UpcomingItem';

// File import (DESIGN-file-import.md): what a plugin read out of a file, and
// the formats the plugins read. `ImportedEvent.recurrence` is the core's
// recurrence shape, the same JSON as `CalendarEvent.recurrence`.
export type { FileImport } from './generated/FileImport';
export type { ImportedEvent } from './generated/ImportedEvent';
export type { SkippedPart } from './generated/SkippedPart';
// The guests' answers a reply file brings, what became of each, and those a
// meeting invited by file shows (DESIGN-invitation-file.md, stage 6).
export type { InvitationReply } from './generated/InvitationReply';
export type { ReplyOutcome } from './generated/ReplyOutcome';
export type { ReplyResult } from './generated/ReplyResult';
export type { GuestAnswer } from './generated/GuestAnswer';
// What creating an invitation someone else organizes does in a calendar (I6).
export type { InvitationImport } from './generated/InvitationImport';
export type { SkippedKind } from './generated/SkippedKind';
export type { ImportFormat } from './generated/ImportFormat';
// The Live Activity plan for events (DESIGN-live-activities.md), decided by
// `cal_core::live_activity` and read by the phone.
export type { LiveActivityPlan } from './generated/LiveActivityPlan';
export type { LiveActivityChain } from './generated/LiveActivityChain';
export type { LiveActivitySection } from './generated/LiveActivitySection';
export type { LiveActivityEvent } from './generated/LiveActivityEvent';
export type { LiveActivityFollowUp } from './generated/LiveActivityFollowUp';
export type { LiveTriggerKey } from './generated/LiveTriggerKey';

// What the host takes and answers (`hostCall`).
export type { Account } from './generated/Account';
export type { AccountRow } from './generated/AccountRow';
export type { AdapterKind } from './generated/AdapterKind';
export type { AdapterKindInfo } from './generated/AdapterKindInfo';
export type { AdoptMeetingRequest } from './generated/AdoptMeetingRequest';
export type { AttachMeetingRequest } from './generated/AttachMeetingRequest';
export type { AttachedMeeting } from './generated/AttachedMeeting';
export type { CompactionReport } from './generated/CompactionReport';
export type { ConflictRecord } from './generated/ConflictRecord';
export type { ContactListRow } from './generated/ContactListRow';
export type { ContactPhoto } from './generated/ContactPhoto';
export type { ContactsSyncStatus } from './generated/ContactsSyncStatus';
export type { ContainerKind } from './generated/ContainerKind';
export type { CustomSound } from './generated/CustomSound';
export type { DayLog } from './generated/DayLog';
export type { DayMarker } from './generated/DayMarker';
export type { Detach } from './generated/Detach';
export type { DeviceSummary } from './generated/DeviceSummary';
export type { EventCreate } from './generated/EventCreate';
export type { EventLocalReminders } from './generated/EventLocalReminders';
export type { EventMeeting } from './generated/EventMeeting';
export type { EventMeetingInspection } from './generated/EventMeetingInspection';
export type { EventRef } from './generated/EventRef';
export type { EventTypeFilter } from './generated/EventTypeFilter';
export type { FormValues } from './generated/FormValues';
export type { FreeBusy } from './generated/FreeBusy';
export type { FreeBusySlot } from './generated/FreeBusySlot';
export type { GroupedEvent } from './generated/GroupedEvent';
export type { HostKeyPinInfo } from './generated/HostKeyPinInfo';
export type { HostKeyPreview } from './generated/HostKeyPreview';
export type { InvitationFile } from './generated/InvitationFile';
export type { InvitationToSend } from './generated/InvitationToSend';
export type { LiveActivityAnswer } from './generated/LiveActivityAnswer';
export type { Meeting } from './generated/Meeting';
export type { MeetingEvent } from './generated/MeetingEvent';
export type { NewAccount } from './generated/NewAccount';
export type { NewContact } from './generated/NewContact';
export type { OnboardingReport } from './generated/OnboardingReport';
export type { PlannedReminder } from './generated/PlannedReminder';
export type { Redirect } from './generated/Redirect';
export type { RenameOutcome } from './generated/RenameOutcome';
export type { ResolutionChoice } from './generated/ResolutionChoice';
export type { Rewritten } from './generated/Rewritten';
export type { SearchFilters } from './generated/SearchFilters';
export type { SearchKind } from './generated/SearchKind';
export type { SearchResults } from './generated/SearchResults';
export type { SignInPage } from './generated/SignInPage';
export type { SyncLogEntry } from './generated/SyncLogEntry';
export type { SyncPreview } from './generated/SyncPreview';
export type { SyncRoundReport } from './generated/SyncRoundReport';
export type { SyncStatus } from './generated/SyncStatus';
export type { SyncTargetSummary } from './generated/SyncTargetSummary';
export type { SyncTrigger } from './generated/SyncTrigger';
export type { EventOpening } from './generated/EventOpening';
export type { Tap } from './generated/Tap';
export type { TapOpens } from './generated/TapOpens';
export type { UpcomingReminder } from './generated/UpcomingReminder';
