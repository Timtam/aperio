/**
 * The desktop's synchronous door into `cal-core`.
 *
 * Every other surface already has one. Mobile calls Rust through a synchronous
 * Expo `Function(...)`; a native frontend links Rust and calls it. The desktop
 * runs its UI in a webview, and the only road from a webview to the Tauri
 * process is `invoke` — IPC, and therefore always asynchronous. A React render
 * cannot await, and `priorityRank` is called inside `Array.prototype.sort`
 * comparators, which cannot await at all. So a rule needed during render can
 * only live in the core if the core can be reached synchronously.
 *
 * WebAssembly is that road: the same Rust compiled into the webview.
 *
 * # Loading is async ONCE; calling is synchronous forever after
 *
 * `initCoreRules()` must be awaited before the first render — see `main.tsx`.
 * Browsers refuse to compile a module this size synchronously on the main
 * thread, so there is no way around the one await, and no reason to want one:
 * it happens while the app is starting anyway. Afterwards every call below is
 * an ordinary function call with no promise in sight.
 *
 * Calling before the module is ready throws rather than returning a wrong
 * answer. A silent fallback here would be a second implementation of the rule,
 * which is the thing this exists to remove.
 */
import init, {
  compareNames as wasmCompareNames,
  detectConference as wasmDetectConference,
  findGroupSuggestions as wasmFindGroupSuggestions,
  suggestGroupMate as wasmSuggestGroupMate,
  withoutDuplicateMeetings as wasmWithoutDuplicateMeetings,
  findMeetingLinkPairs as wasmFindMeetingLinkPairs,
  normalizeJoinUrl as wasmNormalizeJoinUrl,
  collapseEventGroups as wasmCollapseEventGroups,
  planCarry as wasmPlanCarry,
  occurrenceCarryFields as wasmOccurrenceCarryFields,
  futureCarryFields as wasmFutureCarryFields,
  carryOntoFields as wasmCarryOntoFields,
  zoneCarry as wasmZoneCarry,
  groupTasks as wasmGroupTasks,
  tasksOnDays as wasmTasksOnDays,
  backlogWeeks as wasmBacklogWeeks,
  splitDeadlinesByWeek as wasmSplitDeadlinesByWeek,
  taskI18nKeys as wasmTaskI18nKeys,
  subtaskProgress as wasmSubtaskProgress,
  planStatusCascade as wasmPlanStatusCascade,
  planAncestorRecompute as wasmPlanAncestorRecompute,
  autoDateOnStart as wasmAutoDateOnStart,
  expandTaskOccurrences as wasmExpandTaskOccurrences,
  nextTaskOccurrence as wasmNextTaskOccurrence,
  occurrenceMoveTarget as wasmOccurrenceMoveTarget,
  selfAssignOnStatusChange as wasmSelfAssignOnStatusChange,
  taskAssignmentMode as wasmTaskAssignmentMode,
  clampAssignees as wasmClampAssignees,
  signatureIn as wasmSignatureIn,
  stripSignature as wasmStripSignature,
  applySignature as wasmApplySignature,
  dayStart as wasmDayStart,
  taskSettings as wasmTaskSettings,
  seriesShift as wasmSeriesShift,
  tailExceptions as wasmTailExceptions,
  recurrenceSummary as wasmRecurrenceSummary,
  calendarWeeks as wasmCalendarWeeks,
  dayParts as wasmDayParts,
  wallClock as wasmWallClock,
  tzdataVersion as wasmTzdataVersion,
  seriesClockZone as wasmSeriesClockZone,
  canonicalZone as wasmCanonicalZone,
  expansionClock as wasmExpansionClock,
  seriesClockChange as wasmSeriesClockChange,
  movedSlots as wasmMovedSlots,
  eventZoneForm as wasmEventZoneForm,
  shellAfterLanded as wasmShellAfterLanded,
  shellErrorRead as wasmShellErrorRead,
  zoneLabels as wasmZoneLabels,
  zoneSearch as wasmZoneSearch,
  zoneChoice as wasmZoneChoice,
  zoneOffsets as wasmZoneOffsets,
  zoneGroups as wasmZoneGroups,
  compareTitles as wasmCompareTitles,
  isImportantPriority as wasmIsImportantPriority,
  normalPriority as wasmNormalPriority,
  priorityRank as wasmPriorityRank,
} from '../../crates/cal-core-wasm/pkg/cal_core_wasm';

