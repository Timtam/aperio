import { registerRootComponent } from 'expo';

import {
  installConferenceDetector,
  installGroupSuggestionRules,
  installMeetingDuplicateFilter,
  installMeetingLinkRules,
  installEventGroupFold,
  installGroupCarryRules,
  installTaskGroupingRules,
  installTaskDayRules,
  installTaskStatusRules,
  installTaskCascadeRules,
  installTaskOccurrenceRules,
  installTaskAssignmentRules,
  installSignatureRules,
  installDayStartRules,
  installTaskSettingsRules,
  installRecurrenceSummaryRules,
  installCalendarWeekRules,
  installDayPartsRules,
  installWallClockRules,
  installSeriesShiftRules,
  installTailExceptionsRules,
  installSeriesClockRules,
  installZoneListRules,
  installEventZoneFormRules,
  installShellErrorRules,
  installTaskPriorityRules,
  installTextCollation,
  type TaskPriority,
} from '@aperio/shared';

// Initialise i18next (shared translations) before the app renders.
import i18n from './i18n';
import CalFfi from './modules/cal-ffi';
import App from './src/App';

// The core's text-ordering rule, reached through a SYNCHRONOUS bridge call
// (`Function`, not `AsyncFunction`) because its callers are `Array.sort`
// comparators. Installed before the first render for the same reason the
// desktop awaits its WebAssembly module at startup — see DESIGN §4.3 for the
// door, §4.4 for the rule that goes through it.
//
// Bound to the language the USER chose. Every `localeCompare` this replaces
// passed `undefined` and so followed the DEVICE, which is why a German list
// could order differently on a phone than on the desktop.
const installCollation = () =>
  installTextCollation({
    compareNames: (a, b) => CalFfi.compareNames(a, b, i18n.language),
    compareTitles: (a, b) => CalFfi.compareTitles(a, b, i18n.language),
  });
installCollation();
i18n.on('languageChanged', installCollation);

// The priority ranking, from `cal_core::task_priority` through the same
// synchronous bridge. No language in it, so it is installed once and never
// re-bound — unlike the collation above.
//
// Until this existed the rule was reachable from the DESKTOP only (it lived in
// `crates/cal-core-wasm`), so this app ran the TypeScript copy while the
// desktop ran Rust.
installTaskPriorityRules({
  priorityRank: (priority, scale) => CalFfi.priorityRank(priority, scale),
  isImportantPriority: (priority) => CalFfi.isImportantPriority(priority),
  // The bridge speaks strings — `''` is "nothing before", and the answer is
  // one of the three the core knows. The cast is the boundary, not a guess.
  normalPriority: (previous) =>
    CalFfi.normalPriority(previous ?? '') as TaskPriority,
});

// Finding the online meeting in an event — the same rule the desktop reaches
// through WebAssembly, here over the bridge. See `shared/conferencing.ts` for
// the 384 lines of TypeScript this replaces and the six ways the two had drifted.
installConferenceDetector({
  detectConferenceJson: (sourcesJson) => CalFfi.detectConference(sourcesJson),
});

// Recognising a copy — "these two rows look like one appointment". Also
// synchronous, and for the same reason as the collation: both callers ask
// during a render (`useMemo`), where nothing can await. See
// `shared/groupSuggestions.ts` for the two TypeScript rules this replaces.
installGroupSuggestionRules({
  findGroupSuggestionsJson: (inputJson) => CalFfi.findGroupSuggestions(inputJson),
  suggestGroupMateJson: (inputJson) => CalFfi.suggestGroupMate(inputJson),
});

// Hiding a provider-side meeting that already has a calendar entry. The whole
// window crosses at once — the rule this replaces asked the detection door
// twice per row.
installMeetingDuplicateFilter({
  withoutDuplicateMeetingsJson: (eventsJson) =>
    CalFfi.withoutDuplicateMeetings(eventsJson),
});

