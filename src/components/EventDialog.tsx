import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type RefObject,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  allDayDefaultKind,
  applySignature,
  importInto,
  importIntoSentence,
  importOwner,
  importEditorPeople,
  madeNoReminderChoice,
  attendeeNotice,
  notifierSentence,
  silentSentence,
  type AttendeeNotice,
  sendsInvitations as sendsInvitationsFor,
  providerWayLabel,
  savesInvitesByFile,
  switchConfirmation,
  type InvitationSendOffer,
  occurrenceUpdateOffer,
  sendsAfterSave,
  sendsByFile,
  organizerOf,
  signatureIn,
  type ShiftRefusal,
  type WholeSeriesPlan,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useDateFormat } from '../intl/dateFormat';
import { timeInputStep } from '../state/timeStep';
import { useSignatures } from '../state/useSignatures';
import { useInvitationWay } from '../state/useInvitationWay';
import { GuestAnswers } from './GuestAnswers';
import { deleteEventByUser, skipOccurrenceByUser } from '../state/invitationSendOffers';
import { FocusableNote } from '../a11y/FocusableNote';
import { DescriptionLinks } from './DescriptionLinks';
import { SignatureButton } from './SignatureButton';
import {
  addEventExdate,
  createEvent as apiCreateEvent,
  deleteEventById,
  eventGroupsForEvents,
  getEventById,
  getSeriesRows,
  getWholeSeries,
  queryFreeBusy,
  setEventColor,
  setEventLocalReminders,
  settleEvent,
  updateEvent as apiUpdateEvent,
} from '../api/client';
import type { CalendarEvent, FreeBusy, FreeBusySlot, ImportedEvent } from '../api/types';
import {
  answeredTail,
  asNewSeries,
  newSeriesRecurrence,
  describeRecurrence,
  eventPrefillFrom,
  findOffer,
  offerOptions,
  offerUsable,
  prefillTarget,
  deletionsNotRestoredSentence,
  lastLookMissedSentence,
  eventWriteErrorMessage,
  eventWriteFailureReason,
  exceptionsLossOf,
  exceptionsLossQuestion,
  invitationLocked,
  lastOccurrenceDayKey,
  pickerMisreadsRule,
  planCarry,
  groupHolding,
  isUngrouped,
  pendingEditorNote,
  onSavedEventIdChange,
  savedSeriesKeys,
  type SavedEventIdChange,
  recurrenceSummaryText,
  privateReminderWrites,
  readFailureSentence,
  seriesDayKey,
  worthCarrying,
  carryTargetKey,
  seriesZoneChanged,
  tailZoneMove,
  zoneMoveOf,
  zoneOffer,
  zoneVerdictFor,
  asksCopyZones,
  carriedZoneOf,
  copyZonesBeforeOffer,
  copyZonesOffer,
  occurrenceCopiesBeforeOffer,
  occurrenceOffer,
  seriesAllDayOf,
  futureCopiesBeforeOffer,
  zonesAroundSave,
  type CopyZonesAsked,
  type FutureCopiesAsked,
  type OccurrenceCopiesAsked,
  type CarryableFields,
  type CarryScope,
  type ExceptionsLoss,
  type ZoneCarry,
  type ZoneMove,
  removeOriginalAfterCopy,
  carvedOccurrenceKeptSentence,
} from '@aperio/shared';
import {
  createRunsInSteps,
  createsInSteps,
  colourSent,
  movesInSteps,
  eventWriteLeftover,
  originalKeptSentence,
  writeNeverLanded,
  seriesTailMayStand,
  seriesTailRemoved,
} from '@aperio/shared';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { deleteThisAndFuture } from '../state/deleteSeriesFromOccurrence';
import { seriesContent, type EventContent } from '../state/seriesContent';
import { useCalendarDefaultReminders } from '../state/useCalendarDefaultReminders';
import { useEventLocalReminders } from '../state/useEventLocalReminders';
import { useCancellationChoice } from '../state/useCancellationChoice';
import { useCalendarOwnAddress } from '../state/useCalendarOwnAddress';
import { useHeldOnImport } from '../state/useHeldOnImport';
import { useViewState } from '../state/viewStateContext';
import {
  deletedOrWaiting,
  followingDeletedOrWaiting,
  withWaiting,
} from '../state/waitingWords';
import { AttendeePicker } from './AttendeePicker';
import { ConfirmDialog } from './ConfirmDialog';
import { DeleteEventConfirm } from './DeleteEventConfirm';
import { ColorLabelSelect } from './ColorLabelSelect';
import { ConferenceSection } from './ConferenceSection';
import { MeetingControls } from './MeetingControls';
import { useStepWriteWait } from './useStepWriteWait';
import {
  allDayFormEndDate,
  applyDateTimeChange,
  dateInput,
  defaultNewEventTimes,
  isBirthdayEventId,
  isToBeCreated,
  selectableEventCalendars,
  timeInput,
  timesStand,
} from '@aperio/shared';
import {
  DEVICE_CLOCK,
  bothOn,
  clocksOf,
  onEdgeClocks,
  sameFieldClock,
  asTypedEnd,
  endsByDateOf,
  importedRule,
  seriesEndClockName,
  settledEnd,
  type FieldEndFacts,
  calendarZonesOf,
  calendarZoneFacts,
  changeClockField,
  deviceDefaultZone,
  clockFieldGaps,
  clockFieldLabel,
  deviceHint,
  deviceZoneName,
  fieldAt,
  fieldInstant,
  fieldsAt,
  savedSeries,
  remindersLostIn,
  newCalendarQuestion,
  prepareSavedMove,
  type Question,
  saveAnywayQuestion,
  type SavedMove,
  type SavedMoveForm,
  savedMoveKey,
  SeriesNotLoadedError,
  withReadExceptions,
  oneQuestion,
  importConfirmation,
  occurrenceAsAnswered,
  seriesAsAnswered,
  zoneSlotMoves,
  rowsWithMovedSlots,
  nextZoneAnswer,
  zoneChoiceEntry,
  zoneOffsets,
  listedZoneLabels,
  weekdayQuestion,
  DEVICE_CLOCK_ZONE_VIEW,
  answeredReference,
  appliedAnswer,
  deviceZoneFacts,
  edgeButtonLabel,
  edgeClocksOf,
  edgeListUnusable,
  edgeReadOnlyLine,
  edgeRefusedAnnouncement,
  edgeTitle,
  edgeUnchangedAnnouncement,
  edgeWaitAnnouncement,
  edgeZoneSentences,
  eventZoneFormOf,
  eventZoneView,
  keepRuleZoneQuestion,
  keepRuleZoneRefusedText,
  keepRuleZoneStep,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  pickEdgeZone,
  repeatClockSentence,
  switchEdgeZones,
  switchScopeZones,
  zoneChangesOf,
  zonePickAnnouncement,
  zoneScopeAnnouncement,
  occurrenceRepeatLine,
  repeatLeftBehind,
  scopeSwitchAnnouncement,
  zoneSaveRefusalText,
  zoneSaveStep,
  zoneSituationOf,
  type AskedClockChange,
  type ZoneUnanswered,
  type ClockFieldKey,
  type ClockFields,
  type EdgeClocks,
  type EventZoneEditor,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type RepeatClock,
  type RuleFacts,
  type SavedZones,
  type WeekdayQuestionText,
  type ZoneAnswer,
  type ZoneApplied,
  type ZoneEdge,
  type ZonePick,
  type ZonePickStep,
  type ZoneReference,
} from '@aperio/shared';
import {
  answeredRuleSetAt,
  cutoffDay,
  cutRuleSetAt,
  exceptionsAtSeriesTime,
  formInstants,
  isProviderOverride,
  isSeriesOccurrence,
  type LinkedTexts,
  movedTailRule,
  notedRuleStart,
  occurrenceIsoOf,
  occurrenceOfSeries,
  occurrenceWrite,
  openedCopy,
  openedWithLink,
  ownRuleScope,
  planSeriesSplit,
  readSeriesRows,
  ruleFramesOf,
  type RuleScopeFrame,
  type RuleSetAt,
  ruleSetAtIn,
  ruleStartDayOf,
  seriesFromCut,
  seriesIdOf,
  seriesMaybeShownTwice,
  seriesRuleScope,
  seriesTimesFromOccurrenceEdit,
  seriesZoneOf,
  tailSeriesFor,
  TailShiftRefusedError,
  wireInstant,
  writeSeriesSplit,
} from '@aperio/shared';
import { EventRsvp } from './EventRsvp';
import { TitleSuggestBox } from './TitleSuggestBox';
import {
  rankEventSuggestions,
  useTitleSuggestions,
} from '../state/useTitleSuggestions';
import { readLastUsedCalendar, writeLastUsedCalendar } from './lastUsedCalendar';
import { Modal } from './Modal';
import { ReadOnlyText } from './ReadOnlyText';
import { RecurrenceSelector } from './RecurrenceSelector';
import { RemindersEditor, type EditableReminder } from './RemindersEditor';
import { ZonePicker } from './ZonePicker';
import { SoundPrefField } from './SoundPrefField';
import { WeekdayQuestionDialog } from './WeekdayQuestionDialog';
import type { Reminder } from '../api/types';

/**
 * Event create / edit dialog.
 *
 * Phase 4a covers the core fields from DESIGN.md section 7.2: title
 * (required), start/end (date + time), all-day toggle, location,
 * description, calendar. Recurrence, color labels, reminders, attendees,
 * and video-conference links land in subsequent waves.
 *
 * Pass `event=null` to create a new event; pass an existing event to
 * edit it. The dialog handles both with the same form.
 */
/**
 * Pull the bare email out of an attendee entry. The AttendeePicker
 * stores catalog picks as `"Name <email>"`; free-form entries are the
 * email itself. Free/busy needs just the address.
 */
/** The rows that ride ON the event — a real reminder the provider stores and
 *  every other client of the calendar sees. The placement flag is Aperio's own
 *  bookkeeping and never goes on the wire. */
function attachedRows(rows: readonly EditableReminder[]): Reminder[] {
  return rows
    .filter((r) => r.attach !== false)
    .map(({ kind, sound }) => ({ kind, sound }));
}

/** The rows Aperio keeps for this event alone (migration 0043). */
function privateRows(rows: readonly EditableReminder[]): Reminder[] {
  return rows
    .filter((r) => r.attach === false)
    .map(({ kind, sound }) => ({ kind, sound }));
}

function attendeeEmail(entry: string): string {
  const angle = entry.match(/<([^>]+)>/);
  return (angle ? angle[1] : entry).trim();
}

/**
 * True when any of `slots` overlaps the `[startIso, endIso)` window.
 * Compared via epoch millis so it's robust to time-zone/format
 * differences between the form's ISO and the backend's UTC slots.
 */
function isBusyInWindow(
  slots: FreeBusySlot[],
  startIso: string,
  endIso: string,
): boolean {
  const ws = new Date(startIso).getTime();
  const we = new Date(endIso).getTime();
  return slots.some(
    (s) => new Date(s.start).getTime() < we && new Date(s.end).getTime() > ws,
  );
}

export interface EventDialogProps {
  isOpen: boolean;
  onClose: () => void;
  event: CalendarEvent | null;
  /** Pre-selected calendar when creating a new event. */
  defaultCalendarId?: string;
  /**
   * ISO date (YYYY-MM-DD or full ISO) used to pre-fill start/end when
   * creating a new event. The dialog drops the time component so the
   * defaults are "next full hour on that day". Ignored when editing.
   */
  defaultDate?: string;
  /** Pre-fill the start time (HH:mm) when creating — carries the quick-add's
   *  picked time over the "weitere Details" hand-off, so the editor keeps it
   *  instead of re-deriving its own default slot. Ignored when editing. */
  defaultTime?: string;
  /** Pre-fill the title when creating — carries the in-progress title over
   *  from the event quick-add's "weitere Details" hand-off. Ignored when
   *  editing. */
  defaultTitle?: string;
  /** When editing a recurring occurrence, the scope the up-front prompt
   *  resolved to. Seeds the editScope radios; absent ⇒ 'occurrence'. */
  initialScope?: EditScope;
  /** Someone else's meeting opened from a reminder of one occurrence (TODO
   *  A5): the series, showing that occurrence's times. Only while the meeting
   *  is locked; otherwise ignored. */
  shownOccurrence?: string;
  /** An earlier appointment to fill this one from — the quick-add's hand-off
   *  when the user picked one of its offers. Everything but the day travels;
   *  see `eventPrefillFrom`. Create only. */
  prefillFrom?: CalendarEvent | null;
  /** The caller chose `defaultCalendarId` deliberately, so `prefillFrom` must
   *  leave it alone. The quick-add sets it only when its picker was left on
   *  something other than the default it showed (decision 160). */
  targetPinned?: boolean;
  /** An appointment read from a file (DESIGN-file-import.md): the editor
   *  creates it as it stands, its day, its series and the series' gaps
   *  included. The calendar is the editor's own default, as for any new
   *  appointment: the picker is where the import goes. Create only. */
  importFrom?: ImportedEvent | null;
  /** What the import says beside it, as the dialog's first stop. */
  importNote?: string | null;
  /** Told once the imported appointment was created. */
  onImported?: (inPart?: boolean) => void;
}

interface FormState {
  title: string;
  calendarId: string;
  /** The start and the end (DESIGN-event-time-zone.md, Stufe 2): typed and
   *  shown each on the clock the core's view puts its edge on — its zone, or
   *  the device's clock — and holding a stored instant, to the second, while
   *  nobody typed in them. An all-day event uses their dates only, on the
   *  device's days, its end date inclusive. The form may keep them on the
   *  clocks they stood on before; the dialog reads them on the clocks the
   *  view names now (`onEdgeClocks`, keeping the instants). */
  fields: ClockFields;
  allDay: boolean;
  location: string;
  description: string;
  /** RRULE body (without "RRULE:" prefix), or null if non-recurring. */
  rrule: string | null;
  /** Color-label id, or null. */
  colorLabel: string | null;
  /** Each row says where it lives: `attach: true` rides ON the event (a real
   *  VALARM the provider stores and every other client of the calendar sees);
   *  `attach: false` is a reminder Aperio keeps for this event alone. See
   *  `EditableReminder` and migration 0043. */
  reminders: EditableReminder[];
  /** Free-form attendee strings (DESIGN.md §10.4). The
   *  AttendeePicker stores each pick from the contacts catalog
   *  as `"Name <email>"`; raw free-form entries (typed-in
   *  email addresses without a matching contact) round-trip
   *  verbatim. The adapter layer doesn't care about the format
   *  — it ships the array through to the source (CalDAV
   *  ATTENDEE, Graph attendees array, ...) as-is. */
  attendees: string[];
  /** The zones' state as the core answers it (DESIGN-event-time-zone.md,
   *  E9, H8): opened from the row (the whole series opened from an
   *  occurrence: from its series once loaded), then moved by each pick,
   *  switch (of the scope chosen in the form too) and answer. */
  zoneState: EventZoneState;
  /** What this session's changes are measured against (26a): the instants
   *  and the rule the form opened with, moved along by each answer
   *  (`answeredReference`). */
  zoneReference: ZoneReference;
  /** The series' exceptions as a zone change moved them; `null` while they
   *  are the stored ones. */
  exceptions: string[] | null;
  /** The answers of the core this session applied for a zone change, as one
   *  (`nextZoneAnswer`): the last one's start, rule and exceptions, and how
   *  far they moved the occurrences in all. A whole-series save measures the
   *  edit against the series as it leaves it (`zoneAppliedSeries`, question
   *  12 of stage 12), so the answer is never applied twice, and sends the
   *  shift (95a). `null` while no zone was changed with an answer. */
  zoneAnswer: ZoneAnswer | null;
  /** Where the last answer of the core put the start the fields hold
   *  (`ZoneApplied.baselineStart`), the start the form is measured against
   *  from then on: the answer's start on the series' own form, the
   *  occurrence's new place where the whole series opened from one of its
   *  occurrences. `null` while no answer moved it. */
  zoneBaseline: string | null;
  /** The form as it stood before the first answer for the whole series or
   *  its tail chosen in the form: a switch to another scope takes the
   *  answers back (H11, K8). `null` while no answer was given there. */
  zoneUnanswered: ZoneUnanswered | null;
}

/** Whether `form` still holds what the dialog last reset it to. */
function untouched(form: FormState, baseline: FormState | null): boolean {
  return baseline !== null && (form === baseline || JSON.stringify(form) === JSON.stringify(baseline));
}

/** The weekday question (15a, 138a), waiting for the picker to close and
 *  then shown: asked by a pick at an edge, at once, or by the save that
 *  settles a series' clock change a switch left (H9). */
type ZoneQuestionAsk = {
  text: WeekdayQuestionText;
  /** The question the core asked, as its step gives it. */
  question: AskedClockChange;
  /** The zone state and the fields the answer applies to. */
  state: EventZoneState;
  fields: ClockFields;
  /** The button that opened what asks, where the focus goes back to;
   *  `null` at a save, where it stays on Save. */
  trigger: RefObject<HTMLElement | null> | null;
  /** Whether the question shows: only once the picker has closed and the
   *  focus is back on its trigger. */
  shown: boolean;
} & (
  | {
      kind: 'pick';
      edge: ZoneEdge;
      step: Extract<ZonePickStep, { kind: 'picked' }>;
      /** The zone in effect as the button names it, said when nothing
       *  changes. */
      entry: string;
    }
  | { kind: 'save' }
);

/** Fields holding typed values, no instant: a new event's default slot, or an
 *  all-day event's days. */
function typedFields(
  clocks: EdgeClocks,
  start: { date: string; time: string },
  end: { date: string; time: string },
): ClockFields {
  return {
    startClock: clocks.start,
    endClock: clocks.end,
    start: { date: start.date, time: start.time, at: null },
    end: { date: end.date, time: end.time, at: null },
  };
}

/** The fields of a stored event on the device's clock: a timed one holds its
 *  instants, an all-day one its days, the end inclusive. */
function storedFields(start: string, end: string, allDay: boolean): ClockFields {
  if (!allDay) return fieldsAt(start, end, DEVICE_CLOCK);
  const from = new Date(start);
  const to = new Date(end);
  return typedFields(
    bothOn(DEVICE_CLOCK),
    { date: dateInput(from), time: timeInput(from) },
    { date: allDayFormEndDate(from, to), time: timeInput(to) },
  );
}

/** The zone form and its view for a state of the form, as the latest render
 *  reads them: the updaters ask it for the clocks their fields stand on.
 *  `formOf` is `null` only before the first render sets it. */
interface ZoneReader {
  formOf: (form: FormState) => EventZoneForm | null;
  viewOf: (form: FormState) => EventZoneView;
}

/**
 * `next`, after a switch from `prev` of the calendar, all-day, the repeat or
 * a prefill (H8): it always goes through, with the zones' state and the
 * fields as the core moves them, read first on the clocks `prev`'s view
 * names, where the dialog showed them. A clock change of the series it
 * leaves is settled by the save. `repeatClock` names which of H2's sentences
 * the switch says, where the repeat moved the fields' clock.
 */
function switchedForm(
  prev: FormState,
  next: FormState,
  zones: ZoneReader,
): { form: FormState; repeatClock: RepeatClock | null } {
  const shown = onEdgeClocks(prev.fields, edgeClocksOf(zones.viewOf(prev)));
  const from = zones.formOf(prev);
  const to = zones.formOf(next);
  const switched =
    from === null || to === null ? null : switchEdgeZones(from, zoneSituationOf(to), shown);
  if (switched === null) return { form: { ...next, fields: shown }, repeatClock: null };
  return {
    form: { ...next, zoneState: switched.state, fields: switched.fields },
    repeatClock: switched.repeatClock,
  };
}

/**
 * Scope of edit/delete when the user opened a single occurrence of a
 * recurring series. `series` mutates the master row (and therefore
 * every future occurrence); `occurrence` adds the original date to
 * the series' EXDATE list and either creates an override standalone
 * event (edit) or simply skips that date (delete).
 */
type EditScope = 'series' | 'occurrence' | 'this_and_future';

/** The answers a save carries into the submit it starts: the loss question's
 *  yes, and the yes to "Trotzdem speichern?", with the series it was asked
 *  about — that is what is written. */
interface SaveConsent {
  acceptsLoss?: boolean;
  savesAnyway?: boolean;
  moved?: SavedMove<CalendarEvent>;
}

/** How each scope is named in the form, and in the dialog's title. */
const SCOPE_LABEL_KEY = {
  occurrence: 'dialogs.event.scope.occurrence',
  this_and_future: 'dialogs.event.scope.thisAndFuture',
  series: 'dialogs.event.scope.series',
} as const satisfies Record<EditScope, string>;
const SCOPE_TITLE_KEY = {
  occurrence: 'dialogs.event.editTitleScope.occurrence',
  this_and_future: 'dialogs.event.editTitleScope.thisAndFuture',
  series: 'dialogs.event.editTitleScope.series',
} as const satisfies Record<EditScope, string>;

/** True when the id carries the synthetic `@ISO` suffix from `expandEvent`. */
/**
 * One field of a locked invitation (77a): the form's own label, and the value
 * as text a screen reader reaches with Tab.
 *
 * A read-only input, never `disabled` — a disabled control is skipped by the
 * reading cursor, and the value is exactly what the user opened the dialog to
 * hear.
 */
function ReadOnlyField({ label, value }: { label: string; value: string }) {
  return (
    <label className="form__field">
      <span className="form__label">{label}</span>
      <input type="text" readOnly value={value} />
    </label>
  );
}

/**
 * A failure that is said on screen, focused, with only Close (decision 210):
 * a new series may stand, and saving again would create another.
 */
class CloseOnlyNotice extends Error {}