import type { PriorityScale, TaskPriority } from '@aperio/shared';

let ready = false;

/** Compile and instantiate the core rules. Idempotent; await once at startup. */
export async function initCoreRules(): Promise<void> {
  if (ready) return;
  await init();
  ready = true;
}

/**
 * Declare the module already instantiated.
 *
 * For the test environment only, which compiles it synchronously with
 * `initSync` (Node allows that at any size; browsers do not, which is why the
 * app awaits instead). Exported rather than inferred so there is exactly one
 * place that can lie about readiness, and it says so.
 */
export function markCoreRulesReady(): void {
  ready = true;
}

function assertReady(): void {
  if (!ready) {
    throw new Error(
      'core rules used before initCoreRules() resolved — await it in the app bootstrap',
    );
  }
}

/** See `cal_core_wasm::priority_rank`. Synchronous: safe inside a comparator. */
export function priorityRank(
  priority: TaskPriority,
  scale: PriorityScale = 'three',
): number {
  assertReady();
  return wasmPriorityRank(priority, scale);
}

/** See `cal_core_wasm::is_important_priority`. */
export function isImportantPriority(priority: TaskPriority): boolean {
  assertReady();
  return wasmIsImportantPriority(priority);
}

/** See `cal_core_wasm::normal_priority`. */
export function normalPriority(
  previous?: TaskPriority | null,
): TaskPriority {
  assertReady();
  return wasmNormalPriority(previous ?? undefined) as TaskPriority;
}

/** See `cal_core::compare_names`. Synchronous: safe inside a comparator. */
export function compareNames(a: string, b: string, languageTag: string): number {
  assertReady();
  return wasmCompareNames(a, b, languageTag);
}

/** See `cal_core::compare_titles`. Synchronous: safe inside a comparator. */
export function compareTitles(
  a: string,
  b: string,
  languageTag: string,
): number {
  assertReady();
  return wasmCompareTitles(a, b, languageTag);
}

/** See `cal_core::conferencing::detect_conference_json`. JSON in, JSON out;
 *  synchronous, so a render can ask. */
export function detectConferenceJson(sourcesJson: string): string {
  assertReady();
  return wasmDetectConference(sourcesJson);
}

/** See `cal_core::group_suggestion::find_group_suggestions_json`. JSON in,
 *  positions out; synchronous, because the caller asks during a render. */
export function findGroupSuggestionsJson(inputJson: string): string {
  assertReady();
  return wasmFindGroupSuggestions(inputJson);
}

/** See `cal_core::group_suggestion::suggest_group_mate_json`. */
export function suggestGroupMateJson(inputJson: string): string {
  assertReady();
  return wasmSuggestGroupMate(inputJson);
}

/** See `cal_core::meeting_events::without_duplicate_meetings_json`. The whole
 *  window in, the positions that survive out. */
export function withoutDuplicateMeetingsJson(eventsJson: string): string {
  assertReady();
  return wasmWithoutDuplicateMeetings(eventsJson);
}

/** See `cal_core::meeting_link_grouping::find_meeting_link_pairs_json`. */
export function findMeetingLinkPairsJson(inputJson: string): string {
  assertReady();
  return wasmFindMeetingLinkPairs(inputJson);
}

/** See `cal_core::normalize_join_url`. */
export function normalizeJoinUrlThroughCore(url: string): string {
  assertReady();
  return wasmNormalizeJoinUrl(url);
}

/** See `cal_core::event_group_fold::collapse_event_groups_json`. */
export function collapseEventGroupsJson(inputJson: string): string {
  assertReady();
  return wasmCollapseEventGroups(inputJson);
}

/** See `cal_core::group_carry::plan_carry_json`. */
export function planCarryJson(inputJson: string): string {
  assertReady();
  return wasmPlanCarry(inputJson);
}

/** See `cal_core::group_carry::occurrence_carry_fields_json`. */
export function occurrenceCarryFieldsJson(inputJson: string): string {
  assertReady();
  return wasmOccurrenceCarryFields(inputJson);
}