// Pairing a meeting with the appointment it belongs to, and the URL fold the
// identity rests on.
installMeetingLinkRules({
  findMeetingLinkPairsJson: (inputJson) => CalFfi.findMeetingLinkPairs(inputJson),
  normalizeJoinUrl: (url) => CalFfi.normalizeJoinUrl(url),
});

// Folding a group into one row — what a day actually looks like. Also
// synchronous: every view asks while it renders, and the widget snapshot asks
// from a background pass.
installEventGroupFold({
  collapseEventGroupsJson: (inputJson) => CalFfi.collapseEventGroups(inputJson),
});

// Carrying a change to the other copies. Synchronous: the editor decides
// whether to ask the question while it is saving.
installGroupCarryRules({
  planCarryJson: (inputJson) => CalFfi.planCarry(inputJson),
  occurrenceCarryFieldsJson: (inputJson) => CalFfi.occurrenceCarryFields(inputJson),
  futureCarryFieldsJson: (inputJson) => CalFfi.futureCarryFields(inputJson),
  carryOntoFieldsJson: (inputJson) => CalFfi.carryOntoFields(inputJson),
  zoneCarryJson: (questionJson) => CalFfi.zoneCarry(questionJson),
});

// Grouping the task view. Synchronous: the screen asks inside `useMemo`
// while it renders.
installTaskGroupingRules({
  groupTasksJson: (inputJson) => CalFfi.groupTasks(inputJson),
  languageTag: () => i18n.language,
});

// The calendar-day task rules. Synchronous: the day list asks inside
// `useMemo` while it renders.
installTaskDayRules({
  tasksOnDaysJson: (inputJson) => CalFfi.tasksOnDays(inputJson),
  backlogWeeksJson: (inputJson) => CalFfi.backlogWeeks(inputJson),
  splitDeadlinesByWeekJson: (inputJson) => CalFfi.splitDeadlinesByWeek(inputJson),
  languageTag: () => i18n.language,
});

// The task vocabulary's i18n keys, read ONCE here, and the subtask progress.
// Synchronous, like the rest: the rows ask while they render.
installTaskStatusRules({
  taskI18nKeysJson: () => CalFfi.taskI18nKeys(),
  subtaskProgressJson: (inputJson) => CalFfi.subtaskProgress(inputJson),
});

// The parent/subtask status coupling: what a check-off writes, in order.
installTaskCascadeRules({
  planStatusCascadeJson: (inputJson) => CalFfi.planStatusCascade(inputJson),
  planAncestorRecomputeJson: (inputJson) => CalFfi.planAncestorRecompute(inputJson),
  autoDateOnStartJson: (inputJson) => CalFfi.autoDateOnStart(inputJson),
});

// The recurring-task projection: the days a repeating task shows on.
installTaskOccurrenceRules({
  expandTaskOccurrencesJson: (inputJson) => CalFfi.expandTaskOccurrences(inputJson),
  nextTaskOccurrenceJson: (inputJson) => CalFfi.nextTaskOccurrence(inputJson),
  occurrenceMoveTargetJson: (inputJson) => CalFfi.occurrenceMoveTarget(inputJson),
});

// The assignment rules: who holds a task after a status change, and what a
// list can hold.
installTaskAssignmentRules({
  selfAssignOnStatusChangeJson: (inputJson) => CalFfi.selfAssignOnStatusChange(inputJson),
  taskAssignmentModeJson: (inputJson) => CalFfi.taskAssignmentMode(inputJson),
  clampAssigneesJson: (inputJson) => CalFfi.clampAssignees(inputJson),
});

// The signature block of a description: read, strip, apply.
installSignatureRules({
  signatureInJson: (inputJson) => CalFfi.signatureIn(inputJson),
  stripSignatureJson: (inputJson) => CalFfi.stripSignature(inputJson),
  applySignatureJson: (inputJson) => CalFfi.applySignature(inputJson),
});