export function EventDialog({
  isOpen,
  onClose,
  event,
  defaultCalendarId,
  defaultDate,
  defaultTime,
  defaultTitle,
  initialScope,
  shownOccurrence,
  prefillFrom,
  targetPinned,
  importFrom,
  importNote,
  onImported,
}: EventDialogProps) {
  const { t, i18n } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const { openEventGroupCarry, openSendInvitation, invalidateData } = useDialogState();
  const { calendars, colorLabels, selectedCalendarIds } = useCalendarStore();
  const { showHiddenCalendarTargets, timeStepMinutes } = useViewState();

  const isEdit = event !== null;
  // 77a: someone else's meeting, on a provider that takes only this account's
  // own reply and reminders. Read from the calendar the row came FROM, never
  // the one the form points at: a locked invitation has no calendar picker.
  const readCalendar = calendars.find((c) => c.id === event?.calendar_id);
  const locked = isEdit && invitationLocked(readCalendar, event);
  // An appointment on a calendar Aperio cannot write to (an iCal
  // subscription, a share read-only to this account) opens to be read, like
  // someone else's invitation: its fields as the provider has them, and only
  // what Aperio keeps itself — the private reminders and the colour — to
  // change. Nothing is written to the provider (Toni, 2026-11-23).
  const viewOnly = isEdit && !locked && readCalendar?.read_only === true;
  // Either way the form is the provider's row, shown and not edited.
  const asReceived = locked || viewOnly;
  // Someone else's meeting opened from the reminder of one occurrence shows
  // that occurrence's times, as on the phone (EventEditorModal). Only while it
  // is locked: the form is read-only then, and the save writes the provider's
  // row with its reminders and nothing else, so the times shown move nothing.
  // An editable series seeded this way and saved would move to that day.
  const formSource = useMemo(
    () =>
      asReceived && event?.recurrence != null && shownOccurrence != null
        ? occurrenceOfSeries(event, shownOccurrence)
        : event,
    [asReceived, event, shownOccurrence],
  );
  // A day of a locked invitation, written out. The editable form shows a
  // date control; there is none here, so the value says the date in words.
  const readOnlyDay = (dayKey: string): string => {
    const date = new Date(`${dayKey}T00:00:00`);
    const text = Number.isNaN(date.getTime()) ? dayKey : fmt.format(date, 'PPP');
    return form.allDay
      ? t('dialogs.event.invitation.allDayValue', { date: text })
      : text;
  };
  // Stable id for the attendees-picker label — used as the
  // combobox's `aria-labelledby` so the input announces "Teilnehmer,
  // Combobox" with the right name on every screen reader.
  const attendeesLabelId = useId();
  // The message under a time its clock skips, which the time field names as
  // its description.
  const startGapId = useId();
  const endGapId = useId();

  // Per-calendar default reminders (Settings → Kalender). The point of
  // these is to mirror iOS's "Standard-Hinweise", which iOS applies
  // locally instead of writing into the VEVENT body — so iCloud sends
  // us events with `reminders: []` and we re-overlay the user's chosen
  // calendar default at form-init time. The overlay is intentionally
  // confined to this dialog (not the wire layer) so opening + saving
  // an iCloud event without touching anything doesn't silently promote
  // the calendar default into a per-event VALARM on the server.
  const dialogCalendarId = event?.calendar_id;
  const calendarIdsForDefaults = useMemo(
    () => (dialogCalendarId ? [dialogCalendarId] : []),
    [dialogCalendarId],
  );
  const { getDefaultsFor } = useCalendarDefaultReminders(
    calendarIdsForDefaults,
  );

  // Only an ATTACHED default belongs in these rows. The core skips it as soon
  // as the event carries reminders of its own (`effective_reminders`), so the
  // row the user edits here really is the one that fires. An entry that stays
  // in Aperio fires ON TOP of the event's own reminders instead, so showing it
  // as an editable row would lie: changing 15 to 30 would not move it, it
  // would add a second reminder at 30 and leave the 15 ringing. That entry
  // belongs to the calendar, and the settings page says so.
  const attachedDefaultsFor = useCallback(
    (calendarId: string) =>
      getDefaultsFor(calendarId).filter((d) => d.attach === true),
    [getDefaultsFor],
  );

  // This event's PRIVATE reminders — the ones Aperio keeps and tells no
  // provider about. They are not part of the event, so they arrive separately
  // and are merged into the same rows, each marked as what it is.
  const privateSeed = useEventLocalReminders(
    dialogCalendarId ?? null,
    event ? seriesIdOf(event) : null,
  );

  // True when the form's `reminders` slot was filled from the
  // calendar's default rather than from the event itself. Used by the
  // submit path to send `[]` instead of the defaults — keeps the wire
  // pure unless the user explicitly touches the reminders editor.
  const remindersWereFromDefault =
    isEdit &&
    event !== null &&
    (event.reminders ?? []).length === 0 &&
    attachedDefaultsFor(event.calendar_id).length > 0;

  // Read once: the editor is not reopened on another file without closing.
  const imported = !isEdit ? (importFrom ?? null) : null;
  const initialState = useMemo<FormState>(() => {
    const fresh = buildInitialState(
      formSource,
      defaultCalendarId,
      defaultDate,
      defaultTime,
      defaultTitle,
      calendars,
      selectedCalendarIds,
    );
    // An appointment from a file is the form, all but the calendar.
    const base = imported ? formFromImport(imported, fresh.calendarId) : fresh;
    // The event's private reminders sit in the same list, marked as the kind
    // that never reaches the provider. They are the user's decision about this
    // appointment just as much — the difference is only who else gets told.
    const privateRows: EditableReminder[] = privateSeed.reminders.map(
      ({ kind, sound }) => ({ kind, sound, attach: false }),
    );
    if (remindersWereFromDefault && event) {
      return {
        ...base,
        // The placement flag is the calendar's business, never an event's:
        // only the reminder itself is shown (and, once touched, sent).
        // On an all-day appointment as the planner rings a default: whole days
        // at the day-start time (TODO B7 222), so the row says what happens.
        reminders: [
          ...attachedDefaultsFor(event.calendar_id).map(({ kind, sound }) => ({
            kind: event.all_day ? allDayDefaultKind(kind) : kind,
            sound,
            attach: true,
          })),
          ...privateRows,
        ],
      };
    }
    return { ...base, reminders: [...base.reminders, ...privateRows] };
  }, [
    event,
    formSource,
    imported,
    defaultCalendarId,
    defaultDate,
    defaultTime,
    defaultTitle,
    calendars,
    selectedCalendarIds,
    remindersWereFromDefault,
    attachedDefaultsFor,
    privateSeed.reminders,
  ]);

  // The series this editor's saves renamed or moved, so the offer to carry
  // looks the group up where the save left it.
  const savedIdChanges = useRef<SavedEventIdChange[]>([]);
  useEffect(
    () =>
      onSavedEventIdChange((change) => {
        savedIdChanges.current.push(change);
      }),
    [],
  );

  /**
   * Offer to carry a saved edit to the group's other copies.
   *
   * Silent when the event is in no group, when nothing that travels changed,
   * or when every other copy is read-only — a dialog that can only say "there
   * is nothing to do" is worse than no dialog. The editor closes first: the
   * question is about what happens NEXT, and stacking it over the editor it
   * came from is how focus ends up somewhere nobody asked for.
   */
  // "Send the invitation now?" after a save that has something to tell the
  // guests of a meeting invited by file (E11), and first a cancellation to
  // the guests it removed (stage 7). Closes the editor first, as the carry
  // does, and says whether it asked.
  const offerInvitation = useCallback(
    (before: CalendarEvent | null, landed: CalendarEvent): boolean => {
      const send = sendsAfterSave(landed, before);
      if (!send) return false;
      onClose();
      openSendInvitation(send);
      return true;
    },
    [onClose, openSendInvitation],
  );
  // One occurrence of a series invited by file, changed: the guests hear of
  // it by an update of the series, whose file carries the changed occurrence
  // (stage 7). A guest taken off it gets its cancellation first, and a
  // series without it in the update. Nothing where the change left the
  // series (an occurrence Exchange detached is a meeting of its own). The
  // zones the save wrote count against the row's (E14).
  const occurrenceUpdate = useCallback(
    (
      before: CalendarEvent,
      landed: CalendarEvent,
      written: { tzid: string | null; end_tzid: string | null },
    ): InvitationSendOffer<CalendarEvent> | null =>
      // A guest taken off this occurrence alone gets its cancellation first.
      occurrenceUpdateOffer(
        landed,
        before,
        isSeriesOccurrence(landed),
        before,
        occurrenceIsoOf(before),
        written,
      ),
    [],
  );
  const offerToCarry = useCallback(
    async (
      saved: CalendarEvent,
      next: CalendarEvent,
      scope: CarryScope = 'series',
      occurrence?: string | null,
      // What the user SAVED, when the row that came back differs from it: an
      // Exchange exception detached as a single takes what the user did not
      // touch from its own copy (decision 106), and that is not a change of
      // theirs to offer the other copies.
      edited: CalendarEvent = next,
      // A save that moved the series onto another zone (stage 13), or its
      // tail (3.9d-2): the zone is named first among the changes (143a), and
      // each copy is asked of the core how it takes it before the offer
      // opens, a tail's copy from its own cut.
      zoneMove: ZoneMove | null = null,
      // "Send the invitation now?", asked once the carry question is answered
      // (E11; review round 1, finding 17).
      followUp: InvitationSendOffer<CalendarEvent> | null = null,
    ): Promise<boolean> => {
      const fieldsOf = (ev: CalendarEvent): CarryableFields => {
        // The event's own zones travel in every scope: "Ganze Serie" (a
        // single's save is one, 3.9a: E12, E7, T10), "Nur diesen Termin"
        // (3.9c: K5, E11, K12) and "Diesen und alle folgenden" (3.9d: E7,
        // T10, K12 in the tail).
        const zone = carriedZoneOf(ev, calendars.find((c) => c.id === ev.calendar_id));
        return {
          title: ev.title,
          start: ev.start,
          end: ev.end,
          all_day: ev.all_day,
          location: ev.location,
          description: ev.description,
          ...(zone ? { zone } : {}),
        };
      };
      try {
        // Where the save left the series: a provider may hand it back under a
        // new id (Exchange's ChangeKey), and the hosts move its membership
        // there at once. Asked under the old id, a grouped Exchange event was
        // never offered the carry (Toni's manual round, 2026-11-28).
        const keys = savedSeriesKeys(saved, savedIdChanges.current);
        const held = groupHolding(await eventGroupsForEvents(keys), keys);
        if (!held) return false;
        const { group, anchor } = held;
        // After a zone move the edit is measured against the series as its
        // zone answers left it, as the save measured it: a start the answer
        // moved is no change of the user's, and the copies take it with the
        // zone. Only a move made after the choice is named as Start.
        const stood: CarryableFields = zoneMove
          ? {
              ...fieldsOf(saved),
              start: zoneMove.appliedStart,
              end: new Date(
                Date.parse(zoneMove.appliedStart) +
                  (Date.parse(saved.end) - Date.parse(saved.start)),
              ).toISOString(),
              zone: { tzid: zoneMove.anchorBefore.tzid, end_tzid: zoneMove.anchorBefore.endTzid },
            }
          : fieldsOf(saved);
        const repeats = Boolean(edited.recurrence?.rrule);
        const becameSeries = repeats && !saved.recurrence?.rrule;
        const own = fieldsOf(edited);
        // A single that became a series is measured on the clocks it stood
        // and stands on (E10): the zone the save gave it is the device's
        // clock it stood on already (H2), no change to carry; another, UTC's
        // among them, is one. Where its calendar cannot store the device's
        // zone (22a) or its zones are only read (H4), the save gave none.
        const savedZone = deviceZoneName();
        const zonesRead = saved.zones_read_only === true && saved.calendar_id === edited.calendar_id;
        const zones = zonesAroundSave({
          before: stood.zone ?? undefined,
          after: own.zone ?? undefined,
          becameSeries: becameSeries && !zoneMove,
          deviceZone: savedZone,
          defaultZone: zonesRead
            ? null
            : (deviceDefaultZone(
                calendarZoneFacts(calendars.find((c) => c.id === edited.calendar_id)),
                deviceZoneFacts(savedZone, []),
              ).zone ?? null),
        });
        const before: CarryableFields = zones.before ? { ...stood, zone: zones.before } : stood;
        const after: CarryableFields = zoneMove
          ? {
              ...own,
              zone: { tzid: zoneMove.anchorAfter.tzid, end_tzid: zoneMove.anchorAfter.endTzid },
            }
          : zones.after
            ? { ...own, zone: zones.after }
            : own;
        const plan = planCarry(
          group,
          anchor,
          before,
          after,
          (id) => {
            const cal = calendars.find((c) => c.id === id);
            return cal != null && !cal.read_only;
          },
          (_cal, ev) => ev,
        );
        if (!worthCarrying(plan)) return false;
        // Each copy as it is now, asked how it takes the zone, before the
        // offer opens: the offer leaves out the copies already right and names
        // the ones that cannot take it (146a). A copy whose read fails has no
        // verdict and counts as one to write; the carry reads it again.
        let zoneVerdicts: Record<string, ZoneCarry> | null = null;
        if (scope === 'series' && zoneMove && plan.changed.includes('start_zone')) {
          const today = new Date().toISOString();
          const verdicts = new Map<string, ZoneCarry>();
          for (const target of plan.targets) {
            try {
              const copy = await getEventById(target.event_id, target.calendar_id);
              if (copy == null) continue;
              verdicts.set(
                carryTargetKey(target),
                zoneVerdictFor(
                  zoneMove,
                  copy,
                  calendars.find((c) => c.id === target.calendar_id),
                  today,
                ),
              );
            } catch {
              // No verdict: the carry reads this copy again.
            }
          }
          // Every copy already stands as the series does and nothing else
          // changed: there is nothing to ask.
          if (zoneOffer(plan, verdicts).silent) return false;
          zoneVerdicts = Object.fromEntries(verdicts);
        }
        // The event's own zones changed, or it got times of day (3.9a): each
        // copy as it is now, asked how it takes them, before the offer
        // opens, as for a series' zone above.
        let copyZones: CopyZonesAsked | null = null;
        if (asksCopyZones(scope, plan, after, zoneMove)) {
          const question = { repeats, becameSeries };
          const verdicts = await copyZonesBeforeOffer({
            plan,
            after,
            question,
            calendarOf: (id) => calendars.find((c) => c.id === id),
            read: getEventById,
            device: deviceZoneFacts(deviceZoneName(), []),
          });
          if (copyZonesOffer(plan, new Map(Object.entries(verdicts)), after).silent) return false;
          copyZones = { question, verdicts };
        }
        // "Nur diesen Termin" (3.9b): what it does to each copy, asked
        // before the offer opens, so that it names a copy with no occurrence
        // there once (K11). The slot is where the series' rule put it, so the
        // series says whether it names a day (`seriesAllDayOf`).
        let occurrences: OccurrenceCopiesAsked | null = null;
        if (scope === 'occurrence' && occurrence) {
          const slot = occurrence;
          occurrences = await occurrenceCopiesBeforeOffer({
            plan,
            slot,
            slotAllDay: await seriesAllDayOf(saved, getEventById),
            before,
            after,
            calendarOf: (id) => calendars.find((c) => c.id === id),
            read: getEventById,
            rowsOf: async (copy) => (await readSeriesRows(copy, getSeriesRows)).rows,
            device: deviceZoneFacts(deviceZoneName(), []),
          });
          // Every copy's occurrence stands on the zones already and nothing
          // else changed: there is nothing to ask (3.9c).
          if (occurrenceOffer(plan, occurrences, after).silent) return false;
        }
        // "Diesen und alle folgenden" (3.9d): what it does to each copy from
        // the cut, asked before the offer opens, so that it names a copy with
        // no occurrence from there, or whose rule cannot move, once, and the
        // ones that do not get the zones with their reason. A zone picked for
        // the tail is asked of each copy from its own cut (K5, K8, K13).
        // Every other copy is cut all the same, so there is always something
        // to ask.
        let future: FutureCopiesAsked | null = null;
        if (scope === 'future' && occurrence) {
          const cutoffIso = occurrence;
          future = await futureCopiesBeforeOffer({
            plan,
            cutoffIso,
            before,
            after,
            repeats,
            zoneMove,
            calendarOf: (id) => calendars.find((c) => c.id === id),
            read: getEventById,
            rowsOf: async (copy) => (await readSeriesRows(copy, getSeriesRows)).rows,
            today: new Date().toISOString(),
            device: deviceZoneFacts(deviceZoneName(), []),
          });
        }
        // An occurrence edit and a "this and all following" edit both leave a
        // NEW row behind, outside the group. The copies the carry makes are
        // outside it too, so they are tied to this one afterwards — otherwise
        // the appointment the user just made one row would be four again from
        // that point on.
        // Not for a row whose id carries `::rid::`: that is a provider-side
        // override, every group lookup resolves such a row through
        // `seriesIdOf` to its MASTER, and a member registered under the
        // composite id could never be matched by anything. The copies' new
        // rows are still tied to each other.
        const successor =
          scope === 'series' || seriesIdOf(next) !== next.id
            ? null
            : {
                calendar_id: next.calendar_id,
                event_id: next.id,
                title: next.title,
                starts_at: next.start,
              };
        // CLOSE FIRST, then ask. The editor's own `onClose` pops the top frame,
        // and pushing before it meant popping the question instead of the
        // editor: the dialog never appeared and the editor stayed open — stage
        // 2 did nothing at all on this platform.
        onClose();
        openEventGroupCarry({
          group,
          anchor,
          before,
          after,
          scope,
          occurrence,
          successor,
          // A series' zone move goes with the verdicts it was asked of; a
          // tail's with what its cut does to each copy (3.9d-2).
          zoneMove: zoneVerdicts || future ? zoneMove : null,
          zoneVerdicts,
          copyZones,
          occurrences,
          future,
          followUp,
        });
        return true;
      } catch {
        // The grouping lookup is bookkeeping beside a save that already
        // succeeded; failing it must not report the save as failed.
        return false;
      }
    },
    [calendars, onClose, openEventGroupCarry],
  );


  const [form, setForm] = useState<FormState>(initialState);
  const formRef = useRef(form);
  formRef.current = form;
  /** The zone form and its view for a state of the form, as the latest render
   *  reads them (set below, once the series is known). */
  const zoneRef = useRef<ZoneReader>({
    formOf: () => null,
    viewOf: () => DEVICE_CLOCK_ZONE_VIEW,
  });
  // Whether the calendar picked holds the imported appointment already (I4),
  // asked again whenever the pick changes: then it is created as a copy.
  const importedAlone = useMemo(() => (imported ? [imported] : []), [imported]);
  const importCalendar = calendars.find((c) => c.id === form.calendarId);
  const importHeld = useHeldOnImport(
    imported ? form.calendarId : '',
    importedAlone,
    importCalendar?.keeps_uid,
  );
  const importIsHeld = importHeld.status === 'known' && importHeld.held.has(0);
  const importCalendarName = importCalendar?.name ?? '';
  // That the calendar holds it already, or cannot tell, is asked on
  // "Anlegen" (`importConfirmation`; Toni, 2026-11-30), not said here.
  // Whose the imported appointment is, as the calendar picked tells (I6): the
  // account's own meeting is a new appointment; someone else's an invitation
  // the calendar keeps — shown as the file has it, locked like a received one,
  // and locked too while it is still asked — or sets aside, the account's own
  // without its people.
  const importOwn = useCalendarOwnAddress(form.calendarId, !!imported?.organizer?.trim());
  const importAs = useMemo(
    () => (imported ? importInto(importOwner(imported, importOwn), importCalendar) : null),
    [imported, importOwn, importCalendar],
  );
  const importLocked = importAs?.kind === 'invitation' || importAs?.kind === 'checking';
  // The content as it came: the invitation lock adds to the provider's own.
  const fieldsLocked = asReceived || importLocked;
  const importAsNote =
    imported && importAs ? importIntoSentence(imported, importAs, importCalendarName, t) : null;
  const saidImportAsNote = useRef<string | null>(null);
  useEffect(() => {
    if (importAsNote && saidImportAsNote.current !== importAsNote) announce(importAsNote);
    saidImportAsNote.current = importAsNote;
  }, [importAsNote, announce]);
  // Where the lock comes on or off after the editor opened (the owner check
  // answers after the first render), each locked field is replaced by its
  // editable twin or back: the one that had focus leaves the page, and focus
  // would fall out of the dialog onto the body, where the screen reader
  // leaves the dialog's application mode. It goes to the title instead, the
  // first field, which every such swap replaces.
  const titleArea = useRef<HTMLDivElement>(null);
  const lockedBefore = useRef(fieldsLocked);
  useLayoutEffect(() => {
    if (lockedBefore.current === fieldsLocked) return;
    lockedBefore.current = fieldsLocked;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    titleArea.current
      ?.querySelector<HTMLElement>('input, textarea, select, [tabindex="0"]')
      ?.focus({ preventScroll: true });
  }, [fieldsLocked]);
  // Someone else's meeting, as the notice rules read it: nobody to offer to
  // tell, as for a received invitation. An appointment on a calendar Aperio
  // cannot write to reads the same: nothing saved there reaches anyone, so
  // neither "Notify attendees" nor the way the invitations go is offered.
  const noticeOriginal = useMemo(
    () =>
      event
        ? viewOnly
          ? { ...event, organized_elsewhere: true }
          : event
        : importLocked
          ? { organized_elsewhere: true }
          : null,
    [event, importLocked, viewOnly],
  );
  /** The way in the form last followed (`importAs`). */
  const importAsApplied = useRef<string | null>(null);
  // The defaults of the calendar a NEW appointment is heading for. A second
  // read, because the one above is keyed to the OPENED event and has to exist
  // before `initialState` does — while this one follows the calendar picker.
  const createTargetIds = useMemo(
    // No calendar yet (a cold open, before the catalog lands) means nothing to
    // ask about — an empty id would send a read for `calendar..defaultReminders`.
    () => (isEdit || !form.calendarId ? [] : [form.calendarId]),
    [isEdit, form.calendarId],
  );
  const { getDefaultsFor: getCreateDefaultsFor } =
    useCalendarDefaultReminders(createTargetIds);
  // Whether the appointment lives on a calendar only Aperio reads. A local
  // calendar has no other client to tell, so "attached" and "only in Aperio"
  // would mean the same thing there and the choice is not offered.
  const targetIsLocal =
    (calendars.find((c) => c.id === form.calendarId)?.account_id ?? 'local') ===
    'local';

  /**
   * Earlier appointments with this name, offered while a NEW one is typed.
   *
   * Only while creating: opening an existing event and touching its title must
   * not offer to overwrite it with an older version of itself.
   */
  const titleMatches = useTitleSuggestions(form.title, 'events', !isEdit && isOpen);
  const titleOptions = useMemo(
    () =>
      offerOptions(
        rankEventSuggestions(titleMatches, form.title, offerUsable(calendars)),
        (e) => e.calendar_id,
        calendars,
        (name) => t('suggestions.hintReadOnly', { name }),
      ),
    [titleMatches, form.title, calendars, t],
  );
  /**
   * Fill the editor from an earlier appointment.
   *
   * Split out from the suggestion list because the QUICK-ADD hands one in
   * too: picking an offer there opens this editor already filled, instead of
   * filling a one-line capture form the user then has to expand anyway.
   */
  const applyEventPrefill = useCallback(
    (source: CalendarEvent, opts: { keepCalendar?: boolean } = {}): string | null => {
      const fill = eventPrefillFrom(source);
      // Where it goes: the offer's calendar, unless the caller pinned one or
      // that calendar cannot take a new appointment. Decided ONCE, out here,
      // because the answer also has to be said out loud — see below.
      const target = prefillTarget(
        fill.calendar_id,
        calendars,
        opts.keepCalendar === true,
      );
      setForm((prev) => {
        const filled: FormState = {
          ...prev,
          title: fill.title,
          description: fill.description ?? '',
          location: fill.location ?? '',
          allDay: fill.all_day,
          // A new event's end is the day it reaches on the earlier one's
          // clock, settled on its calendar, and spelled when it is saved
          // (`asTypedEnd`, `settledEnd`; DESIGN-series-time-zone.md, 141a).
          rrule: asTypedEnd(
            fill.rrule,
            {
              start: source.start,
              allDay: source.all_day,
              tzid: seriesZoneOf(source),
            },
            endsByDateOf(calendars.find((c) => c.id === source.calendar_id)),
          ),
          colorLabel: fill.color_label,
          reminders: (fill.reminders as Reminder[]).map((r) => ({ ...r, attach: true })),
          attendees: fill.attendees,
          // The calendar the earlier appointment lived on — unless the caller
          // pinned one. Accepting an offer in this editor's own title field
          // never pins, so there the old calendar travels; the quick-add pins
          // only when the user actually picked something there instead of
          // leaving its default.
          calendarId: target.kind === 'offer' ? target.id : prev.calendarId,
        };
        // The DAY stays exactly as it was — it is what makes this a new
        // appointment, and it came from wherever the user opened the editor.
        // The filled form is a switch (H8): the fields go where the core
        // puts them, as a switch of all-day, the repeat or the calendar would
        // take them; nothing chosen about the zone changes. Only the LENGTH
        // travels, laid onto that day on that clock.
        const moved = switchedForm(prev, filled, zoneRef.current).form;
        if (fill.all_day) return moved;
        const { startClock, endClock } = moved.fields;
        const start = fieldInstant(moved.fields.start, startClock);
        if (start.kind !== 'at') return moved;
        const end = new Date(Date.parse(start.at) + fill.durationMinutes * 60_000);
        if (Number.isNaN(end.getTime())) return moved;
        return { ...moved, fields: { ...moved.fields, end: fieldAt(end.toISOString(), endClock) } };
      });
      // The offer named a calendar and the editor is not going to use it.
      //
      // Refusing is right (a read-only calendar rejects the write); refusing
      // quietly is not. The editor then opened on the calendar it already had
      // — usually the first in the list — with nothing explaining why it
      // disagreed with the offer. So the note names both calendars, sits
      // under the picker, and is RETURNED: the caller says it with the
      // announcement of the fill itself (decision 161).
      const kept = calendars.find((c) => c.id === formRef.current.calendarId)?.name;
      const note =
        target.kind === 'readOnly'
          ? kept
            ? t('dialogs.event.prefillCalendarReadOnlyInto', {
                calendar: target.name,
                target: kept,
              })
            : t('dialogs.event.prefillCalendarReadOnly', { calendar: target.name })
          : target.kind === 'unknown'
            ? kept
              ? t('dialogs.event.prefillCalendarUnknownInto', { target: kept })
              : t('dialogs.event.prefillCalendarUnknown')
            : null;
      setPrefillCalendarNote(note);
      // Attendees came along, so the invitation toggle goes OFF. Filling a
      // form from something you wrote once is not the same as deciding to
      // email eight people about it, and that decision has to stay the user's
      // — the toggle is right there, and it is announced.
      if (fill.attendees.length > 0) setNotifyAttendees(false);
      // The reminders came from a real earlier event, so they are the user's
      // own and must be written as such — not treated as the calendar default
      // the editor would otherwise send as an empty list.
      setKeepRemindersAsDefault(false);
      return note;
    },
    [calendars, t],
  );

  const acceptTitleSuggestion = useCallback(
    (key: string) => {
      // By container AND id: the same id can sit in two calendars.
      const source = findOffer(titleMatches, key, (e) => e.calendar_id);
      return source ? applyEventPrefill(source) : null;
    },
    [titleMatches, applyEventPrefill],
  );

  const [error, setError] = useState<string | null>(null);
  /**
   * A split that is written while cutting the old series short may not have
   * reached the provider (decisions 145 and 146): what the editor says in
   * place of the form, and what closing it goes on to — the other copies, or
   * away. Everything is saved; the sentence is the one thing left to take in,
   * so it stays on screen, focused, until the user closes it.
   */
  const [splitNotice, setSplitNotice] = useState<{
    sentence: string;
    proceed: () => Promise<void>;
  } | null>(null);
  // The "please wait" dialog over the form while a series is created in
  // steps (decisions 227, 265).
  const { waitDialog, wait, readWait } = useStepWriteWait();
  const splitNoticeRef = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (splitNotice) splitNoticeRef.current?.focus();
  }, [splitNotice]);
  /**
   * A save of a series that would make the provider drop occurrences the user
   * changed or deleted on their own (decisions 243-253): the adapter sent
   * nothing and said what would be lost, and this asks. Yes submits the same
   * form again with the consent, handed to that one submit only.
   */
  const [lossAsk, setLossAsk] = useState<ExceptionsLoss | null>(null);
  // "Trotzdem speichern?": what the calendar cannot store, asked before the
  // save (`saveAnywayQuestion`); the consents of the submit that asked are
  // carried on by the loss question's yes.
  const [saveAsk, setSaveAsk] = useState<{
    title: string;
    message: string;
    confirm: string;
    /** Where „Nein“ puts the focus: the button that chooses what the
     *  question was about (the zone's), `null` to leave it on Save. */
    trigger: RefObject<HTMLElement | null> | null;
  } | null>(null);
  const lastConsentRef = useRef<SaveConsent>({});
  /** The question before a switch the provider answers with a cancellation
   *  (`switchConfirmation`), while it is open. */
  const [wayConfirm, setWayConfirm] = useState<{
    key: string;
    values: Record<string, string>;
  } | null>(null);
  // The save the question was asked about, as it went out: the yes answers
  // that save and no other (the fields stay editable while it is on its way).
  const askedSaveRef = useRef<string | null>(null);
  const lossQuestion = lossAsk && exceptionsLossQuestion(lossAsk, form.title.trim(), t);
  // Closing the notice goes on — once. It stays until the dialog closes or the
  // carry replaces it, so the form never comes back in between with a live
  // Save and the cursor on nothing.
  const leavingNotice = useRef(false);
  // Whether the editor is still open: a save the user walked away from must
  // not put a notice into a dialog that is gone, or into the next one opened.
  const shownRef = useRef(isOpen);
  useEffect(() => {
    shownRef.current = isOpen;
    return () => {
      shownRef.current = false;
    };
  }, [isOpen]);
  /** Why the offer's calendar was not adopted, when it was not. Rendered
   *  beside the picker AND announced — a sighted user sees the disagreement
   *  and needs the reason just as much. */
  const [prefillCalendarNote, setPrefillCalendarNote] = useState<string | null>(
    null,
  );
  const [submitting, setSubmitting] = useState(false);
  // Flips to `false` the moment the user touches the reminders editor.
  // While still `true` on submit, the dialog sends an empty reminders
  // list — the calendar default stays a default and isn't silently
  // promoted to a per-event VALARM the user never asked for.
  const [keepRemindersAsDefault, setKeepRemindersAsDefault] = useState(
    remindersWereFromDefault,
  );
  // Whether the user touched the reminders editor at all. A NEW appointment
  // saved without a touch made no reminder choice, so the host may write the
  // calendar's default reminders into it (the calendar's "attach" mode); an
  // emptied list after a touch is a choice — "no reminder" — and stays so.
  const remindersTouchedRef = useRef(false);
  // The calendar's attached defaults stand in for an appointment with no
  // reminders of its own, rounded to whole days while it is all-day (TODO B7
  // 222). Switched between all-day and timed while they are untouched, they
  // follow, so the rows keep saying how the default rings; the private rows
  // beside them stay as they are.
  useEffect(() => {
    if (!isEdit || !event || !keepRemindersAsDefault || remindersTouchedRef.current) return;
    const attached = attachedDefaultsFor(event.calendar_id).map(({ kind, sound }) => ({
      kind: form.allDay ? allDayDefaultKind(kind) : kind,
      sound,
      attach: true,
    }));
    setForm((prev) => {
      const next = [...attached, ...prev.reminders.filter((r) => r.attach === false)];
      return JSON.stringify(next) === JSON.stringify(prev.reminders)
        ? prev
        : { ...prev, reminders: next };
    });
    // Only the switch moves them; the rest is read as it stands then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [form.allDay]);
  // "Notify attendees": defaults ON. Only meaningful (and only shown) when
  // the calendar supports server-side scheduling AND the event has
  // attendees; on submit we gate the wire flag on those too.
  const [notifyAttendees, setNotifyAttendees] = useState(true);

  // Attendee free/busy: result of the last "Check availability" run,
  // plus the window it was queried for (so the per-attendee busy verdict
  // is computed against the exact slot the user asked about). `null`
  // until the user runs a check; cleared whenever the attendees or the
  // start/end window change so we never show a stale verdict.
  const [availability, setAvailability] = useState<FreeBusy[] | null>(null);
  const [availabilityWindow, setAvailabilityWindow] = useState<{
    start: string;
    end: string;
  } | null>(null);
  const [checkingAvailability, setCheckingAvailability] = useState(false);
  const [availabilityError, setAvailabilityError] = useState<string | null>(
    null,
  );

  // When editing a single occurrence of a recurring series the user
  // can apply changes to just this occurrence (creates an EXDATE +
  // standalone override) or to the whole series.
  // Expanded from a master OR a provider-sent override — both are one
  // occurrence of a series, and both have to offer the scope choice.
  const isOccurrence = isEdit && !!event && isSeriesOccurrence(event);
  const [editScope, setEditScope] = useState<EditScope>(
    initialScope ?? 'occurrence',
  );
  // Who sends the invitations: the provider, or the user as a file
  // (DESIGN-invitation-file.md, E1, E5, E6).
  const invitation = useInvitationWay({
    calendarId: form.calendarId,
    calendar: calendars.find((c) => c.id === form.calendarId),
    original: noticeOriginal,
    attendees: form.attendees,
    onlyAnOccurrence: isOccurrence && editScope === 'occurrence',
  });
  const {
    byFile: invitesByFile,
    remember: rememberInvitationWay,
    reset: resetInvitationWay,
  } = invitation;
  /** The start the user set the repeat rule at (`RuleSetAt`): once they
   *  changed it in the field (`noteRuleStart`), the start the scope's frame
   *  would have written then, and the form's own; where no frame read the
   *  rule, the one noted before, or the opened start. A zone answer sets it
   *  at the answer's start, and a switch that takes the answers back puts
   *  back the one from before them (H11). `ruleFrame` reads it in the
   *  scope's frame; `null` while the rule is the one the editor was filled
   *  with and no answer moved it. */
  const [ruleSetAt, setRuleSetAt] = useState<RuleSetAt | null>(null);
  const ruleSetAtRef = useRef(ruleSetAt);
  ruleSetAtRef.current = ruleSetAt;
  /** The series an occurrence opened as the whole series, or as "this and all
   *  following", belongs to: its own start is what a whole-series save moves
   *  (`seriesTimesFromOccurrenceEdit`), and its zone is the clock the fields
   *  of either stand on until another is picked (2g, K8). */
  const [wholeSeriesMaster, setWholeSeriesMaster] = useState<CalendarEvent | null>(null);
  /** How loading that series went; `null` where nothing is loaded. */
  const [seriesLoad, setSeriesLoad] = useState<'loading' | 'loaded' | 'failed' | null>(null);
  // "This and all following", or the whole series, opened as such from an
  // occurrence stands on the series' clock (2g, K8), and says at once when
  // the series cannot be loaded (135a).
  const opensFromOccurrence =
    isOccurrence &&
    !fieldsLocked &&
    (initialScope === 'this_and_future' || initialScope === 'series');
  /** The scope is chosen in the form ("Anwenden auf"), a switch like any
   *  other (2g-2d): an occurrence opened without the scope asked first, from
   *  a reminder. */
  const scopeInForm = isOccurrence && !fieldsLocked && initialScope == null;
  /** The series' load in flight: a pick or a save waits for it (2g). */
  const seriesLoadingRef = useRef<Promise<void> | null>(null);
  /** The series of the opened occurrence, as it was when the editor opened. Every
   *  save of it is made from that copy, so that what somebody else changed since
   *  meets the save instead of passing for what the user saw. */
  const openedSeriesRef = useRef<{
    of: CalendarEvent;
    read: Promise<CalendarEvent | null>;
  } | null>(null);
  const readOpenedSeries = useCallback((row: CalendarEvent) => {
    const known = openedSeriesRef.current;
    if (known?.of === row) return known.read;
    const read = getEventById(seriesIdOf(row), row.calendar_id);
    const opened = { of: row, read };
    openedSeriesRef.current = opened;
    // Where it could not be read, it is asked for again.
    const again = () => {
      if (openedSeriesRef.current === opened) openedSeriesRef.current = null;
    };
    read.then((series) => series ?? again(), again);
    return read;
  }, []);
  useEffect(() => {
    if (!isOpen || !event || !isOccurrence || fieldsLocked) return;
    readOpenedSeries(event).catch(() => undefined);
    return () => {
      openedSeriesRef.current = null;
    };
  }, [isOpen, event, isOccurrence, fieldsLocked, readOpenedSeries]);
  /** The opened event's texts since a meeting's link was put into it or taken out. */
  const linkedRef = useRef<LinkedTexts | null>(null);
  useEffect(() => {
    linkedRef.current = null;
  }, [isOpen, event]);
  /** Whether a save already waits for the series' load. */
  const saveAfterLoadRef = useRef(false);
  /** Counts the switches of the scope chosen in the form: a save or a list
   *  waiting for the series' load belongs to the scope it was asked in, and
   *  a switch cancels it (2g-2d). */
  const scopeSwitchRef = useRef(0);
  useEffect(() => {
    if (
      !isOpen ||
      !event ||
      !isOccurrence ||
      (editScope !== 'series' && editScope !== 'this_and_future')
    ) {
      setWholeSeriesMaster(null);
      setSeriesLoad(null);
      seriesLoadingRef.current = null;
      return;
    }
    let alive = true;
    setSeriesLoad('loading');
    const failed = () => {
      setSeriesLoad('failed');
      // A save that waits says it itself, once, as its refusal. Each switch
      // into the series or its tail chosen in the form loads it again, and
      // says again where it cannot.
      if ((opensFromOccurrence || scopeInForm) && !saveAfterLoadRef.current) {
        announce(t('dialogs.event.seriesLoadFailedOpen'));
      }
    };
    seriesLoadingRef.current = readOpenedSeries(event)
      .then((master) => {
        if (!alive) return;
        setWholeSeriesMaster(master?.recurrence?.rrule ? master : null);
        // A series that no longer repeats is loaded: saving says that.
        if (master) setSeriesLoad('loaded');
        else failed();
      })
      .catch(() => {
        // Not loaded: the whole series or "this and all following" of an
        // occurrence says it now, and refuses the save (135a).
        if (alive) failed();
      });
    return () => {
      alive = false;
      seriesLoadingRef.current = null;
    };
  }, [
    isOpen,
    event,
    isOccurrence,
    editScope,
    opensFromOccurrence,
    scopeInForm,
    readOpenedSeries,
    announce,
    t,
  ]);

  // The event's zones (DESIGN-event-time-zone.md, Stufe 2): the core answers
  // what each edge shows and the clock its fields stand on, and what a pick,
  // a switch and the save do; a form only shown too, on the event's clocks
  // with its zones to read (H1), and "Nur dieser Termin" on the occurrence's
  // own row (T9), with pickers where its calendar keeps an occurrence's zone
  // and lines to read with the reason where it does not (E11, H6, H13), and
  // the whole series opened from an occurrence on the series' clocks once
  // that series is loaded (2g-2c). The scope chosen in the form switches
  // like the calendar or the repeat (2g-2d): leaving the whole series or its
  // tail takes their answers back (H11, K8), and one sentence says what
  // changed (H12).
  const deviceZone = deviceZoneName();
  // "Nur dieser Termin" carries its series' rule, which its save never
  // writes (an occurrence owns none): a line to read says it, on the
  // series' zone and kind as the row opened, whatever the occurrence's own
  // edges stand on and whether it is given times (H14).
  const onlyTheOccurrence = isOccurrence && editScope === 'occurrence';
  // The whole series edited from one of its occurrences: the fields hold
  // that occurrence, the core reads the series' head as opened once it is
  // loaded, and the weekday question asks about the series' own start
  // (`RuleFacts.fromOccurrence`, 2d-2).
  const wholeSeriesFromOccurrence = isOccurrence && editScope === 'series';
  // The whole series or its tail ("this and all following") edited from an
  // occurrence: both read the series' head as opened, its rule and its
  // deletions once it is loaded (K8).
  const seriesFromOccurrence = isOccurrence && editScope !== 'occurrence';
  // An occurrence's series, edited whole or from here on: until it is loaded
  // nothing is asked or written, and where it cannot be, or no longer
  // repeats, nothing is (135a, 2g). `null` for any other form.
  const seriesOfOccurrence: 'loading' | 'failed' | 'gone' | 'loaded' | null =
    isOccurrence &&
    !fieldsLocked &&
    (editScope === 'series' || editScope === 'this_and_future')
      ? seriesLoad === 'failed'
        ? 'failed'
        : seriesLoad === 'loaded'
          ? wholeSeriesMaster === null
            ? 'gone'
            : 'loaded'
          : 'loading'
      : null;
  /** `go(true)` once the series' load in flight has ended and the form it
   *  leaves has rendered, there to look again (a load started meanwhile is
   *  waited for the same way); `go(false)` where no series is loaded any
   *  more: the dialog closed, or the scope left the series. */
  const afterSeriesLoads = useCallback((go: (loaded: boolean) => void) => {
    const loading = seriesLoadingRef.current;
    if (loading === null) {
      go(false);
      return;
    }
    void loading.then(() =>
      requestAnimationFrame(() =>
        requestAnimationFrame(() => go(seriesLoadingRef.current !== null)),
      ),
    );
  }, []);
  // Where the series' load settles, a zone control can change its kind: a
  // button becomes the 135a line or goes (a series that could not be
  // loaded), a read-only line becomes a button (a Microsoft 365 occurrence,
  // whose row is read-only, opened as the whole series). The one that had
  // focus leaves the page, and focus would fall onto the body, out of the
  // dialog's application mode. It goes to what stands at that edge's zone
  // now, else at the start's, which says why where the series could not be
  // loaded, else to the title (2g).
  const startZoneSlot = useRef<HTMLDivElement>(null);
  const endZoneSlot = useRef<HTMLDivElement>(null);
  /** The edge whose zone control last had focus. */
  const zoneFocusedRef = useRef<ZoneEdge | null>(null);
  const seriesBefore = useRef(seriesOfOccurrence);
  useLayoutEffect(() => {
    if (seriesBefore.current === seriesOfOccurrence) return;
    seriesBefore.current = seriesOfOccurrence;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    const focusable = (area: HTMLElement | null) =>
      area?.querySelector<HTMLElement>('input, textarea, select, button, [tabindex="0"]') ?? null;
    const target =
      (zoneFocusedRef.current === 'end' ? focusable(endZoneSlot.current) : null) ??
      focusable(startZoneSlot.current) ??
      focusable(titleArea.current);
    target?.focus({ preventScroll: true });
  }, [seriesOfOccurrence]);
  const openedCalendarId = isEdit ? (event?.calendar_id ?? null) : null;
  // The row the core reads as opened, for a scope: the stored event; for the
  // whole series or "Dieses und alle folgenden" from an occurrence the
  // series' head once it is loaded, until then the occurrence's row, which
  // carries its zones (nothing is asked or written before); for "Nur dieser
  // Termin" the occurrence's own row (T9); a file's appointment; none for a
  // new event.
  const openedRowFor = useCallback(
    (scope: EditScope) =>
      openedZoneRow(
        isOccurrence
          ? scope === 'occurrence'
            ? event
            : (wholeSeriesMaster ?? event)
          : isEdit
            ? event
            : imported,
      ),
    [isOccurrence, wholeSeriesMaster, event, isEdit, imported],
  );
  const zoneOpened = useMemo(() => openedRowFor(editScope), [openedRowFor, editScope]);
  // The rule a whole series opened from an occurrence, or its tail ("this
  // and all following"), is saved with: the series' own as loaded while the
  // form leaves the row's (a row carries it as it was when it was drawn),
  // else the form's, as the save writes it (`seriesRule`, `tailSeriesFor`).
  // The core and the weekday question read that one (K8).
  const seriesRuleFor = useCallback(
    (f: FormState, scope: EditScope): string | null =>
      isOccurrence &&
      (scope === 'series' || scope === 'this_and_future') &&
      f.rrule === (event?.recurrence?.rrule ?? null)
        ? (wholeSeriesMaster?.recurrence?.rrule ?? f.rrule)
        : f.rrule,
    [isOccurrence, event, wholeSeriesMaster],
  );
  const seriesRuleOf = useCallback((f: FormState) => seriesRuleFor(f, editScope), [seriesRuleFor, editScope]);
  // The zone form for a state of the form under a scope: what the form edits
  // of an occurrence's series (the core reads the scope only for an
  // occurrence), the row that scope opened, and what the form holds. A
  // switch of the scope asks it under both.
  const zoneFormFor = useCallback(
    (f: FormState, scope: EditScope): EventZoneForm => {
      const { start, end, ruleClock, tookDefault } = f.zoneState;
      const opened = openedRowFor(scope);
      const editor: EventZoneEditor = {
        isEdit,
        isOccurrence,
        scope: isOccurrence ? scope : 'series',
        imported: imported !== null,
        readOnly: fieldsLocked,
      };
      return eventZoneFormOf({
        editor,
        opened,
        calendar: calendarZoneFacts(calendars.find((c) => c.id === f.calendarId)),
        rrule: seriesRuleFor(f, scope),
        allDay: f.allDay,
        // Another calendar than the one the event opened in; an appointment
        // from a file comes from none, so its zone counts as moved (136a).
        calendarMoved:
          imported != null || (openedCalendarId !== null && f.calendarId !== openedCalendarId),
        device: deviceZoneFacts(deviceZone, [
          opened?.tzid,
          opened?.end_tzid,
          start.chosen?.tzid,
          end.chosen?.tzid,
          ruleClock?.tzid,
          tookDefault?.tzid,
        ]),
        fields: f.fields,
        // Something stored is measured against the start it opened with, or
        // the one an answer put the fields at (138a): the series' new start,
        // or the occurrence's new place where the fields hold one;
        // something new and a file's appointment against none.
        baselineStart: isEdit ? (f.zoneBaseline ?? event?.start ?? null) : null,
        state: f.zoneState,
      });
    },
    [
      openedRowFor,
      seriesRuleFor,
      isEdit,
      isOccurrence,
      imported,
      fieldsLocked,
      calendars,
      openedCalendarId,
      deviceZone,
      event,
    ],
  );
  const zoneFormOf = useCallback((f: FormState) => zoneFormFor(f, editScope), [zoneFormFor, editScope]);
  // `null` only where an instant is not RFC 3339: both edges on this device's
  // clock, nothing to choose or read, and the save refuses the times.
  const viewOf = useCallback(
    (f: FormState): EventZoneView => eventZoneView(zoneFormOf(f)) ?? DEVICE_CLOCK_ZONE_VIEW,
    [zoneFormOf],
  );
  zoneRef.current = { formOf: zoneFormOf, viewOf };
  // The view, asked again only when the question changes: one synchronous
  // call into the core per change of what it reads, none for a keystroke
  // anywhere else.
  const zoneQuestionKey = JSON.stringify(zoneFormOf(form));
  const view = useMemo(
    (): EventZoneView => eventZoneView(JSON.parse(zoneQuestionKey) as EventZoneForm) ?? DEVICE_CLOCK_ZONE_VIEW,
    [zoneQuestionKey],
  );
  // The clocks of both edges, by value: the fields keep their identity while
  // they and their clocks stay as they are, so what depends on them (the
  // availability check, the rule's frame) does not run again for another
  // field's keystroke.
  const clockKey = JSON.stringify(edgeClocksOf(view));
  /** The fields on the clocks the view names, as the dialog shows them. */
  const fields = useMemo(
    () => onEdgeClocks(form.fields, JSON.parse(clockKey) as EdgeClocks),
    [form.fields, clockKey],
  );
  const fieldsRef = useRef(fields);
  fieldsRef.current = fields;
  // The zone the series' rule stands on as the form holds it, for its rule
  // moved with a new date and for the words of that rule: the core's
  // (`ruleZone`; a switch can leave the start on another zone until the save
  // settles it, H8), the stored one where the form is all-day, does not
  // repeat or edits one occurrence — as the phone reads it.
  const seriesZone =
    onlyTheOccurrence || form.allDay || !form.rrule?.trim()
      ? seriesZoneOf(wholeSeriesMaster ?? event ?? {})
      : view.ruleZone;
  // Where the rule is moved from and to, read as the save will write it:
  // "this and all following" from the occurrence's place to the form's start;
  // the whole series — which moves the same way from its own start (decision
  // 198) — from that start to the one the edit gives it. An occurrence opened
  // as the whole series moves the series' start by the days it moved
  // (`seriesTimesFromOccurrenceEdit`), read against the series and the
  // occurrence as the answers leave them, as the save reads it, so an answer
  // is never counted twice; until that series is loaded the field reads the
  // occurrence itself. The start the user set the rule at is read in the same
  // frame (`setAt`, `RuleSetAt`), and so is the start a rule is noted at
  // while the fields name none (`noted`): the scope decides the frame, the
  // form's start only where it moves the rule to.
  const ruleFrames = useMemo(() => {
    if (!isEdit || !event) return null;
    const scope = ((): RuleScopeFrame | null => {
      if (isOccurrence && editScope === 'this_and_future') {
        const occIso = occurrenceIsoOf(event);
        return occIso ? ownRuleScope(occIso, event.start) : null;
      }
      if (isOccurrence && editScope !== 'series') return null;
      if (!(isOccurrence ? (wholeSeriesMaster ?? event) : event).recurrence?.rrule) return null;
      if (isOccurrence && wholeSeriesMaster) {
        return seriesRuleScope({
          series: seriesAsAnswered(wholeSeriesMaster, form.zoneAnswer, form.zoneState.ruleClock),
          occurrence: occurrenceAsAnswered(event, form.zoneBaseline),
          allDay: form.allDay,
          startClock: fields.startClock,
        });
      }
      return ownRuleScope(event.start, event.start);
    })();
    return ruleFramesOf({ scope, fields, allDay: form.allDay, ruleSetAt });
  }, [
    isEdit,
    event,
    isOccurrence,
    editScope,
    wholeSeriesMaster,
    fields,
    form.allDay,
    form.zoneAnswer,
    form.zoneState.ruleClock,
    form.zoneBaseline,
    ruleSetAt,
  ]);
  const ruleFrame = ruleFrames?.frame ?? null;
  const ruleFrameRef = useRef(ruleFrame);
  ruleFrameRef.current = ruleFrame;
  /** The start the user set the rule at, read in the frame the scope saves
   *  in (`RuleSetAt`); where no frame reads it, as it was set. */
  const ruleSetAtHere = ruleSetAtIn(ruleFrame, ruleSetAt);
  /** The start a rule changed now is set at (`RuleSetAt`): as the scope's
   *  frame writes it. Where no frame reads the rule (a start date or time
   *  half typed, or a stored event given one) the field shows it unmoved,
   *  as noted: it keeps the start it was noted at, or the opened one, which
   *  a switch or a start named again reads in the scope's frame. */
  const noteRuleStart = (): RuleSetAt | null =>
    event ? notedRuleStart(ruleFrame, ruleSetAt, event.start, event.all_day) : null;
  // The rule "this and all following" — or the whole series — writes, shown in
  // the repeat field as it will be saved (decisions 197, 199): moved with a new
  // date (decisions 189, 192-194) in `ruleFrame`, or from the start the user
  // set the rule at. One that cannot move stays as it is, with the reason
  // (decision 193); saving then says it.
  // Whether the series' own calendar stores its end as a date: an end the
  // 105a guard alone reads as a cut is settled on that before it moves or is
  // carried (`carriedEnd`, DESIGN-series-time-zone.md, 140a).
  const seriesEndsByDate = endsByDateOf(calendars.find((c) => c.id === event?.calendar_id));
  const shownRule = useMemo((): {
    rrule: string | null;
    refused: ShiftRefusal | null;
  } => {
    const unmoved = { rrule: form.rrule, refused: null };
    if (!form.rrule || !event || !ruleFrame) return unmoved;
    const series = wholeSeriesMaster ?? event;
    try {
      const answer = movedTailRule({
        rrule: form.rrule,
        series: { tzid: seriesZone, all_day: series.all_day, endsByDate: seriesEndsByDate },
        from: ruleFrame.setAt ?? ruleFrame.from,
        opened: ruleFrame.setAt ?? ruleFrame.opened,
        tail: { start: ruleFrame.written, all_day: form.allDay },
        calendar: calendarZoneFacts(calendars.find((c) => c.id === form.calendarId)),
      });
      return answer.outcome === 'shifted'
        ? { rrule: answer.rrule, refused: null }
        : { rrule: form.rrule, refused: answer.reason };
    } catch {
      // A door into the core that is missing fails the save loudly, in
      // `tailSeriesFor`; the field keeps showing the rule meanwhile.
      return unmoved;
    }
  }, [
    form.rrule,
    form.allDay,
    form.calendarId,
    calendars,
    event,
    wholeSeriesMaster,
    ruleFrame,
    seriesZone,
    seriesEndsByDate,
  ]);
  // A stored series' rule: its end field reads and writes its day as the form
  // will save it (DESIGN-series-time-zone.md, stage 12, part 3): from the
  // start the rule is written at, the kind, and the zone it is saved with —
  // the stored or chosen one, which the views, the providers and every carry
  // read its end on. That is the series' zone also where the other fields
  // stand on another clock (a switch leaves the start on one until the save
  // settles it, H8) or on UTC (a zone this device cannot use): a `…T235959Z`
  // end means another day on another clock. The field's label names that zone (`seriesEndClockName`).
  // Any other rule — a new series, an event that becomes one, a prefill, a
  // file's (`importedRule`) — keeps the typed day until it is saved
  // (`settledEnd`, 141a), on the zone the save writes, which the label names
  // too. Never the digits of a UTC day for a timed series on a zone (D6):
  // without a frame, the start the rule was noted at (`noteRuleStart`), read
  // in the scope's frame (`ruleFrames.noted`), or the stored start. "Nur
  // dieser Termin" shows no field (H14).
  const endFactsSeries = wholeSeriesMaster ?? event;
  const storedRule = !!endFactsSeries?.recurrence?.rrule;
  const notedStart = ruleSetAt !== null && ruleFrames !== null ? ruleFrames.noted : null;
  const endFactsStart = storedRule
    ? (ruleFrame?.written ?? notedStart ?? endFactsSeries?.start ?? null)
    : null;
  // The day the repeat field derives the parts a rule leaves to its start
  // from (a monthly or yearly day it does not name, the end it offers), read
  // as a frame reads days (`movedTailRule`): on the series' clock, or on
  // this device's days where the form's kind is not the series'. The form's
  // start date where the rule is written from it or no scope frames one; the
  // series' own start where the whole series opened from an occurrence
  // writes it there; and where the fields name no start a frame reads (a
  // start half typed) the start it is noted at (`noteRuleStart`), read in
  // the scope's frame as `endFactsStart` reads it. So those parts stay unmoved with the rest of
  // it, also where the fields stand on another clock, and a change writes
  // them at the start the save moves the rule from.
  const ruleStartDay = (() => {
    if (!isEdit || !event) return fields.start.date;
    const seriesAllDay = endFactsSeries?.all_day ?? false;
    // An occurrence whose row carries no rule (a series that no longer
    // repeats, opened at one of its places, H16) names no series zone
    // (`seriesZoneOf`): its own zone stands in.
    const zone =
      seriesZone ??
      (isOccurrence && !event.recurrence && !wholeSeriesMaster ? (event.tzid ?? null) : null);
    // As noted, read in the scope's frame (`ruleFrames.noted`).
    return ruleStartDayOf({
      frames: ruleFrames,
      fieldsDate: fields.start.date,
      allDay: form.allDay,
      seriesAllDay,
      zone,
    });
  })();
  // The zone the repeat's end day is read on, the series' own; not the
  // zone of the event's end edge ("Zeitzone Ende"), which may differ (E7):
  // the rule's, and for an all-day form the zone its save writes. "Nur
  // dieser Termin" shows no field, only its line (H14).
  const repeatEndZone = form.allDay ? view.start.zone : view.ruleZone;
  const repeatEndAllDay = form.allDay;
  const repeatEndFactsTzid = storedRule ? repeatEndZone : null;
  const endFacts = useMemo(
    (): FieldEndFacts | null =>
      endFactsStart === null
        ? null
        : { start: endFactsStart, allDay: repeatEndAllDay, tzid: repeatEndFactsTzid, deviceZone },
    [endFactsStart, repeatEndAllDay, repeatEndFactsTzid, deviceZone],
  );
  // The repeat rule in words (84a): there are no controls to read in a locked
  // invitation, and an expanded occurrence carries its series' rule. Moved
  // with a new date, it is the rule the save writes, from the new start (197).
  const repeatSentence = useMemo(() => {
    if (!event) return '';
    // The whole series opened from an occurrence is the series' own, once
    // it is loaded: its start and its last day, not the occurrence's.
    const stored = wholeSeriesFromOccurrence ? (wholeSeriesMaster ?? event) : event;
    const moved = !asReceived && shownRule.rrule !== form.rrule;
    // A zone answer rewrote the rule the form holds: that is the one saved.
    const answered = !asReceived && form.zoneAnswer !== null;
    const rrule = (
      moved ? shownRule.rrule : answered ? form.rrule : stored.recurrence?.rrule
    )?.trim();
    // A row its provider changed carries no rule of its own, and its
    // series is not read for it: no line, never „Keine“ (H18).
    if (!rrule) return asReceived && !isProviderOverride(stored) ? t('dialogs.event.recurrence.none') : '';
    // In the editable editor only where the controls would show another rule
    // than the one stored: otherwise they say it themselves.
    if (!asReceived && !pickerMisreadsRule(rrule)) return '';
    // Read on the zone the series repeats on as the form stands.
    const series =
      moved || answered
        ? {
            ...stored,
            start: ruleFrame?.written ?? stored.start,
            recurrence: { ...(stored.recurrence ?? { exceptions: [] }), rrule },
            tzid: seriesZone,
          }
        : stored;
    return recurrenceSummaryText(
      describeRecurrence({
        rrule,
        start: seriesDayKey(series.start, seriesZone, stored.all_day),
        last_day: lastOccurrenceDayKey(series),
      }),
      { t, language: i18n.language },
    );
  }, [
    asReceived,
    event,
    wholeSeriesFromOccurrence,
    wholeSeriesMaster,
    shownRule.rrule,
    form.rrule,
    form.zoneAnswer,
    ruleFrame,
    seriesZone,
    t,
    i18n.language,
  ]);
  // The same words for an invitation from a file, which there are no controls
  // for either (I6).
  const importRepeatSentence = useMemo(() => {
    if (!imported) return '';
    const rrule = imported.recurrence?.rrule?.trim();
    if (!rrule) return t('dialogs.event.recurrence.none');
    return recurrenceSummaryText(
      describeRecurrence({
        rrule,
        start: seriesDayKey(imported.start, seriesZoneOf(imported), imported.all_day),
        // The series from the file, under no id of any calendar's.
        last_day: lastOccurrenceDayKey({
          ...imported,
          id: '',
          recurrence: imported.recurrence ?? null,
        }),
      }),
      { t, language: i18n.language },
    );
  }, [imported, t, i18n.language]);
  // "Nur dieser Termin" saves no rule: its repeat is a line to read, the
  // series' rule as stored and where it can be changed (H14, H19); none for
  // a row its provider changed (H18). The occurrence's row carries its
  // series' rule, zone and kind.
  const occurrenceRepeat = useMemo(
    () =>
      onlyTheOccurrence && event && !fieldsLocked
        ? occurrenceRepeatLine(event, { t, language: i18n.language })
        : null,
    [onlyTheOccurrence, event, fieldsLocked, t, i18n.language],
  );

  // Live mirror of the form for the pristine check below — a ref, so the reset
  // effect reads the CURRENT form without listing it as a dep (which would
  // re-run it on every keystroke).
  const { forCalendar: signatureForCalendar } = useSignatures(
    form.calendarId ? [form.calendarId] : [],
  );
  const boundSignature = form.calendarId
    ? signatureForCalendar(form.calendarId)
    : null;

  /** Which offer this opening has already applied, so a re-render does not
   *  re-fill a form the user has since edited. Cleared by the reset effect
   *  below, which is the only thing that can undo a prefill. */
  const prefillApplied = useRef<string | null>(null);
  /** Which prefill's refusal has been said in this opening. Unlike
   *  `prefillApplied`, the reset does not clear it: saying it is once. */
  const prefillAnnounced = useRef<string | null>(null);
  /** Counts the resets that put the baseline back. The prefill effect lists
   *  it, so it lands again on top of every one: a reset can run before the
   *  prefill's own update has rendered — a store pushing synchronously renders
   *  ahead of the effects' updates — find the form still pristine, and queue
   *  the baseline behind the prefill (Toni's release log, 2026-10-31). */
  const [baselineResets, setBaselineResets] = useState(0);
  /** The signature body this editor last put in by itself, so a calendar
   *  change can SWAP it — and so anything the user wrote or deleted is left
   *  alone. */
  const autoSignature = useRef<string | null>(null);
  /** The reminder rows this editor offered from the calendar's defaults, so a
   *  calendar change can swap them — and so anything the user changed or
   *  deleted is left alone. The signature's twin, for the same reason. */
  const autoReminders = useRef<EditableReminder[]>([]);
  // What the form resets to: `initialState`, and for the whole series or its
  // tail opened from an occurrence the edges as its series reads them once
  // it is loaded (E9, K8): a changed occurrence may carry other zones than
  // its series (T9), a stale row other zones than its head. Part of the
  // baseline, so an untouched form takes them, and a later re-derivation
  // (the private reminders landing) still reaches it; a form already
  // touched keeps what it has.
  const formBaseline = useMemo(
    (): FormState =>
      seriesFromOccurrence && wholeSeriesMaster !== null
        ? { ...initialState, zoneState: openEventZones(openedZoneRow(wholeSeriesMaster)) }
        : initialState,
    [initialState, seriesFromOccurrence, wholeSeriesMaster],
  );
  // The initialState this dialog last reset to — the pristine baseline.
  const appliedInitialRef = useRef<FormState | null>(null);
  // The stored private list that baseline carried. A save may only write the
  // private rows the form ends up with — an empty list included — when THIS
  // list reached the form: then a missing row is the user's decision, not a
  // read that came back after they had started typing.
  const landedPrivateSeedRef = useRef<readonly Reminder[] | null>(null);

  // Reset the form whenever the dialog is opened with new context.
  //
  // `initialState` is a useMemo over `calendars` + `selectedCalendarIds`, so it
  // re-derives identity on every background calendar-catalog refresh
  // (CacheSyncListener → refreshCalendars) while the dialog is open. Resetting
  // then unmounted the focused attendee/notify controls (focus fell to <body>,
  // NVDA switched to browse mode with the dialog still up) AND silently wiped
  // everything the user had typed. So: adopt a fresh initialState only while the
  // form is still PRISTINE (byte-identical to the last one we applied). Once the
  // user has touched anything, their edits win until the dialog closes.
  //
  // `initialState` is not final at first render: the calendar default-reminders
  // overlay hydrates via an async pref read, and a cold calendar store resolves
  // the default calendarId a beat late — both re-derive `initialState` shortly
  // after mount. So `setForm` (and its COUPLED keep-as-default flag — applying
  // the overlaid reminders while leaving the flag false would submit them as
  // per-event VALARMs) must adopt the fresh initialState on EVERY pristine run,
  // exactly like ContactDialog. Only the toggles that are INDEPENDENT of `form`
  // (edit scope, notify) and the transient availability/error resets are gated
  // to the first hydrate — re-arming those on an incidental pristine churn would
  // undo an untouched-form change like the user unchecking "notify attendees".
  useEffect(() => {
    if (!isOpen) {
      appliedInitialRef.current = null;
      landedPrivateSeedRef.current = null;
      setSplitNotice(null);
      setRuleSetAt(null);
      leavingNotice.current = false;
      return;
    }
    const baseline = appliedInitialRef.current;
    const firstHydrate = baseline === null;
    const pristine = firstHydrate || untouched(formRef.current, baseline);
    if (!pristine) return; // user touched the form → their edits win
    appliedInitialRef.current = formBaseline;
    landedPrivateSeedRef.current = privateSeed.reminders;
    setForm(formBaseline);
      // Whatever the prefill put on top of the baseline is gone with it, so
      // it has to be allowed to land again. Without this the prefill latched
      // itself off after its first run and a SECOND reset simply won.
      //
      // That second reset is not hypothetical: React's StrictMode double-
      // invokes passive effects on every mount in dev, and the two effects
      // run in the same commit. Pass one: the reset takes its `firstHydrate`
      // shortcut and queues `setForm(initialState)`; the prefill then queues
      // its own updater on top. Nothing has RENDERED yet, so in pass two
      // `formRef.current` is still the seed object — the pristine test passes
      // by identity — and the reset queues `setForm(initialState)` a third
      // time, now AFTER the prefill's updater. React drains the queue in
      // order and the baseline wins. Only the title survived, because that
      // one rides `defaultTitle` into the baseline rather than through here.
      //
      // Declaration order alone cannot fix that: it orders the two effects
      // within ONE pass, and this is the same effect running twice. Nor is it
      // only StrictMode: a release build re-runs the reset alone, before the
      // prefill's update has rendered, so the prefill has to run again after
      // it (`baselineResets`).
      prefillApplied.current = null;
    setBaselineResets((count) => count + 1);
    setKeepRemindersAsDefault(remindersWereFromDefault);
    if (!firstHydrate) return; // form tracked; leave the independent toggles alone
    setError(null);
    setPrefillCalendarNote(null);
    setEditScope(initialScope ?? 'occurrence');
    setRuleSetAt(null);
    setNotifyAttendees(true);
    resetInvitationWay();
    setAvailability(null);
    setAvailabilityWindow(null);
    setAvailabilityError(null);
  }, [
    isOpen,
    formBaseline,
    remindersWereFromDefault,
    initialScope,
    privateSeed.reminders,
    resetInvitationWay,
  ]);

  /**
   * A prefill handed in by the quick-add, applied once per opening.
   *
   * Declared AFTER the reset effect on purpose. Effects run in declaration
   * order, and the reset's first run takes the `firstHydrate` shortcut — it
   * treats the form as pristine without comparing anything, because there is
   * no baseline yet. Applying the prefill above it meant the reset overwrote
   * everything a moment later, in the same commit: only the title survived,
   * because that one rides `defaultTitle` into `initialState` instead. From
   * here the reset has already run, so the prefill lands on top — and every
   * LATER pristine re-run (a background calendar-catalog refresh re-deriving
   * `initialState`) now sees a form that differs from the baseline and leaves
   * it alone.
   *
   * `targetPinned` is the quick-add saying it does not want its calendar
   * touched, because the user chose one there rather than leaving the default.
   */
  useEffect(() => {
    if (!isOpen || isEdit || !prefillFrom) {
      if (!isOpen) {
        prefillApplied.current = null;
        prefillAnnounced.current = null;
        autoReminders.current = [];
      }
      return;
    }
    // No catalog yet, nothing to decide against: every calendar would read as
    // unknown, and the latch below would keep that refusal after the catalog
    // arrived. `applyEventPrefill` changes with the catalog, so this runs again.
    if (calendars.length === 0) return;
    if (prefillApplied.current === prefillFrom.id) return;
    prefillApplied.current = prefillFrom.id;
    const note = applyEventPrefill(prefillFrom, {
      keepCalendar: targetPinned === true,
    });
    // The fill and the refusal as ONE sentence (decision 161). The quick-add
    // said "filled in" in this same task, and of two announcements in one
    // frame only the last reaches the screen reader, so this one carries
    // both. Once per opening: a pristine reset re-applies the prefill, and
    // repeating the sentence then would come out of nowhere.
    if (note && prefillAnnounced.current !== prefillFrom.id) {
      prefillAnnounced.current = prefillFrom.id;
      announce(`${t('suggestions.applied', { title: prefillFrom.title })} ${note}`);
    }
  }, [
    isOpen,
    isEdit,
    prefillFrom,
    targetPinned,
    calendars.length,
    applyEventPrefill,
    announce,
    t,
    baselineResets,
  ]);

  // The form follows the way an import goes in (I6): an invitation kept as the
  // file has it, one set aside without its people, a new appointment with them.
  // Declared under the reset, as the prefill is (reference: effect order vs.
  // the first hydrate); whose the appointment is arrives after the first
  // commit, so the reset's first run never lands on top of it.
  const importAsKind = importAs?.kind;
  useEffect(() => {
    if (!isOpen || !imported || !importAsKind || importAsKind === 'checking') return;
    if (importAsApplied.current === importAsKind) return;
    importAsApplied.current = importAsKind;
    setForm((prev) => {
      if (importAsKind === 'invitation') {
        return {
          ...formFromImport(imported, prev.calendarId),
          reminders: prev.reminders,
          colorLabel: prev.colorLabel,
        };
      }
      if (importAsKind === 'set-aside') return { ...prev, attendees: [] };
      return { ...prev, attendees: imported.attendees };
    });
  }, [isOpen, imported, importAsKind]);

  /**
   * The calendar's own signature, put on a NEW appointment by itself.
   *
   * A binding is a default, not a button: a calendar that carries a signature
   * should not need a press per appointment. An existing event is never
   * touched — its description is whatever it already is.
   *
   * On a calendar CHANGE the block is swapped rather than stacked, and only
   * when it is still the one this editor put there. Text the user wrote, or a
   * block they deleted, is theirs: mail clients behave the same way when the
   * sending account changes.
   *
   * An appointment from a file gets none (Toni, 2026-10-26): it keeps the
   * description it came with, someone else's invitation and the account's
   * own alike. The Signature button still adds one by hand.
   */
  const fromFile = imported !== null;
  useEffect(() => {
    if (!isOpen || isEdit) return;
    const target = fromFile ? null : boundSignature?.body?.trim() || null;
    setForm((prev) => {
      const current = signatureIn(prev.description);
      const mine = autoSignature.current;
      if (target === null) {
        // This calendar has none. Remove ours, leave anything else standing.
        if (current === null || current !== mine) return prev;
        autoSignature.current = null;
        return { ...prev, description: applySignature(prev.description, '') };
      }
      if (current === target) return prev; // already right
      if (current !== null && current !== mine) return prev; // theirs, not ours
      autoSignature.current = target;
      return { ...prev, description: applySignature(prev.description, target) };
    });
  }, [isOpen, isEdit, boundSignature, fromFile]);

  /**
   * The calendar's ATTACHED default reminders, put on a NEW appointment by
   * itself — visible before saving, and editable like any other row.
   *
   * The host would attach them anyway (`use_calendar_defaults`), but silently:
   * the editor showed an empty reminder list and the appointment came back
   * with alarms nobody could see, let alone remove or move. A default is an
   * offer, and an offer has to be on screen to be declined.
   *
   * Only the ATTACHED half. An entry that stays in Aperio fires beside the
   * event's own reminders rather than instead of them, so a row for it would
   * lie — see `attachedDefaultsFor`.
   *
   * Declared after the prefill effect, and it yields to it: rows that came
   * from an earlier appointment are the user's, not this calendar's. It
   * follows the calendar picker while the rows are still untouched and still
   * exactly what it put there, the same rule the signature above follows —
   * anything the user typed or deleted is theirs.
   */
  // Keyed by the offer's CONTENT, never by the hook's function identity. An
  // effect that re-runs on every render and calls `setForm` — even a
  // `setForm` that returns `prev` — spins forever, because React renders once
  // more before it can bail out, which re-runs the effect. A string dependency
  // compares by value and settles.
  const offeredJson = JSON.stringify(
    isEdit
      ? []
      : getCreateDefaultsFor(form.calendarId)
          .filter((d) => d.attach === true)
          // Into an all-day appointment as the host writes it: whole days
          // (`apply_default_reminder_policy`, TODO B7 222). Switching all-day
          // on or off re-offers the untouched rows in the other form.
          .map(({ kind, sound }) => ({
            kind: form.allDay ? allDayDefaultKind(kind) : kind,
            sound,
            attach: true,
          })),
  );
  useEffect(() => {
    if (!isOpen || isEdit || remindersTouchedRef.current) return;
    const offered = JSON.parse(offeredJson) as EditableReminder[];
    // Read before the updater, not inside it: StrictMode calls an updater
    // twice with the same `prev`, and the first call moves the ref on — the
    // second then saw its own offer as "mine", refused the swap and kept the
    // old rows (a calendar change, the all-day switch). Captured here, both
    // calls decide alike.
    const mine = autoReminders.current;
    setForm((prev) => {
      // Rows the user (or a prefill) put there stay: only an EMPTY list, or
      // exactly what this effect last offered, may be replaced by another
      // calendar's offer.
      //
      // "Empty" has to count, and not only "equals mine". StrictMode invokes
      // passive effects twice per mount, and both passes queue their updates
      // before either renders: the reset effect above re-applies the pristine
      // baseline in the second pass, wiping the offer this one placed in the
      // first — and a guard that only accepted `mine` would then see an empty
      // list it no longer recognises and give up, leaving the appointment
      // without the reminder the calendar offers. Untouched and empty is
      // nothing to lose.
      const adoptable =
        prev.reminders.length === 0 ||
        JSON.stringify(prev.reminders) === JSON.stringify(mine);
      if (!adoptable) return prev;
      if (JSON.stringify(prev.reminders) === JSON.stringify(offered)) return prev;
      autoReminders.current = offered;
      return { ...prev, reminders: offered };
    });
  }, [isOpen, isEdit, offeredJson]);

  // Any change to the attendee set, the start/end window, the all-day
  // flag, or the target calendar invalidates a previous availability
  // check — drop it so we never render a busy/free verdict against a
  // window the user has since moved.
  useEffect(() => {
    setAvailability(null);
    setAvailabilityWindow(null);
    setAvailabilityError(null);
  }, [
    form.attendees,
    fields,
    form.allDay,
    form.calendarId,
  ]);

  const update = useCallback(
    <K extends keyof FormState>(key: K, value: FormState[K]) => {
      setForm((prev) => ({ ...prev, [key]: value }));
    },
    [],
  );

  /**
   * One of the four date and time fields changed. They are coupled: editing
   * the start slides the end along (preserving duration), editing the end is
   * clamped so it can't precede the start — Outlook/Google behaviour. A timed
   * event's fields are read and typed on the clock the view puts them on
   * (`changeClockField`); an all-day event's dates are the device's days.
   */
  const updateTime = useCallback((key: ClockFieldKey, value: string) => {
    setForm((prev) => {
      const shown = onEdgeClocks(prev.fields, edgeClocksOf(zoneRef.current.viewOf(prev)));
      if (!prev.allDay) return { ...prev, fields: changeClockField(shown, key, value) };
      const side = key === 'startDate' || key === 'startTime' ? 'start' : 'end';
      const part = key === 'startDate' || key === 'endDate' ? 'date' : 'time';
      if (shown[side][part] === value) return prev;
      const next = applyDateTimeChange(
        {
          startDate: shown.start.date,
          startTime: shown.start.time,
          endDate: shown.end.date,
          endTime: shown.end.time,
          allDay: true,
        },
        key,
        value,
      );
      return {
        ...prev,
        fields: typedFields(
          clocksOf(shown),
          { date: next.startDate, time: next.startTime },
          { date: next.endDate, time: next.endTime },
        ),
      };
    });
  }, []);

  // "Check availability": query the attendees' free/busy over the
  // currently-entered window and surface who's busy. Best-effort — a
  // provider that can't answer (no scheduling, permission denied) comes
  // back with empty slots, which simply read as "free/unknown" rather
  // than failing the dialog.
  const checkAvailability = useCallback(async () => {
    // All-day wire end is exclusive (last day + 1) so the free/busy
    // window actually covers the event's final day.
    const { start, end } = formInstants(fields, form.allDay);
    if (!start || !end) {
      setAvailabilityError(t('dialogs.event.dateInvalid'));
      return;
    }
    const emails = form.attendees.map(attendeeEmail).filter(Boolean);
    if (emails.length === 0) return;

    setCheckingAvailability(true);
    setAvailabilityError(null);
    try {
      const result = await queryFreeBusy(form.calendarId, emails, start, end);
      setAvailability(result);
      setAvailabilityWindow({ start, end });
      const busyCount = result.filter((fb) =>
        isBusyInWindow(fb.slots, start, end),
      ).length;
      announce(
        busyCount === 0
          ? t('dialogs.event.availability.allFree')
          : t('dialogs.event.availability.someBusy', { count: busyCount }),
      );
    } catch (err) {
      // A check that failed says why, and the previous answer goes: "All
      // attendees are free" must never stand beside it (decision 273).
      setAvailability(null);
      setAvailabilityWindow(null);
      setAvailabilityError(
        readFailureSentence('dialogs.event.availability.failed', err, t),
      );
    } finally {
      setCheckingAvailability(false);
    }
  }, [
    form.attendees,
    fields,
    form.allDay,
    form.calendarId,
    announce,
    t,
  ]);

  /**
   * The clock the repeat field's form stood on when it was entered (134a).
   * Each arrow in the native select is a change, and a change that switches
   * the repeat on or off moves the fields to another clock silently; once the
   * field is left — or the form saved from it —, what the labels now name is
   * said once, if it is another clock than on entering.
   */
  const repeatClockAtFocus = useRef<EdgeClocks | null>(null);
  /** Which of H2's sentences the last switch of the repeat named since the
   *  field was entered (`ZoneSwitched.repeatClock`); `null` for none. */
  const repeatClockSwitched = useRef<RepeatClock | null>(null);
  const repeatArea = useRef<HTMLDivElement>(null);
  const isRepeatSelect = (target: EventTarget) =>
    target instanceof HTMLSelectElement &&
    target === repeatArea.current?.querySelector('select');
  const sayRepeatClock = useCallback(() => {
    const before = repeatClockAtFocus.current;
    if (before === null) return;
    repeatClockAtFocus.current = null;
    const repeatClock = repeatClockSwitched.current;
    repeatClockSwitched.current = null;
    // Only where the start's clock really changed since the field was
    // entered: back where it was, nothing is said.
    const now = fieldsRef.current;
    if (repeatClock === null || sameFieldClock(before.start, now.startClock)) return;
    const said = repeatClockSentence(repeatClock, now, i18n.language, t);
    if (said !== null) announce(said);
  }, [i18n.language, t, announce]);

  // Choosing each edge's zone (E2, E9): a button after the edge's time opens
  // the picker; a zone picked moves the fields as the core answers, and for
  // a stored series its rule and exceptions too, or asks the weekday question
  // first (138a). A pick asks or waits at once (H8).
  const startZoneButtonRef = useRef<HTMLButtonElement>(null);
  const endZoneButtonRef = useRef<HTMLButtonElement>(null);
  const zoneButtonRef = (edge: ZoneEdge) => (edge === 'start' ? startZoneButtonRef : endZoneButtonRef);
  const [zonePickerOpen, setZonePickerOpen] = useState(false);
  /** The edge the picker chooses for, the last one opened. */
  const [zonePickerEdge, setZonePickerEdge] = useState<ZoneEdge>('start');
  const [zoneQuestion, setZoneQuestion] = useState<ZoneQuestionAsk | null>(null);
  /** "Ohne neue Zeitzone speichern?" (H10), while it is open. */
  const [keepAsk, setKeepAsk] = useState<ReturnType<typeof keepRuleZoneQuestion> | null>(null);
  const zonePickerShown =
    view.start.placement === 'picker' || view.end.placement === 'picker';
  /** Today, for the zone groups' clocks: read once per opening. */
  const zoneToday = useMemo(() => (isOpen ? new Date().toISOString() : ''), [isOpen]);
  /** Each edge's instant as its fields name it, where the picker's cities
   *  show their offsets; today where it names none. */
  const zoneStartAt = wireInstant(fields.start, fields.startClock) ?? zoneToday;
  const zoneEndAt = wireInstant(fields.end, fields.endClock) ?? zoneToday;
  const startShown = view.start.placement !== 'none';
  const endShown = view.end.placement !== 'none';
  // One synchronous call into the core per edge and instant.
  const zoneOffsetsAt = useMemo(() => {
    const at = (shown: boolean, instant: string) => {
      if (!shown || zoneToday === '') return null;
      try {
        return zoneOffsets(instant, zoneToday);
      } catch {
        // Without the core's list there is no entry to name, nor a list to
        // choose from.
        return null;
      }
    };
    const start = at(startShown, zoneStartAt);
    const end =
      endShown && start !== null && zoneEndAt === zoneStartAt ? start : at(endShown, zoneEndAt);
    return { start, end };
  }, [startShown, endShown, zoneStartAt, zoneEndAt, zoneToday]);
  /** The zone in effect at an edge as its button and its line name it. */
  const zoneEntryOf = (edge: ZoneEdge): string | null => {
    const offsets = zoneOffsetsAt[edge];
    return offsets === null ? null : zoneChoiceEntry(view[edge].zone, offsets, t, view.kind);
  };
  /** The listed zones the picker marks as refused on this device, where the
   *  core says its list marks them (`marksUnusable`). */
  const pickerEdgeView = view[zonePickerEdge];
  const zoneUnusable = useMemo(
    () =>
      edgeListUnusable(
        pickerEdgeView,
        listedZoneLabels().map((label) => label.zone),
        pickerEdgeView.zone,
      ),
    [pickerEdgeView],
  );
  useEffect(() => {
    if (isOpen) return;
    setZonePickerOpen(false);
    setZoneQuestion(null);
    setKeepAsk(null);
  }, [isOpen]);
  // The weekday question opens once the picker has closed: the picker's
  // Modal gives the focus back to the button that opened it in a microtask
  // after its commit, so this waits one more, puts the focus on the
  // question's trigger itself, and only then opens the question — whose
  // Modal then gives the focus back to that button when it closes (measured
  // with NVDA, "Gemessen"). Asked at a save, the focus stays on Save.
  useEffect(() => {
    if (zonePickerOpen || zoneQuestion === null || zoneQuestion.shown) return;
    let live = true;
    const trigger = zoneQuestion.trigger;
    queueMicrotask(() => {
      if (!live) return;
      trigger?.current?.focus({ preventScroll: true });
      setZoneQuestion((ask) => ask && { ...ask, shown: true });
    });
    return () => {
      live = false;
    };
  }, [zonePickerOpen, zoneQuestion]);

  /** What the weekday question needs of the series as the form holds it. */
  const ruleFactsOf = useCallback(
    (f: FormState): RuleFacts => ({
      rrule: seriesRuleOf(f) ?? '',
      // A whole series opened from an occurrence, and its tail, are asked
      // with the series' own deletions: the occurrence's row carries them as
      // they were when it was drawn (K8).
      exceptions:
        f.exceptions ??
        (seriesFromOccurrence
          ? wholeSeriesMaster?.recurrence
          : (event?.recurrence ?? imported?.recurrence)
        )?.exceptions ??
        [],
      endsByDate: seriesEndsByDate,
      // The fields hold one occurrence of the whole series: the clock change
      // is asked about the series' own start as an answer left it, and a
      // changed occurrence keeps its times (95a). Nothing is asked before
      // the series is loaded: the pick and the save wait for it. The tail
      // is asked at the fields' start, where the series it becomes begins
      // (K8): it opens at its place in the series, a changed occurrence too
      // (126).
      fromOccurrence:
        wholeSeriesFromOccurrence && wholeSeriesMaster !== null && event
          ? {
              seriesStart: f.zoneAnswer?.start ?? wholeSeriesMaster.start,
              changed: isProviderOverride(event),
            }
          : null,
    }),
    [
      seriesRuleOf,
      seriesFromOccurrence,
      wholeSeriesFromOccurrence,
      wholeSeriesMaster,
      event,
      imported,
      seriesEndsByDate,
    ],
  );

  /** An answer of the core, carried out: the zone state, the fields and,
   *  where it moved the series onto another clock, the rule and the
   *  exceptions it wrote. The start the answer gives is where the rule now
   *  stands (question 12 of stage 12), so a date moved afterwards moves the
   *  rule from there, and only once; what the changes are measured against
   *  moves along with it (26a). Where the scope is chosen in the form, the
   *  first answer keeps the form as it stood before it, for a switch to
   *  another scope that takes the answers back (H11): the fields as shown,
   *  since no answer comes while the form can change. */
  const applyZoneApplied = useCallback(
    (applied: ZoneApplied) => {
      const before =
        scopeInForm && applied.answer !== null
          ? { fields: fieldsRef.current, ruleSetAt: ruleSetAtRef.current }
          : null;
      setForm((prev) => ({
        ...prev,
        zoneState: applied.state,
        fields: applied.fields,
        ...(applied.series === null
          ? {}
          : { rrule: applied.series.rrule, exceptions: applied.series.exceptions }),
        zoneAnswer:
          applied.answer === null ? prev.zoneAnswer : nextZoneAnswer(prev.zoneAnswer, applied.answer),
        zoneReference: answeredReference(prev.zoneReference, applied),
        zoneBaseline: applied.baselineStart ?? prev.zoneBaseline,
        zoneUnanswered:
          prev.zoneUnanswered ??
          (before === null
            ? null
            : {
                fields: before.fields,
                rrule: prev.rrule,
                exceptions: prev.exceptions,
                zoneAnswer: prev.zoneAnswer,
                zoneReference: prev.zoneReference,
                zoneBaseline: prev.zoneBaseline,
                ruleSetAt: before.ruleSetAt,
              }),
      }));
      if (applied.answer !== null) {
        setRuleSetAt(
          answeredRuleSetAt(
            applied.answer.start,
            applied.fields,
            formRef.current.allDay,
            ruleFrameRef.current?.seriesFrame ?? false,
          ),
        );
      }
    },
    [scopeInForm],
  );

  /** What a pick at `edge` says once it applied, as one announcement. */
  const sayZonePick = (
    edge: ZoneEdge,
    step: Extract<ZonePickStep, { kind: 'picked' }>,
    applied: ZoneApplied,
    before: FormState,
  ) => {
    const rrule = applied.series?.rrule ?? before.rrule;
    // Measured against the rule the core was asked with: a changed
    // occurrence opened as the whole series carries none of its own, so
    // the series' rule is no rewrite (2g).
    const rewritten =
      applied.series !== null && applied.series.rrule !== seriesRuleOf(before)
        ? applied.series.rrule
        : null;
    const after = zoneRef.current.viewOf({
      ...before,
      zoneState: applied.state,
      fields: applied.fields,
      rrule,
    });
    announce(
      zonePickAnnouncement({
        edge,
        // The fields hold the series' own start, or one event: one of its
        // occurrences where the whole series opened from one (2g).
        subject: after.kind === 'series' && !wholeSeriesFromOccurrence ? 'series' : 'event',
        clock: after[edge].clock,
        follower: step.follower,
        moves: step.moves,
        fields: applied.fields,
        startMoved: applied.startMoved,
        rewritten,
        // The fields hold one of the series' occurrences: the rule's days
        // are read from the series' start where the answer put it (2g).
        ruleDay:
          wholeSeriesFromOccurrence && applied.answer !== null
            ? seriesDayKey(applied.answer.start, applied.state.ruleClock?.tzid ?? null, before.allDay)
            : null,
        language: i18n.language,
        t,
      }),
    );
  };

  /** "Anwenden auf" set to `next` (2g-2d): a switch like the calendar's
   *  (H8). The core moves the zones and the fields onto the row and the
   *  clocks of the scope chosen; leaving the whole series or its tail takes
   *  their answers back (H11, K8) — the fields as they were shown before the
   *  first, the rule, its deletions, the start it was set at, and what the
   *  save measures against — and its picks stay for a way back. A save or a list waiting
   *  for the series' load is cancelled: it was asked of the scope left. One
   *  sentence says what changed (H12), and that a rule changed elsewhere
   *  does not apply under "Nur dieser Termin" (H17). An untouched form
   *  stays untouched: its baseline brings the edges of the scope chosen
   *  once its series is loaded (`formBaseline`), and the private reminders
   *  still landing after it reach it. */
  const onScopeChange = (next: EditScope) => {
    if (next === editScope) return;
    const current = formRef.current;
    const { switched, back } = switchScopeZones({
      from: zoneFormFor(current, editScope),
      toWith: (rrule) => zoneFormFor({ ...current, rrule }, next),
      rrule: current.rrule,
      fields: fieldsRef.current,
      unanswered: current.zoneUnanswered,
    });
    saveAfterLoadRef.current = false;
    scopeSwitchRef.current += 1;
    setEditScope(next);
    // "Nur dieser Termin" shows the series' rule, which its save keeps: a
    // rule changed under another scope stays in the form for a switch back,
    // and is said once not to apply here (H17).
    const repeatLeft =
      next === 'occurrence' &&
      isOccurrence &&
      event != null &&
      repeatLeftBehind(event, back?.rrule ?? current.rrule);
    // Times the core cannot read: the save refuses them.
    if (switched === null) {
      const said = scopeSwitchAnnouncement(null, repeatLeft, t);
      if (said !== null) announce(said);
      return;
    }
    const after: FormState = {
      ...current,
      zoneState: switched.state,
      fields: switched.fields,
      ...(back === null
        ? {}
        : {
            rrule: back.rrule,
            exceptions: back.exceptions,
            zoneAnswer: back.zoneAnswer,
            zoneReference: back.zoneReference,
            zoneBaseline: back.zoneBaseline,
            zoneUnanswered: null,
          }),
    };
    if (back !== null || !untouched(current, appliedInitialRef.current)) setForm(after);
    if (back !== null) setRuleSetAt(back.ruleSetAt);
    const said = scopeSwitchAnnouncement(zoneScopeAnnouncement({
      view: eventZoneView(zoneFormFor(after, next)) ?? DEVICE_CLOCK_ZONE_VIEW,
      switched,
      // A pick of no zone is named as the list showed it before.
      pickedIn: zoneRef.current.viewOf(current).kind,
      timesBack: back !== null,
      allDay: current.allDay,
      fields: switched.fields,
      language: i18n.language,
      t,
    }), repeatLeft, t);
    if (said !== null) announce(said);
  };

  /** A row of the picker was chosen for `edge`. */
  const onZonePick = (edge: ZoneEdge, pick: ZonePick) => {
    setZonePickerOpen(false);
    const entry = zoneEntryOf(edge) ?? '';
    const current = formRef.current;
    const asked = zoneRef.current.formOf(current);
    if (asked === null) return;
    // The button waits for the series before the list opens (2g).
    if (seriesOfOccurrence !== null && seriesOfOccurrence !== 'loaded') return;
    const step = pickEdgeZone(asked, edge, pick, fieldsRef.current, ruleFactsOf(current));
    // No pick here: the button said why instead of opening the list.
    if (step.kind === 'none') return;
    // The zone in effect again — "Aktuell", its city or its group: nothing
    // changes, not even its spelling (120a).
    if (step.kind === 'unchanged') {
      announce(edgeUnchangedAnnouncement(edge, entry, t));
      return;
    }
    // No answer can be written (20a): the zone stays, and why is said.
    if (step.kind === 'refused') {
      announce(edgeRefusedAnnouncement(edge, step.reason, pick.kind === 'zone' ? pick.zone : null, t));
      return;
    }
    if (step.applied !== null) {
      applyZoneApplied(step.applied);
      sayZonePick(edge, step, step.applied, current);
      return;
    }
    if (step.question === null) return;
    setZoneQuestion({
      kind: 'pick',
      edge,
      step,
      entry,
      question: step.question,
      state: step.state,
      fields: step.fields,
      text: weekdayQuestion({
        change: step.question.change,
        start: step.question.start,
        rrule: step.question.rrule,
        zone: pick.kind === 'zone' ? pick.zone : null,
        language: i18n.language,
        t,
        ofSeries: step.question.occurrenceOf !== null,
      }),
      trigger: zoneButtonRef(edge),
      shown: false,
    });
  };

  /** The save again, from the form an answer left, once it has rendered,
   *  with the consents of the save that asked. */
  const submitAgain = useCallback(() => {
    const consent = lastConsentRef.current;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => void submitRef.current(null, consent)),
    );
  }, []);

  /** "Zeitzone nicht ändern" at a save, and "Ja" to "Ohne neue Zeitzone
   *  speichern?" (H9, H10): the start back on the series' zone, the fields
   *  with it, then the save goes on. The core keeps nothing only where it
   *  cannot read the times: the save then says so, never nothing. */
  const keepRuleZoneAndSave = () => {
    const asked = zoneRef.current.formOf(formRef.current);
    const kept = asked === null ? null : keepRuleZoneStep(asked, fieldsRef.current);
    if (kept !== null) applyZoneApplied(kept);
    submitAgain();
  };

  /** The weekday question's answer: carried out; after a pick it is said,
   *  at a save the save goes on from the form it leaves (H9). */
  const onZoneQuestionAnswer = (asked: ZoneQuestionAsk, answer: 'rule' | 'now') => {
    setZoneQuestion(null);
    const { change } = asked.question;
    const applied = appliedAnswer(
      asked.state,
      asked.fields,
      answer === 'rule' ? change.asRule : change.asNow,
      asked.question,
    );
    if (applied === null) return;
    applyZoneApplied(applied);
    if (asked.kind === 'pick') sayZonePick(asked.edge, asked.step, applied, formRef.current);
    else submitAgain();
  };

  /** „Zeitzone nicht ändern“: after a pick nothing changes; at a save the
   *  start goes back on the series' zone, and the save goes on (H9). */
  const onZoneQuestionKeep = (asked: ZoneQuestionAsk) => {
    setZoneQuestion(null);
    if (asked.kind === 'pick') {
      announce(edgeUnchangedAnnouncement(asked.edge, asked.entry, t));
      return;
    }
    keepRuleZoneAndSave();
  };

  // `acceptsLoss` is the loss question's yes, handed to the one submit it
  // starts (decisions 243-253); the form's own submit never carries it, so no
  // later save can. `savesAnyway` is the yes to "Trotzdem speichern?" (a new
  // series on UTC, reminders the calendar does not keep), carried on to the
  // loss question's submit so it is not asked twice.
  const onSubmit = useCallback(
    async (e: FormEvent | null, consent: SaveConsent = {}) => {
      e?.preventDefault();
      if (submitting) return; // re-entry guard while a slow PUT is in flight
      const acceptsLoss = consent.acceptsLoss === true;
      lastConsentRef.current = consent;
      // Whether the user already said yes to "Trotzdem speichern?" for this save.
      let answered = consent.savesAnyway === true;
      // What the calendar cannot store, asked once before anything is written
      // (Toni, 2026-11-30: "Erinnerung kommt nicht an", "Serie auf UTC"):
      // `true` where the question is now open and the save waits for it.
      const askSaveAnyway = (
        utcClock: string | null,
        zoneWaits = false,
        moveQuestion: Question | null = null,
        changed: readonly CalendarEvent[] = [],
      ): boolean => {
        if (answered) return false;
        // An appointment from a file: someone else's invitation set aside,
        // one the calendar holds already, or a calendar that cannot tell —
        // asked in the same question (Toni, 2026-11-30).
        const importQuestion =
          !isEdit && imported
            ? importConfirmation(
                {
                  events: [imported],
                  rows: [0],
                  into: () => importAs ?? { kind: 'new' },
                  held: importHeld,
                  calendar: importCalendarName,
                  surface: 'editor',
                },
                t,
              )
            : null;
        const target = calendars.find((c) => c.id === form.calendarId);
        const rows = keepRemindersAsDefault ? [] : attachedRows(form.reminders);
        // The changed occurrences a move brings lose theirs as well.
        const lost = viewOnly
          ? remindersLostIn(target, [])
          : remindersLostIn(target, [{ reminders: rows }], changed);
        const question = oneQuestion(
          // Only a new appointment comes from a file, only a stored one moves.
          importQuestion ?? moveQuestion,
          saveAnywayQuestion(
            {
              calendar: target?.name ?? '',
              utcClock,
              lost,
              placement: !targetIsLocal && !viewOnly,
              zoneWaits,
            },
            t,
          ),
        );
        if (question === null) return false;
        setSaveAsk({ ...question, trigger: question.zone ? startZoneButtonRef : null });
        return true;
      };
      // Saving from the repeat field counts as leaving it (134a).
      sayRepeatClock();
      setError(null);

      // The rows the user marked "only in Aperio" never go to the provider;
      // they are written to Aperio's own store after the save, against
      // whatever id the appointment ends up with.
      // `keepRemindersAsDefault` is about the CALENDAR's defaults, which are
      // attached rows by construction: it exists so an untouched default is
      // not promoted into a per-event alarm. A private row is never a
      // default — it came out of the store — so the gate must not empty it,
      // or an unrelated save (change the location, press Save) would delete
      // the user's private reminder here AND on every other device.
      const privateReminders = privateRows(form.reminders);
      // The stored rows arrive asynchronously and reach the form only while
      // it is still pristine. If they never landed, their absence from the
      // rows is ignorance, not a decision — and writing an empty list would
      // destroy them. If they did, the user removing the last one IS a
      // decision, and it must be written: judging by the rows still in the
      // form mistook that for a seed that never arrived, and the removed
      // reminder went on ringing on every device.
      const privateSeedLanded =
        privateSeed.reminders.length === 0 ||
        landedPrivateSeedRef.current === privateSeed.reminders;
      // Write them against whatever the appointment ended up being — a
      // create mints an id, an occurrence override makes a new event, a
      // series split makes a tail. The signature travels with them so the
      // row can find its event again after the provider remints the id.
      //
      // An emptied list is still written when there WAS a row: that is the
      // record of the decision, and a peer that has not heard yet must have
      // something to lose against. A failure here never fails the save — the
      // appointment is already stored, and a lost private reminder is worth
      // less than an error the user cannot act on.
      //
      // `oldKeyLivesOn` is for a save that leaves the event the dialog opened
      // where it was — an occurrence carved out of its series, the tail of a
      // split, an occurrence written into its series. Its row is that
      // event's and stays; only a save of the SAME event under another key
      // clears the old one (`privateReminderWrites`).
      const savePrivate = async (
        saved: CalendarEvent,
        { oldKeyLivesOn = false }: { oldKeyLivesOn?: boolean } = {},
      ) => {
        const hadSomethingToLose =
          privateSeed.reminders.length > 0 && privateSeedLanded;
        if (privateReminders.length === 0 && !hadSomethingToLose) return;
        const seriesId = seriesIdOf(saved);
        // The SIGNATURE has to describe the event the row is keyed by. A
        // save that carved one occurrence out of a series describes that
        // occurrence, not the series the row names — so only a save of the
        // series itself refreshes it; otherwise whatever was stored stands.
        const describesTheKeyedEvent = saved.id === seriesId;
        const oldCalendar = dialogCalendarId;
        const oldEvent = event ? seriesIdOf(event) : null;
        const writes = privateReminderWrites({
          to: {
            calendar_id: saved.calendar_id,
            event_id: seriesId,
            reminders: privateReminders,
            title: describesTheKeyedEvent
              ? saved.title
              : privateSeed.title || saved.title,
            starts_at: describesTheKeyedEvent
              ? saved.start
              : privateSeed.startsAt || saved.start,
          },
          from:
            !oldKeyLivesOn &&
            privateSeed.hadRow &&
            oldCalendar != null &&
            oldEvent != null
              ? { calendar_id: oldCalendar, event_id: oldEvent }
              : null,
        });
        for (const write of writes) {
          await setEventLocalReminders(write).catch(() => undefined);
        }
      };

      // A form shown as received writes only what Aperio keeps itself (and,
      // for a locked invitation, its own reminders), none of the fields: so
      // none of them is checked. A title the provider left empty, as on a
      // free/busy share, must not stop a reminder being set (review of the
      // read-only view, 2026-11-29).
      if (asReceived && event) {
        // A locked invitation writes its own reminders to the calendar.
        if (locked && askSaveAnyway(null)) return;
        setSubmitting(true);
        try {
          // The row Aperio keys its own things by. On a calendar Aperio cannot
          // write to: the series for an occurrence expanded from it, the row
          // itself otherwise. 77a: a locked invitation goes back as the
          // provider has it — the occurrence's own override by its id,
          // otherwise the series, read fresh — so no form value can reach the
          // wire, and the adapter decides against the server's copy whether
          // anything is sent at all.
          const loaded =
            isProviderOverride(event) || (viewOnly && seriesIdOf(event) === event.id)
              ? event
              : await getEventById(seriesIdOf(event), event.calendar_id);
          if (!loaded) {
            throw new Error(
              t('dialogs.event.seriesLoadFailed', { title: event.title }),
            );
          }
          let saved: CalendarEvent | null = null;
          if (locked) {
            const payload: CalendarEvent = {
              ...loaded,
              reminders: keepRemindersAsDefault ? [] : attachedRows(form.reminders),
              send_invitations: false,
            };
            // It waits as your answer does, which may be waiting still.
            saved = await apiUpdateEvent(payload, event.calendar_id, {
              before: loaded,
              mayWait: true,
            });
          }
          await savePrivate(loaded);
          // The colour only when it was changed, and under the row's own id:
          // a single change of a series wears its own (colours are looked up
          // by exact id), so writing the series' id there recoloured every
          // other occurrence, and a save that only added a reminder cleared
          // the series' colour.
          if (form.colorLabel !== (event.color_label ?? null)) {
            await setEventColor(loaded.id, loaded.calendar_id, form.colorLabel);
          }
          const said = t('dialogs.event.updated', { title: loaded.title });
          announce(await withWaiting(said, [saved], t));
          onClose();
        } catch (err) {
          setError(eventWriteErrorMessage(err, t));
        } finally {
          setSubmitting(false);
        }
        return;
      }

      const trimmedTitle = form.title.trim();
      if (!trimmedTitle) {
        setError(t('dialogs.event.titleRequired'));
        return;
      }
      if (!form.calendarId) {
        setError(t('dialogs.event.calendarRequired'));
        return;
      }
      // An occurrence's series, edited whole or from here on, that could not
      // be loaded has no clock to read the fields on: never the device's
      // (135a). One still loading is waited for, as the pick waits (2g), and
      // one that no longer repeats is said.
      if (seriesOfOccurrence === 'failed') {
        setError(t('dialogs.event.seriesLoadFailedOpen'));
        return;
      }
      if (seriesOfOccurrence === 'loading') {
        if (!saveAfterLoadRef.current) {
          saveAfterLoadRef.current = true;
          const switches = scopeSwitchRef.current;
          afterSeriesLoads((loaded) => {
            // The scope was switched meanwhile: this save was asked of the
            // one left, and the switch cancelled it.
            if (switches !== scopeSwitchRef.current) return;
            saveAfterLoadRef.current = false;
            if (loaded) void submitRef.current(null, consent);
          });
        }
        return;
      }
      if (seriesOfOccurrence === 'gone' && event) {
        setError(t('dialogs.event.thisAndFutureNotRepeating', { title: event.title }));
        return;
      }

      // A typed time a clock skips: said under its field, and saving refuses
      // it with the same words (H5).
      const gap = zoneSaveRefusalText({ fields, refusal: undefined, readOnly: null, language: i18n.language, t });
      if (gap !== null) {
        setError(gap);
        return;
      }

      // All-day events go on the wire with an EXCLUSIVE end (last day + 1,
      // local midnight) — the convention the views and every provider
      // adapter assume. The form's end-date input stays inclusive.
      const { start, end } = formInstants(fields, form.allDay);
      if (!start || !end) {
        setError(t('dialogs.event.dateInvalid'));
        return;
      }
      if (new Date(end).getTime() < new Date(start).getTime()) {
        setError(t('dialogs.event.endBeforeStart'));
        return;
      }
      // A file's appointment is asked about only once what the calendar
      // holds and whose it is are known.
      if (!isEdit && imported) {
        if (importHeld.status === 'checking') {
          setError(t('fileImport.held.editorStillChecking', { calendar: importCalendarName }));
          return;
        }
        if (importAs?.kind === 'checking') {
          setError(t('fileImport.invitation.stillChecking'));
          return;
        }
      }
      // The zones (H8 to H10): the core refuses, waits, asks the weekday
      // question about a series' clock change a switch left, or names the
      // zones to write. An answer, or the start put back on the series' zone,
      // applies, and the save starts again from the form it leaves. Nothing
      // is written before.
      let savedZones: SavedZones;
      const step = zoneSaveStep(
        zoneFormOf(form),
        zoneChangesOf({
          fields,
          reference: form.zoneReference,
          allDay: form.allDay,
          openedAllDay: zoneOpened?.all_day === true,
          rrule: form.rrule,
        }),
        fields,
        ruleFactsOf(form),
      );
      switch (step.kind) {
        case 'none':
          setError(t('dialogs.event.dateInvalid'));
          return;
        case 'refused':
          setError(
            zoneSaveRefusalText({
              fields,
              refusal: step.refusal,
              readOnly: step.readOnly,
              undo: step.undo,
              language: i18n.language,
              t,
            }),
          );
          return;
        case 'keepRefused':
          setError(keepRuleZoneRefusedText(step, t));
          return;
        case 'wait':
          // A wait for valid times is the refusal of the times.
          if (step.wait === 'times') {
            setError(t('dialogs.event.dateInvalid'));
            return;
          }
          setKeepAsk(keepRuleZoneQuestion(step.ruleZone, t, step.refusal));
          return;
        case 'ask':
          setZoneQuestion({
            kind: 'save',
            question: step.question,
            state: step.state,
            fields,
            text: weekdayQuestion({
              change: step.question.change,
              start: step.question.start,
              rrule: step.question.rrule,
              zone: step.newZone,
              language: i18n.language,
              t,
              ofSeries: step.question.occurrenceOf !== null,
              atSave: true,
              keepRefused:
                step.keepRefusal === null
                  ? null
                  : { refusal: step.keepRefusal, ruleZone: step.ruleZone },
            }),
            trigger: null,
            shown: false,
          });
          return;
        case 'apply':
          applyZoneApplied(step.applied);
          submitAgain();
          return;
        case 'write':
          savedZones = step.saved;
          break;
      }
      // Notify attendees: the rule the checkbox and the sentence show
      // (`attendeeNotice`, decisions 70a, 74a and 76a).
      const targetCal = calendars.find((c) => c.id === form.calendarId);
      const sendInvitations = sendsInvitationsFor(
        attendeeNotice({
          calendar: targetCal,
          attendees: form.attendees,
          original: noticeOriginal,
          byFile: invitesByFile,
        }),
        notifyAttendees,
      );

      // Into another calendar the appointment is written anew, and does not
      // carry everything the old one has: read first, and asked with the rest
      // (Toni, 2026-12-22). The series is read from its provider, whose
      // original is deleted afterwards.
      const move: SavedMoveForm | null =
        event && form.calendarId !== event.calendar_id
          ? {
              scope: isOccurrence ? editScope : null,
              occurrenceIso: isOccurrence ? occurrenceIsoOf(event) : null,
              rrule: form.rrule,
              ruleSetAt: ruleSetAtHere,
              zoneAnswered: form.zoneAnswer !== null,
              timesStand: timesStand(event, {
                start,
                end,
                all_day: form.allDay,
                tzid: savedZones.tzid,
                end_tzid: savedZones.end_tzid,
              }),
              byFile: invitesByFile,
              sendInvitations,
              source: readCalendar,
              target: targetCal,
            }
          : null;
      // The yes answers the save it was asked about: the fields stay editable
      // for a moment while the series is read.
      let moved = consent.moved ?? null;
      if (moved && (!move || moved.key !== savedMoveKey(move))) {
        moved = null;
        answered = false;
      }
      if (moved === null && event && move) {
        setSubmitting(true);
        try {
          moved = await readWait(() =>
            prepareSavedMove(event, move, { getEventById, getWholeSeries }),
          );
        } catch (err) {
          // Nothing was written: the form stays.
          setError(
            err instanceof SeriesNotLoadedError
              ? t('dialogs.event.seriesLoadFailed', { title: event.title })
              : eventWriteErrorMessage(err, t),
          );
          return;
        } finally {
          setSubmitting(false);
        }
        // The dialog is gone: nothing asks there any more.
        if (!shownRef.current) return;
        lastConsentRef.current = { ...consent, moved };
      }
      const moveQuestion =
        moved &&
        newCalendarQuestion(
          moved.loss,
          { calendar: targetCal?.name ?? '', source: readCalendar },
          t,
        );
      // The start's picker may wait for the save (138a): then "Nein" does
      // not land on it, and the question says what helps (R3).
      const waits = view.start.wait !== null;
      if (askSaveAnyway(view.calendarRefuses, waits, moveQuestion, moved?.changed)) return;

      // The series keeps its exceptions; its zones are the ones the core
      // names (`SavedZones`): the stored ones as they are written while
      // untouched (3a), the device's for something new (E1), a single's
      // after its repeat is switched on or off (E6, H2). An imported
      // appointment keeps the file's gaps and zones, as an event edited here
      // keeps its own (136a, F4).
      const opened = event && withReadExceptions(event, moved);
      const storedExceptions =
        (isOccurrence ? opened?.recurrence : (opened?.recurrence ?? imported?.recurrence))
          ?.exceptions ?? [];
      // A rule that is no stored series' own — a file's included, whose end
      // was read once as a day (`importedRule`) — holds its end as the typed
      // day until here: spelled through that day on the facts saved (141a,
      // D3), the start saved and the zone saved.
      const ruleToSave = storedRule
        ? form.rrule
        : settledEnd(form.rrule, { start, allDay: form.allDay, tzid: savedZones.tzid });
      const savedRepeat = savedSeries(ruleToSave, form.exceptions ?? storedExceptions, {
        tzid: savedZones.tzid,
        end_tzid: savedZones.end_tzid,
      });

      setSubmitting(true);
      // Only the series' own write asks (decisions 246, 247). A split's cut
      // refused the same way shows the sentence, because a yes there would
      // write the new series a second time. The carry asks on its own, once
      // after its loop, for its copies' series writes (decision 251).
      let lossAskable = false;
      let sentSave: string | null = null;
      let consentSent = false;
      try {
        // The reminders list to send to the server. When
        // `keepRemindersAsDefault` is still true, the editor was never
        // touched and the rows the user is looking at came from the
        // calendar's default — sending them would silently promote
        // the default to a per-event VALARM that lives on the wire
        // independently of the default. Sending `[]` instead keeps
        // the calendar default a default.
        const remindersForWire = keepRemindersAsDefault
          ? []
          : attachedRows(form.reminders);

        // The way taken here is the one the calendar's next meeting opens
        // with (E6).
        void rememberInvitationWay();
        // When the target stores the color natively (local, or color-capable
        // CalDAV via RFC 7986 COLOR), apiCreate/UpdateEvent already carries it
        // on `color_label` — so the extra setEventColor call is only needed
        // for non-capable externals, where it writes a host-local override.
        const storesColorNatively =
          targetCal?.account_id === 'local' ||
          targetCal?.supports_event_color === true;

        // Whether the carry question has already taken over the dialog stack:
        // it closes this editor itself, so closing again below would pop the
        // question instead.
        let carriedToGroup = false;
        if (isEdit && event) {
          const seriesId = seriesIdOf(event);

          // Already an override — the user is editing an occurrence they have
          // edited before. There is nothing to carve out: the row in front of
          // them IS the exception, and the series already has its EXDATE. So
          // update it in place, by its OWN id.
          //
          // Without this branch it fell through to the series update below,
          // which writes to `seriesId` — and `seriesId` now resolves an
          // override to its master. "Just this one" would have rewritten the
          // whole series, which is the one outcome this dialog exists to
          // prevent.
          // What "only this occurrence" does to the series it belongs to:
          // write the occurrence itself where the provider can hold an
          // exception, carve it out where it cannot (decision 79b, the rule
          // both editors and both drag paths share).
          // The zones the occurrence is written with, in place or carved
          // out: the core's.
          const occurrenceZones = { tzid: savedZones.tzid, end_tzid: savedZones.end_tzid };
          const occurrenceWriteKind = occurrenceWrite({
            row: event,
            calendar: calendars.find((c) => c.id === event.calendar_id),
            scope: editScope,
            // An occurrence that also changes calendar leaves its series: the
            // series stays where it is, so the copy cannot be an exception of it.
            destination:
              form.calendarId !== event.calendar_id ? 'another-calendar' : 'in-series',
          });
          if (occurrenceWriteKind.kind === 'in-place') {
            const overrideRow: CalendarEvent = {
              ...event,
              // The id ADDRESSES the occurrence: its own when the provider
              // already holds the exception, the minted one when this save is
              // what creates it.
              id: occurrenceWriteKind.id,
              title: trimmedTitle,
              calendar_id: form.calendarId,
              start,
              end,
              all_day: form.allDay,
              location: form.location.trim() || null,
              description: form.description.trim() || null,
              // An override is one instance and owns no rule. Its zones are
              // the core's (`SavedZones`): the row's as read while untouched,
              // the series' on an expanded occurrence and its own on an
              // exception (T9), else the ones picked.
              recurrence: null,
              ...occurrenceZones,
              ...colourSent(event, form.colorLabel),
              reminders: remindersForWire,
              attendees: form.attendees,
              send_invitations: sendInvitations,
              invites_by_file: invitesByFile,
            };
            // What comes back is normally the override itself. Exchange may
            // instead detach it as a single of its own, when it will not move
            // an exception past a neighbouring occurrence, so the colour and
            // the carry follow the row that came back. The private reminders
            // stay on the series, where an override's belong.
            // It can wait for its provider as a whole event does.
            const landed = await apiUpdateEvent(overrideRow, event.calendar_id, {
              before: openedWithLink(openedCopy(event), linkedRef.current),
              mayWait: await isUngrouped(event, eventGroupsForEvents),
            });
            // The occurrence stays in its series: the series keeps its key.
            await savePrivate(overrideRow, { oldKeyLivesOn: true });
            if (!storesColorNatively) {
              await setEventColor(
                landed.id,
                landed.calendar_id,
                form.colorLabel,
              );
              if (landed.id !== overrideRow.id) {
                // The override's id names nothing any more.
                await setEventColor(
                  overrideRow.id,
                  overrideRow.calendar_id,
                  null,
                ).catch(() => undefined);
              }
            }
            const said = t('dialogs.event.occurrenceUpdated', { title: trimmedTitle });
            announce(await withWaiting(said, [landed], t));
            // The other copies have a series each, so carrying this means
            // carving the same occurrence out of them — not updating a row.
            // `offerToCarry` closes the editor itself when it asks; when it
            // stays silent nothing has closed yet. The update of a series
            // invited by file comes after the carry question, or alone.
            const followUp = occurrenceUpdate(event, landed, occurrenceZones);
            if (
              !(await offerToCarry(
                event,
                landed,
                'occurrence',
                occurrenceIsoOf(event),
                overrideRow,
                null,
                followUp,
              ))
            ) {
              onClose();
              if (followUp) openSendInvitation(followUp);
            }
            return;
          }

          if (occurrenceWriteKind.kind === 'carve-out') {
            // The provider cannot keep a changed occurrence inside its series,
            // so the occurrence leaves it: the series skips the slot and a
            // standalone event takes its place. The copy comes FIRST, as in
            // the move (`moveActions.ts`): a create that fails — another
            // calendar's account offline, say — then leaves the series whole,
            // where skipping first would have lost the occurrence.
            const occIso = occurrenceWriteKind.occurrence;
            await settleEvent(seriesId, event.calendar_id);
            {
              const created = await apiCreateEvent({
                calendar_id: form.calendarId,
                title: trimmedTitle,
                description: form.description.trim() || null,
                location: form.location.trim() || null,
                start,
                end,
                all_day: form.allDay,
                recurrence: null,
                // The standalone event keeps the zones the occurrence stood
                // on, or the ones picked: the core's (E6, T9).
                ...occurrenceZones,
                ...colourSent(event, form.colorLabel),
                reminders: remindersForWire,
                sound: null,
                attendees: form.attendees,
                send_invitations: sendInvitations,
                invites_by_file: invitesByFile,
                ...organizerOf(event ?? {}),
              });
              // The standalone event stands: a busy provider that kept the
              // occurrence in its series is said, and the editor only closes;
              // any other failure never reads as "nothing was changed" (277).
              const removed = await removeOriginalAfterCopy('skip', () =>
                addEventExdate(seriesId, occIso, event.calendar_id),
              );
              // The series lives on without this slot, or with it while the
              // provider is busy: it keeps its key, and the event that stands
              // gets what Aperio keeps for it either way.
              await savePrivate(created, { oldKeyLivesOn: true });
              if (!storesColorNatively) {
                await setEventColor(
                  created.id,
                  created.calendar_id,
                  form.colorLabel,
                );
              }
              if (!removed) {
                throw new CloseOnlyNotice(
                  carvedOccurrenceKeptSentence(
                    created.title,
                    event.calendar_id,
                    created.calendar_id,
                    (id) => calendars.find((c) => c.id === id)?.name,
                    t,
                  ),
                );
              }
              announce(
                t('dialogs.event.occurrenceUpdated', { title: trimmedTitle }),
              );
              // A series invited by file: its guests hear of the gap by an
              // update of the series, then of the occurrence by an invitation
              // to the appointment that now stands for it (review round 6).
              // A series its provider invites to still leaves the new
              // appointment to invite, where it went to a calendar that sends
              // by file (review round 7).
              const carvedFollowUp: InvitationSendOffer<CalendarEvent> | null =
                event.invites_by_file === true && event.attendees.length > 0
                  ? {
                      event,
                      offer: 'update',
                      then: sendsAfterSave(created, null),
                    }
                  : sendsAfterSave(created, null);
              if (
                !(await offerToCarry(
                  event,
                  created,
                  'occurrence',
                  occIso,
                  // The zones it was written with, as the in-place branch
                  // hands them over (3.9c).
                  { ...created, ...occurrenceZones },
                  null,
                  carvedFollowUp,
                ))
              ) {
                onClose();
                if (carvedFollowUp) openSendInvitation(carvedFollowUp);
              }
              return;
            }
          }

          // The recurrence "this and all following" writes, with the rule the
          // repeat field shows (decision 197), moved to the start actually
          // written: the series' own read against `opened` (in
          // `tailSeriesFor`), the user's from the start they set it at. A
          // rule that cannot move with the date or time is said in words,
          // before anything is written (decision 193). The field reads the
          // form's start; a series rewritten whole from its first occurrence
          // keeps its own clock's time where the fields' reading did not
          // change (`seriesTimesFromOccurrenceEdit`), and its rule follows
          // that.
          // The calendar the series is written to, for the rule moved there.
          // A split's new series, and the whole series rewritten from its
          // first occurrence, write the zones the core names (`SavedZones`):
          // a zone picked here (K8), else the series' while it keeps its
          // kind, none all-day, and where it gets a time of day the default
          // the core gives there (E1), also without a repeat; its rule, its
          // bound and its exceptions are computed on that zone (on a picked
          // clock as the answer moved the tail, `answeredTail`).
          const tailCalendar = calendarZoneFacts(
            calendars.find((c) => c.id === form.calendarId),
          );
          const tailZones = { tzid: savedZones.tzid, end_tzid: savedZones.end_tzid };
          const tailSeriesForEdit = (
            args: Omit<
              Parameters<typeof tailSeriesFor>[0],
              'opened' | 'rule' | 'whole' | 'calendar' | 'endsByDate' | 'intoAnotherCalendar'
            >,
            opened: string,
            own: {
              from: string;
              /** The start the user set the rule at, in the frame this save
               *  writes; `ruleSetAtHere` where not given. */
              setAt?: string | null;
              refused: 'thisAndFuture' | 'series';
              whole?: boolean;
              /** The zone the core names for a series that gets a time of
               *  day here (`SavedZones`), where it names one. */
              zone?: string | null;
            },
          ) => {
            try {
              const openedRule = event.recurrence?.rrule ?? null;
              let rule = form.rrule;
              const setAt = own.setAt === undefined ? ruleSetAtHere : own.setAt;
              const set = setAt !== null || rule !== openedRule;
              if (set && rule) {
                // The user's rule names the days the field showed: it moves
                // from the start it was set at — as it would have been
                // written — to the start written now, as the field showed it.
                const moved = movedTailRule({
                  rrule: rule,
                  series: {
                    tzid: seriesZoneOf(args.master),
                    all_day: args.master.all_day,
                    endsByDate: seriesEndsByDate,
                  },
                  from: setAt ?? own.from,
                  opened: setAt ?? opened,
                  tail: args.tail,
                  calendar: tailCalendar,
                  zone: own.zone,
                });
                if (moved.outcome === 'refused') {
                  throw new TailShiftRefusedError(moved.reason);
                }
                rule = moved.rrule;
              }
              return tailSeriesFor({
                ...args,
                opened,
                rule: { form: rule, opened: openedRule, touched: set },
                whole: own.whole,
                calendar: tailCalendar,
                zone: own.zone,
                endsByDate: seriesEndsByDate,
                intoAnotherCalendar: form.calendarId !== event.calendar_id,
              });
            } catch (err) {
              if (err instanceof TailShiftRefusedError) {
                throw new Error(
                  t(
                    own.refused === 'series'
                      ? 'dialogs.event.seriesShiftRefused'
                      : 'dialogs.event.thisAndFutureShiftRefused',
                    {
                      title: event.title,
                      reason: t(`dialogs.moveScope.refusal.${err.reason}`),
                    },
                  ),
                );
              }
              throw err;
            }
          };

          // The link of a meeting made here, or taken out, is in the opened event: for an
          // occurrence without a row of its own that is its series.
          const seriesLink = isProviderOverride(event) ? null : linkedRef.current;

          // No `event.recurrence` precondition: this branch reads the rule
          // off the MASTER it loads below, and an override — which is exactly
          // the row a user splits a series at — carries none of its own.
          // "This and all following" where nothing comes before: the whole
          // series from here, written in place by the series branch below
          // (decision 118).
          let wholeFromCut: {
            series: CalendarEvent;
            occIso: string;
            /** The series as loaded, whose occurrences the cut counts from. */
            master: CalendarEvent;
            plan: WholeSeriesPlan;
            /** The series from the cut moved onto the clock picked for it,
             *  and its plan (K8); `undefined` where the rule's clock did not
             *  change. */
            answered: { series: CalendarEvent; plan: WholeSeriesPlan } | undefined;
          } | null = null;
          if (isOccurrence && editScope === 'this_and_future') {
            // Split the series at this occurrence: create a NEW series from
            // here carrying the edits, then truncate the original to end just
            // before it (keeping its own fields; the order is decision 136,
            // see `writeSeriesSplit`). The new series continues the
            // original PATTERN (with the remaining COUNT) — unless the user
            // changed the rule in the form, which then is the new series' rule
            // (decision 121).
            const occIso = occurrenceIsoOf(event);
            // Pass the owning calendar so an EXTERNAL master resolves via the SWR
            // cache. A null master (cold cache) is a hard error, never a silent
            // fall-through to a whole-series edit that would move every occurrence.
            const master =
              moved?.whole?.series ?? (await readOpenedSeries(event));
            if (!occIso || !master) {
              throw new Error(
                t('dialogs.event.thisAndFutureLoadFailed', {
                  title: event.title,
                }),
              );
            }
            // Loaded, but no longer a series — changed elsewhere since this row
            // was drawn. There is nothing to split, and the form holds an
            // occurrence of a rule that is gone: saying why beats "could not be
            // loaded", which a retry cannot fix.
            const masterRecurrence = master.recurrence ?? null;
            if (!masterRecurrence?.rrule) {
              throw new Error(
                t('dialogs.event.thisAndFutureNotRepeating', {
                  title: event.title,
                }),
              );
            }
            // With the rows the provider keeps for single occurrences: one
            // changed in Outlook is listed among the master's exceptions, and
            // only its own row says it is still there (decision 125).
            const seriesRows =
              moved?.whole?.rows ?? (await readSeriesRows(master, getSeriesRows)).rows;
            const plan = planSeriesSplit(master, occIso, seriesRows);
            // Nor is a split that cannot be planned: falling through to the
            // series edit moved every occurrence (see `planSeriesSplit`). The
            // phone has always refused it.
            if (plan == null) {
              throw new Error(
                t('dialogs.event.thisAndFutureLoadFailed', {
                  title: event.title,
                }),
              );
            }
            // A zone picked here (K8): the tail is written as a series of its
            // own that begins at the cut, moved onto the clock the answers
            // chose as a whole series is (95a), with only its own deletions
            // and rows; the head is still cut by the split's own plan.
            // Nothing where the rule's clock did not change. A tail that
            // cannot be planned on its new clock is refused before anything
            // is written, as a split that cannot be planned is.
            let answered: { series: CalendarEvent; plan: WholeSeriesPlan } | undefined;
            try {
              answered = answeredTail({
                master,
                plan,
                cutoffIso: occIso,
                rows: seriesRows,
                answer: form.zoneAnswer,
                ruleClock: form.zoneState.ruleClock,
                endsByDate: seriesEndsByDate,
              });
            } catch {
              throw new Error(
                t('dialogs.event.thisAndFutureLoadFailed', {
                  title: event.title,
                }),
              );
            }
            if (plan.kind === 'whole') {
              wholeFromCut = {
                series: seriesFromCut(master, plan, occIso),
                occIso,
                master,
                plan,
                answered,
              };
            } else {
              // What the repeat field shows — the series' own pattern from
              // here on, moved with a new date, or what the user set there —
              // the zone; and the deleted occurrences, carried along with the
              // edit by their place or their day (decisions 152, 188, 189,
              // 197; the core's rule, see `tailSeriesFor`). Decided before
              // anything is written, so a failure changes nothing. On a
              // picked clock the tail is that series of its own, rewritten
              // from its start as a whole series is (198, K8).
              const tailSeries = {
                ...(answered
                  ? tailSeriesForEdit(
                      {
                        master: answered.series,
                        cutoffIso: answered.series.start,
                        plan: answered.plan,
                        tail: { start, all_day: form.allDay },
                      },
                      answered.series.start,
                      {
                        from: answered.series.start,
                        refused: 'thisAndFuture',
                        whole: true,
                        zone: tailZones.tzid,
                      },
                    )
                  : tailSeriesForEdit(
                      {
                        master,
                        cutoffIso: occIso,
                        plan,
                        tail: { start, all_day: form.allDay },
                      },
                      event.start,
                      {
                        from: occIso,
                        refused: 'thisAndFuture',
                        zone: tailZones.tzid,
                      },
                    )),
                ...tailZones,
              };
              // The arithmetic — the COUNT the tail keeps, the EXDATEs that
              // travel with it, the series' zone it splits on — lives in
              // `planSeriesSplit`; the order and the undo in
              // `writeSeriesSplit`. See shared/seriesSplit.ts for why each of
              // those details decides whether the two halves line up.
              // The cut as the provider saved it: deleted occurrences it brought
              // back and that could not be deleted again ride on it (253).
              const head: { saved?: CalendarEvent } = {};
              // What the old part stays, and what it is made from.
              const opened = openedWithLink(master, seriesLink);
              const written = await wait(
                createsInSteps(
                  calendars.find((c) => c.id === form.calendarId),
                  tailSeries.recurrence,
                ),
                () => writeSeriesSplit(
                  {
                    settle: () => settleEvent(master.id, master.calendar_id, opened),
                    createTail: () =>
                      apiCreateEvent(
                        {
                          calendar_id: form.calendarId,
                          title: trimmedTitle,
                          description: form.description.trim() || null,
                          location: form.location.trim() || null,
                          start,
                          end,
                          all_day: form.allDay,
                          ...tailSeries,
                          ...colourSent(event, form.colorLabel),
                          reminders: remindersForWire,
                          sound: null,
                          attendees: form.attendees,
                          send_invitations: sendInvitations,
                          invites_by_file: invitesByFile,
                          ...organizerOf(master),
                        },
                      ),
                    // Notify on the truncate too (symmetric with delete-this-and-
                    // following): on notify-flag providers attendees must be told
                    // the original series now ends before the cutoff, or they keep
                    // the old occurrences AND get the new tail invite.
                    truncate: async (headRule) => {
                      head.saved = await apiUpdateEvent(
                        {
                          ...opened,
                          recurrence: { ...masterRecurrence, rrule: headRule },
                          // The head keeps the series' guests and its way:
                          // they hear that it ends early as that way tells
                          // them — by the switch the editor shows, or, where
                          // the tail went to the file and no switch shows,
                          // as a provider tells every change (review round
                          // 2, finding 12).
                          send_invitations: sendsInvitationsFor(
                            attendeeNotice({
                              calendar: targetCal,
                              attendees: master.attendees ?? [],
                              original: master,
                              byFile: master.invites_by_file === true,
                            }),
                            invitesByFile && master.invites_by_file !== true
                              ? true
                              : notifyAttendees,
                          ),
                          // The head keeps the series' guests, and with them
                          // the series' way (review round 1, finding 13).
                          invites_by_file: master.invites_by_file === true,
                          truncate_tail_overrides: true,
                        },
                        master.calendar_id,
                        { before: opened },
                      );
                    },
                    // The undo of the create, told as the create was.
                    removeTail: (tail) =>
                      deleteEventById(tail.id, tail.calendar_id, sendInvitations),
                  },
                  plan,
                ),
              ).catch((err: unknown) => {
                const date = cutoffDay(occIso, i18n.language);
                // The new series was created and could neither be completed
                // nor deleted again (decisions 203, 210): it may stand beside
                // the old one, which runs on uncut. Said on screen, and only
                // closed: saving again would create another.
                const leftover = eventWriteLeftover(err);
                if (seriesTailMayStand(err) && leftover) {
                  const sentence = t('dialogs.event.thisAndFutureNewMayStand', {
                    title: trimmedTitle,
                    date,
                  });
                  throw new CloseOnlyNotice(
                    leftover.invited
                      ? `${sentence} ${t('dialogs.event.writeError.invitationsMayHaveGone')}`
                      : sentence,
                  );
                }
                // The old series was not cut, and the new one could not be
                // deleted again: it may stand twice. That is said first, with
                // what went wrong — and only closed, as above (210).
                // The new one was made with its invitation.
                if (seriesMaybeShownTwice(err)) {
                  const sentence = t('dialogs.event.thisAndFutureMaybeTwice', {
                    title: trimmedTitle,
                    date,
                    detail: eventWriteFailureReason(err, t),
                  });
                  throw new CloseOnlyNotice(
                    sendInvitations
                      ? `${sentence} ${t('dialogs.event.writeError.invitationsMayHaveGone')}`
                      : sentence,
                  );
                }
                // Cutting the old series was refused and the new one deleted
                // again: nothing changed, but invitees it invited got its
                // cancellation too (212).
                if (seriesTailRemoved(err) && sendInvitations) {
                  throw new Error(
                    `${eventWriteErrorMessage(err, t)} ${t('dialogs.event.writeError.invitationsCancelledToo')}`,
                  );
                }
                throw err;
              });
              const created = written.tail;
              // The tail is a continuation of the same appointment, so it gets
              // the private list under its new id. The head keeps its own
              // under the series key: it still has every occurrence before
              // the change.
              await savePrivate(created, { oldKeyLivesOn: true });
              if (!storesColorNatively) {
                await setEventColor(
                  created.id,
                  created.calendar_id,
                  form.colorLabel,
                );
              }
              // The other copies have a series each, so carrying this means
              // splitting theirs at the same point — not updating a row. A
              // tail moved onto a clock picked for it carries the clock (K5,
              // K8): each copy is asked of the core how it takes it from its
              // own cut, as a series' copy is (143a), and a single gets your
              // own move (K13). A zone changed without an answer was never
              // asked of the core and still offers no carry (137a): the
              // carry would write start and end without zone and rule. One
              // without a zone only because its calendar keeps none was
              // never picked, and carries as before.
              const tailAsSaved = { ...tailSeries, start, end, all_day: form.allDay };
              const zoneMove =
                answered === undefined
                  ? null
                  : tailZoneMove({
                      master,
                      plan,
                      cutoffIso: occIso,
                      saved: tailAsSaved,
                      answer: form.zoneAnswer,
                    });
              const zoneUnasked =
                answered !== undefined && seriesZoneChanged(master, tailAsSaved) && zoneMove === null;
              const goOn = async () => {
                if (
                  zoneUnasked ||
                  !(await offerToCarry(event, created, 'future', occIso, created, zoneMove))
                ) {
                  onClose();
                }
              };
              // The new series is written even when cutting the old one short
              // may not have reached the provider (145): then the old one may
              // still run through the cutoff. That is said on screen, focused,
              // and the editor goes on only once it is closed (146) — an
              // announcement alone was never seen, and the carry dialog
              // opening next spoke over it.
              //
              // Cutting the old series can make Exchange bring its deleted
              // occurrences back too (a zone it writes again, 247); any it
              // could not delete again are said the same way (253). And so is
              // a new series the last look at missed.
              const cut =
                written.headCut === 'unsure'
                  ? t('dialogs.event.thisAndFutureUpdatedMaybeTwice', {
                      title: trimmedTitle,
                      date: cutoffDay(occIso, i18n.language),
                      detail: eventWriteFailureReason(written.failure, t),
                    })
                  : deletionsNotRestoredSentence(
                      head.saved?.deletions_not_restored,
                      trimmedTitle,
                      i18n.language,
                      t,
                    );
              const missed = lastLookMissedSentence(created, trimmedTitle, t);
              const sentence = [cut, missed].filter(Boolean).join(' ');
              if (sentence) {
                // Left while it saved: no dialog to put the notice in, so it
                // is said, once, and nothing opens after the user has gone.
                if (!shownRef.current) {
                  announce(sentence);
                  return;
                }
                leavingNotice.current = false;
                setSplitNotice({ sentence, proceed: goOn });
                return;
              }
              announce(
                t('dialogs.event.thisAndFutureUpdated', { title: trimmedTitle }),
              );
              await goOn();
              return;
            }
          }

          // The row that is the series. The scope prompt opens the series
          // itself, so a row of a series gets here only when no prompt set its
          // scope, when an occurrence edit could not be planned, or when "this
          // and all following" has nothing before it (`wholeFromCut`, decision
          // 118); a split that cannot be planned throws above instead. Its
          // fields hold that occurrence: the series is read — loaded, or taken
          // from the cut, with its start there and its rule from there on — and
          // the edit is read as a change to it, so an untouched date leaves the
          // series start where it is and an untouched rule stays the series'.
          const loadedSeries = wholeFromCut
            ? wholeFromCut.series
            : isOccurrence
              ? (moved?.whole?.series ?? (await readOpenedSeries(event)))
              : opened;
          if (!loadedSeries) {
            throw new Error(
              t('dialogs.event.seriesLoadFailed', { title: event.title }),
            );
          }
          // The stored series moved onto another zone here, by an answer of
          // the core (`ruleClock`; question 12 of stage 12): the edit is
          // measured against the series as the answer leaves it — its start,
          // rule and exceptions on the new zone — so an answer that moved the
          // start is not moved again by the rule moving with the date, and a
          // date moved after it counts on the new clock. Where the fields hold
          // one of its occurrences, against that occurrence where the answer
          // put it (`zoneBaseline`), as the repeat field reads it.
          // "This and all following" from the first occurrence on stands
          // on the clock picked for it as `answeredTail` moved it (K8).
          const loadedRecurrence = loadedSeries.recurrence;
          const ruleClock = form.zoneState.ruleClock;
          const series = wholeFromCut
            ? (wholeFromCut.answered?.series ?? loadedSeries)
            : seriesAsAnswered(loadedSeries, form.zoneAnswer, ruleClock);
          const times = isOccurrence
            ? seriesTimesFromOccurrenceEdit(
                series,
                seriesZoneOf(series),
                occurrenceAsAnswered(event, form.zoneBaseline),
                { start, end },
                form.allDay,
                fields.startClock,
              )
            : { start, end };
          // The start the user set the rule at, where "this and all following"
          // from the first occurrence rewrites the series (`wholeFromCut`):
          // read as a change to the series from its cut, as its start is, and
          // as a form of the kind it was noted in (`cutRuleSetAt`).
          const cutSetAt =
            wholeFromCut && isOccurrence
              ? cutRuleSetAt(
                  {
                    series,
                    occurrence: occurrenceAsAnswered(event, form.zoneBaseline),
                    allDay: form.allDay,
                    startClock: fields.startClock,
                  },
                  ruleSetAtHere,
                  ruleSetAt,
                  Date.parse(end) - Date.parse(start),
                )
              : ruleSetAtHere;
          // A row of a series saves the series as loaded: its rule where the
          // form did not change the row's, its exceptions, and the zones the
          // core names (`SavedZones`).
          const seriesRule =
            form.rrule === (event.recurrence?.rrule ?? null)
              ? (series.recurrence?.rrule ?? form.rrule)
              : form.rrule;
          const seriesWrite = isOccurrence
            ? savedSeries(
                seriesRule,
                form.exceptions ?? series.recurrence?.exceptions ?? [],
                { tzid: savedZones.tzid, end_tzid: savedZones.end_tzid },
              )
            : savedRepeat;
          // The whole series moves as "this and all following" from its own
          // start would (decision 198): when its start moved or it switched
          // between all-day and a time of day, its rule moves with the date,
          // its deleted occurrences keep their place, its bound the length and
          // its zone follows the kind (191, 195). Its start stays where the
          // edit put it, off its own rule too, as providers show such a start.
          // Untouched, the recurrence stays as it is: a new title respells no
          // exception. Another calendar writes the series there as a NEW one
          // (224, 259), with its real deletions only, so an occurrence changed
          // elsewhere comes back at its usual time instead of travelling as a
          // deletion: moved by the plan, the plan says so (`asNewSeries`);
          // otherwise its real deletions (`newSeriesRecurrence`) go the way the
          // exceptions go, where they are or at a new time of day.
          const movesCalendar = form.calendarId !== event.calendar_id;
          const rewritesFromStart =
            Date.parse(times.start) !== Date.parse(series.start) ||
            form.allDay !== series.all_day ||
            // A rule the user set at another start moves to this one.
            (ruleSetAtHere !== null && Date.parse(ruleSetAtHere) !== Date.parse(times.start));
          // How far the zone answers moved every occurrence (95a), for a
          // whole series moved onto another zone here with an answer, and
          // for one rewritten from its first occurrence on (K8).
          const zoneShift =
            ruleClock !== null &&
            form.zoneAnswer !== null &&
            loadedRecurrence?.rrule
              ? form.zoneAnswer.movedMinutes
              : null;
          const storedRows =
            !wholeFromCut && series.recurrence?.rrule && (rewritesFromStart || movesCalendar)
              ? (moved?.whole?.rows ?? (await readSeriesRows(series, getSeriesRows)).rows)
              : null;
          // The rows name their slots on the stored clock, the series stands
          // on the answered one ("Zone, dann Datum"): each changed occurrence
          // is read at its occurrence's new slot, so the plan does not take it
          // for a deletion.
          const seriesRows =
            storedRows && zoneShift !== null
              ? rowsWithMovedSlots(
                  storedRows,
                  zoneSlotMoves(
                    loadedSeries,
                    storedRows,
                    ruleClock?.tzid ?? null,
                    zoneShift,
                    seriesEndsByDate,
                  ),
                )
              : storedRows;
          const wholePlan =
            seriesRows && rewritesFromStart
              ? planSeriesSplit(series, series.start, seriesRows)
              : null;
          const keptRecurrence =
            movesCalendar && seriesRows
              ? newSeriesRecurrence(
                  { ...series, ...seriesWrite },
                  seriesRows,
                  endsByDateOf(calendars.find((c) => c.id === event.calendar_id)),
                )
              : seriesWrite.recurrence;
          const typed: EventContent = {
            title: trimmedTitle,
            location: form.location.trim() || null,
            description: form.description.trim() || null,
            reminders: remindersForWire,
            attendees: form.attendees,
          };
          // Its fields were filled from one occurrence of it, and the series was read
          // when the editor opened: under the version the occurrence was shown with, so
          // that a change somebody made since meets this one.
          const over =
            isOccurrence && !isProviderOverride(event)
              ? {
                  etag: event.etag,
                  ...seriesContent(
                    typed,
                    openedWithLink(event, seriesLink),
                    openedWithLink(series, seriesLink),
                  ),
                }
              : null;
          const updated: CalendarEvent = {
            ...series,
            ...(over ? { ...over.write, etag: over.etag } : typed),
            id: seriesId,
            calendar_id: form.calendarId,
            start: times.start,
            end: times.end,
            all_day: form.allDay,
            // "This and all following" from the series' first occurrence on
            // takes its rule and the deleted occurrences along as a split
            // does (decisions 152, 188, 189, 197), and so does a moved whole
            // series (198); an untouched one keeps them, at a new time of day
            // where only that changed — or the occurrences they cancel would
            // come back at that time. The zones go with the repeat (T1).
            ...(wholeFromCut?.answered
              ? {
                  // On the clock picked for it, the series from its cut is
                  // rewritten from its own start as a whole series is (198,
                  // K8): its changed occurrences stay, at their times (95a).
                  ...tailSeriesForEdit(
                    {
                      master: wholeFromCut.answered.series,
                      cutoffIso: wholeFromCut.answered.series.start,
                      plan: movesCalendar
                        ? asNewSeries(wholeFromCut.answered.plan)
                        : wholeFromCut.answered.plan,
                      tail: { start: times.start, all_day: form.allDay },
                    },
                    wholeFromCut.answered.series.start,
                    {
                      from: wholeFromCut.answered.series.start,
                      setAt: cutSetAt,
                      refused: 'thisAndFuture',
                      whole: true,
                      zone: tailZones.tzid,
                    },
                  ),
                  ...tailZones,
                }
              : wholeFromCut
              ? {
                  ...tailSeriesForEdit(
                    {
                      master: wholeFromCut.master,
                      cutoffIso: wholeFromCut.occIso,
                      plan: movesCalendar ? asNewSeries(wholeFromCut.plan) : wholeFromCut.plan,
                      tail: { start: times.start, all_day: form.allDay },
                    },
                    // Read as a change to the series from its cut, as its start is.
                    wholeFromCut.occIso,
                    {
                      from: wholeFromCut.occIso,
                      // The rule set at the form's start, read as that
                      // change too: the field moved it from the form's start,
                      // which may be a changed first occurrence's own day.
                      setAt: cutSetAt,
                      refused: 'thisAndFuture',
                      zone: tailZones.tzid,
                    },
                  ),
                  // The zones the core names, as a split's new series.
                  ...tailZones,
                }
              : wholePlan?.kind === 'whole'
                ? {
                    ...tailSeriesForEdit(
                      {
                        master: series,
                        cutoffIso: series.start,
                        plan: movesCalendar ? asNewSeries(wholePlan) : wholePlan,
                        tail: { start: times.start, all_day: form.allDay },
                      },
                      series.start,
                      {
                        from: series.start,
                        refused: 'series',
                        whole: true,
                        // A series that gets a time of day here stands on
                        // the zone the core names, which after "Ja" on
                        // "Ohne neue Zeitzone speichern?" is the one it took
                        // when all-day was switched off (H10): its rule, its
                        // bound and its exceptions are computed there.
                        zone: seriesWrite.tzid,
                      },
                    ),
                    // The zones the core names, an end chosen by itself
                    // included (E9), also where the whole series opened from
                    // an occurrence (2g-2c).
                    tzid: seriesWrite.tzid,
                    end_tzid: seriesWrite.end_tzid,
                  }
                : {
                    recurrence: exceptionsAtSeriesTime(
                      keptRecurrence,
                      seriesWrite.tzid,
                      series.start,
                      times.start,
                      form.allDay || series.all_day,
                    ),
                    tzid: seriesWrite.tzid,
                    end_tzid: seriesWrite.end_tzid,
                  }),
            ...colourSent(series, form.colorLabel),
            send_invitations: sendInvitations,
            invites_by_file: invitesByFile,
          };
          // Thread the *original* calendar_id so the backend can
          // tell an in-place edit (Save with the picker untouched)
          // apart from a calendar-change move (Save with the picker
          // pointing somewhere new). Without this hint, the latter
          // would PUT to a resource that doesn't exist on the new
          // calendar — iCloud 412s the precondition because the
          // old etag's If-Match can never be satisfied at the new
          // URL. The backend takes the hint and reroutes the
          // change as a create-on-target + delete-from-source.
          // The consent the question gave (decisions 243-253) rides this one
          // write and nothing else: `updated` goes on to the carry offer, and
          // what comes back never carries it.
          // Only when this is the save the question was about, unchanged; a
          // save changed in the meantime is counted and asked about again.
          lossAskable = true;
          sentSave = JSON.stringify(updated);
          consentSent = acceptsLoss && sentSave === askedSaveRef.current;
          // Another calendar creates the series anew there: in steps where the
          // target writes its deleted and changed occurrences so (decisions
          // 227, 265).
          // The zone answers' shift rides this one write too, for a series
          // timed before and after, written in place (95a): CalDAV moves its
          // changed occurrences by it. A date moved after the answer is not in
          // it; those occurrences stay where a date move leaves them (TODO.md).
          const shiftSent =
            zoneShift !== null &&
            !movesCalendar &&
            !form.allDay &&
            !loadedSeries.all_day &&
            !!updated.recurrence?.rrule
              ? { occurrence_shift_minutes: zoneShift }
              : {};
          // A whole event in its place can wait for its provider, unless
          // something is asked after the save that needs it to have arrived. One
          // that is not created yet can wait in another calendar just as well.
          const mayWait =
            wholeFromCut == null &&
            (!movesCalendar || isToBeCreated(loadedSeries)) &&
            (await isUngrouped(loadedSeries, eventGroupsForEvents));
          const saved = await wait(
            form.calendarId !== event.calendar_id &&
              movesInSteps(
                // One stored as invited by file moves with its account, even
                // where this save switches it back.
                {
                  recurrence: updated.recurrence,
                  invites_by_file: updated.invites_by_file || loadedSeries.invites_by_file,
                },
                calendars.find((c) => c.id === event.calendar_id),
                calendars.find((c) => c.id === form.calendarId),
                moved?.changed,
              ),
            () =>
              apiUpdateEvent(
                {
                  ...(consentSent ? { ...updated, accepts_exception_loss: true } : updated),
                  ...shiftSent,
                },
                event.calendar_id,
                {
                  changed: moved?.changed,
                  before: openedWithLink(
                    {
                      ...(wholeFromCut?.master ?? loadedSeries),
                      ...(over && { ...over.opened, etag: over.etag }),
                    },
                    seriesLink,
                  ),
                  mayWait,
                },
              ),
          );
          lossAskable = false;
          // A calendar-picker move is rerouted as create-on-target +
          // delete-from-source, so the appointment comes back with the id and
          // calendar it has NOW. The private row and the colour are keyed by
          // exactly those.
          const landed = saved ?? updated;
          await savePrivate(landed);
          // Color rides update_event for local + color-capable calendars; only
          // a non-capable external needs the separate host-local override.
          if (!storesColorNatively) {
            await setEventColor(
              landed.id,
              landed.calendar_id,
              form.colorLabel,
            );
          }
          // The appointment may exist several times over. Ask — after the
          // save, so the user's own change is never at stake — whether the
          // other copies should follow (DESIGN-event-groups.md, Stufe 2).
          // A "this and all following" that rewrote the whole series asks as
          // what the user chose: each copy is cut at the same point, and one
          // with earlier occurrences keeps them.
          // Its "before" is the series at the cut, as the phone's is: the
          // opened row may be an occurrence the provider moved, and offering
          // the copies that move would carry a change nobody made.
          // A save that moved the series onto another zone carries the zone
          // to the copies in the one question (stage 13, 143a; it replaces
          // 137a): each copy is asked of the core how it takes it. So does a
          // "this and all following" save, from each copy's own cut (K5, K8,
          // 3.9d-2), as at a split. A zone change the core was never asked
          // about (no answer) still offers no carry: the carry would write
          // start and end without zone and rule, and the copies could move by
          // an hour or a day.
          const zoneMove = wholeFromCut
            ? wholeFromCut.answered === undefined
              ? null
              : tailZoneMove({
                  master: wholeFromCut.master,
                  plan: wholeFromCut.plan,
                  cutoffIso: wholeFromCut.occIso,
                  saved: updated,
                  answer: form.zoneAnswer,
                })
            : zoneMoveOf(loadedSeries, updated, form.zoneAnswer);
          const zoneChanged = seriesZoneChanged(
            wholeFromCut ? wholeFromCut.series : loadedSeries,
            updated,
          );
          // The invitation file, where the guests should hear of the change
          // (E11): after the carry question where that opens, else on its
          // own. "This and all following" from the first occurrence rewrites
          // the same series, so it counts too (review round 1, finding 17).
          const seriesBefore = wholeFromCut ? wholeFromCut.series : loadedSeries;
          const followUp = sendsAfterSave(landed, seriesBefore);
          const carryOnly = async () =>
            zoneChanged && zoneMove === null
              ? false
              : wholeFromCut
                ? // The row the save returned names the series' new part
                  // (its id may be new: Exchange's ChangeKey); what the user
                  // sent is the change. Mirrors the phone.
                  offerToCarry(
                    wholeFromCut.series,
                    landed,
                    'future',
                    wholeFromCut.occIso,
                    updated,
                    zoneMove,
                    followUp,
                  )
                : offerToCarry(loadedSeries, landed, 'series', null, updated, zoneMove, followUp);
          const carry = async () =>
            (await carryOnly()) || offerInvitation(seriesBefore, landed);
          // Deleted occurrences the provider brought back and Aperio could not
          // delete again (253): the save stands, and the days are said on
          // screen, focused, before the editor goes on — as after a split
          // that may show twice (146).
          const back = deletionsNotRestoredSentence(
            saved?.deletions_not_restored,
            trimmedTitle,
            i18n.language,
            t,
          );
          // A move to another calendar whose original the provider was too
          // busy to delete (277): the move stands, and so does the original,
          // which is said the same way.
          const kept = saved
            ? originalKeptSentence(
                [saved],
                (id) => calendars.find((c) => c.id === id)?.name,
                t,
              )
            : null;
          const left = [back, kept].filter(Boolean).join(' ');
          if (left) {
            if (!shownRef.current) {
              announce(left);
              return;
            }
            leavingNotice.current = false;
            setSplitNotice({
              sentence: left,
              proceed: async () => {
                if (!(await carry())) onClose();
              },
            });
            return;
          }
          const said = t(
            wholeFromCut
              ? 'dialogs.event.thisAndFutureUpdatedWhole'
              : 'dialogs.event.updated',
            { title: trimmedTitle },
          );
          announce(await withWaiting(said, [saved], t));
          carriedToGroup = await carry();
        } else {
          // Whether the calendar holds it already decides whether it keeps
          // its UID (I4).
          if (imported && importHeld.status === 'checking') {
            setError(t('fileImport.held.editorStillChecking', { calendar: importCalendarName }));
            return;
          }
          // Whose it is decides what it keeps (I6).
          if (importAs?.kind === 'checking') {
            setError(t('fileImport.invitation.stillChecking'));
            return;
          }
          // Someone else's meeting the calendar keeps goes in as theirs, as the
          // file has it; anything else carries what the form holds.
          const people = importEditorPeople(imported, importAs, form.attendees);
          const request = {
            calendar_id: form.calendarId,
            title: trimmedTitle,
            description: form.description.trim() || null,
            location: form.location.trim() || null,
            start,
            end,
            all_day: form.allDay,
            ...savedRepeat,
            color_label: form.colorLabel,
            reminders: remindersForWire,
            sound: null,
            ...people,
            send_invitations: sendInvitations,
            invites_by_file: invitesByFile,
            // An untouched editor made no reminder choice: the calendar's
            // "attach" mode may then write its defaults into the new event.
            use_calendar_defaults: madeNoReminderChoice(
              remindersTouchedRef.current,
              remindersForWire,
            ),
            // An imported appointment keeps its file's UID, so importing it
            // again finds it (I4); one the calendar holds already is a copy,
            // with a UID of its own.
            uid_to_keep: importIsHeld ? null : (imported?.uid ?? null),
            // One from a file is not kept: only its provider knows whether it has that UID.
            may_wait: !imported,
          };
          // The zones are the core's (`SavedZones`): an imported appointment
          // keeps the file's, or none, as a copy does (decisions 136a, 262,
          // F4), and a new event gets the zone a new event starts with (E1),
          // or the one the form chose. One whose calendar writes its deletions one by one
          // is created in steps (decisions 227, 265), unless it goes in as
          // someone else's meeting (I6).
          const created = await wait(
            createRunsInSteps(
              calendars.find((c) => c.id === form.calendarId),
              request,
              importOwn,
            ),
            () => apiCreateEvent(request),
          );
          await savePrivate(created);
          if (!storesColorNatively) {
            await setEventColor(
              created.id,
              created.calendar_id,
              form.colorLabel,
            );
          }
          onImported?.();
          // Remember the calendar for the next new-event open. Only
          // for *creates*: edits shouldn't bias future picks, since
          // the user might have only changed a recurring event in
          // a calendar they don't usually write to.
          writeLastUsedCalendar(form.calendarId);
          // A series that stands though the last look at it was missed: said
          // on screen, focused, as after a split. The provider invited its
          // guests, so there is no file to offer.
          const missed = lastLookMissedSentence(created, trimmedTitle, t);
          if (missed) {
            if (!shownRef.current) {
              announce(missed);
              return;
            }
            leavingNotice.current = false;
            setSplitNotice({
              sentence: missed,
              proceed: async () => {
                onClose();
              },
            });
            return;
          }
          const said = t('dialogs.event.created', { title: trimmedTitle });
          announce(await withWaiting(said, [created], t));
          // The invitation file for its guests (E11).
          carriedToGroup = offerInvitation(null, created);
        }
        if (!carriedToGroup) onClose();
      } catch (err) {
        // An appointment from a file that may stand is not offered again by
        // its list (review round 16 of #128).
        if (!isEdit && imported && !writeNeverLanded(err)) onImported?.(true);
        // A new series that may stand, beside the old one or in the other
        // calendar (decisions 203, 210): said on screen and only closed —
        // saving again would create another.
        const mayStand =
          err instanceof CloseOnlyNotice
            ? err.message
            : eventWriteLeftover(err)
              ? eventWriteErrorMessage(err, t)
              : null;
        if (mayStand) {
          if (!shownRef.current) {
            announce(mayStand);
            return;
          }
          leavingNotice.current = false;
          setSplitNotice({
            sentence: mayStand,
            proceed: async () => onClose(),
          });
          return;
        }
        // A save that would drop occurrences of the series asks first
        // (decisions 243-253), in a dialog over the form; nothing was sent.
        const loss = exceptionsLossOf(err);
        if (loss && lossAskable && !consentSent && shownRef.current) {
          askedSaveRef.current = sentSave;
          setLossAsk(loss);
          return;
        }
        // In words, including a provider's refusal, a fact of the core
        // error's object.
        setError(eventWriteErrorMessage(err, t));
      } finally {
        setSubmitting(false);
      }
    },
    [
      form,
      fields,
      view,
      targetIsLocal,
      importHeld,
      seriesOfOccurrence,
      readOpenedSeries,
      afterSeriesLoads,
      zoneFormOf,
      zoneOpened,
      ruleFactsOf,
      applyZoneApplied,
      submitAgain,
      sayRepeatClock,
      submitting,
      isEdit,
      event,
      imported,
      importIsHeld,
      importAs,
      importOwn,
      noticeOriginal,
      importCalendarName,
      onImported,
      locked,
      viewOnly,
      asReceived,
      isOccurrence,
      editScope,
      ruleSetAt,
      ruleSetAtHere,
      storedRule,
      seriesEndsByDate,
      keepRemindersAsDefault,
      // What was STORED for this event decides whether an emptied list is a
      // decision to write or ignorance to leave alone, and which signature a
      // save that does not describe the keyed event keeps (see `savePrivate`).
      privateSeed.hadRow,
      privateSeed.reminders,
      privateSeed.title,
      privateSeed.startsAt,
      dialogCalendarId,
      calendars,
      readCalendar,
      notifyAttendees,
      invitesByFile,
      rememberInvitationWay,
      offerInvitation,
      occurrenceUpdate,
      openSendInvitation,
      announce,
      offerToCarry,
      onClose,
      wait,
      readWait,
      t,
      i18n.language,
    ],
  );
  // The loss question's yes submits again through the latest render's submit.
  const submitRef = useRef(onSubmit);
  submitRef.current = onSubmit;

  // A meeting you organize (with attendees) offers "cancel + notify" vs
  // "remove silently"; everything else is a plain delete. The same choice is
  // offered for a whole meeting/series and for a single occurrence — `scope`
  // routes the dialog's confirm to the right removal.
  const {
    offersChoice,
    alwaysNotifies,
    silent: cancellationIsSilent,
    sentence: cancellationSentence,
  } = useCancellationChoice(event);
  // A meeting the account organizes gets the cancel dialog: with a choice
  // where the provider can delete silently, as a plain confirmation that says
  // who informs the attendees where it cannot (decision 80a) — and as a plain
  // confirmation that says NOBODY is told where the event keeps the server out
  // of its scheduling (98). Deleting a meeting stays a question in all three.
  const asksBeforeCancelling = offersChoice || alwaysNotifies || cancellationIsSilent;
  const [cancelChoiceOpen, setCancelChoiceOpen] = useState(false);
  const [declineOpen, setDeclineOpen] = useState(false);
  const [cancelChoiceScope, setCancelChoiceScope] = useState<
    'series' | 'occurrence' | 'this_and_future'
  >('series');

  // The actual removal, parameterised by whether the provider should email a
  // cancellation to the attendees. Used both by the plain-delete path and the
  // cancel-choice dialog.
  const performDelete = useCallback(
    async (sendCancellations: boolean) => {
      if (!event) return;
      setError(null);
      setSubmitting(true);
      try {
        const seriesId = seriesIdOf(event);
        const kept = await deleteEventByUser(seriesId, event.calendar_id, sendCancellations, {
          mayWait: true,
        });
        const said = sendCancellations
          ? t('dialogs.event.meetingCancelled', { title: event.title })
          : t('dialogs.event.deleted', { title: event.title });
        announce(await deletedOrWaiting(said, kept, t));
        onClose();
      } catch (err) {
        // In words, including a provider's refusal, a fact of the core
        // error's object.
        setError(eventWriteErrorMessage(err, t));
      } finally {
        setSubmitting(false);
      }
    },
    [event, announce, onClose, t],
  );

  // Remove a single occurrence of a recurring series. When `sendCancellations`
  // is true (organizer chose "cancel + notify") the provider emails attendees a
  // cancellation for just this occurrence; otherwise it's a silent local skip.
  const performOccurrenceDelete = useCallback(
    async (sendCancellations: boolean) => {
      if (!event) return;
      const occIso = occurrenceIsoOf(event);
      if (!occIso) return;
      setError(null);
      setSubmitting(true);
      try {
        const kept = await skipOccurrenceByUser(
          seriesIdOf(event),
          occIso,
          event.calendar_id,
          sendCancellations,
          event,
          { mayWait: true },
        );
        const said = sendCancellations
          ? t('dialogs.event.occurrenceCancelled', { title: event.title })
          : t('dialogs.event.occurrenceDeleted', { title: event.title });
        announce(await deletedOrWaiting(said, kept, t));
        onClose();
      } catch (err) {
        setError(
          eventWriteErrorMessage(err, t),
        );
      } finally {
        setSubmitting(false);
      }
    },
    [event, announce, onClose, t],
  );

  // "Delete this and all following": truncate the series to end before this
  // occurrence — or delete it, when nothing comes before (decision 118).
  // `sendCancellations` notifies attendees of the change.
  const performThisAndFutureDelete = useCallback(
    async (sendCancellations: boolean) => {
      if (!event) return;
      const occIso = occurrenceIsoOf(event);
      if (!occIso) return;
      setError(null);
      setSubmitting(true);
      try {
        const done = await deleteThisAndFuture(event, occIso, sendCancellations);
        announce(
          await followingDeletedOrWaiting(done, event.title, sendCancellations, t, i18n.language),
        );
        onClose();
      } catch (err) {
        setError(
          eventWriteErrorMessage(err, t),
        );
      } finally {
        setSubmitting(false);
      }
    },
    [event, announce, onClose, t, i18n.language],
  );

  // "Notify attendees" or the sentence that says who informs them: the rule
  // both editors share (decisions 70a, 74a, 76a).
  const noticeFor = (calendarId: string, attendees: string[]) => {
    const calendar = calendars.find((c) => c.id === calendarId);
    const byFile = savesInvitesByFile(
      invitation.wayFor(calendar, calendarId),
      attendees,
      noticeOriginal,
    );
    const notice = attendeeNotice({ calendar, attendees, original: noticeOriginal, byFile });
    // Two sentences, one place they can appear: who informs the attendees, or
    // that nobody will (`scheduling_silenced`, decision 98).
    const spec =
      notice === 'silent'
        ? silentSentence(calendar, 'change')
        : notifierSentence(calendar, 'change');
    return { notice, sentence: t(spec.key, spec.values) };
  };
  /** A notice that shows a sentence rather than a switch. */
  const saysASentence = (notice: AttendeeNotice) =>
    notice === 'always' || notice === 'silent';
  const { notice, sentence: noticeSentence } = noticeFor(
    form.calendarId,
    form.attendees,
  );
  // When the sentence appears while editing, it is said once, as part of
  // what the user just did: nothing else tells a screen reader that the save
  // will now mail the guests. On open it is simply there. The first guest
  // added says it with "X added" (`AttendeePicker`), another calendar chosen
  // says it after the choice.
  const noticeAfterAdding = (next: string[]): string | null => {
    const after = noticeFor(form.calendarId, next);
    return !saysASentence(notice) && saysASentence(after.notice) ? after.sentence : null;
  };
  const announceNoticeForCalendar = (calendarId: string) => {
    const after = noticeFor(calendarId, form.attendees);
    if (
      saysASentence(after.notice) &&
      (!saysASentence(notice) || after.sentence !== noticeSentence)
    ) {
      announce(after.sentence);
    }
  };

  const onDelete = useCallback(async () => {
    if (!event) return;
    if (submitting) return;
    // 77a/83b: removing the account's copy of someone else's meeting tells
    // the organizer it is declined, so it asks first and says so.
    if (locked) {
      setDeclineOpen(true);
      return;
    }
    // Removing a single occurrence of a recurring event. One with a row of its own
    // names no rule, and is one all the same.
    if (isOccurrence && editScope === 'occurrence') {
      // Organizer with attendees → offer "cancel this occurrence + notify" vs
      // silent local skip; otherwise a plain EXDATE (no attendee notification).
      if (asksBeforeCancelling) {
        setCancelChoiceScope('occurrence');
        setCancelChoiceOpen(true);
        return;
      }
      await performOccurrenceDelete(false);
      return;
    }
    // Removing this occurrence and all following ones (truncate the series).
    if (isOccurrence && editScope === 'this_and_future') {
      if (asksBeforeCancelling) {
        setCancelChoiceScope('this_and_future');
        setCancelChoiceOpen(true);
        return;
      }
      await performThisAndFutureDelete(false);
      return;
    }
    // Organizer removing a whole meeting/series with attendees → ask whether to notify.
    if (asksBeforeCancelling) {
      setCancelChoiceScope('series');
      setCancelChoiceOpen(true);
      return;
    }
    await performDelete(false);
  }, [
    event,
    submitting,
    locked,
    isOccurrence,
    editScope,
    asksBeforeCancelling,
    performDelete,
    performOccurrenceDelete,
    performThisAndFutureDelete,
  ]);

  // The scope chosen in the up-front prompt is part of WHAT this dialog edits,
  // so the title says it, and a screen reader reads it out on open. The form
  // repeats it as a read-only field, a stop that Tab reaches.
  // Every choice counts, the whole series too: it opens the series itself,
  // which is no occurrence, so the scope is what tells it apart.
  const chosenScope =
    isEdit && initialScope != null ? t(SCOPE_LABEL_KEY[editScope]) : null;
  const title = !isEdit
    ? imported
      ? t('fileImport.editorTitle')
      : t('dialogs.event.newTitle')
    : initialScope != null
      ? t(SCOPE_TITLE_KEY[editScope])
      : t('dialogs.event.editTitle');
  const pendingNote = event && pendingEditorNote(t, event, 'event');

  // Birthday events (DESIGN.md §10.3) are synthesised from
  // contacts. The full edit form would let the user type into
  // fields whose save would fail at the backend — better to
  // short-circuit to a read-only summary the user can dismiss.
  // The contact source is what they edit instead.
  if (event && isBirthdayEventId(event.id)) {
    return (
      <Modal
        isOpen={isOpen}
        onClose={onClose}
        title={t('dialogs.event.birthdayTitle')}
        className="modal--form modal--birthday"
      >
        <div className="form">
          <FocusableNote className="modal-birthday__name">
            {event.title}
          </FocusableNote>
          {event.description && (
            <FocusableNote className="form__hint">
              {t('dialogs.event.birthdayAge', { age: event.description })}
            </FocusableNote>
          )}
          <FocusableNote className="form__hint">
            {t('dialogs.event.birthdayHint')}
          </FocusableNote>
          <div className="form__actions">
            <button
              type="button"
              className="form__action form__action--primary"
              onClick={onClose}
            >
              {t('dialogs.event.birthdayClose')}
            </button>
          </div>
        </div>
      </Modal>
    );
  }

  if (splitNotice) {
    const close = () => {
      if (leavingNotice.current) return;
      leavingNotice.current = true;
      void splitNotice.proceed();
    };
    return (
      <Modal
        isOpen={isOpen}
        onClose={close}
        title={title}
        className="modal--form"
        dismissOnBackdrop={false}
      >
        <div className="form">
          <FocusableNote
            ref={splitNoticeRef}
            className="form__hint form__hint--warning"
          >
            {splitNotice.sentence}
          </FocusableNote>
          <div className="form__actions">
            <button
              type="button"
              className="form__action form__action--primary"
              onClick={close}
            >
              {t('dialogs.close')}
            </button>
          </div>
        </div>
      </Modal>
    );
  }

  // What the fields' clock makes the form say: a time it skips under that
  // time's field (a timed event only; the device's clock moves such a time on
  // as it always did), and after the end time the times on this device and
  // what the series' zone runs into (question 9 of stage 12).
  const gaps = form.allDay
    ? { start: null, end: null }
    : clockFieldGaps(fields, i18n.language, t);
  const shownDeviceHint = deviceHint(fields, deviceZone, i18n.language, t);
  const clockSentences = [
    ...(shownDeviceHint ? [shownDeviceHint] : []),
    ...edgeZoneSentences(view, t),
  ];

  /**
   * An edge's zone after its time (E2, T12): a button "Zeitzone Beginn: …"
   * that opens the picker, or says why a pick waits (138a); a line to read
   * where the core shows the zone only (H4, H13); nothing where it shows
   * none. "Dieses und alle folgenden" whose series could not be loaded says
   * so at the start's place (135a), all-day too.
   */
  const zoneControl = (edge: ZoneEdge) => {
    if (seriesOfOccurrence === 'failed') {
      return edge === 'start' ? (
        <ReadOnlyText label={edgeTitle('start', t)} value={t('dialogs.event.seriesLoadFailedOpen')} />
      ) : null;
    }
    if (form.allDay) return null;
    const edgeView = view[edge];
    const entry = zoneEntryOf(edge);
    if (edgeView.placement === 'none' || entry === null) return null;
    if (edgeView.placement === 'read_only') {
      const line = edgeReadOnlyLine(edge, entry, view.readOnly, t);
      return <ReadOnlyText label={line.label} value={line.value} />;
    }
    return (
      <div className="form__field">
        <button
          ref={zoneButtonRef(edge)}
          type="button"
          className="form__action"
          aria-haspopup="dialog"
          onClick={() => {
            if (submitting) return;
            // The whole series from an occurrence asks nothing before its
            // series is loaded: the list opens once it is (2g).
            if (seriesOfOccurrence === 'loading') {
              const switches = scopeSwitchRef.current;
              afterSeriesLoads((loaded) => {
                if (loaded && switches === scopeSwitchRef.current) zoneButtonRef(edge).current?.click();
              });
              return;
            }
            if (seriesOfOccurrence === 'gone' && event) {
              announce(t('dialogs.event.thisAndFutureNotRepeating', { title: event.title }));
              return;
            }
            // A start changed before the choice would be lost between the
            // answer and the save, and times without an instant give the
            // core nothing to answer: said instead (138a).
            if (edgeView.wait !== null) {
              announce(edgeWaitAnnouncement(edge, edgeView.wait, t, view.start.unusable !== null));
              return;
            }
            setZonePickerEdge(edge);
            setZonePickerOpen(true);
          }}
        >
          {edgeButtonLabel(edge, entry, t)}
        </button>
      </div>
    );
  };

  return (
    <>
    <Modal
      isOpen={isOpen}
      // Not while it saves: Escape or the × would leave a write running with
      // nowhere to say how it ended (210). Cancel is held the same way.
      onClose={() => {
        if (!submitting) onClose();
      }}
      title={title}
      className="modal--form"
      dismissOnBackdrop={false}
    >
      <form onSubmit={onSubmit} className="form">
        {/* A change of it that has not arrived, before the first field and the
            first stop in the dialog, so it is heard on open. */}
        {pendingNote && <FocusableNote className="form__hint">{pendingNote}</FocusableNote>}
        {/* Why the fields below cannot be changed, before the first of them,
            and the first stop in the dialog. */}
        {locked && (
          <FocusableNote className="form__hint form__hint--invitation">
            {t('dialogs.event.invitation.hint')}
          </FocusableNote>
        )}
        {viewOnly && (
          <FocusableNote className="form__hint form__hint--invitation">
            {t('dialogs.event.readOnlyCalendar.hint')}
          </FocusableNote>
        )}
        {/* What the import left out, before the first field and the first
            stop in the dialog, so it is heard on open. */}
        {imported && importNote && (
          <FocusableNote className="form__hint">{importNote}</FocusableNote>
        )}
        {importAsNote && <FocusableNote className="form__hint">{importAsNote}</FocusableNote>}
        {/* Not on a calendar Aperio cannot write to: the answer would be
            written to it (review of the read-only view, 2026-11-29). */}
        {isEdit && event && !viewOnly && (
          <EventRsvp
            event={event}
            // The answer goes where the editor was opened: one occurrence or
            // the series (Toni, 2026-11-30).
            scope={isOccurrence ? editScope : null}
            // Answering leaves a locked invitation open: the reminders are
            // the only thing left to save here, and closing would throw them
            // away. The views still refresh.
            onResponded={locked ? invalidateData : onClose}
          />
        )}
        <div ref={titleArea} style={{ display: 'contents' }}>
          {fieldsLocked ? (
            <ReadOnlyField label={t('dialogs.event.fields.title')} value={form.title} />
          ) : (
            <TitleSuggestBox
              label={t('dialogs.event.fields.title')}
              value={form.title}
              onChange={(v) => update('title', v)}
              options={titleOptions}
              onAccept={acceptTitleSuggestion}
              required
            />
          )}
        </div>

        {asReceived ? (
          <ReadOnlyField
            label={t('dialogs.event.fields.calendar')}
            value={readCalendar?.name ?? ''}
          />
        ) : (
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.event.fields.calendar')}
          </span>
          <select
            value={form.calendarId}
            onChange={(e) => {
              // The user has answered the question the note asked.
              setPrefillCalendarNote(null);
              // What a save said about the calendar picked before ("Dieser
              // Kalender …") no longer speaks of this one, as in the move
              // dialog. Mirrored on the phone.
              setError(null);
              const calendarId = e.target.value;
              // Another calendar may store other zones: the view is read
              // again, silently, on each arrow (139a), and the switch goes
              // through as the core moves the fields (H8), the same on the
              // phone.
              setForm((prev) => switchedForm(prev, { ...prev, calendarId }, zoneRef.current).form);
              announceNoticeForCalendar(calendarId);
            }}
            required
          >
            <option value="" disabled>
              {t('dialogs.event.pickCalendar')}
            </option>
            {/* Offer only calendars the user can write to AND still shows in
                the sidebar (`selectableEventCalendars`): a read-only feed
                rejects new events, and a hidden calendar is a confusing
                target. The event being edited might itself live on a read-only
                or hidden calendar — `currentId` keeps it so the picker still
                matches `form.calendarId`. */}
            {selectableEventCalendars(calendars, {
              selectedIds: selectedCalendarIds,
              currentId: form.calendarId,
              includeHidden: showHiddenCalendarTargets,
            }).map((cal) => (
              <option key={cal.id} value={cal.id}>
                {cal.name}
              </option>
            ))}
          </select>
          {prefillCalendarNote && (
            <span className="form__hint">{prefillCalendarNote}</span>
          )}
        </label>
        )}

        {!fieldsLocked && (
          <label className="form__field form__field--inline">
            <input
              type="checkbox"
              checked={form.allDay}
              onChange={(e) => {
                const allDay = e.target.checked;
                // The dates stay; the times come back as typed on the clock
                // the form then stands on ("Ganztägig an", "Ganztägig aus"),
                // and a series made all-day here writes no zone.
                setForm((prev) => switchedForm(prev, { ...prev, allDay }, zoneRef.current).form);
              }}
            />
            <span>{t('dialogs.event.fields.allDay')}</span>
          </label>
        )}

        {fieldsLocked ? (
          <>
            {/* The same labels as the editable form, so the dialog reads the
                same way whoever organizes the meeting: on the event's clocks,
                each zone after its time to read, and the times on this device
                after the end time (H1). An all-day invitation has no times,
                exactly as the editable form has none. */}
            <ReadOnlyField
              label={clockFieldLabel('startDate', fields.startClock, deviceZone, t)}
              value={readOnlyDay(fields.start.date)}
            />
            {!form.allDay && (
              <ReadOnlyField
                label={clockFieldLabel('startTime', fields.startClock, deviceZone, t)}
                value={fields.start.time}
              />
            )}
            {zoneControl('start')}
            <ReadOnlyField
              label={clockFieldLabel('endDate', fields.endClock, deviceZone, t)}
              value={readOnlyDay(fields.end.date)}
            />
            {!form.allDay && (
              <ReadOnlyField
                label={clockFieldLabel('endTime', fields.endClock, deviceZone, t)}
                value={fields.end.time}
              />
            )}
            {zoneControl('end')}
            {clockSentences.map((sentence) => (
              <ReadOnlyText
                key={`${sentence.label}:${sentence.value}`}
                label={sentence.label}
                value={sentence.value}
              />
            ))}
          </>
        ) : (
          <>
        {/* The labels name the clock the fields stand on where it is not the
            device's: "Startzeit (New York)". */}
        <div className="form__row">
          <label className="form__field">
            <span className="form__label">
              {clockFieldLabel('startDate', fields.startClock, deviceZone, t)}
            </span>
            <input
              type="date"
              value={fields.start.date}
              onChange={(e) => updateTime('startDate', e.target.value)}
              required
            />
          </label>
          {!form.allDay && (
            <label className="form__field">
              <span className="form__label">
                {clockFieldLabel('startTime', fields.startClock, deviceZone, t)}
              </span>
              <input
                type="time"
                value={fields.start.time}
                step={timeInputStep(fields.start.time, timeStepMinutes)}
                onChange={(e) => updateTime('startTime', e.target.value)}
                aria-invalid={gaps.start !== null || undefined}
                aria-describedby={gaps.start !== null ? startGapId : undefined}
                required
              />
            </label>
          )}
        </div>
        {/* A time the clock skips, under its field and as its description;
            saving refuses it with the same words. */}
        {gaps.start !== null && (
          <p id={startGapId} className="form__error">
            {gaps.start}
          </p>
        )}
        <div
          ref={startZoneSlot}
          style={{ display: 'contents' }}
          onFocus={() => (zoneFocusedRef.current = 'start')}
        >
          {zoneControl('start')}
        </div>

        <div className="form__row">
          <label className="form__field">
            <span className="form__label">
              {clockFieldLabel('endDate', fields.endClock, deviceZone, t)}
            </span>
            <input
              type="date"
              value={fields.end.date}
              onChange={(e) => updateTime('endDate', e.target.value)}
              required
            />
          </label>
          {!form.allDay && (
            <label className="form__field">
              <span className="form__label">
                {clockFieldLabel('endTime', fields.endClock, deviceZone, t)}
              </span>
              <input
                type="time"
                value={fields.end.time}
                step={timeInputStep(fields.end.time, timeStepMinutes)}
                onChange={(e) => updateTime('endTime', e.target.value)}
                aria-invalid={gaps.end !== null || undefined}
                aria-describedby={gaps.end !== null ? endGapId : undefined}
                required
              />
            </label>
          )}
        </div>
        {gaps.end !== null && (
          <p id={endGapId} className="form__error">
            {gaps.end}
          </p>
        )}
        <div
          ref={endZoneSlot}
          style={{ display: 'contents' }}
          onFocus={() => (zoneFocusedRef.current = 'end')}
        >
          {zoneControl('end')}
        </div>
        {/* After the end time, each sentence its own read-only field with a
            tab stop of its own: the times on this device where the fields
            stand on another clock, then what the series' zone runs into. */}
        {clockSentences.map((sentence) => (
          <ReadOnlyText
            key={`${sentence.label}:${sentence.value}`}
            label={sentence.label}
            value={sentence.value}
          />
        ))}
          </>
        )}

        {fieldsLocked ? (
          form.location.trim() !== '' && (
            <ReadOnlyField
              label={t('dialogs.event.fields.location')}
              value={form.location}
            />
          )
        ) : (
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.event.fields.location')}
          </span>
          <input
            type="text"
            value={form.location}
            onChange={(e) => update('location', e.target.value)}
            autoComplete="off"
          />
        </label>
        )}

        {fieldsLocked ? (
          form.description.trim() !== '' && (
            <ReadOnlyText
              label={t('dialogs.event.fields.description')}
              value={form.description}
            />
          )
        ) : (
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.event.fields.description')}
          </span>
          <textarea
            value={form.description}
            onChange={(e) => update('description', e.target.value)}
            rows={4}
          />
          {/* Beside the field, not inside it: a signature is an addition at
              the end, and the text above stays the user's. */}
          <SignatureButton
            boundTo={form.calendarId}
            description={form.description}
            onChange={(next) => update('description', next)}
          />
        </label>
        )}
        <DescriptionLinks text={form.description} />
        {/* Any conference in this event, whoever created it — an Outlook or
            eM Client invitation as readily as one Aperio made. Detection is
            shared with the mobile app and reads URLs rather than prose, so it
            does not depend on the invitation's language. */}
        <ConferenceSection
          location={form.location}
          description={form.description}
        />
        {/* Creating one, as opposed to joining one. Only for a meeting Aperio
            owns — an event carrying someone else's link gets Join above and no
            Remove here, because it is not ours to delete. */}
        {/* Making one, as opposed to joining one: not on a meeting the
            account does not organize. */}
        {!fieldsLocked && (
          <MeetingControls
            event={event ? openedCopy(event) : null}
            onEventChanged={(saved) => {
              linkedRef.current = saved;
              update('location', saved.location ?? '');
              update('description', saved.description ?? '');
            }}
          />
        )}

        {fieldsLocked ? (
          form.attendees.map((attendee, index) => (
            <ReadOnlyField
              key={`${attendee}-${index}`}
              label={
                index === 0
                  ? t('dialogs.event.fields.attendees')
                  : t('dialogs.event.attendees.chipsLabel')
              }
              value={attendee}
            />
          ))
        ) : (
        <div className="form__field">
          <span className="form__label" id={attendeesLabelId}>
            {t('dialogs.event.fields.attendees')}
          </span>
          <AttendeePicker
            value={form.attendees}
            onChange={(next) => update('attendees', next)}
            labelledBy={attendeesLabelId}
            addedNote={noticeAfterAdding}
          />
        </div>
        )}

        {invitation.asks && (
          <fieldset className="form__field">
            <legend className="form__label">
              {t('dialogs.event.invitationWay.legend')}
            </legend>
            <label className="form__field form__field--inline">
              <input
                type="radio"
                name="event-invitation-way"
                checked={invitation.way === 'provider'}
                onChange={() => invitation.choose('provider')}
              />
              <span>
                {(() => {
                  const label = providerWayLabel(
                    calendars.find((c) => c.id === form.calendarId),
                  );
                  return t(label.key, label.values);
                })()}
              </span>
            </label>
            <label className="form__field form__field--inline">
              <input
                type="radio"
                name="event-invitation-way"
                checked={invitation.way === 'file'}
                onChange={() => {
                  // A switch the provider answers with a cancellation is asked
                  // first, as a question one cannot read past.
                  const ask = switchConfirmation(
                    calendars.find((c) => c.id === event?.calendar_id),
                    noticeOriginal,
                    'file',
                  );
                  if (ask) setWayConfirm(ask);
                  else invitation.choose('file');
                }}
              />
              <span>{t('dialogs.event.invitationWay.byFile')}</span>
            </label>
          </fieldset>
        )}
        {event && <GuestAnswers event={event} />}
        {event &&
          sendsByFile(event, calendars.find((c) => c.id === event.calendar_id)) &&
          !fieldsLocked && (
            <button
              type="button"
              className="form__action"
              onClick={() => {
                // The send dialog takes this editor's place, and the file is
                // the meeting as saved: a change on screen would be lost
                // unsaved and missing from the file. Saving offers the file
                // itself (review round 1, finding 14).
                // The way counts too: switched away from the file, the
                // meeting as saved is not what the form says (review round
                // 3, finding 14).
                const unchanged =
                  appliedInitialRef.current != null &&
                  JSON.stringify(form) === JSON.stringify(appliedInitialRef.current) &&
                  invitation.way === 'file';
                if (!unchanged) {
                  // The save offers the file only when the guests have
                  // something to hear; a change outside the file just asks to
                  // save first (review round 5, finding 3). The zone counts:
                  // the file names it (E14). Mirrors the phone.
                  const fileOf = (f: FormState | null) =>
                    f == null
                      ? ''
                      : JSON.stringify([
                          f.title,
                          f.fields,
                          f.allDay,
                          f.rrule,
                          f.zoneState,
                          f.location,
                          f.description,
                          f.attendees,
                        ]);
                  const fileUnchanged =
                    fileOf(form) === fileOf(appliedInitialRef.current) &&
                    invitation.way === 'file';
                  announce(
                    t(
                      fileUnchanged
                        ? 'dialogs.sendInvitation.saveFirstOnly'
                        : 'dialogs.sendInvitation.saveFirst',
                    ),
                  );
                  return;
                }
                openSendInvitation({ event, offer: 'menu' });
              }}
            >
              {t('dialogs.sendInvitation.menu')}
            </button>
          )}
        {notice === 'offer' && (
          <label className="form__field form__field--inline">
            <input
              type="checkbox"
              checked={notifyAttendees}
              onChange={(e) => setNotifyAttendees(e.target.checked)}
            />
            <span>{t('dialogs.event.fields.notifyAttendees')}</span>
          </label>
        )}
        {saysASentence(notice) && (
          <FocusableNote className="form__hint">{noticeSentence}</FocusableNote>
        )}

        {calendars.find((c) => c.id === form.calendarId)
          ?.supports_scheduling &&
          form.attendees.length > 0 && (
            <>
              <div className="form__field availability">
                <button
                  type="button"
                  className="form__action availability__check"
                  onClick={checkAvailability}
                  disabled={checkingAvailability}
                >
                  {checkingAvailability
                    ? t('dialogs.event.availability.checking')
                    : t('dialogs.event.availability.check')}
                </button>
                {availabilityError && (
                  <p className="form__error" role="alert">
                    {availabilityError}
                  </p>
                )}
                {availability && availabilityWindow && (
                  <div className="availability__results" role="status">
                    <p className="availability__summary">
                      {availability.filter((fb) =>
                        isBusyInWindow(
                          fb.slots,
                          availabilityWindow.start,
                          availabilityWindow.end,
                        ),
                      ).length === 0
                        ? t('dialogs.event.availability.allFree')
                        : t('dialogs.event.availability.someBusy', {
                            count: availability.filter((fb) =>
                              isBusyInWindow(
                                fb.slots,
                                availabilityWindow.start,
                                availabilityWindow.end,
                              ),
                            ).length,
                          })}
                    </p>
                    <ul className="availability__list">
                      {availability.map((fb) => {
                        const busy = isBusyInWindow(
                          fb.slots,
                          availabilityWindow.start,
                          availabilityWindow.end,
                        );
                        return (
                          <li
                            key={fb.email}
                            className={
                              busy
                                ? 'availability__item availability__item--busy'
                                : 'availability__item availability__item--free'
                            }
                          >
                            <span className="availability__email">
                              {fb.email}
                            </span>
                            <span className="availability__status">
                              {busy
                                ? t('dialogs.event.availability.busy')
                                : t('dialogs.event.availability.free')}
                            </span>
                          </li>
                        );
                      })}
                    </ul>
                  </div>
                )}
              </div>
            </>
          )}

        {/* A colour is Aperio's own — except where the provider stores it,
            and there an attendee may not write one. */}
        {(!asReceived || readCalendar?.supports_event_color !== true) && (
          <label className="form__field">
            <span className="form__label">
              {t('dialogs.event.fields.colorLabel')}
            </span>
            <ColorLabelSelect
              value={form.colorLabel}
              onChange={(next) => update('colorLabel', next)}
              labels={colorLabels}
              noneLabel={t('dialogs.event.noColorLabel')}
            />
          </label>
        )}

        {fieldsLocked ? (
          (asReceived ? repeatSentence : importRepeatSentence) !== '' && (
            <ReadOnlyField
              label={t('dialogs.event.recurrence.label')}
              value={asReceived ? repeatSentence : importRepeatSentence}
            />
          )
        ) : onlyTheOccurrence ? (
          // Its own line, before "Anwenden auf": the rule this scope keeps,
          // and the scopes that change it (H14, H19). Two sentences, which
          // the field shows whole.
          occurrenceRepeat !== null && (
            <ReadOnlyText label={t('dialogs.event.recurrence.label')} value={occurrenceRepeat} />
          )
        ) : (
          <>
          {/* A rule the controls cannot hold is shown by them as a DIFFERENT
              rule, and touching one would save that different rule. So the
              stored rule is said in words above them (87b). */}
          {repeatSentence !== '' && (
            // Its own label: the controls below carry `recurrence.label`, and
            // two adjacent stops with the same name saying different things
            // is worse than no summary at all.
            <ReadOnlyField
              label={t(
                // A rule a zone answer rewrote is no longer the stored one.
                shownRule.rrule !== form.rrule || form.zoneAnswer !== null
                  ? 'dialogs.event.recurrence.movedLabel'
                  : 'dialogs.event.recurrence.storedLabel',
              )}
              value={repeatSentence}
            />
          )}
          {shownRule.refused !== null && (
            // Before the controls, and focusable, so it is read on the way to
            // them inside the dialog's application role: the rule they show
            // stays as it is, and saving will say so too (193).
            <FocusableNote className="form__hint">
              {t(
                isOccurrence
                  ? 'dialogs.event.recurrence.cannotMove'
                  : 'dialogs.event.recurrence.cannotMoveSeries',
                { reason: t(`dialogs.moveScope.refusal.${shownRule.refused}`) },
              )}
            </FocusableNote>
          )}
          {/* Its repeat field says once, when it is left, which clock the
              fields moved to (134a): every arrow there is a change. */}
          <div
            ref={repeatArea}
            style={{ display: 'contents' }}
            onFocus={(e) => {
              // Each entry starts afresh: a dialog closed from the field
              // never left it.
              if (isRepeatSelect(e.target)) {
                repeatClockAtFocus.current = clocksOf(fieldsRef.current);
                repeatClockSwitched.current = null;
              }
            }}
            onBlur={(e) => {
              if (isRepeatSelect(e.target)) sayRepeatClock();
            }}
          >
          <RecurrenceSelector
            value={shownRule.rrule}
            onChange={(rrule) => {
              // The user's rule from here on, at the start it was set at — as
              // it would be written, or as the field showed it where no frame
              // reads it: a later new date moves it from there (197).
              setRuleSetAt(noteRuleStart());
              // Repeat on or off is a switch (H8): the fields go where the
              // core puts them, silently on each arrow; which clock they
              // went to is said once the field is left (H2).
              setForm((prev) => {
                const switched = switchedForm(prev, { ...prev, rrule }, zoneRef.current);
                if (switched.repeatClock !== null) {
                  repeatClockSwitched.current = switched.repeatClock;
                }
                return switched.form;
              });
            }}
            startDay={ruleStartDay}
            capabilities={
              calendars.find((c) => c.id === form.calendarId)
                ?.recurrence_capabilities
            }
            endFacts={endFacts}
            clockName={seriesEndClockName(repeatEndZone, repeatEndAllDay, deviceZone)}
            announce={announce}
          />
          </div>
          </>
        )}

        <RemindersEditor
          // On a calendar Aperio cannot write to, the rows the calendar
          // brought are read, not edited: a change could never be saved
          // there (Toni, 2026-11-29). The editable rows are Aperio's own.
          value={viewOnly ? form.reminders.filter((r) => r.attach === false) : form.reminders}
          fixed={viewOnly ? form.reminders.filter((r) => r.attach !== false) : undefined}
          onChange={(next) => {
            update(
              'reminders',
              viewOnly ? [...form.reminders.filter((r) => r.attach !== false), ...next] : next,
            );
            // The moment the user touches the editor, the entries
            // become real per-event reminders — clear the
            // "keep as default" gate so submit actually sends them.
            setKeepRemindersAsDefault(false);
            remindersTouchedRef.current = true;
          }}
          mode="event"
          // Where each reminder lives is a real choice on a calendar somebody
          // else can read: attached, the provider stores it and every client
          // of the calendar rings; only in Aperio, it stays here. A LOCAL
          // calendar has no such audience — its events are Aperio's own — so
          // the choice would be one without a difference and is not offered.
          // A calendar Aperio cannot write to keeps no reminder of Aperio's:
          // every one added there is Aperio's own.
          placement={!targetIsLocal && !viewOnly}
          placementSurface={viewOnly ? 'calendar' : 'event'}
          // The app-start collector reads an entry's own reminders from the
          // LOCAL store, and no wire format carries the kind — so on an
          // external calendar it could never fire, attached or private. Same
          // rule as the calendar defaults: don't offer what stays silent.
          allowAppStart={targetIsLocal}
          allDay={form.allDay}
          // Whether "after the start" reaches this calendar: its adapter's
          // manifest says (TODO B7 222). A calendar not yet listed keeps
          // nothing more. On a calendar Aperio cannot write to every row is
          // Aperio's own and rings here, as the calendar defaults say.
          afterStartKept={
            viewOnly ||
            (calendars.find((c) => c.id === form.calendarId)?.reminder_capabilities
              ?.after_start ??
              false)
          }
          beforeEndKept={
            viewOnly ||
            (calendars.find((c) => c.id === form.calendarId)?.reminder_capabilities
              ?.before_end ??
              false)
          }
        />

        {/* §14.4 per-event sound override. Edit-only: the key is the
            event's (series) id, which an event has only once its provider
            created it. New events inherit the calendar / global default. */}
        {isEdit && event && !isToBeCreated(event) && (
          <SoundPrefField prefKey={`sound.item.${seriesIdOf(event)}`} />
        )}

        {/* The recurring-edit scope is normally chosen in the up-front
            prompt (see EditEventScopeDialog), so the editor just confirms it
            read-only — one clear choice beats a radio group a screen-reader
            user could miss. A read-only field rather than a line of text, so
            Tab reaches it like every other field of the form. The radios
            remain as a fallback for any path that opens an occurrence
            without going through the prompt. */}
        {chosenScope != null && (
          <label className="form__field">
            <span className="form__label">
              {t('dialogs.event.scope.label')}
            </span>
            <input type="text" readOnly value={chosenScope} />
          </label>
        )}
        {isOccurrence && initialScope == null && !asReceived && (
          <fieldset className="form__field">
            <legend className="form__label">
              {t('dialogs.event.scope.label')}
            </legend>
            <label className="form__field form__field--inline">
              <input
                type="radio"
                name="event-scope"
                checked={editScope === 'occurrence'}
                onChange={() => onScopeChange('occurrence')}
              />
              <span>{t('dialogs.event.scope.occurrence')}</span>
            </label>
            <label className="form__field form__field--inline">
              <input
                type="radio"
                name="event-scope"
                checked={editScope === 'this_and_future'}
                onChange={() => onScopeChange('this_and_future')}
              />
              <span>{t('dialogs.event.scope.thisAndFuture')}</span>
            </label>
            <label className="form__field form__field--inline">
              <input
                type="radio"
                name="event-scope"
                checked={editScope === 'series'}
                onChange={() => onScopeChange('series')}
              />
              <span>{t('dialogs.event.scope.series')}</span>
            </label>
          </fieldset>
        )}

        {/* Not beside the "Apply to" field, which says the same. */}
        {isEdit && event?.recurrence && !isOccurrence && chosenScope == null && (
          <p className="form__hint">
            {t('dialogs.event.recurrence.editsSeries')}
          </p>
        )}

        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}

        <div className="form__actions">
          {/* Nothing to delete where Aperio cannot write. */}
          {isEdit && !viewOnly && (
            <button
              type="button"
              onClick={onDelete}
              aria-disabled={submitting || undefined}
              className="form__action form__action--danger"
            >
              {t('dialogs.event.delete')}
            </button>
          )}
          <button
            type="button"
            // aria-disabled (matching the delete button above) instead of native
            // disabled: natively disabling the focused Save/Cancel button blurs
            // focus to <body> for the whole save round-trip and strands it there
            // when the save fails. The onClick guard preserves "can't cancel
            // mid-save".
            onClick={() => {
              if (!submitting) onClose();
            }}
            aria-disabled={submitting || undefined}
            className="form__action"
          >
            {t('dialogs.cancel')}
          </button>
          <button
            type="submit"
            // aria-disabled keeps focus on Save through the round-trip; the
            // onSubmit re-entry guard (`if (submitting) return`) already blocks
            // a double PUT, so no native disable is needed.
            aria-disabled={submitting || undefined}
            className="form__action form__action--primary"
          >
            {isEdit ? t('dialogs.save') : t('dialogs.create')}
          </button>
        </div>
      </form>
    </Modal>
    {waitDialog}
    {zonePickerShown && (
      <ZonePicker
        isOpen={zonePickerOpen}
        title={edgeTitle(zonePickerEdge, t)}
        at={zonePickerEdge === 'start' ? zoneStartAt : zoneEndAt}
        today={zoneToday}
        stored={pickerEdgeView.zone}
        deviceZone={deviceZone}
        calendarZones={calendarZonesOf(calendars.find((c) => c.id === form.calendarId))}
        kind={view.kind}
        keepsZone={pickerEdgeView.keepsZone}
        unusable={zoneUnusable}
        onPick={(pick) => onZonePick(zonePickerEdge, pick)}
        onCancel={() => setZonePickerOpen(false)}
      />
    )}
    {zoneQuestion && (
      <WeekdayQuestionDialog
        isOpen={zoneQuestion.shown}
        question={zoneQuestion.text}
        onKeep={() => onZoneQuestionKeep(zoneQuestion)}
        onCancel={() => setZoneQuestion(null)}
        onAnswer={(answer) => onZoneQuestionAnswer(zoneQuestion, answer)}
      />
    )}
    {keepAsk && (
      <ConfirmDialog
        isOpen
        onClose={() => setKeepAsk(null)}
        onCancel={() => {
          // Nein: back to the form, on "Zeitzone Beginn" (H10). A frame
          // later: the question's Modal gives the focus back to Save in a
          // microtask after its commit, which would otherwise come last.
          requestAnimationFrame(() =>
            startZoneButtonRef.current?.focus({ preventScroll: true }),
          );
        }}
        onConfirm={() => {
          setKeepAsk(null);
          keepRuleZoneAndSave();
        }}
        title={keepAsk.title}
        message={keepAsk.message}
        confirmLabel={keepAsk.confirm}
        cancelLabel={keepAsk.cancel}
      />
    )}
    {event && (
      <DeleteEventConfirm
        event={declineOpen ? event : null}
        onClose={() => setDeclineOpen(false)}
        onDelete={(_ev, send) => {
          // The dialogs close one after the other: a modal restores focus to
          // what opened it, and unmounting both in one commit drops focus to
          // the page.
          setDeclineOpen(false);
          void (isOccurrence && editScope === 'occurrence'
            ? performOccurrenceDelete(send)
            : performDelete(send));
        }}
      />
    )}
    {wayConfirm && (
      <ConfirmDialog
        isOpen
        onClose={() => setWayConfirm(null)}
        title={t('dialogs.event.invitationWay.confirmTitle')}
        message={t(wayConfirm.key, wayConfirm.values)}
        confirmLabel={t('dialogs.event.invitationWay.confirmYes')}
        cancelLabel={t('dialogs.event.invitationWay.confirmNo')}
        onConfirm={() => invitation.choose('file')}
      />
    )}
    {saveAsk && (
      <ConfirmDialog
        isOpen
        onClose={() => setSaveAsk(null)}
        onCancel={() => {
          // No: where the zone was the reason, land on its button, the way to
          // choose one the calendar stores (the button is there for a series
          // made here; elsewhere the focus stays on Save). A frame later: the
          // question's Modal gives the focus back to Save in a microtask
          // after its commit, which would otherwise come last.
          const trigger = saveAsk.trigger;
          if (trigger === null) return;
          requestAnimationFrame(() => trigger.current?.focus({ preventScroll: true }));
        }}
        onConfirm={() => {
          setSaveAsk(null);
          const consent = { ...lastConsentRef.current, savesAnyway: true };
          // Once the question has handed the focus back: the save may open
          // "please wait" at once, and must not open while this one closes.
          requestAnimationFrame(() =>
            requestAnimationFrame(() => void submitRef.current(null, consent)),
          );
        }}
        title={saveAsk.title}
        message={saveAsk.message}
        confirmLabel={saveAsk.confirm}
      />
    )}
    {lossQuestion && (
      <ConfirmDialog
        isOpen
        onClose={() => setLossAsk(null)}
        title={lossQuestion.title}
        message={lossQuestion.message}
        confirmLabel={lossQuestion.confirm}
        onConfirm={() => {
          // The same save again, now with the consent; the form is what it
          // was when the question came. Called directly, not through the
          // form's submit: the consent goes to this one submit and nowhere
          // else, and no web view API it may lack stands in between.
          void submitRef.current(null, { ...lastConsentRef.current, acceptsLoss: true });
        }}
      />
    )}
    {event && (
      <ConfirmDialog
        isOpen={cancelChoiceOpen}
        onClose={() => setCancelChoiceOpen(false)}
        title={t(
          // Nothing is cancelled for anyone when nobody is told: it is a
          // delete, and it says so.
          cancellationIsSilent
            ? 'dialogs.confirm.deleteEventTitle'
            : 'dialogs.event.cancelChoice.title',
        )}
        message={
          cancellationIsSilent
            ? `${t('dialogs.confirm.deleteEventMessage', { title: event.title })} ${t(
                cancellationSentence.key,
                cancellationSentence.values,
              )}`
            : alwaysNotifies
            ? t(
                cancelChoiceScope === 'occurrence'
                  ? 'dialogs.event.cancelChoice.alwaysOccurrenceMessage'
                  : cancelChoiceScope === 'this_and_future'
                    ? 'dialogs.event.cancelChoice.alwaysThisAndFutureMessage'
                    : 'dialogs.event.cancelChoice.alwaysMessage',
                {
                  title: event.title,
                  sentence: t(cancellationSentence.key, cancellationSentence.values),
                },
              )
            : t(
                cancelChoiceScope === 'occurrence'
                  ? 'dialogs.event.cancelChoice.occurrenceMessage'
                  : cancelChoiceScope === 'this_and_future'
                    ? 'dialogs.event.cancelChoice.thisAndFutureMessage'
                    : 'dialogs.event.cancelChoice.message',
                { title: event.title },
              )
        }
        confirmLabel={
          cancellationIsSilent
            ? undefined
            : t(
                cancelChoiceScope === 'occurrence'
                  ? 'dialogs.event.cancelChoice.cancelOccurrence'
                  : cancelChoiceScope === 'this_and_future'
                    ? 'dialogs.event.cancelChoice.cancelThisAndFuture'
                    : 'dialogs.event.cancelChoice.cancelMeeting',
              )
        }
        onConfirm={() => {
          // Asking the provider to send would ask for what it will not do.
          const send = !cancellationIsSilent;
          if (cancelChoiceScope === 'occurrence') {
            void performOccurrenceDelete(send);
          } else if (cancelChoiceScope === 'this_and_future') {
            void performThisAndFutureDelete(send);
          } else {
            void performDelete(send);
          }
        }}
        extraActions={alwaysNotifies || cancellationIsSilent ? [] : [
          {
            label: t('dialogs.event.cancelChoice.removeSilently'),
            onClick: () => {
              if (cancelChoiceScope === 'occurrence') {
                void performOccurrenceDelete(false);
              } else if (cancelChoiceScope === 'this_and_future') {
                void performThisAndFutureDelete(false);
              } else {
                void performDelete(false);
              }
            },
            danger: true,
          },
        ]}
      />
    )}
    </>
  );
}