/** See `cal_core::group_carry::future_carry_fields_json`. */
export function futureCarryFieldsJson(inputJson: string): string {
  assertReady();
  return wasmFutureCarryFields(inputJson);
}

/** See `cal_core::group_carry::carry_onto_json`. */
export function carryOntoFieldsJson(inputJson: string): string {
  assertReady();
  return wasmCarryOntoFields(inputJson);
}

/** See `cal_core::group_zone_carry::zone_carry_json`. */
export function zoneCarryJson(questionJson: string): string {
  assertReady();
  return wasmZoneCarry(questionJson);
}

/** See `cal_core::task_grouping::group_tasks_json`. */
export function groupTasksJson(inputJson: string): string {
  assertReady();
  return wasmGroupTasks(inputJson);
}

/** See `cal_core::task_day::tasks_on_days_json`. */
export function tasksOnDaysJson(inputJson: string): string {
  assertReady();
  return wasmTasksOnDays(inputJson);
}
/** See `cal_core::task_day::backlog_weeks_json`. */
export function backlogWeeksJson(inputJson: string): string {
  assertReady();
  return wasmBacklogWeeks(inputJson);
}
/** See `cal_core::task_day::split_deadlines_by_week_json`. */
export function splitDeadlinesByWeekJson(inputJson: string): string {
  assertReady();
  return wasmSplitDeadlinesByWeek(inputJson);
}

/** See `cal_core::task_status::task_i18n_keys_json`. */
export function taskI18nKeysJson(): string {
  assertReady();
  return wasmTaskI18nKeys();
}

/** See `cal_core::task_status::subtask_progress_json`. */
export function subtaskProgressJson(inputJson: string): string {
  assertReady();
  return wasmSubtaskProgress(inputJson);
}

/** See `cal_core::task_cascade::plan_status_cascade_json`. */
export function planStatusCascadeJson(inputJson: string): string {
  assertReady();
  return wasmPlanStatusCascade(inputJson);
}

/** See `cal_core::task_cascade::plan_ancestor_recompute_json`. */
export function planAncestorRecomputeJson(inputJson: string): string {
  assertReady();
  return wasmPlanAncestorRecompute(inputJson);
}

/** See `cal_core::task_cascade::auto_date_on_start_json`. */
export function autoDateOnStartJson(inputJson: string): string {
  assertReady();
  return wasmAutoDateOnStart(inputJson);
}

/** See `cal_core::task_occurrences::expand_task_occurrences_json`. */
export function expandTaskOccurrencesJson(inputJson: string): string {
  assertReady();
  return wasmExpandTaskOccurrences(inputJson);
}

/** See `cal_core::task_occurrences::next_task_occurrence_json`. */
export function nextTaskOccurrenceJson(inputJson: string): string {
  assertReady();
  return wasmNextTaskOccurrence(inputJson);
}

/** See `cal_core::task_occurrences::occurrence_move_target_json`. */
export function occurrenceMoveTargetJson(inputJson: string): string {
  assertReady();
  return wasmOccurrenceMoveTarget(inputJson);
}

/** See `cal_core::task_assignment::self_assign_on_status_json`. */
export function selfAssignOnStatusChangeJson(inputJson: string): string {
  assertReady();
  return wasmSelfAssignOnStatusChange(inputJson);
}

/** See `cal_core::task_assignment::task_assignment_mode_json`. */
export function taskAssignmentModeJson(inputJson: string): string {
  assertReady();
  return wasmTaskAssignmentMode(inputJson);
}

/** See `cal_core::task_assignment::clamp_assignees_json`. */
export function clampAssigneesJson(inputJson: string): string {
  assertReady();
  return wasmClampAssignees(inputJson);
}

/** See `cal_core::signatures::signature_in_json`. */
export function signatureInJson(inputJson: string): string {
  assertReady();
  return wasmSignatureIn(inputJson);
}

/** See `cal_core::signatures::strip_signature_json`. */
export function stripSignatureJson(inputJson: string): string {
  assertReady();
  return wasmStripSignature(inputJson);
}

/** See `cal_core::signatures::apply_signature_json`. */
export function applySignatureJson(inputJson: string): string {
  assertReady();
  return wasmApplySignature(inputJson);
}

