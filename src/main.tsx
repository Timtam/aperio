import React from 'react';
import ReactDOM from 'react-dom/client';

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
  installTaskPriorityRules,
  installTextCollation,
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
} from '@aperio/shared';

import { hostTzdataVersion } from './api/client';
import { App } from './App';
import { installConsoleBridge } from './dev/consoleBridge';
import { applyThemeMode, readThemeMode } from './state/themeMode';
import { applyUiScale, readUiScale } from './state/uiScale';
import {
  compareNames,
  compareTitles,
  detectConferenceJson,
  findGroupSuggestionsJson,
  suggestGroupMateJson,
  withoutDuplicateMeetingsJson,
  findMeetingLinkPairsJson,
  normalizeJoinUrlThroughCore,
  collapseEventGroupsJson,
  planCarryJson,
  occurrenceCarryFieldsJson,
  futureCarryFieldsJson,
  carryOntoFieldsJson,
  zoneCarryJson,
  groupTasksJson,
  tasksOnDaysJson,
  backlogWeeksJson,
  splitDeadlinesByWeekJson,
  taskI18nKeysJson,
  subtaskProgressJson,
  planStatusCascadeJson,
  planAncestorRecomputeJson,
  autoDateOnStartJson,
  expandTaskOccurrencesJson,
  nextTaskOccurrenceJson,
  occurrenceMoveTargetJson,
  selfAssignOnStatusChangeJson,
  taskAssignmentModeJson,
  clampAssigneesJson,
  signatureInJson,
  stripSignatureJson,
  applySignatureJson,
  dayStartJson,
  taskSettingsJson,
  initCoreRules,
  isImportantPriority,
  normalPriority,
  priorityRank,
  recurrenceSummaryJson,
  calendarWeeksJson,
  dayPartsJson,
  wallClockJson,
  moduleTzdataVersion,
  seriesShiftJson,
  tailExceptionsJson,
  seriesClockZoneThroughCore,
  canonicalZoneThroughCore,
  expansionClockThroughCore,
  seriesClockChangeJson,
  movedSlotsJson,
  zoneLabelsJson,
  zoneSearchJson,
  zoneChoiceJson,
  zoneOffsetsJson,
  zoneGroupsJson,
  eventZoneFormJson,
  shellErrorReadJson,
  shellAfterLandedJson,
} from './wasm/coreRules';
import i18n from './i18n';
import './styles.css';

// Mirror webview console output into the Rust log stream in EVERY build.
// In dev it surfaces in the terminal; in release it flows into the
// persistent log file so a user's exported log (Settings → Protokolle)
// captures frontend errors too.
installConsoleBridge();

// Apply the device-local UI scale (root font-size) BEFORE the first paint so
// the interface never renders at 100% and then jumps. Every rem token follows.
applyUiScale(readUiScale());

// Same for the device-local theme mode: resolve light/dark/system onto
// <html data-theme> before anything renders, so the palette never flashes.
applyThemeMode(readThemeMode());