// The day-start rules: overdue, slipped, pinned, reminded, and the fire gate.
installDayStartRules({
  dayStartJson: (inputJson) => CalFfi.dayStart(inputJson),
});

// The task settings: how the stored preferences read, and what a change stores.
installTaskSettingsRules({
  taskSettingsJson: (inputJson) => CalFfi.taskSettings(inputJson),
});

// Shifting a recurring series by whole days: the rule a whole-series move
// writes, or why it cannot move. The same door the desktop reaches through
// WebAssembly.
installSeriesShiftRules({
  seriesShiftJson: (inputJson) => CalFfi.seriesShift(inputJson),
});

// Which deleted occurrences a series keeps when "this and all following" writes
// it from the cut on (decisions 152, 188). A native library older than the door
// has no such function: "this and all following" then fails before it writes
// anything, as the series shift does, rather than guessing here.
installTailExceptionsRules({
  tailExceptionsJson: (inputJson) => CalFfi.tailExceptions(inputJson),
});

// A repeat rule in words (84a): the locked invitation shows it, and so does
// the editor when the picker cannot rebuild the stored rule.
installRecurrenceSummaryRules({
  recurrenceSummaryJson: (inputJson: string) => CalFfi.recurrenceSummary(inputJson),
});

// The calendar week a day is shown in, with its ISO number (DESIGN §5.2): the
// same rule the desktop asks through WebAssembly.
installCalendarWeekRules({
  calendarWeeksJson: (inputJson: string) => CalFfi.calendarWeeks(inputJson),
});

// The parts a repeat rule takes from the day a series starts on: the same
// rule the desktop asks through WebAssembly.
installDayPartsRules({
  dayPartsJson: (dayKey: string) => CalFfi.dayParts(dayKey),
});

// Dates and times on a series' clock: the same rule the desktop asks
// through WebAssembly, on the zones this native library carries.
installWallClockRules({
  wallClockJson: (questionJson: string) => CalFfi.wallClock(questionJson),
});

// The clock a series repeats on: which stored zone names are a zone. Every
// expansion of a series asks, and so do the reminder and widget passes, so it
// is installed before anything can render or run in the background.
installSeriesClockRules({
  seriesClockZone: (tzid) => CalFfi.seriesClockZone(tzid),
  expansionClock: (allDay, tzid) => CalFfi.expansionClock(allDay, tzid),
  canonicalZone: (name) => CalFfi.canonicalZone(name),
  seriesClockChangeJson: (questionJson) => CalFfi.seriesClockChange(questionJson),
  movedSlotsJson: (questionJson) => CalFfi.movedSlots(questionJson),
});

// The world zone list a series' zone is chosen from: names, search, offsets
// and groups, all synchronous.
installZoneListRules({
  zoneLabelsJson: () => CalFfi.zoneLabels(),
  zoneSearchJson: (inputJson) => CalFfi.zoneSearch(inputJson),
  zoneChoiceJson: (inputJson) => CalFfi.zoneChoice(inputJson),
  zoneOffsetsJson: (inputJson) => CalFfi.zoneOffsets(inputJson),
  zoneGroupsJson: (inputJson) => CalFfi.zoneGroups(inputJson),
});

// The zone part of an event's form: how its two edges open, show, save, and
// what a pick, a switch and keeping the series' zone do (H7). Synchronous.
installEventZoneFormRules({
  eventZoneFormJson: (questionJson) => CalFfi.eventZoneForm(questionJson),
});

// How a failed call reads: its code, its object, whether it landed, and what
// a later call's error becomes once an earlier one landed (stage 2-3d).
// Synchronous: every error sentence asks it.
installShellErrorRules({
  shellErrorReadJson: (handedJson) => CalFfi.shellErrorRead(handedJson),
  shellAfterLandedJson: (questionJson) => CalFfi.shellAfterLanded(questionJson),
});

registerRootComponent(App);