/**
 * The form an appointment read from a file fills (DESIGN-file-import.md),
 * in `calendarId`: its day and time, its series' rule (the gaps and zone
 * travel with `importFrom` to the save), its alarms as the user's own
 * choice, and its invitees.
 */
function formFromImport(imported: ImportedEvent, calendarId: string): FormState {
  // The file's instants, held: an import counts as stored (136a), and the
  // dialog shows them on the clock of the file's zone.
  const fields = storedFields(imported.start, imported.end, imported.all_day);
  const rrule = importedRule(imported);
  return {
    title: imported.title,
    calendarId,
    fields,
    allDay: imported.all_day,
    location: imported.location ?? '',
    description: imported.description ?? '',
    // Its end read once as a day on the file's facts, then a typed day as a
    // new series' (`importedRule`, DESIGN-series-time-zone.md, part 3).
    rrule,
    colorLabel: null,
    reminders: imported.reminders.map((r) => ({ ...r, attach: true })),
    attendees: imported.attendees,
    zoneState: openEventZones(openedZoneRow(imported)),
    zoneReference: openedZoneReference(fields, rrule),
    exceptions: null,
    zoneAnswer: null,
    zoneBaseline: null,
    zoneUnanswered: null,
  };
}

function buildInitialState(
  event: CalendarEvent | null,
  defaultCalendarId: string | undefined,
  defaultDate: string | undefined,
  defaultTime: string | undefined,
  defaultTitle: string | undefined,
  calendars: { id: string; read_only: boolean }[],
  selectedIds: ReadonlySet<string>,
): FormState {
  if (event) {
    // The stored instants, held, so an untouched save writes them to the
    // second; the dialog shows them on the clocks its view names. All-day
    // ends are stored EXCLUSIVE (last day + 1); the form's end-date input
    // shows the last covered day. Legacy inclusive rows (end == start)
    // clamp to a valid single-day range.
    const fields = storedFields(event.start, event.end, event.all_day);
    const rrule = event.recurrence?.rrule ?? null;
    return {
      title: event.title,
      calendarId: event.calendar_id,
      fields,
      allDay: event.all_day,
      location: event.location ?? '',
      description: event.description ?? '',
      rrule,
      colorLabel: event.color_label ?? null,
      // The event's own reminders are attached by definition — they are on
      // the provider. Its private ones are merged in by the dialog, which is
      // where they arrive from (they are not part of the event).
      reminders: (event.reminders ?? []).map((r) => ({ ...r, attach: true })),
      attendees: event.attendees ?? [],
      // The edges open as the core reads the row (E9), measured from here.
      zoneState: openEventZones(openedZoneRow(event)),
      zoneReference: openedZoneReference(fields, rrule),
      exceptions: null,
      zoneAnswer: null,
      zoneBaseline: null,
      zoneUnanswered: null,
    };
  }

  // New event: a 1-hour slot whose time-of-day adapts to context:
  //  - anchored on today       → next :00/:30 slot (just ahead of now)
  //  - anchored on another day → 09:00 (start of the workday)
  //  - no anchor at all        → next full hour from now
  // The anchor is normally the day the active view is focused on,
  // threaded in by the caller as `defaultDate`.
  let { start, end } = defaultNewEventTimes(defaultDate, new Date());
  // …but if the caller carried a picked start time over (the quick-add's
  // "weitere Details" hand-off), honour it instead of the derived slot, keeping
  // the 1-hour duration.
  if (defaultTime && /^\d{2}:\d{2}$/.test(defaultTime)) {
    const [h, m] = defaultTime.split(':').map(Number);
    const picked = new Date(start);
    picked.setHours(h, m, 0, 0);
    start = picked;
    end = new Date(picked.getTime() + 60 * 60 * 1000);
  }

  // Fallback chain for the calendar dropdown on a *new* event:
  //   1. explicit `defaultCalendarId` from the caller (e.g. when the
  //      user pressed Enter on a specific calendar's row)
  //   2. last-used calendar (persisted in localStorage on every
  //      successful create) — provided it still exists and isn't
  //      read-only
  //   3. first writable calendar
  //   4. first calendar regardless of read-only-ness (degenerate case
  //      where the only available calendar is a subscription feed; the
  //      dropdown filter will still hide it and the submit blocks)
  // Prefer a calendar the user can create in AND still shows in the sidebar —
  // the same set `selectableEventCalendars` offers in the dropdown.
  const selectable = selectableEventCalendars(calendars, { selectedIds });
  const lastUsed = readLastUsedCalendar();
  const lastUsedIfValid =
    lastUsed && selectable.some((c) => c.id === lastUsed) ? lastUsed : null;
  const fallbackCalendar =
    defaultCalendarId ??
    lastUsedIfValid ??
    selectable[0]?.id ??
    calendars[0]?.id ??
    '';

  return {
    title: defaultTitle ?? '',
    calendarId: fallbackCalendar,
    // Typed, as if by hand: nothing is stored yet, and a new series' default
    // zone takes them as they stand.
    fields: typedFields(
      bothOn(DEVICE_CLOCK),
      { date: dateInput(start), time: timeInput(start) },
      { date: dateInput(end), time: timeInput(end) },
    ),
    allDay: false,
    location: '',
    description: '',
    rrule: null,
    colorLabel: null,
    reminders: [],
    attendees: [],
    zoneState: openEventZones(null),
    zoneReference: openedZoneReference(null, null),
    exceptions: null,
    zoneAnswer: null,
    zoneBaseline: null,
    zoneUnanswered: null,
  };
}