// The core rules, compiled into this webview as WebAssembly, are the desktop's
// only SYNCHRONOUS road into `cal-core` — Tauri's `invoke` is IPC and a React
// render cannot await. Compiling the module is the one asynchronous step, and
// it happens here, once, before the first render: afterwards every call is an
// ordinary function call, including the ones inside `Array.sort` comparators.
//
// A failure is fatal and SAID, not swallowed. Rules that silently fall back to
// a second implementation are the thing this exists to remove, and a blank
// window would tell a screen-reader user nothing at all.
initCoreRules()
  .then(async () => {
    // One tzdata source for the host and this module, built into both
    // (decision 104a). A module built from another release, a stale
    // package in development, must not start: the form would read a
    // series' times on other rules than the adapters write them with.
    const hostTzdata = await hostTzdataVersion();
    const moduleTzdata = moduleTzdataVersion();
    if (hostTzdata !== moduleTzdata) {
      throw new Error(
        `die Zeitzonendaten des Programms (${hostTzdata}) und seines WebAssembly-Moduls (${moduleTzdata}) unterscheiden sich`,
      );
    }

    // The core's ordering rule, bound to the language the USER chose — not the
    // one the operating system reports, which is what `localeCompare` followed
    // before. Re-bound on every language change, so a switch reorders the
    // lists it should.
    const installCollation = () =>
      installTextCollation({
        compareNames: (a, b) => compareNames(a, b, i18n.language),
        compareTitles: (a, b) => compareTitles(a, b, i18n.language),
      });
    installCollation();
    i18n.on('languageChanged', installCollation);

    // The priority ranking, from `cal_core::task_priority`. No language in it,
    // so it is installed once and never re-bound — unlike the collation above.
    installTaskPriorityRules({
      priorityRank,
      isImportantPriority,
      normalPriority,
    });

    // Finding the online meeting in an event. No language in it either, so it
    // is installed once — see `shared/conferencing.ts` for what it replaces.
    installConferenceDetector({ detectConferenceJson });

    // Recognising a copy. Also installed once, and also synchronous — both
    // callers ask inside a `useMemo`, where nothing can await.
    installGroupSuggestionRules({ findGroupSuggestionsJson, suggestGroupMateJson });

    // Hiding a provider-side meeting that already has a calendar entry.
    installMeetingDuplicateFilter({ withoutDuplicateMeetingsJson });

    // Pairing a meeting with the appointment it belongs to, and the URL fold
    // the identity rests on.
    installMeetingLinkRules({
      findMeetingLinkPairsJson,
      normalizeJoinUrl: normalizeJoinUrlThroughCore,
    });

    // Folding a group into one row — what a day actually looks like.
    installEventGroupFold({ collapseEventGroupsJson });

    // Carrying a change to the other copies.
    installGroupCarryRules({
      planCarryJson,
      occurrenceCarryFieldsJson,
      futureCarryFieldsJson,
      carryOntoFieldsJson,
      zoneCarryJson,
    });

    // Grouping the task view.
    installTaskGroupingRules({ groupTasksJson, languageTag: () => i18n.language });

    // The calendar-day task rules.
    installTaskDayRules({
      tasksOnDaysJson,
      backlogWeeksJson,
      splitDeadlinesByWeekJson,
      languageTag: () => i18n.language,
    });

    // The task vocabulary's i18n keys, read once here, and the subtask
    // progress.
    installTaskStatusRules({ taskI18nKeysJson, subtaskProgressJson });

    // The parent/subtask status coupling: what a check-off writes, in order.
    installTaskCascadeRules({
      planStatusCascadeJson,
      planAncestorRecomputeJson,
      autoDateOnStartJson,
    });

    // The recurring-task projection: the days a repeating task shows on.
    installTaskOccurrenceRules({
      expandTaskOccurrencesJson,
      nextTaskOccurrenceJson,
      occurrenceMoveTargetJson,
    });

    // The assignment rules: who holds a task after a status change, and what
    // a list can hold.
    installTaskAssignmentRules({
      selfAssignOnStatusChangeJson,
      taskAssignmentModeJson,
      clampAssigneesJson,
    });

    // The signature block of a description: read, strip, apply.
    installSignatureRules({ signatureInJson, stripSignatureJson, applySignatureJson });

    // The day-start rules: overdue, slipped, pinned, reminded, and the fire gate.
    installDayStartRules({ dayStartJson });

    // The task settings: how the stored preferences read, and what a change stores.
    installTaskSettingsRules({ taskSettingsJson });
    installSeriesShiftRules({ seriesShiftJson });
    // Which deleted occurrences a series keeps when "this and all following"
    // writes it from the cut on (decisions 152, 188).
    installTailExceptionsRules({ tailExceptionsJson });

    // A repeat rule in words (84a): the locked invitation shows it, and
    // so does the editor when the picker cannot rebuild the stored rule.
    installRecurrenceSummaryRules({ recurrenceSummaryJson });

    // The calendar week a day is shown in, with its ISO number (DESIGN §5.2):
    // the week and month views and, later, every place that names a week.
    installCalendarWeekRules({ calendarWeeksJson });

    // The parts a repeat rule takes from the day a series starts on.
    installDayPartsRules({ dayPartsJson });

    // Dates and times on a series' clock, with the zones this module carries.
    installWallClockRules({ wallClockJson });

    // The clock a series repeats on: which stored zone names are a zone.
    installSeriesClockRules({
      seriesClockZone: seriesClockZoneThroughCore,
      canonicalZone: canonicalZoneThroughCore,
      expansionClock: expansionClockThroughCore,
      seriesClockChangeJson,
      movedSlotsJson,
    });

    // The world zone list from the core in WebAssembly: names, search,
    // offsets and groups, from the zones the module carries since stage 8.
    installZoneListRules({
      zoneLabelsJson,
      zoneSearchJson,
      zoneChoiceJson,
      zoneOffsetsJson,
      zoneGroupsJson,
    });

    // The zone part of an event's form: how its two edges open, show, save,
    // and what a pick, a switch and keeping the series' zone do (H7).
    installEventZoneFormRules({ eventZoneFormJson });

    // How a failed call reads: its code, its object, whether it landed, and
    // what a later call's error becomes once an earlier one landed (stage
    // 2-3d). Every error sentence asks it.
    installShellErrorRules({ shellErrorReadJson, shellAfterLandedJson });

    ReactDOM.createRoot(document.getElementById('root')!).render(
      <React.StrictMode>
        <App />
      </React.StrictMode>,
    );
  })
  .catch((err: unknown) => {
    console.error('the core rules failed to load', err);
    const root = document.getElementById('root');
    if (root) {
      root.setAttribute('role', 'alert');
      root.textContent = `Aperio konnte seine Kernregeln nicht laden: ${
        err instanceof Error ? err.message : String(err)
      }`;
    }
  });