/** See `cal_core::day_start::day_start_json`. */
export function dayStartJson(inputJson: string): string {
  assertReady();
  return wasmDayStart(inputJson);
}

/** See `cal_core::task_settings::task_settings_json`. */
export function taskSettingsJson(inputJson: string): string {
  assertReady();
  return wasmTaskSettings(inputJson);
}

/** See `cal_core::series_shift::series_shift_json`. */
export function seriesShiftJson(inputJson: string): string {
  assertReady();
  return wasmSeriesShift(inputJson);
}

/** See `cal_core::tail_exceptions::tail_exceptions_json`. */
export function tailExceptionsJson(inputJson: string): string {
  assertReady();
  return wasmTailExceptions(inputJson);
}

/** See `cal_core::recurrence_summary::recurrence_summary_json`. */
export function recurrenceSummaryJson(inputJson: string): string {
  assertReady();
  return wasmRecurrenceSummary(inputJson);
}

/** See `cal_core::wall_clock::wall_clock_json`. */
export function wallClockJson(questionJson: string): string {
  assertReady();
  return wasmWallClock(questionJson);
}

/** The tzdata release this module's zones were built from (104a). */
export function moduleTzdataVersion(): string {
  assertReady();
  return wasmTzdataVersion();
}

/** See `cal_core::day_parts::day_parts_json`. */
export function dayPartsJson(dayKey: string): string {
  assertReady();
  return wasmDayParts(dayKey);
}

/** See `cal_core::calendar_week::calendar_weeks_json`. */
export function calendarWeeksJson(inputJson: string): string {
  assertReady();
  return wasmCalendarWeeks(inputJson);
}

/** See `cal_core::series_clock_zone`: the stored name, or `''` for UTC. */
export function seriesClockZoneThroughCore(tzid: string): string {
  assertReady();
  return wasmSeriesClockZone(tzid);
}

/** See `cal_core::canonical_zone`: tzdata's spelling, or `''` for an unknown name. */
export function canonicalZoneThroughCore(name: string): string {
  assertReady();
  return wasmCanonicalZone(name);
}

/** See `cal_core::series_clock_change_json`. */
export function seriesClockChangeJson(questionJson: string): string {
  assertReady();
  return wasmSeriesClockChange(questionJson);
}

/** See `cal_core::moved_slots_json`. */
export function movedSlotsJson(questionJson: string): string {
  assertReady();
  return wasmMovedSlots(questionJson);
}

/** See `cal_core::event_zone_form_json`; `shared/eventZoneForm.ts` asks it. */
export function eventZoneFormJson(questionJson: string): string {
  assertReady();
  return wasmEventZoneForm(questionJson);
}

/** See `cal_core::shell_error_json`; `shared/eventWriteError.ts` asks it. */
export function shellErrorReadJson(handedJson: string): string {
  assertReady();
  return wasmShellErrorRead(handedJson);
}

/** See `cal_core::after_landed_json`; `shared/eventWriteError.ts` asks it. */
export function shellAfterLandedJson(questionJson: string): string {
  assertReady();
  return wasmShellAfterLanded(questionJson);
}

/** See `cal_core::expansion_clock`: `device-days`, `zone` or `utc`. */
export function expansionClockThroughCore(allDay: boolean, tzid: string): string {
  assertReady();
  return wasmExpansionClock(allDay, tzid);
}

/** See `cal_core::zone_labels_json`. */
export function zoneLabelsJson(): string {
  assertReady();
  return wasmZoneLabels();
}

/** See `cal_core::zone_search_json`. */
export function zoneSearchJson(inputJson: string): string {
  assertReady();
  return wasmZoneSearch(inputJson);
}

/** See `cal_core::zone_choice_json`. */
export function zoneChoiceJson(inputJson: string): string {
  assertReady();
  return wasmZoneChoice(inputJson);
}

/** See `cal_core::zone_offsets_json`. */
export function zoneOffsetsJson(inputJson: string): string {
  assertReady();
  return wasmZoneOffsets(inputJson);
}

/** See `cal_core::zone_groups_json`. */
export function zoneGroupsJson(inputJson: string): string {
  assertReady();
  return wasmZoneGroups(inputJson);
}
