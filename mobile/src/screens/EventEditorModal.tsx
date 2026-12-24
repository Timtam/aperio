import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Alert,
  findNodeHandle,
  Platform,
  Pressable,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  View,
  type ViewInstance,
} from 'react-native';

import type {
  ClockField,
  ClockFieldKey,
  ClockFields,
  ColorLabel,
  EdgeClocks,
  EventTimes,
  EventZoneForm,
  EventZoneState,
  EventZoneView,
  ExpandedOccurrence,
  FieldClock,
  ImportedEvent,
  ImportInto,
  Reminder,
  RepeatClock,
  RuleFacts,
  RuleScopeFrame,
  RuleSetAt,
  SavedZones,
  ZoneAnswer,
  ZoneApplied,
  ZoneEdge,
  ZonePick,
  ZonePickStep,
  ZoneReference,
  ZoneUnanswered,
} from '@aperio/shared';
import {
  calendarZonesOf,
  calendarZoneFacts,
  changeClockField,
  deviceDefaultZone,
  onEdgeClocks,
  clockFieldGaps,
  clockFieldLabel,
  DEVICE_CLOCK,
  deviceZoneName,
  fieldAt,
  fieldInstant,
  fieldsAt,
  savedSeries,
  sameFieldClock,
  seriesZoneOf,
  remindersLostIn,
  saveAnywayQuestion,
  oneQuestion,
  importConfirmation,
  weekdayQuestion,
  seriesAsAnswered,
  answeredRuleSetAt,
  notedRuleStart,
  ownRuleScope,
  ruleFramesOf,
  ruleSetAtIn,
  seriesRuleScope,
  cutRuleSetAt,
  zoneSlotMoves,
  rowsWithMovedSlots,
  nextZoneAnswer,
  zoneOffsets,
  listedZoneLabels,
  answeredReference,
  appliedAnswer,
  edgeButtonLabel,
  edgeClocksOf,
  edgeListUnusable,
  edgeRefusedAnnouncement,
  edgeTitle,
  edgeUnchangedAnnouncement,
  edgeWaitAnnouncement,
  keepRuleZoneQuestion,
  keepRuleZoneRefusedText,
  keepRuleZoneStep,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  pickEdgeZone,
  repeatClockSentence,
  switchEdgeZones,
  takesNoSeries,
  timesStand,
  zoneChangesOf,
  zonePickAnnouncement,
  zoneSaveRefusalText,
  zoneSaveStep,
  zoneScopeAnnouncement,
  scopeSwitchAnnouncement,
  zoneSituationOf,
  importEditorPeople,
  importInto,
  importIntoSentence,
  importOwner,
  allDayDefaultKind,
  allDayWireEnd,
  applyDateTimeChange,
  answeredTail,
  applySignature,
  asNewSeries,
  attendeeNotice,
  type AttendeeNotice,
  cutoffDay,
  defaultNewEventTimes,
  deletionsNotRestoredSentence,
  lastLookMissedSentence,
  describeRecurrence,
  eventPrefillFrom,
  eventWriteErrorMessage,
  eventWriteFailureReason,
  exceptionsAtSeriesTime,
  exceptionsLossOf,
  exceptionsLossQuestion,
  findOffer,
  invitationLocked,
  isBirthdayEventId,
  isToBeCreated,
  lastOccurrenceDayKey,
  madeNoReminderChoice,
  movedTailRule,
  asTypedEnd,
  endsByDateOf,
  importedRule,
  seriesEndClockName,
  settledEnd,
  type FieldEndFacts,
  newCalendarQuestion,
  newSeriesRecurrence,
  notifierSentence,
  offerOptions,
  offerUsable,
  organizerOf,
  originalKeptSentence,
  pickerMisreadsRule,
  planSeriesSplit,
  prefillTarget,
  prepareSavedMove,
  type Question,
  readErrorMessage,
  readSeriesRows,
  recurrenceSummaryText,
  selectableEventCalendars,
  sendsInvitations as sendsInvitationsFor,
  providerWayLabel,
  type SavedMove,
  type SavedMoveForm,
  savedMoveKey,
  savesInvitesByFile,
  switchConfirmation,
  invitationOffer,
  sendsAfterSave,
  sendsByFile,
  seriesDayKey,
  seriesFromCut,
  seriesMaybeShownTwice,
  SeriesNotLoadedError,
  type ShiftRefusal,
  signatureIn,
  silentSentence,
  tailSeriesFor,
  TailShiftRefusedError,
  toIso,
  type WholeSeriesPlan,
  withReadExceptions,
  writeSeriesSplit,
} from '@aperio/shared';

import { AttendeesEditor } from '../components/AttendeesEditor';
import { markImportedFromEditor } from '../state/importProgress';
import { useCalendarOwnAddress } from '../state/useCalendarOwnAddress';
import { useHeldOnImport } from '../state/useHeldOnImport';
import { showSaveWeekdayQuestion, showWeekdayAlert } from '../state/weekdayAlert';
import { TitleField } from '../components/TitleField';
import { TitleSuggestions } from '../components/TitleSuggestions';
import {
  rankEventSuggestions,
  useTitleSuggestions,
} from '../state/useTitleSuggestions';
import { AvailabilityChecker } from '../components/AvailabilityChecker';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import { ConferenceSection } from '../components/ConferenceSection';
import { MeetingControls } from '../components/MeetingControls';
import { DateTimeFieldButton } from '../components/DateTimeFieldButton';
import { QuickTimeButton } from '../components/QuickTimeButton';
import { DescriptionLinks } from '../components/DescriptionLinks';
import { GuestAnswers } from '../components/GuestAnswers';
import { ReadOnlyField } from '../components/ReadOnlyField';
import { SignatureButton } from '../components/SignatureButton';
import {
  signatureForCalendar,
  useSignatures,
} from '../state/useSignatures';
import { useInvitationWay } from '../state/useInvitationWay';
import { RadioGroup } from '../components/RadioGroup';
import { EventRsvp } from '../components/EventRsvp';
// Named apart from the error class below, which carries a sentence to it.
import { CloseOnlyNotice as CloseOnlyNoticeScreen } from '../components/CloseOnlyNotice';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { askNative } from '../components/askNative';
import { RecurrenceSelector } from '../components/RecurrenceSelector';
import {
  ADAPTER_KIND_DEVICE_CALENDAR,
  listAccounts,
  type Account,
} from '../api/accounts';
import {
  listEventLocalReminders,
  setEventLocalReminders,
} from '../api/eventLocalReminders';
import {
  RemindersEditor,
  type EditableReminder,
} from '../components/RemindersEditor';
import { SoundSelect } from '../components/SoundSelect';
import { ZonePickerDialog } from '../components/ZonePickerDialog';
import { useCancelHeader } from '../components/useCancelHeader';
import { useActionHeader } from '../components/useActionHeader';
import {
  addEventExdate,
  Calendar,
  CalendarEvent,
  createEvent,
  deleteEvent,
  getEventById,
  getSeriesRows,
  getWholeSeries,
  listCalendars,
  settleEvent,
  updateEvent,
} from '../api/calendar';
import { listColorLabels } from '../api/colorLabels';
import { setEventColor } from '../api/containerColor';
import {
  isProviderOverride,
  type LinkedTexts,
  occurrenceWrite,
  openedWithLink,
  planCarry,
  groupHolding,
  isUngrouped,
  pendingEditorNote,
  onSavedEventIdChange,
  savedSeriesKeys,
  type SavedEventIdChange,
  privateReminderWrites,
  seriesIdOf,
  worthCarrying,
  carryTargetKey,
  seriesZoneChanged,
  tailZoneMove,
  zoneMoveOf,
  carryZonesNamed,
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
  deviceZoneFacts,
  type CopyZonesAsked,
  type FutureCopiesAsked,
  type OccurrenceCopiesAsked,
  type CarryableFields,
  type CarryScope,
  type ZoneCarry,
  type ZoneMove,
  createRunsInSteps,
  createsInSteps,
  colourSent,
  movesInSteps,
  eventWriteLeftover,
  writeNeverLanded,
  seriesTailMayStand,
  seriesTailRemoved,
  removeOriginalAfterCopy,
  carvedOccurrenceKeptSentence,
} from '@aperio/shared';
import { eventGroupsForEvents } from '../api/eventGroups';
import type { InvitationFollowUp, RootStackScreenProps } from '../navigation/types';
import { useShowHiddenCalendarTargets } from '../settings/hiddenTargets';
import { useCalendarVisibility } from '../state/calendarVisibility';
import { carryOfferOf, carryQuestion } from '../state/carryOffer';
import { confirmDeleteEvent } from '../state/eventDeleteScope';
import { stepWriteWait, waitForRead } from '../state/stepWriteWait';
import { writeLastUsedCalendar } from '../state/lastUsedCalendar';
import { useCalendarDefaultReminders } from '../state/useCalendarDefaultReminders';
import { useSoundPref } from '../state/useSoundPref';
import { withWaiting } from '../state/waitingWords';
import { useTheme, useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';
import {
  afterEndLines,
  bothOnClocks,
  edgeZoneEntry,
  editorScopeSwitch,
  editorRepeatLine,
  editorZoneFormOf,
  editorZoneSetup,
  editorZoneView,
  lockedTimeLines,
  NO_FIELD,
  occurrenceBefore,
  occurrenceEditTimes,
  occurrenceInPlaceFollowUp,
  openedFields,
  pickSubject,
  seededFields,
  editorRuleStartDay,
  seriesFromSlot,
  seriesGoneRefusal,
  zoneReadLine,
  type EditScope,
  type EditorZoneSetting,
} from '../state/eventEditorZones';

// Create / edit a calendar event. Screen-reader-first: every control is an
// addressable element with an explicit label; the calendar picker is a
// collapsed picker; all-day is a switch; start/end date + time are accessible
// DateTimeFieldButtons (always present — an event has a start and end). On edit the
// loaded event is sent back whole with the edits applied, so recurrence /
// reminders / attendees / the inline sound field round-trip untouched (the
// per-event sound OVERRIDE is a `sound.item.{id}` pref, edited below).

/**
 * The form's date and time state: the four fields, the start's two on the
 * start's clock and the end's two on the end's (`ClockFields`), all-day, the
 * zones' state, and the exceptions a zone change moved (`null`: the stored
 * ones). They live in ONE state object because they are coupled: moving the
 * start slides the end along, the end never precedes the start
 * (`changeClockField`, `applyDateTimeChange`), and switching repeat, all-day
 * or the calendar moves the fields to another clock. Mirrors the desktop.
 */
interface EditorTimes {
  /** Typed and shown each on the clock the core's view puts its edge on,
   *  holding a stored instant while nobody typed in them; read on the clocks
   *  the view names now (`onEdgeClocks`, keeping the instants). */
  fields: ClockFields;
  allDay: boolean;
  /** The zones' state as the core answers it (DESIGN-event-time-zone.md,
   *  E9, H8): opened from the row, then moved by each pick, switch and
   *  answer. */
  zoneState: EventZoneState;
  /** What this session's changes are measured against (26a): the instants
   *  and the rule the form opened with, moved along by each answer
   *  (`answeredReference`). */
  zoneReference: ZoneReference;
  exceptions: string[] | null;
  /** Where the last answer of the core put the start the fields hold
   *  (`ZoneApplied.baselineStart`): the series' new start, or the
   *  occurrence's new place where the whole series opened from one of its
   *  occurrences. `null` while no answer moved it. In this state, so a save
   *  run again after an answer reads it (`saveAgain`). Mirrors the desktop. */
  zoneBaseline: string | null;
  /** The form as it stood before the first answer given while the scope is
   *  chosen in the form: a switch to another scope takes the answers back
   *  (H11). `null` while no answer was given there. Mirrors the desktop. */
  zoneUnanswered: ZoneUnanswered | null;
}

/** What a switch is about to change of the form (H8) — the repeat, all-day
 *  or the calendar — or, for a pick and an answer, the zones' state and the
 *  fields they leave. */
interface ZoneFormChange {
  rrule?: string | null;
  allDay?: boolean;
  calendarId?: string;
  state?: EventZoneState;
  fields?: ClockFields;
}

/** The instant a timed field names, `null` where it names none. */
function instantOrNull(field: ClockField, clock: FieldClock): string | null {
  const named = fieldInstant(field, clock);
  return named.kind === 'at' ? named.at : null;
}

/** The rows that ride ON the event — a real alarm the provider stores and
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

/** The editor's title for each scope of a series edit. */
const SCOPE_TITLE_KEY = {
  occurrence: 'dialogs.event.editTitleScope.occurrence',
  this_and_future: 'dialogs.event.editTitleScope.thisAndFuture',
  series: 'dialogs.event.editTitleScope.series',
} as const;

/** How long after the zone picker or the weekday question is gone what the
 *  choice did is said: once VoiceOver and TalkBack have begun reading the
 *  zone button the focus moved back to. */
const ZONE_SAY_DELAY_MS = 400;

/** The answers a save carries into the save it starts: the loss question's
 *  yes, and the yes to "Trotzdem speichern?", with the series it was asked
 *  about — that is what is written. Mirrors the desktop. */
interface SaveConsent {
  acceptsLoss?: boolean;
  savesAnyway?: boolean;
  moved?: SavedMove<CalendarEvent>;
}

/**
 * A failure that is said on screen, focused, with only Close (decision 210):
 * a new series may stand, and saving again would create another. Mirrors the
 * desktop.
 */
class CloseOnlyNotice extends Error {}

export default function EventEditorModal({
  route,
  navigation,
}: RootStackScreenProps<'EventEditor'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { colors } = useTheme();
  const { hidden: hiddenCalendars } = useCalendarVisibility();
  const showHiddenCalendarTargets = useShowHiddenCalendarTargets();
  const {
    eventId,
    calendarId,
    occurrence,
    shownOccurrence,
    anchor,
    initialTitle,
    initialTime,
    initialScope,
    prefillFrom,
    targetPinned,
    importFrom,
    importNote,
    importToken,
    importIndex,
  } = route.params;
  const editing = eventId != null;
  // An appointment read from a file (DESIGN-file-import.md, I5): read once,
  // the editor is not reopened on another file without leaving.
  const imported = !editing ? (importFrom ?? null) : null;
  // A single occurrence of a recurring series was opened (occurrence = its
  // instant) — offer the edit scope + seed the dates from the occurrence.
  const isOccurrence = occurrence != null;
  // "This and all following", asked before the editor opened: its fields
  // stand on the series' clock, so the series has to load (K8, 135a).
  const opensFollowing = editing && isOccurrence && initialScope === 'this_and_future';
  // Seeded from the up-front "this occurrence vs whole series" prompt
  // (eventEditScope). When the prompt set it, the control below is read-only.
  const [editScope, setEditScope] = useState<
    'occurrence' | 'series' | 'this_and_future'
  >(initialScope ?? 'occurrence');
  // The header title is read out when the editor opens. It says whether this
  // is a new event or an edit and, when the up-front prompt chose a scope,
  // which part of a series the edit reaches, as on the desktop.
  // The notice after a partial write takes it as its title too.
  const headerTitle =
    eventId != null && isBirthdayEventId(eventId)
      ? t('dialogs.event.birthdayTitle')
      : !editing
        ? imported
          ? t('fileImport.editorTitle')
          : t('dialogs.event.newTitle')
        : initialScope != null
          ? t(SCOPE_TITLE_KEY[editScope])
          : t('dialogs.event.editTitle');
  useEffect(() => {
    navigation.setOptions({ title: headerTitle });
  }, [navigation, headerTitle]);

  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /**
   * A split that is written while cutting the old series short may not have
   * reached the provider (decisions 145 and 146): what the editor says in
   * place of the form, and what closing it goes on to — the other copies, or
   * away. Everything is saved; the sentence is the one thing left to take in,
   * so it stays up (`CloseOnlyNotice`, a native alert) until the user closes
   * it. Mirrors the desktop.
   */
  const [splitNotice, setSplitNotice] = useState<{
    sentence: string;
    proceed: () => Promise<void>;
  } | null>(null);
  // Whether the editor is still on screen: a save the user walked away from
  // must not put a notice on a screen that is gone.
  const shown = useRef(true);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);
  // Closing the notice goes on — once. It stays on screen until the editor is
  // replaced or goes away, so nothing of the form comes back in between.
  const leavingNotice = useRef(false);
  // A save of a series that would make the provider drop occurrences the user
  // changed or deleted on their own (decisions 243-253) asks first; yes saves
  // the same form again with the consent, handed to that one save only, so a
  // save its own checks stop keeps none for a later one. Mirrors the desktop.
  const saveRef = useRef<(consent?: SaveConsent) => Promise<void>>(async () => undefined);
  // The consents of the last save, carried on by the loss question's yes.
  const lastConsentRef = useRef<SaveConsent>({});
  // The save the question was asked about, as it went out: the yes answers
  // that save and no other (the fields stay editable while it is on its way).
  const askedSaveRef = useRef<string | null>(null);
  const closeNotice = useCallback(() => {
    if (splitNotice == null || leavingNotice.current) return;
    leavingNotice.current = true;
    void splitNotice.proceed();
  }, [splitNotice]);
  // Every way out of the notice goes on as its Close does, as the desktop's
  // Escape does: the header button, the swipe and the Android back button.
  // "Cancel" would also have said the saved split was about to be undone.
  useEffect(() => {
    if (splitNotice == null) return;
    leavingNotice.current = false;
    return navigation.addListener('beforeRemove', (event) => {
      if (leavingNotice.current) return;
      event.preventDefault();
      closeNotice();
    });
  }, [splitNotice, navigation, closeNotice]);
  // The header: Cancel; Close while the notice is up; and while a save runs
  // the editor is not left (210), as the desktop's is not closed: a save left
  // behind would run unseen, and a series it left that may stand would never
  // be said on screen.
  useCancelHeader(navigation, 'mobile.cancel', {
    writing: saving,
    close: splitNotice != null ? closeNotice : undefined,
  });

  const [calendars, setCalendars] = useState<Calendar[]>([]);
  // Accounts whose calendars never store a reminder Aperio writes: the device
  // calendar's alarms belong to the OS and the adapter drops what it is given.
  // "Attached" there would be a promise nothing keeps, so no choice is offered.
  const [deviceAccountIds, setDeviceAccountIds] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  const [original, setOriginal] = useState<CalendarEvent | null>(null);
  /** Its texts since a meeting's link was put into it or taken out. */
  const linkedRef = useRef<LinkedTexts | null>(null);

  const [title, setTitle] = useState('');
  const [calId, setCalId] = useState(calendarId);
  // The four date/time fields + all-day + the series' zone live in ONE state
  // object (`EditorTimes`): see there. The maths is the shared, unit-tested
  // `changeClockField` / `applyDateTimeChange` the desktop EventDialog uses, so
  // both platforms behave identically (Outlook/Google).
  const [times, setTimes] = useState<EditorTimes>(() => ({
    fields: { ...bothOnClocks(DEVICE_CLOCK), start: NO_FIELD, end: NO_FIELD },
    allDay: false,
    // What it opens with comes with the load; a new event opens with none.
    zoneState: openEventZones(null),
    zoneReference: openedZoneReference(null, null),
    exceptions: null,
    zoneBaseline: null,
    zoneUnanswered: null,
  }));
  const { allDay } = times;
  // The device's zone as its runtime reports it, read once per opening: the
  // labels, the hint and a new series' default compare against it.
  const deviceZone = useMemo(() => deviceZoneName(), []);
  // The RRULE body (without "RRULE:"), or null = non-recurring. The series'
  // EXDATE exceptions are preserved from the original on save.
  const [recurrence, setRecurrence] = useState<string | null>(null);
  // 135a: "this and all following" whose series could not be loaded opens with
  // that said, and refuses to save; its fields never fall back to the device's
  // clock.
  const [seriesLoadFailed, setSeriesLoadFailed] = useState(false);
  const [location, setLocation] = useState('');
  /**
   * Earlier appointments with this name, offered while a NEW one is typed.
   *
   * Only while creating: opening an existing event and touching its title must
   * not offer to overwrite it with an older version of itself.
   */
  const titleMatches = useTitleSuggestions(title, 'events', !editing);
  const titleOptions = useMemo(
    () =>
      offerOptions(
        rankEventSuggestions(titleMatches, title, offerUsable(calendars)),
        (e) => e.calendar_id,
        calendars,
        (name) => t('suggestions.hintReadOnly', { name }),
      ),
    [titleMatches, title, calendars, t],
  );
  // 77a: someone else's meeting, on a provider that takes only this account's
  // own reply and reminders. From the calendar the row came FROM — a locked
  // invitation has no calendar picker to change.
  const locked = invitationLocked(
    calendars.find((c) => c.id === original?.calendar_id),
    original ?? null,
  );
  // An appointment on a calendar Aperio cannot write to (an iCal
  // subscription, a share read-only to this account) opens to be read, like
  // someone else's invitation: its fields as the provider has them, and only
  // what Aperio keeps itself — the private reminders and the colour — to
  // change. Nothing is written to the provider (Toni, 2026-11-23). Mirrors
  // the desktop.
  const viewOnly =
    !locked &&
    original != null &&
    calendars.find((c) => c.id === original.calendar_id)?.read_only === true;
  // Either way the form is the provider's row, shown and not edited.
  const asReceived = locked || viewOnly;
  /** The scope is chosen in the form ("Anwenden auf"), a switch like any
   *  other (2g-3e): an occurrence of a still repeating series opened without
   *  the scope asked first, from a reminder. Mirrors the desktop. */
  const scopeInForm =
    isOccurrence && original?.recurrence != null && initialScope == null && !asReceived;
  // Whether the calendar picked holds the imported appointment already (I4),
  // asked again whenever the pick changes: then it is created as a copy.
  const importedAlone = useMemo(() => (imported ? [imported] : []), [imported]);
  const importCalendar = calendars.find((c) => c.id === calId);
  // Not known before the calendars are: asked once they load.
  const importHeld = useHeldOnImport(
    imported ? calId : '',
    importedAlone,
    calendars.length === 0 ? undefined : importCalendar?.keeps_uid,
  );
  const importIsHeld = importHeld.status === 'known' && importHeld.held.has(0);
  const importCalendarName = importCalendar?.name ?? '';
  // That the calendar holds it already, or cannot tell, is asked on save
  // (`importConfirmation`; Toni, 2026-11-30), not said here. Mirrors the
  // desktop.
  // Whose the imported appointment is, as the calendar picked tells (I6): the
  // account's own meeting is a new appointment; someone else's an invitation
  // the calendar keeps — shown as the file has it, locked like a received one,
  // and locked too while it is still asked — or sets aside, the account's own
  // without its people.
  const importOwn = useCalendarOwnAddress(calId, !!imported?.organizer?.trim());
  const importAs = useMemo((): ImportInto | null => {
    if (!imported) return null;
    // Not known before the calendars are: until they load, a calendar that
    // keeps invitations would read as one that does not, and its sentence
    // would be said first.
    if (calendars.length === 0) return { kind: 'checking' };
    return importInto(importOwner(imported, importOwn), importCalendar);
  }, [imported, importOwn, importCalendar, calendars.length]);
  const importLocked = importAs?.kind === 'invitation' || importAs?.kind === 'checking';
  // The content as it came: the invitation lock adds to the provider's own.
  // The calendar, the reminders and the colour stay the person's to choose.
  const fieldsLocked = asReceived || importLocked;

  /** The core's answers the zone choices applied in this session, as one
   *  (`nextZoneAnswer`, question 12 of stage 12): the whole-series save
   *  measures the edit against the series as the answer left it
   *  (`seriesAsAnswered`), so the answer is never applied a second time,
   *  and sends how far it moved the occurrences (95a). `null` while no
   *  answer was applied here. */
  const [zoneAnswer, setZoneAnswer] = useState<ZoneAnswer | null>(null);
  // The event's zones (DESIGN-event-time-zone.md, Stufe 2): the core answers
  // what each edge shows and the clock its fields stand on, and what a pick,
  // a switch and the save do; a form only shown too, on the event's clocks
  // with its zones to read (H1), and "Nur dieser Termin" on the occurrence's
  // own row (T9), with pickers where its calendar keeps an occurrence's zone
  // and lines to read with the reason where it does not (E11, H6, H13), and
  // the whole series opened from an occurrence on the occurrence, measured
  // against where the answers put it (`zoneBaseline`); "this and all
  // following" and the whole series write the core's zones (2g-3c). A
  // series that lost its rule on another device, opened at one of its old
  // occurrences as either, refuses at its zone buttons and its save (H15,
  // `seriesGone`). The scope chosen in the form is a switch (2g-3e; H8, H11,
  // H12): each scope is asked as it stands, and nothing is held back. Read on
  // every render, as a lock or an import's way in can settle after the load.
  // Mirrors the desktop. What the core is asked lives in `eventEditorZones`,
  // where the tests reach it.
  const zoneSetting = useMemo(
    (): EditorZoneSetting => ({
      editing,
      original,
      imported,
      isOccurrence,
      occurrence: occurrence ?? null,
      editScope,
      fieldsLocked,
      zoneAnswer,
      zoneBaseline: times.zoneBaseline,
    }),
    [
      editing,
      original,
      imported,
      isOccurrence,
      occurrence,
      editScope,
      fieldsLocked,
      zoneAnswer,
      times.zoneBaseline,
    ],
  );
  const zoneSetup = useMemo(() => editorZoneSetup(zoneSetting), [zoneSetting]);
  const onlyTheOccurrence = zoneSetup.onlyTheOccurrence;
  // H15: an occurrence of a series that lost its rule on another device,
  // opened as "this and all following" (or the whole series): its zone
  // buttons and its save say so and write nothing. Mirrors the desktop's
  // `seriesOfOccurrence === 'gone'`.
  const seriesGone = seriesGoneRefusal(zoneSetting, t);
  // The row the core reads as opened: the stored event — for a row of a
  // series, the series this editor loads — or a file's appointment; none for
  // a new event.
  const zoneSource = editing ? original : imported;
  const zoneOpened = useMemo(() => openedZoneRow(zoneSource), [zoneSource]);
  /** The form as the core reads it, with what a switch, a pick or an answer
   *  is about to change. */
  const zoneFormWith = useCallback(
    (change: ZoneFormChange = {}): EventZoneForm =>
      editorZoneFormOf(zoneSetting, {
        calendars,
        calendarId: change.calendarId ?? calId,
        rrule: change.rrule !== undefined ? change.rrule : recurrence,
        allDay: change.allDay ?? allDay,
        deviceZone,
        fields: change.fields ?? times.fields,
        state: change.state ?? times.zoneState,
      }),
    [zoneSetting, calendars, calId, recurrence, allDay, deviceZone, times.fields, times.zoneState],
  );
  // The view, asked again only when the question changes: one synchronous
  // call into the core per change of what it reads, none for a keystroke
  // anywhere else.
  const zoneQuestionKey = JSON.stringify(zoneFormWith());
  const view = useMemo(
    (): EventZoneView => editorZoneView(JSON.parse(zoneQuestionKey) as EventZoneForm),
    [zoneQuestionKey],
  );
  // The fields on the clocks the view names, by value: they keep their
  // identity while they and their clocks stay as they are. A switch moves
  // them in the state itself, as the core says; anything else that moves a
  // clock, an import's lock settling, keeps the instants.
  const clockKey = JSON.stringify(edgeClocksOf(view));
  const fields = useMemo(
    () => onEdgeClocks(times.fields, JSON.parse(clockKey) as EdgeClocks),
    [times.fields, clockKey],
  );
  /** The zone readers of the latest render, for an answer that comes after
   *  it (a native alert's). */
  const zoneNowRef = useRef({ formWith: zoneFormWith, fields });
  zoneNowRef.current = { formWith: zoneFormWith, fields };
  /**
   * The times after a switch of the calendar, all-day, the repeat or a
   * prefill (H8): it always goes through, with the zones' state and the
   * fields as the core moves them, from the fields as shown. A clock change
   * of the series it leaves is settled by the save. `repeatClock` names which
   * of H2's sentences the switch says, where the repeat moved the fields'
   * clock. Times the core cannot read (an instant that is not RFC 3339)
   * keep the fields as shown, which the next render reads on the clock it
   * then stands on, keeping their instants; the save refuses them. Mirrors
   * the desktop's `switchedForm`.
   */
  const switchedTimes = useCallback(
    (change: ZoneFormChange): { times: EditorTimes; repeatClock: RepeatClock | null } => {
      const next: EditorTimes = { ...times, allDay: change.allDay ?? times.allDay };
      const switched = switchEdgeZones(
        zoneFormWith(),
        zoneSituationOf(zoneFormWith(change)),
        fields,
      );
      if (switched === null) return { times: { ...next, fields }, repeatClock: null };
      return {
        times: { ...next, zoneState: switched.state, fields: switched.fields },
        repeatClock: switched.repeatClock,
      };
    },
    [times, zoneFormWith, fields],
  );
  const startDate = fields.start.date;
  const startTime = fields.start.time;
  const endDate = fields.end.date;
  const endTime = fields.end.time;
  // The instants the form names: the device's days for an all-day event (the
  // end exclusive, see allDayWireEnd), the fields' own on their clock
  // otherwise; `null` where a field names none (a gap, half a value).
  const formInstants = useMemo((): { start: string | null; end: string | null } => {
    if (allDay) {
      return {
        start: toIso(fields.start.date, fields.start.time, true),
        end: allDayWireEnd(fields.end.date),
      };
    }
    return {
      start: instantOrNull(fields.start, fields.startClock),
      end: instantOrNull(fields.end, fields.endClock),
    };
  }, [allDay, fields]);
  // The zone the series' rule stands on as the form holds it, for its rule
  // moved with a new date and for the words of that rule: the core's
  // (`ruleZone`; a switch can leave the start on another zone until the save
  // settles it, H8), the stored one where the form is all-day, does not
  // repeat or edits one occurrence. And the zones the target calendar
  // stores, which the zone list offers. Mirrors the desktop.
  const seriesZone =
    onlyTheOccurrence || allDay || !recurrence?.trim()
      ? seriesZoneOf(original ?? {})
      : view.ruleZone;
  const targetRow = calendars.find((c) => c.id === calId);
  const targetZones = calendarZonesOf(targetRow);
  // The target calendar's facts about zones, as the core reads them: a series
  // that gets a time of day here starts on the default it gives there. One
  // object per row, so what depends on it runs again only with the row.
  const targetCalendar = useMemo(() => calendarZoneFacts(targetRow), [targetRow]);
  // The message of a typed time the series' clock skips, under its field.
  const gaps = useMemo(
    () => clockFieldGaps(fields, i18n.language, t),
    [fields, i18n.language, t],
  );
  /** A typed or picked date or time: on the fields' clock for a timed event,
   *  on the device's days for an all-day one. A time the series' clock skips
   *  is said once it appears, under its field and, on iOS, aloud. */
  const setDateTime = (key: ClockFieldKey, value: string) => {
    if (allDay) {
      const before: EventTimes = { startDate, startTime, endDate, endTime, allDay: true };
      const after = applyDateTimeChange(before, key, value);
      const typed = (date: string, time: string, was: ClockField): ClockField =>
        date === was.date && time === was.time ? was : { date, time, at: null };
      setTimes({
        ...times,
        fields: {
          startClock: fields.startClock,
          endClock: fields.endClock,
          start: typed(after.startDate, after.startTime, fields.start),
          end: typed(after.endDate, after.endTime, fields.end),
        },
      });
      return;
    }
    const next = changeClockField(fields, key, value);
    if (next === fields) return;
    setTimes({ ...times, fields: next });
    sayNewGaps(next);
  };
  /** Says a gap message that `next` shows and the fields do not yet, queued
   *  behind VoiceOver's reading of the control just used. Android reads it
   *  from the message's live region. */
  const sayNewGaps = (next: ClockFields) => {
    if (Platform.OS !== 'ios') return;
    const nextGaps = clockFieldGaps(next, i18n.language, t);
    const appeared = [
      nextGaps.start !== gaps.start ? nextGaps.start : null,
      nextGaps.end !== gaps.end ? nextGaps.end : null,
    ].filter((message): message is string => message !== null);
    if (appeared.length > 0) {
      AccessibilityInfo.announceForAccessibilityWithOptions(appeared.join(' '), {
        queue: true,
      });
    }
  };

  /** Said under the calendar picker when an accepted offer's calendar could
   *  not be used — the same note the desktop shows (decision 161). */
  const [prefillNote, setPrefillNote] = useState<string | null>(null);
  /**
   * Fill the editor from an earlier appointment.
   *
   * Split out from the suggestion list because the QUICK-ADD hands one in too:
   * picking an offer there opens this screen already filled, instead of
   * filling a one-line capture form the user then has to expand anyway.
   */
  const applyEventPrefill = useCallback(
    (source: CalendarEvent, opts: { keepCalendar?: boolean } = {}): string | null => {
      const fill = eventPrefillFrom(source);
      setTitle(fill.title);
      setDescription(fill.description ?? '');
      setLocation(fill.location ?? '');
      // A new event's end is the day it reaches on the earlier one's clock,
      // settled on its calendar, and spelled when it is saved (`asTypedEnd`,
      // `settledEnd`; DESIGN-series-time-zone.md, 141a). Mirrors the desktop.
      setRecurrence(
        asTypedEnd(
          fill.rrule,
          {
            start: source.start,
            allDay: source.all_day,
            tzid: seriesZoneOf(source),
          },
          endsByDateOf(calendars.find((c) => c.id === source.calendar_id)),
        ),
      );
      setColorLabel(fill.color_label ?? '');
      setReminders((fill.reminders as Reminder[]).map((r) => ({ ...r, attach: true })));
      setAttendees(fill.attendees);
      // Attendees came along, so the invitation toggle goes OFF. Filling a
      // form from something written once is not the same as deciding to email
      // people about it, and that decision stays the user's.
      if (fill.attendees.length > 0) setNotifyAttendees(false);
      // The reminders are the user's own now, not the calendar's default.
      setKeepRemindersAsDefault(false);
      // The calendar the earlier appointment lived on — unless the caller
      // pinned one, or it takes no new appointments. Accepting an offer in
      // this screen's own title field never pins; the quick-add pins only
      // when its picker was left on something other than its default.
      const target = prefillTarget(
        fill.calendar_id,
        calendars,
        opts.keepCalendar === true,
      );
      if (target.kind === 'offer') setCalId(target.id);
      // The DAY stays exactly as it is — only the LENGTH travels, laid onto
      // whatever day the editor was opened on. The filled form is a switch
      // (H8): the fields go where the core puts them, as a switch of all-day,
      // the repeat or the calendar would take them; nothing chosen about the
      // zone changes: a title fills the rule, not the zone. Mirrors the
      // desktop.
      const nextAllDay = fill.all_day === true;
      const switched = switchedTimes({
        rrule: fill.rrule,
        allDay: nextAllDay,
        calendarId: target.kind === 'offer' ? target.id : calId,
      }).times;
      const moved = switched.fields;
      if (nextAllDay) {
        setTimes(switched);
      } else {
        // A start that names no instant (a gap, half a value) gets no length,
        // and the form stays as it is, as before.
        const start = instantOrNull(moved.start, moved.startClock);
        const end =
          start === null ? Number.NaN : Date.parse(start) + fill.durationMinutes * 60_000;
        if (Number.isFinite(end)) {
          setTimes({
            ...switched,
            fields: { ...moved, end: fieldAt(new Date(end).toISOString(), moved.endClock) },
          });
        }
      }
      // Refused: the offer named one calendar and this one stays — said, and
      // shown under the picker, naming both (as on the desktop).
      const kept = calendars.find((c) => c.id === calId)?.name;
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
      setPrefillNote(note);
      return note;
    },
    [calendars, calId, t, switchedTimes],
  );

  /**
   * The form an appointment read from a file fills (DESIGN-file-import.md),
   * all but the calendar and the reminders: its day and time, its series'
   * rule (the gaps and zone travel with `importFrom` to the save), and its
   * invitees. Mirrors the desktop's `formFromImport`.
   *
   * The file's appointment counts as a stored one (136a): its fields hold
   * its instants, which the form shows on the clocks the core's view names,
   * kept as the file has it (someone else's invitation) too, on its own
   * clocks, as a locked invitation is (H1). Its edges open as the core reads
   * it.
   */
  const seedFromImport = useCallback((from: ImportedEvent) => {
    const seeded = seededFields(from.start, from.end, from.all_day);
    // Its end read once as a day on the file's facts, then a typed day as a
    // new series' (`importedRule`). Mirrors the desktop.
    const rrule = importedRule(from);
    setTimes({
      fields: seeded,
      allDay: from.all_day,
      zoneState: openEventZones(openedZoneRow(from)),
      zoneReference: openedZoneReference(seeded, rrule),
      exceptions: null,
      zoneBaseline: null,
      zoneUnanswered: null,
    });
    setTitle(from.title);
    setLocation(from.location ?? '');
    setDescription(from.description ?? '');
    setRecurrence(rrule);
    setAttendees(from.attendees);
  }, []);

  const acceptTitleSuggestion = useCallback(
    (key: string) => {
      // By calendar AND id: the same id can sit in two calendars.
      const source = findOffer(titleMatches, key, (e) => e.calendar_id);
      return source ? applyEventPrefill(source) : null;
    },
    [titleMatches, applyEventPrefill],
  );

  // A prefill handed in by the quick-add. Once, after the form has its initial
  // state: the day and the calendar picked over there are already in it, and
  // the prefill deliberately leaves those alone.
  const prefillApplied = useRef(false);
  useEffect(() => {
    if (editing || !prefillFrom || prefillApplied.current || loading) return;
    prefillApplied.current = true;
    const note = applyEventPrefill(prefillFrom, {
      keepCalendar: targetPinned === true,
    });
    // Queued behind what VoiceOver reads as the screen opens, and behind the
    // quick-add's "filled in", which the phone queues too.
    if (note) {
      AccessibilityInfo.announceForAccessibilityWithOptions(note, { queue: true });
    }
  }, [editing, prefillFrom, loading, targetPinned, applyEventPrefill]);
  const [description, setDescription] = useState('');

  const { signatures } = useSignatures();
  const autoSignature = useRef<string | null>(null);
  // The bound colour-label id ('' = none). Only LOCAL events carry it on their
  // own row; on an external calendar the colour is a host-local override (the
  // OverridesRepo path, deferred on mobile), so the picker is gated to local.
  const [colorLabel, setColorLabel] = useState('');
  // Reminders (relative-to-start / absolute / app-start), the same Reminder[]
  // the task editor edits — round-trips through create/update_event unchanged.
  // Each row says where it lives: attached rides ON the event (a real alarm
  // the provider stores and every other client of the calendar sees); the
  // others are reminders Aperio keeps for this appointment alone (migration
  // 0043). See `EditableReminder`.
  const [reminders, setReminders] = useState<EditableReminder[]>([]);
  // What was STORED for this event, and whether it actually reached the rows
  // on screen. An emptied list is a decision worth writing only if the stored
  // rows were there to be emptied; and the SIGNATURE is kept so a save that
  // does not describe the keyed event leaves it as it was.
  const privateSeedRef = useRef<{
    reminders: Reminder[];
    /** Whether a row was stored at all — an emptied list is one too, and a
     *  key the save leaves behind still has to be retired. */
    hadRow: boolean;
    title: string;
    startsAt: string;
    landed: boolean;
  }>({ reminders: [], hadRow: false, title: '', startsAt: '', landed: false });
  // True while the rows on screen came from the CALENDAR's default reminders
  // rather than from the event itself (see the overlay effect below). While it
  // holds, the save sends `[]` — the default stays a default instead of being
  // silently promoted to a per-event VALARM on the server. Mirrors the desktop
  // EventDialog's keepRemindersAsDefault.
  const [keepRemindersAsDefault, setKeepRemindersAsDefault] = useState(false);
  /** The start the user set the repeat rule at, once they changed it in the
   *  field or an answer of the core moved it (`RuleSetAt`), as the frame it
   *  was set in writes it; `null` while it is the rule the editor was filled
   *  with. The screen opens anew for every event, so nothing resets it.
   *  Mirrors the desktop (2g-3d). */
  const [ruleSetAt, setRuleSetAt] = useState<RuleSetAt | null>(null);
  // Free-form attendee strings ("Name <email>" / bare email) + whether to send
  // invitations (only meaningful on an external calendar with attendees).
  const [attendees, setAttendees] = useState<string[]>([]);
  const [notifyAttendees, setNotifyAttendees] = useState(true);
  // Per-event sound OVERRIDE (§14.4 item level) — a host-local `sound.item.{id}`
  // pref, NOT the inline Event.sound (which the reminder resolver ignores). Keyed
  // by the loaded row's id, the id its reminders fire under: the master's (so
  // it's per-series), or a provider override's own when one was opened in place.
  // Edit-only: an event has no id before its provider created it, so it inherits the
  // container/global default until re-edited (matches the desktop, which hides this
  // picker until then).
  const soundItem = original != null && !isToBeCreated(original) ? original.id : null;
  const itemSound = useSoundPref(soundItem ? `sound.item.${soundItem}` : null);

  // Per-calendar default reminders (Settings → Kalender). Two jobs, one read:
  // while EDITING they re-overlay the opened event's calendar default, since
  // an entry applied at notification time is never in the event body and the
  // event would otherwise read as "no reminder" although one demonstrably
  // fires; while CREATING they are OFFERED for the calendar the appointment is
  // heading for, so an attached default can be seen, changed or removed before
  // it is written in.
  const calendarDefaults = useCalendarDefaultReminders(
    editing ? (original?.calendar_id ?? '') : calId,
  );
  // Guards the one-shot overlay: it must not fire twice for the same event and
  // must never clobber rows the user already edited (the pref read can resolve
  // a beat after the editor is usable).
  const overlaidForRef = useRef<string | null>(null);
  /** The rows the create offer above last put there, so a calendar change can
   *  swap them and anything the user changed is left alone. */
  const offeredRemindersRef = useRef<EditableReminder[]>([]);
  const remindersTouchedRef = useRef(false);
  // The form as it stood once the meeting was loaded and the form now, as
  // JSON of one object: the editor's "Send the invitation …" compares them
  // (`sendFromEditor`).
  const loadedForm = useRef<string | null>(null);
  const formNowRef = useRef<string | null>(null);
  // Which account the appointment is heading for, and whether saying "attached"
  // there would mean anything: a LOCAL calendar has no other client to tell,
  // and the DEVICE calendar's alarms are the OS's and are never written by
  // Aperio, so in both cases the choice would be one without a difference.
  const targetAccountId =
    calendars.find((c) => c.id === calId)?.account_id ?? 'local';
  const placementOffered =
    targetAccountId !== 'local' && !deviceAccountIds.has(targetAccountId);
  // A read-only calendar of the phone's own (holidays, birthdays, a
  // subscription the OS keeps): Aperio rings nothing for it, so a reminder of
  // Aperio's own would never arrive, nor a sound chosen for one. Its
  // reminders are set in the phone's Calendar app (Toni, 2026-11-29).
  const viewOnDevice = viewOnly && deviceAccountIds.has(targetAccountId);
  /**
   * The calendar's ATTACHED defaults, offered on a NEW appointment.
   *
   * The Host would attach them anyway (`use_calendar_defaults`), but silently:
   * the editor showed an empty list and the appointment came back carrying
   * alarms nobody could see, let alone remove or move. A default is an offer,
   * and an offer has to be on screen to be declined. Follows the calendar
   * picker while the rows are still untouched and still exactly what this
   * effect put there — anything the user changed is theirs.
   */
  useEffect(() => {
    if (editing || calendarDefaults.loading || remindersTouchedRef.current) return;
    const offered: EditableReminder[] = calendarDefaults.value
      .filter((d) => d.attach === true)
      // Into an all-day appointment as the Host writes it: whole days
      // (`apply_default_reminder_policy`, TODO B7 222). Switching all-day on
      // or off re-offers the untouched rows in the other form.
      .map(({ kind, sound }) => ({
        kind: allDay ? allDayDefaultKind(kind) : kind,
        sound,
        attach: true,
      }));
    // Read before the updater, not inside it: StrictMode calls an updater
    // twice with the same `prev`, and the first call moves the ref on — the
    // second then saw its own offer as "mine" and refused the swap. Captured
    // here, both calls decide alike.
    const mine = offeredRemindersRef.current;
    setReminders((prev) => {
      // Rows the user (or a prefill from an earlier appointment) put there
      // stay: only an EMPTY list, or exactly what this effect last offered,
      // may be replaced by another calendar's offer. Empty has to count on its
      // own — the editor's own load resets the rows, and a guard that accepted
      // only `mine` would then see a list it no longer recognises and give up.
      // Untouched and empty is nothing to lose; a removal sets the touched
      // flag above and returns before ever reaching here.
      const adoptable =
        prev.length === 0 || JSON.stringify(prev) === JSON.stringify(mine);
      if (!adoptable) return prev;
      if (JSON.stringify(prev) === JSON.stringify(offered)) return prev;
      offeredRemindersRef.current = offered;
      return offered;
    });
  }, [editing, calId, calendarDefaults.loading, calendarDefaults.value, allDay]);

  useEffect(() => {
    if (!editing || original == null || calendarDefaults.loading) return;
    if (overlaidForRef.current === original.id) return;
    overlaidForRef.current = original.id;
    if (remindersTouchedRef.current) return;
    if ((original.reminders ?? []).length > 0) return;
    // Only an ATTACHED default belongs in these rows. The Host skips it as
    // soon as the event carries reminders of its own (`effective_reminders`),
    // so the row the user edits here really is the one that fires. An entry
    // that stays in Aperio fires ON TOP of the event's own reminders instead,
    // so showing it as an editable row would lie: changing 15 to 30 would not
    // move it, it would add a second reminder and leave the 15 ringing. That
    // entry belongs to the calendar, and the settings page says so.
    const attached = calendarDefaults.value.filter((d) => d.attach === true);
    if (attached.length === 0) return;
    // These ARE the calendar's ATTACHED defaults: the moment the user touches
    // them they ride on the appointment, so each row has to read as attached.
    // Whatever the private-reminder load already appended stays — that is
    // stored data, not a default this overlay owns.
    // On an all-day appointment as the planner rings a default: whole days
    // at the day-start time (TODO B7 222), so the row says what happens.
    setReminders((prev) => [
      ...attached.map(({ kind, sound }) => ({
        kind: original.all_day ? allDayDefaultKind(kind) : kind,
        sound,
        attach: true,
      })),
      ...prev.filter((r) => r.attach === false),
    ]);
    setKeepRemindersAsDefault(true);
  }, [editing, original, calendarDefaults.loading, calendarDefaults.value]);

  // Switched between all-day and timed while the overlaid defaults are
  // untouched, they follow, so the rows keep saying how the default rings
  // (TODO B7 222); the private rows beside them stay.
  useEffect(() => {
    if (!editing || !keepRemindersAsDefault || remindersTouchedRef.current) return;
    const attached = calendarDefaults.value
      .filter((d) => d.attach === true)
      .map(({ kind, sound }) => ({
        kind: allDay ? allDayDefaultKind(kind) : kind,
        sound,
        attach: true,
      }));
    setReminders((prev) => {
      const next = [...attached, ...prev.filter((r) => r.attach === false)];
      return JSON.stringify(next) === JSON.stringify(prev) ? prev : next;
    });
    // Only the switch moves them; the rest is read as it stands then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [allDay]);

  useEffect(() => {
    void (async () => {
      try {
        // The palette feeds the colour picker (best-effort — a failure just
        // hides the picker's named options, never blocks the editor).
        const [cals, labels, accounts] = await Promise.all([
          listCalendars(),
          listColorLabels().catch(() => [] as ColorLabel[]),
          listAccounts().catch(() => [] as Account[]),
        ]);
        setCalendars(cals);
        setColorLabels(labels);
        setDeviceAccountIds(
          new Set(
            accounts
              .filter((a) => a.adapter_kind === ADAPTER_KIND_DEVICE_CALENDAR)
              .map((a) => a.id),
          ),
        );
        if (editing && eventId != null) {
          // Pass the route's calendarId so an EXTERNAL event resolves via the
          // SWR cache (the local store has no row for it) — otherwise the editor
          // opens empty + a save would duplicate it.
          const ev = await getEventById(eventId, calendarId);
          if (ev != null) {
            setOriginal(ev);
            setTitle(ev.title);
            setCalId(ev.calendar_id);
            // Editing a single occurrence shows ITS date (the master's start is
            // the first occurrence); keep the master's time-of-day + duration.
            // Gate on the freshly-loaded recurrence, not just the route param: if
            // the series lost its recurrence on another device between list-render
            // and edit, a stale occurrence param seeds the master's own times,
            // never moves the master. "This and all following" (or the whole
            // series) of such a series refuses at its zone buttons and its
            // save (H15, `seriesGone`), both scopes as the desktop reads them
            // (`seriesOfOccurrence`, 2g-2c).
            //
            // Someone else's meeting, opened from its reminder, shows the
            // occurrence too (`shownOccurrence`), but only while it IS locked:
            // then the form is read-only and the save writes the provider's
            // row with its reminders and nothing else, so the times shown can
            // move nothing. An editable series seeded this way and saved as
            // the series would be moved to that occurrence.
            // A calendar Aperio cannot write to is read-only the same way.
            const shownCalendar = cals.find((c) => c.id === ev.calendar_id);
            const seedFrom =
              occurrence ??
              (shownOccurrence != null &&
              (invitationLocked(shownCalendar, ev) || shownCalendar?.read_only === true)
                ? shownOccurrence
                : null);
            // The fields hold the stored instants; the form shows them on
            // the clocks the core's view names — for "this and all
            // following" the series' until another is picked (K8;
            // DESIGN-event-time-zone.md, Stufe 3). Mirrors the desktop.
            const seeded = openedFields(ev, seedFrom);
            // The edges open as the core reads the row (E9), measured from
            // here: the times the fields name and the series' rule.
            setTimes({
              fields: seeded,
              allDay: ev.all_day,
              zoneState: openEventZones(openedZoneRow(ev)),
              zoneReference: openedZoneReference(seeded, ev.recurrence?.rrule ?? null),
              exceptions: null,
              zoneBaseline: null,
              zoneUnanswered: null,
            });
            setLocation(ev.location ?? '');
            setDescription(ev.description ?? '');
            setColorLabel(ev.color_label ?? '');
            setReminders((ev.reminders ?? []).map((r) => ({ ...r, attach: true })));
            // The private ones are not part of the event, so they arrive
            // separately and join the same list, each marked as what it is.
            void listEventLocalReminders()
              .then((rows) => {
                const seriesId = seriesIdOf(ev);
                const row = rows.find(
                  (r) => r.calendar_id === ev.calendar_id && r.event_id === seriesId,
                );
                // Never over an edit the user already made — and then these
                // rows are not on screen, so the save must not speak for the
                // stored ones either: their absence would be ignorance, not a
                // decision, and writing an empty list would destroy them.
                if (remindersTouchedRef.current) return;
                privateSeedRef.current = {
                  reminders: row?.reminders ?? [],
                  hadRow: row !== undefined,
                  title: row?.title ?? '',
                  startsAt: row?.starts_at ?? '',
                  landed: true,
                };
                if (!row || row.reminders.length === 0) return;
                const late = row.reminders.map((r) => ({ ...r, attach: false }));
                // Into an untouched form the late rows join what it opened
                // with, by exactly those rows, as the desktop's pristine reset
                // does: an edit rendered together with them still differs
                // (review round 4, finding 4; round 5, finding 2).
                if (loadedForm.current != null && loadedForm.current === formNowRef.current) {
                  const base = JSON.parse(loadedForm.current) as { reminders: unknown[] };
                  loadedForm.current = JSON.stringify({
                    ...base,
                    reminders: [...base.reminders, ...late],
                  });
                }
                setReminders((prev) => [...prev, ...late]);
              })
              .catch(() => {
                // Host unreachable: the event's own reminders still show, and
                // the next open tries again.
              });
            setRecurrence(ev.recurrence?.rrule ?? null);
            setAttendees(ev.attendees ?? []);
          } else if (opensFollowing) {
            // 135a: the series is not there to stand the fields on.
            const message = t('dialogs.event.seriesLoadFailedOpen');
            setSeriesLoadFailed(true);
            setError(message);
            AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
          }
        } else if (imported) {
          // An appointment from a file is the form, all but the calendar; its
          // alarms are the user's own choice, as on the desktop.
          seedFromImport(imported);
          setReminders(imported.reminders.map((r) => ({ ...r, attach: true })));
        } else {
          // New event: a ONE-HOUR slot whose time-of-day adapts to context —
          // anchored on today → the next :00/:30 slot, on another day → 09:00,
          // with no anchor → the next full hour. Identical to the desktop
          // (shared defaultNewEventTimes); the old code seeded end = start,
          // so every new mobile event opened zero minutes long and refused to
          // save until the end was fixed by hand.
          let { start, end } = defaultNewEventTimes(anchor, new Date());
          // …unless the quick-add handed a picked start time over ("More
          // details …"); then honour it and keep the one-hour duration.
          if (initialTime && /^\d{2}:\d{2}$/.test(initialTime)) {
            const [h, m] = initialTime.split(':').map(Number);
            const picked = new Date(start);
            picked.setHours(h, m, 0, 0);
            start = picked;
            end = new Date(picked.getTime() + 60 * 60 * 1000);
          }
          // A new event: its fields typed on the device's clock, shown on
          // the clocks the core's view names (E1).
          setTimes({
            fields: fieldsAt(start.toISOString(), end.toISOString(), DEVICE_CLOCK),
            allDay: false,
            zoneState: openEventZones(null),
            zoneReference: openedZoneReference(null, null),
            exceptions: null,
            zoneBaseline: null,
            zoneUnanswered: null,
          });
          // `initialTitle` carries the title typed into the event quick-add
          // before "More details …".
          if (initialTitle) setTitle(initialTitle);
        }
      } catch (err) {
        // A load: a busy provider says so, never that nothing was changed.
        // "This and all following" says that the series is missing (135a),
        // and refuses to save.
        const message = opensFollowing
          ? t('dialogs.event.seriesLoadFailedOpen')
          : readErrorMessage(err, t);
        if (opensFollowing) setSeriesLoadFailed(true);
        setError(message);
        AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
      } finally {
        setLoading(false);
      }
    })();
  }, [
    editing,
    eventId,
    calendarId,
    occurrence,
    shownOccurrence,
    anchor,
    initialTitle,
    initialTime,
    imported,
    seedFromImport,
    t,
    deviceZone,
    initialScope,
    isOccurrence,
    opensFollowing,
  ]);

  /**
   * Offer to carry a saved edit to the group's other copies.
   *
   * Returns whether it navigated: silent (and `false`) when the event is in no
   * group, when nothing that travels changed, or when every other copy is
   * read-only — a screen that can only say "there is nothing to do" is worse
   * than no screen. When it does navigate it REPLACES the editor's own
   * goBack, so the user lands on one question instead of watching the editor
   * close and something else appear.
   */
  // The series this editor's saves renamed or moved, so the offer to carry
  // looks the group up where the save left it. Mirrors the desktop.
  const savedIdChanges = useRef<SavedEventIdChange[]>([]);
  useEffect(
    () =>
      onSavedEventIdChange((change) => {
        savedIdChanges.current.push(change);
      }),
    [],
  );

  const offerToCarry = useCallback(
    async (
      saved: CalendarEvent,
      next: CalendarEvent,
      scope: CarryScope = 'series',
      occurrenceIso?: string | null,
      // What the user SAVED, when the row that came back differs from it: an
      // Exchange exception detached as a single takes what the user did not
      // touch from its own copy (decision 106), and that is not a change of
      // theirs to offer the other copies.
      edited: CalendarEvent = next,
      // A save that moved the series onto another zone (stage 13), or its
      // tail (3.9d-2): the zone is named first among the changes (143a), and
      // each copy is asked of the core how it takes it before the offer
      // opens, a tail's copy from its own cut. Mirrors the desktop.
      zoneMove: ZoneMove | null = null,
      // The invitation offer that comes after the carry, as on the desktop:
      // the carry screen opens it when it closes (E11).
      followUp: InvitationFollowUp | null = null,
    ): Promise<boolean> => {
      try {
        // Where the save left the series: a provider may hand it back under a
        // new id (Exchange's ChangeKey), and the hosts move its membership
        // there at once. Asked under the old id, a grouped Exchange event was
        // never offered the carry (Toni's manual round, 2026-11-28).
        const keys = savedSeriesKeys(saved, savedIdChanges.current);
        const held = groupHolding(await eventGroupsForEvents(keys), keys);
        if (!held) return false;
        const { group, anchor } = held;
        const cals = await listCalendars();
        const fieldsOf = (ev: CalendarEvent): CarryableFields => {
          // The event's own zones travel in every scope: "Ganze Serie" (a
          // single's save is one, 3.9a: E12, E7, T10), "Nur diesen Termin"
          // (3.9c: K5, E11, K12) and "Diesen und alle folgenden" (3.9d: E7,
          // T10, K12 in the tail). Mirrors the desktop.
          const zone = carriedZoneOf(ev, cals.find((c) => c.id === ev.calendar_id));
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
        // Mirrors the desktop.
        const savedZone = deviceZone;
        const zonesRead = saved.zones_read_only === true && saved.calendar_id === edited.calendar_id;
        const zones = zonesAroundSave({
          before: stood.zone ?? undefined,
          after: own.zone ?? undefined,
          becameSeries: becameSeries && !zoneMove,
          deviceZone: savedZone,
          defaultZone: zonesRead
            ? null
            : (deviceDefaultZone(
                calendarZoneFacts(cals.find((c) => c.id === edited.calendar_id)),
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
            const cal = cals.find((c) => c.id === id);
            return cal != null && !cal.read_only;
          },
          (_cal, ev) => ev,
        );
        if (!worthCarrying(plan)) return false;
        // The carry screen lives on the CALENDAR stack only. The editor is
        // also reachable from Tasks and Settings (search results, a task's
        // linked event), and replacing with a route this navigator does not
        // have would strand the user in an editor that will not close. Ask
        // first, before any copy is read; when it is not there, the save
        // simply stands on its own.
        const reachable = navigation
          .getState()
          ?.routeNames?.includes('EventGroupCarry');
        if (!reachable) return false;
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
                  cals.find((c) => c.id === target.calendar_id),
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
        // copy as it is now, asked how it takes them, before the question.
        // Mirrors the desktop.
        let copyZones: CopyZonesAsked | null = null;
        if (asksCopyZones(scope, plan, after, zoneMove)) {
          const question = { repeats, becameSeries };
          const verdicts = await copyZonesBeforeOffer({
            plan,
            after,
            question,
            calendarOf: (id) => cals.find((c) => c.id === id),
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
        // Mirrors the desktop.
        let occurrences: OccurrenceCopiesAsked | null = null;
        if (scope === 'occurrence' && occurrenceIso) {
          const slot = occurrenceIso;
          occurrences = await occurrenceCopiesBeforeOffer({
            plan,
            slot,
            slotAllDay: await seriesAllDayOf(saved, getEventById),
            before,
            after,
            calendarOf: (id) => cals.find((c) => c.id === id),
            read: getEventById,
            rowsOf: async (copy) => (await readSeriesRows(copy, getSeriesRows)).rows,
            device: deviceZoneFacts(deviceZone, []),
          });
          // Every copy's occurrence stands on the zones already and nothing
          // else changed: there is nothing to ask (3.9c).
          if (occurrenceOffer(plan, occurrences, after).silent) return false;
        }
        // "Diesen und alle folgenden" (3.9d): what it does to each copy from
        // the cut, asked before the question, so that it names a copy with
        // no occurrence from there, or whose rule cannot move, once, and the
        // ones that do not get the zones with their reason. A zone picked for
        // the tail is asked of each copy from its own cut (K5, K8, K13).
        // Every other copy is cut all the same, so there is always something
        // to ask. Mirrors the desktop.
        let future: FutureCopiesAsked | null = null;
        if (scope === 'future' && occurrenceIso) {
          const cutoffIso = occurrenceIso;
          future = await futureCopiesBeforeOffer({
            plan,
            cutoffIso,
            before,
            after,
            repeats,
            zoneMove,
            calendarOf: (id) => cals.find((c) => c.id === id),
            read: getEventById,
            rowsOf: async (copy) => (await readSeriesRows(copy, getSeriesRows)).rows,
            today: new Date().toISOString(),
            device: deviceZoneFacts(deviceZone, []),
          });
        }
        // The question itself, in a native alert, before the carry screen
        // opens (Toni, 2026-11-30: the question native, the screen only for
        // the report). No: the save stands on its own, and the editor closes
        // as it would without a group. Nothing any copy can take: said, and
        // the same.
        const question = carryQuestion({
          plan,
          offer: carryOfferOf(
            plan,
            scope,
            zoneMove != null,
            zoneVerdicts,
            copyZones,
            after,
            occurrences,
            future,
          ),
          scope,
          // A single's or an occurrence's edge without a zone is on the
          // device's clock (E10), and so is a tail's whose rule was cleared.
          ...carryZonesNamed({ zoneMove, copyZones, occurrences, future, after }),
          calendarName: (id) => cals.find((c) => c.id === id)?.name ?? id,
          t,
        });
        if (question.nothingToCarry) {
          await new Promise<void>((resolve) =>
            Alert.alert(
              t('dialogs.eventGroupCarry.title'),
              question.message,
              [{ text: t('dialogs.eventGroupCarry.dismiss'), onPress: () => resolve() }],
              { cancelable: true, onDismiss: () => resolve() },
            ),
          );
          return false;
        }
        const carryIt = await askNative(
          {
            title: t('dialogs.eventGroupCarry.title'),
            message: question.message,
            confirm: t('dialogs.eventGroupCarry.carry'),
          },
          t('dialogs.eventGroupCarry.keep'),
        );
        if (!carryIt) return false;
        navigation.replace('EventGroupCarry', {
          group,
          anchor,
          before,
          after,
          scope,
          occurrence: occurrenceIso,
          // An occurrence edit and a "this and all following" edit both leave
          // a NEW row behind, outside the group. The copies the carry makes
          // are outside it too, so they are tied to this one afterwards —
          // otherwise the appointment the user just made one row would be four
          // again from that point on.
          // Not for a row whose id carries `::rid::`: that is a provider-side
          // override, every group lookup resolves such a row through
          // `seriesIdOf` to its MASTER, and a member registered under the
          // composite id could never be matched by anything. The copies' new
          // rows are still tied to each other.
          successor:
            scope === 'series' || seriesIdOf(next) !== next.id
              ? null
              : {
                  calendar_id: next.calendar_id,
                  event_id: next.id,
                  title: next.title,
                  starts_at: next.start,
                },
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
        // Bookkeeping beside a save that already succeeded; failing it must
        // not report the save as failed.
        return false;
      }
    },
    [navigation, t, deviceZone],
  );


  const importAsNote =
    imported && importAs ? importIntoSentence(imported, importAs, importCalendarName, t) : null;
  // Said once when it appears: it comes after the editor opened.
  const saidImportNotes = useRef<{ as: string | null }>({ as: null });
  useEffect(() => {
    if (importAsNote && saidImportNotes.current.as !== importAsNote) {
      AccessibilityInfo.announceForAccessibilityWithOptions(importAsNote, { queue: true });
    }
    saidImportNotes.current.as = importAsNote;
  }, [importAsNote]);
  // Someone else's meeting, as the notice rules read it: nobody to offer to
  // tell, as for a received invitation. An appointment on a calendar Aperio
  // cannot write to reads the same: nothing saved there reaches anyone, so
  // neither "Notify attendees" nor the way the invitations go is offered.
  // Mirrors the desktop.
  const noticeOriginal = useMemo(
    () =>
      original
        ? viewOnly
          ? { ...original, organized_elsewhere: true }
          : original
        : importLocked
          ? { organized_elsewhere: true }
          : null,
    [original, importLocked, viewOnly],
  );
  // Who sends the invitations: the provider, or the user as a file
  // (DESIGN-invitation-file.md, E1, E5, E6). Mirrors the desktop. One
  // occurrence goes its series' way, also a changed one search opens at no
  // slot (as the zones read it, `onlyTheOccurrence`).
  const invitation = useInvitationWay({
    calendarId: calId,
    calendar: calendars.find((c) => c.id === calId),
    original: noticeOriginal,
    attendees,
    onlyAnOccurrence: onlyTheOccurrence,
  });
  const { byFile: invitesByFile, remember: rememberInvitationWay } = invitation;
  // The form as it stood once the meeting was loaded: "Send the invitation
  // …" sends the meeting as saved, so a form changed since is saved first —
  // the save then offers the file itself. Mirrors the desktop (review round
  // 1, finding 14).
  // The private reminders arrive after the load; into an untouched form they
  // move the baseline along rather than read as a change nobody made (review
  // round 3, finding 12; round 4, finding 4).
  // What the invitation file carries, apart from the rest the form holds:
  // a change only outside it saves without anything to tell the guests
  // (review round 5, finding 3). The zone counts: the file names it (E14).
  const fileForm = JSON.stringify({
    title,
    fields: times.fields,
    allDay: times.allDay,
    zone: times.zoneState,
    recurrence,
    location,
    description,
    attendees,
    way: invitation.way,
  });
  const formNow = JSON.stringify({ file: fileForm, calId, colorLabel, reminders });
  useEffect(() => {
    formNowRef.current = formNow;
  }, [formNow]);
  useEffect(() => {
    if (!loading && original != null && loadedForm.current == null) {
      loadedForm.current = formNow;
    }
  }, [loading, original, formNow]);
  const sendFromEditor = useCallback(() => {
    if (original == null) return;
    if (loadedForm.current !== formNow) {
      // The save offers the file only when the guests have something to
      // hear; a change outside the file just asks to save first (review
      // round 5, finding 3).
      const loadedFile = (JSON.parse(loadedForm.current ?? '{}') as { file?: string }).file;
      Alert.alert(
        t('dialogs.sendInvitation.title'),
        t(
          loadedFile === fileForm
            ? 'dialogs.sendInvitation.saveFirstOnly'
            : 'dialogs.sendInvitation.saveFirst',
        ),
      );
      return;
    }
    navigation.replace('SendInvitation', { event: original, offer: 'menu' });
  }, [original, formNow, fileForm, navigation, t]);

  // "Send the invitation now?" after a save that has something to tell the
  // guests of a meeting invited by file (E11, stage 5): the send screen takes
  // the editor's place, as the desktop's dialog does. Says whether it opened.
  // Like the carry, only where this stack has the screen.
  const offerInvitation = useCallback(
    (followUp: InvitationFollowUp | null): boolean => {
      if (!followUp) return false;
      const reachable = navigation.getState()?.routeNames?.includes('SendInvitation');
      if (!reachable) return false;
      navigation.replace('SendInvitation', followUp);
      return true;
    },
    [navigation],
  );
  // The form follows the way an import goes in (I6): an invitation kept as the
  // file has it, one set aside without its people, a new appointment with
  // them. After the load, which seeds the form first.
  const importAsKind = importAs?.kind;
  const importAsApplied = useRef<string | null>(null);
  useEffect(() => {
    if (!imported || loading || !importAsKind || importAsKind === 'checking') return;
    if (importAsApplied.current === importAsKind) return;
    importAsApplied.current = importAsKind;
    if (importAsKind === 'invitation') seedFromImport(imported);
    else if (importAsKind === 'set-aside') setAttendees([]);
    else setAttendees(imported.attendees);
  }, [imported, importAsKind, loading, seedFromImport]);

  // The calendar's own signature, put on a NEW appointment by itself. A
  // binding is a default, not a button: a calendar that carries one should not
  // need a press per appointment. An existing event is never touched.
  //
  // On a calendar change the block is SWAPPED rather than stacked, and only
  // while it is still the one this editor put there — text the user wrote, or
  // a block they deleted, is theirs. Mail clients behave the same way when the
  // sending account changes.
  //
  // An appointment from a file gets none (Toni, 2026-10-26): it keeps the
  // description it came with, someone else's invitation and the account's own
  // alike. The Signature button still adds one by hand. The block waits for
  // the load, which seeds a description and would wipe it.
  const fromFile = imported !== null;
  useEffect(() => {
    if (editing || !calendarId || loading) return;
    let cancelled = false;
    void signatureForCalendar(calendarId, signatures).then((sig) => {
      if (cancelled) return;
      const target = fromFile ? null : sig?.body?.trim() || null;
      setDescription((prev) => {
        const current = signatureIn(prev);
        const mine = autoSignature.current;
        if (target === null) {
          if (current === null || current !== mine) return prev;
          autoSignature.current = null;
          return applySignature(prev, '');
        }
        if (current === target) return prev;
        if (current !== null && current !== mine) return prev;
        autoSignature.current = target;
        return applySignature(prev, target);
      });
    });
    return () => {
      cancelled = true;
    };
  }, [editing, calendarId, signatures, loading, fromFile]);
  // Where the rule is moved from and to, read as the save will write it:
  // "this and all following" from the occurrence's place to the form's start;
  // the whole series — which moves the same way from its own start (decision
  // 198) — from that start to the one the edit gives it, an occurrence opened
  // as the whole series moving it by the days it moved, read against the
  // series and the occurrence as the answers leave them (`seriesFromSlot`,
  // 2g-3c), so an answer is never counted twice. A start the clock skips is
  // read on the day the field shows (`ruleFrameInstant`), so the field moves
  // the rule there meanwhile. The start the user set the rule at is read in
  // the same frame (`setAt`, `RuleSetAt`), and so is the start a rule is
  // noted at while the fields name none (`noted`): the scope decides the
  // frame, the form's start only where it moves the rule to. Mirrors the
  // desktop (2g-3d).
  const ruleFrames = useMemo(() => {
    if (!editing || !original?.recurrence?.rrule) return null;
    const scope = ((): RuleScopeFrame | null => {
      if (isOccurrence && occurrence != null && editScope === 'this_and_future') {
        return ownRuleScope(occurrence, occurrence);
      }
      if (isOccurrence && editScope !== 'series') return null;
      if (isOccurrence && occurrence != null) {
        return seriesRuleScope(
          seriesFromSlot({
            series: seriesAsAnswered(original, zoneAnswer, times.zoneState.ruleClock),
            original,
            slot: occurrence,
            baseline: times.zoneBaseline,
            allDay,
            startClock: fields.startClock,
          }),
        );
      }
      return ownRuleScope(original.start, original.start);
    })();
    return ruleFramesOf({ scope, fields, allDay, ruleSetAt });
  }, [
    editing,
    original,
    occurrence,
    isOccurrence,
    editScope,
    fields,
    allDay,
    zoneAnswer,
    times.zoneState.ruleClock,
    times.zoneBaseline,
    ruleSetAt,
  ]);
  const ruleFrame = ruleFrames?.frame ?? null;
  // For an answer of the core, carried out where nothing else is read
  // (`applyZoneApplied`): the frame the form stands in, and its kind.
  const ruleNowRef = useRef({ frame: ruleFrame, allDay });
  ruleNowRef.current = { frame: ruleFrame, allDay };
  /** The start the user set the rule at, read in the frame the scope saves
   *  in (`RuleSetAt`); where no frame reads it, as it was set. */
  const ruleSetAtHere = ruleSetAtIn(ruleFrame, ruleSetAt);
  // The rule "this and all following" — or the whole series — writes, shown in
  // the repeat field as it will be saved (decisions 197, 199): moved with a new
  // date (decisions 189, 192-194) in `ruleFrame`, or from the start the user
  // set the rule at, read in that frame. One that cannot move stays as it is,
  // with the reason (decision 193); saving then says it. Mirrors the desktop.
  // Whether the series' own calendar stores its end as a date: an end the
  // 105a guard alone reads as a cut is settled on that before it moves or is
  // carried (`carriedEnd`, DESIGN-series-time-zone.md, 140a). Mirrors the
  // desktop.
  const seriesEndsByDate = endsByDateOf(calendars.find((c) => c.id === original?.calendar_id));
  const shownRule = useMemo((): {
    rrule: string | null;
    refused: ShiftRefusal | null;
  } => {
    const unmoved = { rrule: recurrence, refused: null };
    if (!recurrence || !original?.recurrence || !ruleFrame) return unmoved;
    try {
      const answer = movedTailRule({
        rrule: recurrence,
        series: { tzid: seriesZone, all_day: original.all_day, endsByDate: seriesEndsByDate },
        from: ruleFrame.setAt ?? ruleFrame.from,
        opened: ruleFrame.setAt ?? ruleFrame.opened,
        tail: { start: ruleFrame.written, all_day: allDay },
        calendar: targetCalendar,
      });
      return answer.outcome === 'shifted'
        ? { rrule: answer.rrule, refused: null }
        : { rrule: recurrence, refused: answer.reason };
    } catch {
      // A door into the core that is missing fails the save loudly, in
      // `tailSeriesFor`; the field keeps showing the rule meanwhile.
      return unmoved;
    }
  }, [recurrence, allDay, original, ruleFrame, seriesZone, targetCalendar, seriesEndsByDate]);
  // A stored series' rule: its end field reads and writes its day as the form
  // will save it (DESIGN-series-time-zone.md, stage 12, part 3), on the zone
  // it is saved with — the stored or chosen one, which the views, the
  // providers and every carry read its end on, also where the other fields
  // stand on another clock (a switch leaves the start on one until the save
  // settles it, H8) or on UTC. The field's label names that zone
  // (`seriesEndClockName`). Any other rule — a file's included
  // (`importedRule`) — keeps the typed day until it is saved (`settledEnd`,
  // 141a), on the zone the save writes. Never the digits of a UTC day for a
  // timed series on a zone (D6): without a frame, the start the rule was
  // noted at, read in the scope's frame (`ruleFrames.noted`), or the stored
  // start. "Nur dieser Termin" shows no field (H14). Mirrors the desktop.
  const storedRule = !!original?.recurrence?.rrule;
  const notedStart = ruleSetAt !== null && ruleFrames !== null ? ruleFrames.noted : null;
  const endFactsStart = storedRule
    ? (ruleFrame?.written ?? notedStart ?? original?.start ?? null)
    : null;
  // The day the repeat field derives the parts a rule leaves to its start
  // from (a monthly or yearly day it does not name, the end it offers), read
  // as a frame reads days (`movedTailRule`): on the series' clock, or on this
  // device's days where the form's kind is not the series'. Where no frame
  // reads the stored rule, the start it is noted at, read in the scope's
  // frame as `endFactsStart` reads it, so those parts stay unmoved with the
  // rest of it, and a change writes them at the start the save moves the
  // rule from (`editorRuleStartDay`). Mirrors the desktop (2g-3d).
  const ruleStartDay = editorRuleStartDay({
    editing,
    original,
    frames: ruleFrames,
    fields,
    allDay,
    zone: seriesZone,
  });
  // The zone the repeat's end day is read on, the series' own; not the
  // zone of the event's end edge ("Zeitzone Ende"), which may differ (E7):
  // the rule's, and for an all-day form the zone its save writes. "Nur
  // dieser Termin" shows no field, only its line (H14). Mirrors the desktop.
  const repeatEndZone = allDay ? view.start.zone : view.ruleZone;
  const repeatEndAllDay = allDay;
  const repeatEndFactsTzid = storedRule ? repeatEndZone : null;
  const endFacts = useMemo(
    (): FieldEndFacts | null =>
      endFactsStart === null
        ? null
        : { start: endFactsStart, allDay: repeatEndAllDay, tzid: repeatEndFactsTzid, deviceZone },
    [endFactsStart, repeatEndAllDay, repeatEndFactsTzid, deviceZone],
  );
  // The repeat rule in words (84a), because there are no controls to read.
  // Moved with a new date, it is the rule the save writes, from the new start
  // (197).
  const repeatSentence = (() => {
    if (!original) return '';
    const moved = !asReceived && shownRule.rrule !== recurrence;
    // A zone answer rewrote the rule the form holds: that is the one saved,
    // as the desktop says it.
    const answered = !asReceived && zoneAnswer !== null;
    const rule = (
      moved ? shownRule.rrule : answered ? recurrence : original.recurrence?.rrule
    )?.trim();
    // A row its provider changed carries no rule of its own, and its series
    // is not read for it: no line, never „Keine“ (H18).
    if (!rule) return asReceived && !isProviderOverride(original) ? t('dialogs.event.recurrence.none') : '';
    // In the editable editor only where the controls would show another rule
    // than the one stored (87b): otherwise they say it themselves.
    if (!asReceived && !pickerMisreadsRule(rule)) return '';
    const series =
      moved || answered
        ? {
            ...original,
            start: ruleFrame?.written ?? original.start,
            recurrence: original.recurrence && { ...original.recurrence, rrule: rule },
          }
        : original;
    return recurrenceSummaryText(
      describeRecurrence({
        rrule: rule,
        start: seriesDayKey(series.start, seriesZone, original.all_day),
        last_day: lastOccurrenceDayKey(series),
      }),
      { t, language: i18n.language },
    );
  })();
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
  // a row its provider changed (H18). Mirrors the desktop.
  const occurrenceRepeat = useMemo(
    () => (fieldsLocked ? null : editorRepeatLine(zoneSetting, { t, language: i18n.language })),
    [fieldsLocked, zoneSetting, t, i18n.language],
  );

  /** What the weekday question needs of the series as the form holds it. */
  const ruleFacts = useMemo(
    (): RuleFacts => ({
      rrule: recurrence ?? '',
      exceptions:
        times.exceptions ?? (original?.recurrence ?? imported?.recurrence)?.exceptions ?? [],
      endsByDate: seriesEndsByDate,
      // The whole series opened from an occurrence: its rule is read
      // against the series' own start as the answers leave it. Mirrors the
      // desktop.
      fromOccurrence: zoneSetup.fromOccurrence,
    }),
    [recurrence, times.exceptions, original, imported, seriesEndsByDate, zoneSetup.fromOccurrence],
  );
  /** What the first answer given while the scope is chosen in the form
   *  keeps of the form as it stands (H11): read by `applyZoneApplied`, which
   *  a native alert's answer runs after the render it was asked in. */
  const unansweredNowRef = useRef({ scopeInForm, fields, recurrence, zoneAnswer, ruleSetAt });
  unansweredNowRef.current = { scopeInForm, fields, recurrence, zoneAnswer, ruleSetAt };
  /** An answer of the core, carried out: the zone state, the fields and,
   *  where it moved the series onto another clock, the rule and the
   *  exceptions it wrote. The start the answer gives is where the rule now
   *  stands (question 12 of stage 12), so a date moved afterwards moves the
   *  rule from there, and only once; what the changes are measured against
   *  moves along with it (26a). Where the scope is chosen in the form, the
   *  first answer keeps the form as it stood before it, for a switch to
   *  another scope that takes the answers back (H11): the fields as shown,
   *  since no answer comes while the form can change. Mirrors the desktop. */
  const applyZoneApplied = useCallback((applied: ZoneApplied) => {
    const { series, answer } = applied;
    const now = unansweredNowRef.current;
    const before = now.scopeInForm && answer !== null ? now : null;
    setTimes((prev) => ({
      ...prev,
      zoneState: applied.state,
      fields: applied.fields,
      ...(series === null ? {} : { exceptions: series.exceptions }),
      zoneReference: answeredReference(prev.zoneReference, applied),
      zoneBaseline: applied.baselineStart ?? prev.zoneBaseline,
      zoneUnanswered:
        prev.zoneUnanswered ??
        (before === null
          ? null
          : {
              fields: before.fields,
              rrule: before.recurrence,
              exceptions: prev.exceptions,
              zoneAnswer: before.zoneAnswer,
              zoneReference: prev.zoneReference,
              zoneBaseline: prev.zoneBaseline,
              ruleSetAt: before.ruleSetAt,
            }),
    }));
    if (series !== null) setRecurrence(series.rrule);
    if (answer !== null) {
      setZoneAnswer((prev) => nextZoneAnswer(prev, answer));
      // Noted as the frame the form stands in writes it (`RuleSetAt`), with
      // the form's start the answer left. Mirrors the desktop.
      const now = ruleNowRef.current;
      setRuleSetAt(
        answeredRuleSetAt(answer.start, applied.fields, now.allDay, now.frame?.seriesFrame ?? false),
      );
    }
  }, []);
  /** The save again, from the form an answer left, once it has rendered,
   *  with the consents of the save that asked. */
  const saveAgain = useCallback(() => {
    const consent = lastConsentRef.current;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => void saveRef.current(consent)),
    );
  }, []);
  /** "Zeitzone nicht ändern" at a save, and "Ja" to "Ohne neue Zeitzone
   *  speichern?" (H9, H10): the start back on the series' zone, the fields
   *  with it, then the save goes on. The core keeps nothing only where it
   *  cannot read the times: the save then says so, never nothing. */
  const keepRuleZoneAndSave = useCallback(() => {
    const now = zoneNowRef.current;
    const kept = keepRuleZoneStep(now.formWith(), now.fields);
    if (kept !== null) applyZoneApplied(kept);
    saveAgain();
  }, [applyZoneApplied, saveAgain]);

  const save = useCallback(async (consent: SaveConsent = {}) => {
    const acceptsLoss = consent.acceptsLoss === true;
    lastConsentRef.current = consent;
    // Whether the user already said yes to "Trotzdem speichern?" for this save.
    let answered = consent.savesAnyway === true;
    // The zone the stored series was moved onto here by an answer of the
    // core, if any, and where the last answer put the start the fields hold
    // (read before the whole-series branch names its own times).
    const ruleClock = times.zoneState.ruleClock;
    const zoneBaseline = times.zoneBaseline;
    // What the calendar cannot store, asked once in a native alert before
    // anything is written (Toni, 2026-11-30: "Erinnerung kommt nicht an",
    // "Serie auf UTC"): `true` where the save stops for the question. A yes
    // saves again with the consent; a no where the zone was the reason lands
    // on the zone button. Mirrors the desktop.
    const askSaveAnyway = async (
      utcClock: string | null,
      zoneWaits = false,
      moveQuestion: Question | null = null,
      changed: readonly CalendarEvent[] = [],
    ): Promise<boolean> => {
      if (answered) return false;
      // An appointment from a file: someone else's invitation set aside, one
      // the calendar holds already, or a calendar that cannot tell — asked in
      // the same question (Toni, 2026-11-30). Mirrors the desktop.
      const importQuestion = imported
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
      const target = calendars.find((c) => c.id === calId);
      const rows = keepRemindersAsDefault ? [] : attachedRows(reminders);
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
            placement: placementOffered && !viewOnly,
            zoneWaits,
          },
          t,
        ),
      );
      if (question === null) return false;
      // What an earlier press said no longer stands once the form got this
      // far: not left under the form after a No (review round 4). The
      // desktop clears it at the start of every submit.
      setError(null);
      const yes = await askNative(question, t('dialogs.confirm.cancel'));
      if (yes) void saveRef.current({ ...lastConsentRef.current, savesAnyway: true });
      else if (question.zone) afterZoneDialog(startZoneButtonRef, null);
      return true;
    };
    // 135a: without its series, "this and all following" has no clock to
    // stand its fields on, so nothing is written. First, before the title:
    // nothing was loaded, so the title is empty too, and asking for it would
    // send the person the wrong way.
    if (seriesLoadFailed) {
      const message = t('dialogs.event.seriesLoadFailedOpen');
      setError(message);
      AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
      return;
    }
    // The rows marked "only in Aperio" never go to the provider; they are
    // written to Aperio's own store after the save, against whatever id the
    // appointment ends up with. The signature travels with them so the row can
    // find its event again after the provider remints the id.
    // `keepRemindersAsDefault` is about the CALENDAR's defaults, which are
    // attached rows by construction. A private row was never a default — it
    // came out of the store — so the gate must not empty it, or an unrelated
    // save would delete the user's private reminder here and on every device.
    const privateReminders = privateRows(reminders);
    // An emptied list is still written when there WAS a row — that is the
    // record of the decision. A failure never fails the save: the appointment
    // is already stored, and a lost private reminder is worth less than an
    // error the user cannot act on.
    //
    // `oldKeyLivesOn` is for a save that leaves the event the editor opened
    // where it was — an occurrence carved out of its series, the tail of a
    // split, an occurrence written into its series. Its row is that event's and
    // stays; only a save of the SAME event under another key clears the old one
    // (`privateReminderWrites`). Mirrors the desktop EventDialog.
    const savePrivate = async (
      saved: CalendarEvent,
      { oldKeyLivesOn = false }: { oldKeyLivesOn?: boolean } = {},
    ) => {
      const seed = privateSeedRef.current;
      const hadSomethingToLose = seed.reminders.length > 0 && seed.landed;
      if (privateReminders.length === 0 && !hadSomethingToLose) return;
      const seriesId = seriesIdOf(saved);
      // The SIGNATURE has to describe the event the row is keyed by. A save
      // that carved one occurrence out of a series describes that occurrence,
      // not the series the row names — so only a save of the series itself
      // refreshes it; otherwise whatever was stored stands.
      const describesTheKeyedEvent = saved.id === seriesId;
      const oldEvent = original ? seriesIdOf(original) : null;
      const writes = privateReminderWrites({
        to: {
          calendar_id: saved.calendar_id,
          event_id: seriesId,
          reminders: privateReminders,
          title: describesTheKeyedEvent ? saved.title : seed.title || saved.title,
          starts_at: describesTheKeyedEvent ? saved.start : seed.startsAt || saved.start,
        },
        from:
          !oldKeyLivesOn &&
          seed.landed &&
          seed.hadRow &&
          original != null &&
          oldEvent != null
            ? { calendar_id: original.calendar_id, event_id: oldEvent }
            : null,
      });
      for (const write of writes) {
        await setEventLocalReminders(write).catch(() => undefined);
      }
    };
    // A form shown as received writes only what Aperio keeps itself (and, for
    // a locked invitation, its own reminders), none of the fields: so none of
    // them is checked. A title the provider left empty, as on a free/busy
    // share, must not stop a reminder being set. Mirrors the desktop.
    if (asReceived && original != null) {
      // A locked invitation writes its own reminders to the calendar.
      if (locked && (await askSaveAnyway(null))) return;
      setError(null);
      setSaving(true);
      try {
        // 77a: a locked invitation writes its own reminders and nothing else.
        // The row goes back as the provider has it, so no form value — and no
        // re-stamped rule or re-trimmed text — can reach the wire, and the
        // adapter decides against the server's copy whether anything is sent.
        let saved: CalendarEvent | null = null;
        if (locked) {
          // It waits as your answer does, which may be waiting still.
          saved = await updateEvent(
            {
              ...original,
              reminders: keepRemindersAsDefault ? [] : attachedRows(reminders),
              send_invitations: false,
            },
            original.calendar_id,
            { before: original, mayWait: true },
          );
        }
        await savePrivate(original);
        // The colour only when it was changed, and under the row's own id: a
        // single change of a series wears its own (colours are looked up by
        // exact id), and a save that only added a reminder must not clear
        // the series' colour. No colour is null, never an empty id.
        const colorNow = colorLabel || null;
        if (colorNow !== (original.color_label ?? null)) {
          await setEventColor(original.id, original.calendar_id, colorNow);
        }
        const said = t('dialogs.event.updated', { title: original.title });
        AccessibilityInfo.announceForAccessibility(await withWaiting(said, [saved], t));
        navigation.goBack();
      } catch (err) {
        const message = eventWriteErrorMessage(err, t);
        setError(message);
        AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
      } finally {
        setSaving(false);
      }
      return;
    }
    const trimmedTitle = title.trim();
    if (trimmedTitle.length === 0) {
      showSaid(setError, t('dialogs.event.titleRequired'));
      return;
    }
    if (calId.trim().length === 0) {
      showSaid(setError, t('dialogs.event.calendarRequired'));
      return;
    }
    if (imported) {
      // Whether the calendar holds it already decides whether it keeps its
      // UID (I4); whose it is decides what it keeps (I6).
      if (importHeld.status === 'checking') {
        showSaid(setError, t('fileImport.held.editorStillChecking', { calendar: importCalendarName }));
        return;
      }
      if (importAs?.kind === 'checking') {
        showSaid(setError, t('fileImport.invitation.stillChecking'));
        return;
      }
    }
    /** A zone refusal said under the form and aloud on both platforms, as
     *  before; nothing is written. */
    const refuse = (message: string) => {
      setError(message);
      AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
    };
    // H15: "this and all following" (or the whole series) of a series that
    // lost its rule on another device has nothing to split or rewrite from
    // there. It used to save the plain event with the first occurrence's
    // times under the scope's header. Said, and nothing is written, before
    // any question. After the title and the calendar, as the desktop.
    if (seriesGone !== null) {
      refuse(seriesGone);
      return;
    }
    // A repeat in a calendar that takes no series, brought by a change of the
    // calendar or a file: its adapter refuses it, so nothing about the zone or
    // the reminders is asked first. Only the phone's own calendars take none.
    if (
      !onlyTheOccurrence &&
      recurrence?.trim() &&
      takesNoSeries(calendars.find((c) => c.id === calId))
    ) {
      refuse(t('dialogs.event.writeError.seriesNotStorable'));
      return;
    }
    // A typed time a clock skips: said under its field, and saving refuses it
    // with the same words (H5). Mirrors the desktop.
    const gap = zoneSaveRefusalText({ fields, refusal: undefined, readOnly: null, language: i18n.language, t });
    if (gap !== null) {
      refuse(gap);
      return;
    }
    // All-day: start = local midnight of the start day; end = local midnight of
    // the day AFTER the last picked day (END-EXCLUSIVE, the view convention —
    // see allDayWireEnd). Timed: the instants the fields name on their clock,
    // a stored one unchanged while nobody touched its field.
    const { start, end } = formInstants;
    if (start == null || end == null) {
      showSaid(setError, t('dialogs.event.dateInvalid'));
      return;
    }
    // Reject only an end BEFORE the start — a zero-length event is legal (and
    // the desktop accepts it). The strings are UTC ISO from the same builder,
    // but compare as instants so a differing sub-second/offset shape can't
    // flip the verdict.
    if (new Date(end).getTime() < new Date(start).getTime()) {
      showSaid(setError, t('dialogs.event.endBeforeStart'));
      return;
    }
    // The zones (H8 to H10): the core refuses, waits, asks the weekday
    // question about a series' clock change a switch left, or names the
    // zones to write. An answer, or the start put back on the series' zone,
    // applies, and the save starts again from the form it leaves. Nothing is
    // written before. Mirrors the desktop.
    let savedZones: SavedZones;
    const step = zoneSaveStep(
      zoneFormWith(),
      zoneChangesOf({
        fields,
        reference: times.zoneReference,
        allDay,
        openedAllDay: zoneOpened?.all_day === true,
        rrule: recurrence,
      }),
      fields,
      ruleFacts,
    );
    switch (step.kind) {
      case 'none':
        showSaid(setError, t('dialogs.event.dateInvalid'));
        return;
      case 'refused': {
        const message = zoneSaveRefusalText({
          fields,
          refusal: step.refusal,
          readOnly: step.readOnly,
          undo: step.undo,
          language: i18n.language,
          t,
        });
        if (message !== null) refuse(message);
        return;
      }
      case 'keepRefused':
        refuse(keepRuleZoneRefusedText(step, t));
        return;
      case 'wait': {
        // A wait for valid times is the refusal of the times.
        if (step.wait === 'times') {
          showSaid(setError, t('dialogs.event.dateInvalid'));
          return;
        }
        // "Ohne neue Zeitzone speichern?" (H10) in a native alert: "Ja"
        // keeps the series' zone and saves; "Nein" goes back to the form,
        // on "Zeitzone Beginn".
        const question = keepRuleZoneQuestion(step.ruleZone, t, step.refusal);
        setError(null);
        if (await askNative(question, question.cancel)) keepRuleZoneAndSave();
        else afterZoneDialog(startZoneButtonRef, null);
        return;
      }
      case 'ask': {
        // The weekday question at the save (H9), "Abbrechen" its Cancel,
        // which saves nothing: a native alert on iOS, the app's dialog on
        // Android, whose own alert shows only three of its four buttons.
        const asked = step.question;
        const text = weekdayQuestion({
          change: asked.change,
          start: asked.start,
          rrule: asked.rrule,
          zone: step.newZone,
          language: i18n.language,
          t,
          ofSeries: asked.occurrenceOf !== null,
          atSave: true,
          keepRefused:
            step.keepRefusal === null
              ? null
              : { refusal: step.keepRefusal, ruleZone: step.ruleZone },
        });
        setError(null);
        showSaveWeekdayQuestion(
          { ...text, cancel: text.cancel ?? t('dialogs.cancel') },
          (answer) => {
            if (answer === 'keep') {
              keepRuleZoneAndSave();
              return;
            }
            const applied = appliedAnswer(
              step.state,
              fields,
              answer === 'rule' ? asked.change.asRule : asked.change.asNow,
              asked,
            );
            if (applied === null) return;
            applyZoneApplied(applied);
            saveAgain();
          },
        );
        return;
      }
      case 'apply':
        applyZoneApplied(step.applied);
        saveAgain();
        return;
      case 'write':
        savedZones = step.saved;
        break;
    }
    const cal = calendars.find((c) => c.id === calId);
    // Invitations only go out when the target calendar advertises RFC-6638
    // scheduling (a local calendar, an iCal feed, or a CalDAV/iCloud account
    // whose scheduling probe failed all report supports_scheduling=false) AND
    // there is someone to tell AND the toggle is on. Mirrors the desktop.
    // Only the organizer notifies anyone (decision 70a), removed invitees may
    // still be told (74a), and a provider that always notifies does so
    // (76a): `attendeeNotice`, the rule the desktop shares. The host applies
    // it again before it writes.
    const sendInvitations = sendsInvitationsFor(
      attendeeNotice({ calendar: cal, attendees, original: noticeOriginal, byFile: invitesByFile }),
      notifyAttendees,
    );
    // Into another calendar the appointment is written anew, and does not
    // carry everything the old one has: read first, and asked with the rest
    // (Toni, 2026-12-22). The series is read from its provider, whose original
    // is deleted afterwards. Mirrors the desktop.
    const readCalendar = calendars.find((c) => c.id === original?.calendar_id);
    const move: SavedMoveForm | null =
      editing && original != null && calId !== original.calendar_id
        ? {
            scope: isOccurrence ? editScope : null,
            occurrenceIso: isOccurrence ? occurrence : null,
            rrule: recurrence,
            ruleSetAt: ruleSetAtHere,
            zoneAnswered: zoneAnswer !== null,
            // Read against the series: the fields can hold one occurrence.
            timesStand: timesStand(original, {
              ...(isOccurrence && occurrence != null
                ? occurrenceEditTimes({
                    series: original,
                    original,
                    slot: occurrence,
                    baseline: zoneBaseline,
                    edited: { start, end },
                    allDay,
                    startClock: fields.startClock,
                  })
                : { start, end }),
              all_day: allDay,
              tzid: savedZones.tzid,
              end_tzid: savedZones.end_tzid,
            }),
            byFile: invitesByFile,
            sendInvitations,
            source: readCalendar,
            target: cal,
          }
        : null;
    // The yes answers the save it was asked about: the fields stay editable for
    // a moment while the series is read.
    let moved = consent.moved ?? null;
    if (moved && (!move || moved.key !== savedMoveKey(move))) {
      moved = null;
      answered = false;
    }
    if (moved === null && original != null && move) {
      setError(null);
      setSaving(true);
      try {
        moved = await waitForRead(
          { title: t('dialogs.stepWrite.title'), body: t('dialogs.stepWrite.reading') },
          () => prepareSavedMove(original, move, { getEventById, getWholeSeries }),
        );
      } catch (err) {
        // Nothing was written: the form stays.
        const message =
          err instanceof SeriesNotLoadedError
            ? t('dialogs.event.seriesLoadFailed', { title: original.title })
            : eventWriteErrorMessage(err, t);
        if (shown.current) setError(message);
        AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
        return;
      } finally {
        setSaving(false);
      }
      // The editor is gone: nothing asks there any more.
      if (!shown.current) return;
      lastConsentRef.current = { ...consent, moved };
    }
    const moveQuestion =
      moved &&
      newCalendarQuestion(moved.loss, { calendar: cal?.name ?? '', source: readCalendar }, t);
    // Before anything is written: the remembered invitation way below is
    // a write too.
    // The start's picker may wait for the save (138a): then "Abbrechen"
    // does not land on it, and the question says what helps (R3).
    const waits = view.start.wait !== null;
    if (await askSaveAnyway(view.calendarRefuses, waits, moveQuestion, moved?.changed)) return;
    // Colour: the event carries the chosen label on the event itself — for a
    // LOCAL event it rides its row; for a colour-CAPABLE external calendar the
    // provider stores it as native COLOR; a non-capable provider ignores it,
    // and the colour lives as a host-local override (set after the save below).
    const colorCapable = cal?.account_id === 'local' || cal?.supports_event_color === true;
    const colorToSend = colorLabel || null;
    // The way taken here is the one the calendar's next meeting opens with
    // (E6).
    void rememberInvitationWay();
    // Reminders for the wire: while `keepRemindersAsDefault` holds, the rows on
    // screen came from the CALENDAR default and were never touched — sending
    // them would promote the default into a per-event VALARM that then lives on
    // independently of it. Send `[]` instead (same rule as the desktop).
    const remindersForWire = keepRemindersAsDefault ? [] : attachedRows(reminders);
    // Keep the series' EXDATE exceptions when editing, and write the zones
    // the core names (`SavedZones`): the stored ones as they are written
    // while untouched (3a), the device's for something new (E1), a single's
    // after its repeat is switched on or off (E6, H2). An imported
    // appointment keeps the file's gaps and zones, as an event edited here
    // keeps its own (136a, F4). `original` is the row this save writes over:
    // the event, or the series an occurrence belongs to. A rule that is no
    // stored series' own — a file's included, whose end was read once as a
    // day (`importedRule`) — holds its end as the typed day until here:
    // spelled through that day on the facts saved (141a, D3), the start
    // saved and the zone saved. Mirrors the desktop.
    const seriesToSend = savedSeries(
      storedRule
        ? recurrence
        : settledEnd(recurrence, { start, allDay, tzid: savedZones.tzid }),
      times.exceptions ??
        ((original && withReadExceptions(original, moved))?.recurrence ?? imported?.recurrence)
          ?.exceptions,
      { tzid: savedZones.tzid, end_tzid: savedZones.end_tzid },
    );
    setError(null);
    setSaving(true);
    // Only the series' own write asks (decisions 246, 247): a split's cut
    // refused the same way shows the sentence, because saying yes there would
    // write the new series a second time. Mirrors the desktop.
    let lossAskable = false;
    let sentSave: string | null = null;
    let consentSent = false;
    try {
      // What "only this occurrence" does to the series it belongs to: write
      // the occurrence itself where the provider can hold an exception, carve
      // it out where it cannot (decision 79b, the rule the desktop shares).
      // The slot travels beside the row here: this editor opens the SERIES
      // MASTER, so the row alone says nothing about which occurrence is meant.
      const occurrenceWriteKind =
        editing && original != null
          ? occurrenceWrite({
              row: original,
              occurrence,
              calendar: calendars.find((c) => c.id === original.calendar_id),
              scope: editScope,
              // An occurrence that also changes calendar leaves its series: the
              // series stays where it is. Mirrors the desktop EventDialog.
              destination: calId !== original.calendar_id ? 'another-calendar' : 'in-series',
            })
          : ({ kind: 'series' } as const);
      if (editing && original != null && occurrenceWriteKind.kind === 'in-place') {
        // The occurrence stays IN its series: the exception the provider
        // already holds, or the one this save creates. Its zones, as carved
        // out below: the core's (T9). Mirrors the desktop.
        const occurrenceZones = { tzid: savedZones.tzid, end_tzid: savedZones.end_tzid };
        const overrideRow: CalendarEvent = {
          ...original,
          id: occurrenceWriteKind.id,
          title: trimmedTitle,
          calendar_id: calId,
          start,
          end,
          all_day: allDay,
          location: location.trim() || null,
          description: description.trim() || null,
          // An override is one instance and owns no rule. Its zones are the
          // core's (`SavedZones`): the row's as read while untouched, the
          // series' on an expanded slot (`original` is the series then) and
          // its own on an exception (T9), else the ones picked.
          recurrence: null,
          ...occurrenceZones,
          ...colourSent(original, colorToSend),
          reminders: remindersForWire,
          attendees,
          send_invitations: sendInvitations,
          invites_by_file: invitesByFile,
        };
        // What comes back is normally the override itself. Exchange may instead
        // detach it as a single of its own, when it will not move an exception
        // past a neighbouring occurrence, so the colour and the carry follow
        // the row that came back. The private reminders stay on the series,
        // where an override's belong: keyed by the single, the save would
        // empty the series' own row. It can wait for its provider as a whole event
        // does. Mirrors the desktop EventDialog.
        const updated = await updateEvent(overrideRow, original.calendar_id, {
          before: openedWithLink(original, linkedRef.current),
          mayWait: await isUngrouped(original, eventGroupsForEvents),
        });
        // The occurrence stays in its series: the series keeps its key.
        await savePrivate(overrideRow, { oldKeyLivesOn: true });
        if (!colorCapable) {
          await setEventColor(updated.id, calId, colorToSend);
          if (updated.id !== overrideRow.id) {
            // The override's id names nothing any more.
            await setEventColor(overrideRow.id, calId, null).catch(() => undefined);
          }
        }
        const said = t('dialogs.event.occurrenceUpdated', { title: trimmedTitle });
        AccessibilityInfo.announceForAccessibility(await withWaiting(said, [updated], t));
        // The other copies have a series each, so carrying this means carving
        // the same occurrence out of them — not updating a row. The "before"
        // is the OCCURRENCE, and the slot the one `occurrenceWrite` resolved:
        // this editor opens the series master for an occurrence the provider
        // does not hold yet, and with the master's start as "before" every
        // occurrence edit looked like a move of the whole series — accepting
        // the carry moved every copy's series (review of #90). As the
        // carve-out branch below.
        // One occurrence of a series invited by file, changed: the guests
        // hear of it by an update of the series, whose file carries the
        // changed occurrence (stage 7), after the carry question or alone. A
        // guest taken off it gets its cancellation first, and a series
        // without it in the update. Nothing where the change left the series
        // (an occurrence Exchange detached is a meeting of its own). The
        // zones the save wrote count against the row's (E14). Mirrors the
        // desktop.
        const { before: occurrenceRow, followUp } = occurrenceInPlaceFollowUp({
          original,
          slot: occurrenceWriteKind.occurrence,
          landed: updated,
          written: occurrenceZones,
        });
        if (
          await offerToCarry(
            occurrenceRow,
            updated,
            'occurrence',
            occurrenceWriteKind.occurrence,
            overrideRow,
            null,
            followUp,
          )
        ) {
          return;
        }
        if (offerInvitation(followUp)) return;
        navigation.goBack();
        return;
      }
      if (editing && original != null && occurrenceWriteKind.kind === 'carve-out') {
        // The provider cannot keep a changed occurrence inside its series, so
        // the occurrence leaves it: the series skips the slot (EXDATE) and a
        // STANDALONE event carries the edits. Mirrors the desktop EventDialog.
        // The copy comes FIRST, as in the move: a create that fails — another
        // calendar's account offline, say — then leaves the series whole,
        // where skipping first would have lost the occurrence.
        await settleEvent(occurrenceWriteKind.seriesId, original.calendar_id);
        const created = await createEvent({
          calendar_id: calId,
          title: trimmedTitle,
          description: description.trim() || null,
          location: location.trim() || null,
          start,
          end,
          all_day: allDay,
          recurrence: null,
          // The standalone event keeps the zones the occurrence stood on, or
          // the ones picked: the core's (E6, T9).
          tzid: savedZones.tzid,
          end_tzid: savedZones.end_tzid,
          ...colourSent(original, colorToSend),
          reminders: remindersForWire,
          sound: null,
          attendees,
          send_invitations: sendInvitations,
          invites_by_file: invitesByFile,
          // The occurrence's organizer, so it never becomes an invitee of the
          // standalone copy (decision 72a).
          ...organizerOf(original),
        });
        // The standalone event stands: a busy provider that kept the
        // occurrence in its series is said, and the editor only closes; any
        // other failure never reads as "nothing was changed" (277). Mirrors
        // the desktop.
        const removed = await removeOriginalAfterCopy('skip', () =>
          addEventExdate(
            occurrenceWriteKind.seriesId,
            occurrenceWriteKind.occurrence,
            original.calendar_id,
          ),
        );
        // The series lives on without this slot, or with it while the
        // provider is busy: it keeps its key, and the event that stands gets
        // what Aperio keeps for it either way.
        await savePrivate(created, { oldKeyLivesOn: true });
        if (!colorCapable) {
          await setEventColor(created.id, calId, colorToSend);
        }
        if (!removed) {
          throw new CloseOnlyNotice(
            carvedOccurrenceKeptSentence(
              created.title,
              original.calendar_id,
              created.calendar_id,
              (id) => calendars.find((c) => c.id === id)?.name,
              t,
            ),
          );
        }
        AccessibilityInfo.announceForAccessibility(
          t('dialogs.event.occurrenceUpdated', { title: trimmedTitle }),
        );
        // The other copies have a series each, so carrying this means carving
        // the same occurrence out of them — not updating a row. An override
        // the provider already keeps (moved here to another calendar) is its
        // own "before"; the slot's time would offer a move the user never made.
        // A series invited by file: its guests hear of the gap by an update
        // of the series, then of the occurrence by an invitation to the
        // appointment that now stands for it (review round 6). Mirrors the
        // desktop.
        // A series its provider invites to still leaves the new appointment
        // to invite, where it went to a calendar that sends by file (review
        // round 7).
        // The series as it stands now, with its gap: `original` was read
        // before it, and a local calendar's file is made from the row offered
        // (review round 7).
        const seriesNow =
          original.invites_by_file === true && original.attendees.length > 0
            ? ((await getEventById(seriesIdOf(original), original.calendar_id).catch(
                () => null,
              )) ?? original)
            : null;
        const carvedFollowUp: InvitationFollowUp | null = seriesNow
          ? { event: seriesNow, offer: 'update', then: sendsAfterSave(created, null) }
          : sendsAfterSave(created, null);
        if (
          await offerToCarry(
            isProviderOverride(original)
              ? original
              : occurrenceBefore(original, occurrenceWriteKind.occurrence),
            created,
            'occurrence',
            occurrenceWriteKind.occurrence,
            // The zones it was written with, as the in-place branch hands
            // them over (3.9c). Mirrors the desktop.
            { ...created, tzid: savedZones.tzid, end_tzid: savedZones.end_tzid },
            null,
            carvedFollowUp,
          )
        ) {
          return;
        }
        if (offerInvitation(carvedFollowUp)) return;
        navigation.goBack();
        return;
      }
      // "This and all following" where nothing comes before: the whole series
      // from here, written in place by the series branch below (decision 118).
      let wholeFromCut: CalendarEvent | null = null;
      // Its plan and its cut, for what it repeats by from there, and the
      // series from the cut moved onto the clock picked for it with its plan
      // (K8; `undefined` where the rule's clock did not change).
      let wholeCut: {
        plan: WholeSeriesPlan;
        occIso: string;
        answered: { series: CalendarEvent; plan: WholeSeriesPlan } | undefined;
      } | null = null;
      // A split's new series, and the whole series rewritten from its first
      // occurrence, write the zones the core names (`SavedZones`): a zone
      // picked here (K8), else the series' while it keeps its kind, where its
      // calendar keeps zones (none where it keeps none), none all-day, and
      // where it gets a time of day the default the core gives there (E1),
      // also without a repeat. Its rule, its bound and its exceptions are
      // computed on the series' zone, on the clock an answer moved the tail
      // onto (`answeredTail`), and on that default where it gets a time of
      // day. Mirrors the desktop (2g-2c).
      const tailZones = { tzid: savedZones.tzid, end_tzid: savedZones.end_tzid };
      // The recurrence "this and all following" writes, with the rule the
      // repeat field shows (decision 197), moved to the start actually written:
      // the series' own read against `opened` (in `tailSeriesFor`), the
      // user's from the start they set it at. A rule that cannot move with the
      // date or time is said in words, before anything is written (decision
      // 193). Mirrors the desktop, also where a series rewritten whole from
      // its first occurrence keeps its own clock's time.
      const tailSeriesForEdit = (
        args: Omit<
          Parameters<typeof tailSeriesFor>[0],
          'opened' | 'rule' | 'whole' | 'endsByDate' | 'intoAnotherCalendar'
        >,
        opened: string,
        own: {
          from: string;
          /** The start the user set the rule at, in the frame this save
           *  writes; `ruleSetAtHere` where not given. */
          setAt?: string | null;
          refused: 'thisAndFuture' | 'series';
          whole?: boolean;
          /** The zone the core names for a series that gets a time of day
           *  here (`SavedZones`), where it names one. */
          zone?: string | null;
        },
      ) => {
        try {
          const openedRule = original?.recurrence?.rrule ?? null;
          let rule = recurrence;
          const setAt = own.setAt === undefined ? ruleSetAtHere : own.setAt;
          const set = setAt !== null || rule !== openedRule;
          if (set && rule) {
            // The user's rule names the days the field showed: it moves from
            // the start it was set at — as it would have been written — to the
            // start written now, as the field showed it. Mirrors the desktop.
            const moved = movedTailRule({
              rrule: rule,
              series: {
                tzid: seriesZone,
                all_day: args.master.all_day,
                endsByDate: seriesEndsByDate,
              },
              from: setAt ?? own.from,
              opened: setAt ?? opened,
              tail: args.tail,
              calendar: targetCalendar,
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
            // A series that gets a time of day here starts on the zone the
            // core names, or the one the target calendar can store (22a).
            calendar: targetCalendar,
            zone: own.zone,
            endsByDate: seriesEndsByDate,
            intoAnotherCalendar: original != null && calId !== original.calendar_id,
          });
        } catch (err) {
          if (err instanceof TailShiftRefusedError) {
            throw new Error(
              t(
                own.refused === 'series'
                  ? 'dialogs.event.seriesShiftRefused'
                  : 'dialogs.event.thisAndFutureShiftRefused',
                {
                  title: original?.title ?? title,
                  reason: t(`dialogs.moveScope.refusal.${err.reason}`),
                },
              ),
            );
          }
          throw err;
        }
      };
      if (
        editing &&
        original != null &&
        isOccurrence &&
        occurrence != null &&
        editScope === 'this_and_future' &&
        original.recurrence?.rrule
      ) {
        // "This and all following": split the series at this occurrence. The
        // arithmetic — the COUNT the tail keeps, the EXDATEs that travel with
        // it, the series' zone it splits on — lives in `planSeriesSplit`; the
        // order and the undo in `writeSeriesSplit`. See shared/seriesSplit.ts
        // for why each of those details decides whether the two halves line
        // up. An occurrence of a series without a rule never gets here: it
        // is refused before (H15).
        // The loaded `original` IS the master (getEventById resolves the
        // series), so its start anchors the occurrence count.
        // With the rows the provider keeps for single occurrences: one changed
        // elsewhere is listed among the master's exceptions, and only its own
        // row says it is still there (decision 125). Mirrors the desktop.
        // Going to another calendar whole, the series was read before the
        // question.
        const master = withReadExceptions(original, moved);
        const cutRows =
          moved?.whole?.rows ?? (await readSeriesRows(original, getSeriesRows)).rows;
        const plan = planSeriesSplit(master, occurrence, cutRows);
        if (plan == null) {
          throw new Error(t('dialogs.event.thisAndFutureLoadFailed', { title }));
        }
        // A zone picked here (K8): the tail is written as a series of its
        // own that begins at the cut, moved onto the clock the answers chose
        // as a whole series is (95a), with only its own deletions and rows;
        // the head is still cut by the split's own plan. Nothing where the
        // rule's clock did not change. A tail that cannot be planned on its
        // new clock is refused before anything is written, as a split that
        // cannot be planned is. Mirrors the desktop.
        let answered: { series: CalendarEvent; plan: WholeSeriesPlan } | undefined;
        try {
          answered = answeredTail({
            master,
            plan,
            cutoffIso: occurrence,
            rows: cutRows,
            answer: zoneAnswer,
            ruleClock,
            endsByDate: seriesEndsByDate,
          });
        } catch {
          throw new Error(t('dialogs.event.thisAndFutureLoadFailed', { title }));
        }
        if (plan.kind === 'whole') {
          wholeFromCut = seriesFromCut(master, plan, occurrence);
          wholeCut = { plan, occIso: occurrence, answered };
        } else {
          // What the repeat field shows — the series' own pattern from here
          // on, moved with a new date, or what the user set there — the zone;
          // and the deleted occurrences, carried along with the edit by their
          // place or their day (decisions 152, 188, 189, 197; the core's
          // rule, see `tailSeriesFor`). Decided before anything is
          // written, so a failure — a native library older than the door
          // included — changes nothing. On a picked clock the tail is that
          // series of its own, rewritten from its start as a whole series is
          // (198, K8). Mirrors the desktop.
          const tailSeries = {
            ...(answered
              ? tailSeriesForEdit(
                  {
                    master: answered.series,
                    cutoffIso: answered.series.start,
                    plan: answered.plan,
                    tail: { start, all_day: allDay },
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
                    master: original,
                    cutoffIso: occurrence,
                    plan,
                    tail: { start, all_day: allDay },
                  },
                  occurrence,
                  {
                    from: occurrence,
                    refused: 'thisAndFuture',
                    zone: tailZones.tzid,
                  },
                )),
            ...tailZones,
          };
          const masterRecurrence = original.recurrence;
          // The cut as the provider saved it: deleted occurrences it brought
          // back and that could not be deleted again ride on it (253).
          const head: { saved?: CalendarEvent } = {};
          // What the old part stays, and what it is made from: with the link of a
          // meeting made here.
          const opened = openedWithLink(original, linkedRef.current);
          const written = await stepWriteWait(
            createsInSteps(
              calendars.find((c) => c.id === calId),
              tailSeries.recurrence,
            ),
            () => writeSeriesSplit(
              {
                settle: () => settleEvent(original.id, original.calendar_id, opened),
                createTail: () =>
                  createEvent(
                    {
                      calendar_id: calId,
                      title: trimmedTitle,
                      description: description.trim() || null,
                      location: location.trim() || null,
                      start,
                      end,
                      all_day: allDay,
                      ...tailSeries,
                      ...colourSent(original, colorToSend),
                      reminders: remindersForWire,
                      sound: null,
                      attendees,
                      send_invitations: sendInvitations,
                      invites_by_file: invitesByFile,
                      ...organizerOf(original),
                    },
                  ),
                // Notify on the truncate too (symmetric with
                // delete-this-and-following): on notify-flag providers attendees
                // must learn the original series now ends before the cutoff, else
                // they keep the old occurrences AND receive the new tail invite.
                truncate: async (headRule) => {
                  head.saved = await updateEvent(
                    {
                      ...opened,
                      recurrence: { ...masterRecurrence, rrule: headRule },
                      // The head keeps the series' guests and its way: they
                      // hear that it ends early as that way tells them (review
                      // round 2, finding 12). Mirrors the desktop.
                      send_invitations: sendsInvitationsFor(
                        attendeeNotice({
                          calendar: cal,
                          attendees: original.attendees ?? [],
                          original,
                          byFile: original.invites_by_file === true,
                        }),
                        invitesByFile && original.invites_by_file !== true
                          ? true
                          : notifyAttendees,
                      ),
                      // The head keeps the series' guests, and with them the
                      // series' way (review round 1, finding 13). Mirrors the desktop.
                      invites_by_file: original.invites_by_file === true,
                      truncate_tail_overrides: true,
                    },
                    original.calendar_id,
                    { before: opened },
                  );
                },
                // The undo of the create, told as the create was.
                removeTail: (tail) =>
                  deleteEvent(tail.id, tail.calendar_id, sendInvitations),
              },
              plan,
            ),
          ).catch((err: unknown) => {
            const date = cutoffDay(occurrence, i18n.language);
            // The new series was created and could neither be completed nor
            // deleted again (decisions 203, 210): it may stand beside the old
            // one, which runs on uncut. Said on screen, and only closed.
            // Mirrors the desktop.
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
            // The old series was not cut, and the new one could not be deleted
            // again: it may stand twice. That is said first, with what went
            // wrong — and only closed, as above (210).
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
          // The tail is a continuation of the same appointment, so it gets the
          // private list under its new id. The head keeps its own under the
          // series key: it still has every occurrence before the change. Mirrors
          // the desktop EventDialog.
          await savePrivate(created, { oldKeyLivesOn: true });
          if (!colorCapable) {
            await setEventColor(created.id, calId, colorToSend);
          }
          // The other copies have a series each, so carrying this means splitting
          // theirs at the same point — not updating a row. A tail moved onto a
          // clock picked for it carries the clock (K5, K8): each copy is asked
          // of the core how it takes it from its own cut, as a series' copy is
          // (143a), and a single gets your own move (K13). A zone changed
          // without an answer was never asked of the core and still offers no
          // carry (137a): the carry would write start and end without zone and
          // rule. One without a zone only because its calendar keeps none was
          // never picked, and carries as before. Mirrors the desktop.
          const tailAsSaved = { ...tailSeries, start, end, all_day: allDay };
          const zoneMove =
            answered === undefined
              ? null
              : tailZoneMove({
                  master: original,
                  plan,
                  cutoffIso: occurrence,
                  saved: tailAsSaved,
                  answer: zoneAnswer,
                });
          const zoneUnasked =
            answered !== undefined && seriesZoneChanged(original, tailAsSaved) && zoneMove === null;
          const goOn = async () => {
            if (
              !zoneUnasked &&
              await offerToCarry(
                occurrenceBefore(original, occurrence),
                created,
                'future',
                occurrence,
                created,
                zoneMove,
              )
            ) {
              return;
            }
            navigation.goBack();
          };
          // The new series is written even when cutting the old one short may
          // not have reached the provider (145): then the old one may still run
          // through the cutoff. That is said on screen, focused, and the editor
          // goes on only once it is closed (146). Cutting the old series can
          // make Exchange bring its deleted occurrences back too (a zone it
          // writes again, 247); any it could not delete again are said the same
          // way (253), and so is a new series the last look at missed. Mirrors
          // the desktop.
          const cut =
            written.headCut === 'unsure'
              ? t('dialogs.event.thisAndFutureUpdatedMaybeTwice', {
                  title: trimmedTitle,
                  date: cutoffDay(occurrence, i18n.language),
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
            // Left while it saved: no screen to put the notice on, so it is
            // said — once, and nothing navigates from a screen that is gone.
            if (!shown.current) {
              AccessibilityInfo.announceForAccessibility(sentence);
              return;
            }
            setSplitNotice({ sentence, proceed: goOn });
            return;
          }
          AccessibilityInfo.announceForAccessibility(
            t('dialogs.event.thisAndFutureUpdated', { title: trimmedTitle }),
          );
          await goOn();
          return;
        }
      }
      if (editing && original != null) {
        // Send the loaded event back whole with the edits applied — preserves
        // recurrence / reminders / attendees / sound / etag. Pass the ORIGINAL
        // calendar so a calendar-picker change is detected as a cross-calendar
        // move (create-on-target + delete-from-source) rather than an in-place
        // PUT to a non-existent target resource (which an external provider
        // rejects 412). A cross-adapter move returns the new event at the target.
        //
        // `original` is the series itself. The scope prompt opens it without an
        // occurrence; the scope control in the form opens it at one. Its
        // fields then hold that occurrence, so the
        // edit is read as a change to the series: an untouched date leaves
        // the series start where it is.
        // A series rewritten from a cut (decision 118) is read from there: its
        // start is the cut, its rule the one it has from the cut on.
        // The stored series moved onto another zone here, by an answer of
        // the core (`ruleClock`; question 12 of stage 12), is read as the
        // answer left it: its start, rule and exceptions on the new zone, on
        // both edges whatever this save writes (all-day switched on
        // afterwards writes none). A start the answer moved is the start the
        // edit begins from, and a date moved after it counts on the new clock
        // from there, so the answer is not applied a second time below.
        // Where the fields hold one of its occurrences, against that
        // occurrence where the answer put it (`zoneBaseline`), as the repeat
        // field reads it. Mirrors the desktop.
        // "This and all following" from the first occurrence on stands on
        // the clock picked for it as `answeredTail` moved it (K8).
        const base =
          wholeCut?.answered?.series ??
          wholeFromCut ??
          seriesAsAnswered(withReadExceptions(original, moved), zoneAnswer, ruleClock);
        const times =
          isOccurrence && occurrence != null && base.recurrence != null
            ? occurrenceEditTimes({
                series: base,
                original,
                slot: occurrence,
                baseline: zoneBaseline,
                edited: { start, end },
                allDay,
                startClock: fields.startClock,
              })
            : { start, end };
        // The whole series moves as "this and all following" from its own
        // start would (decision 198): when its start moved or it switched
        // between all-day and a time of day, its rule moves with the date, its
        // deleted occurrences keep their place, its bound the length and its
        // zone follows the kind (191, 195). Its start stays where the edit put
        // it, off its own rule too. Untouched, the recurrence stays as it is.
        // Another calendar writes the series there as a NEW one (224, 259),
        // with its real deletions only, so an occurrence changed elsewhere
        // comes back at its usual time instead of travelling as a deletion:
        // moved by the plan, the plan says so (`asNewSeries`); otherwise its
        // real deletions (`newSeriesRecurrence`) go the way the exceptions go,
        // where they are or at a new time of day. Mirrors the desktop.
        const movesCalendar = calId !== original.calendar_id;
        const rewritesFromStart =
          Date.parse(times.start) !== Date.parse(base.start) ||
          allDay !== base.all_day ||
          // A rule the user set at another start moves to this one.
          (ruleSetAtHere !== null && Date.parse(ruleSetAtHere) !== Date.parse(times.start));
        // How far the zone answers moved every occurrence (95a), for a whole
        // series moved onto another zone here with an answer, also one opened
        // from an occurrence, and one rewritten from its first occurrence on
        // (K8). Mirrors the desktop.
        const zoneShift =
          ruleClock !== null &&
          zoneAnswer !== null &&
          original.recurrence?.rrule
            ? zoneAnswer.movedMinutes
            : null;
        const storedRows =
          !wholeCut && base.recurrence?.rrule && (rewritesFromStart || movesCalendar)
            ? (moved?.whole?.rows ?? (await readSeriesRows(base, getSeriesRows)).rows)
            : null;
        // The rows name their slots on the stored clock, the series stands on
        // the answered one ("Zone, dann Datum"): each changed occurrence is
        // read at its occurrence's new slot, so the plan does not take it for
        // a deletion.
        const seriesRows =
          storedRows && zoneShift !== null
            ? rowsWithMovedSlots(
                storedRows,
                zoneSlotMoves(
                  original,
                  storedRows,
                  ruleClock?.tzid ?? null,
                  zoneShift,
                  seriesEndsByDate,
                ),
              )
            : storedRows;
        const wholePlan =
          seriesRows && rewritesFromStart ? planSeriesSplit(base, base.start, seriesRows) : null;
        const keptRecurrence =
          movesCalendar && seriesRows
            ? newSeriesRecurrence(
                { ...base, ...seriesToSend },
                seriesRows,
                endsByDateOf(calendars.find((c) => c.id === base.calendar_id)),
              )
            : seriesToSend.recurrence;
        // The start the user set the rule at, where "this and all following"
        // from the first occurrence rewrites the series (`wholeCut`): read as
        // a change to the series from its cut, as its start is, and as a form
        // of the kind it was noted in (`cutRuleSetAt`). The phone's cut is
        // the series' own first slot, its fields on the series' clock
        // under "this and all following" (2g-3e also where the scope is
        // chosen in the form), so the start comes back as noted. Mirrors the
        // desktop, whose first occurrence a provider may have moved.
        const cutSetAt =
          wholeCut && occurrence != null
            ? cutRuleSetAt(
                seriesFromSlot({
                  series: base,
                  original,
                  slot: occurrence,
                  baseline: zoneBaseline,
                  allDay,
                  startClock: fields.startClock,
                }),
                ruleSetAtHere,
                ruleSetAt,
                Date.parse(end) - Date.parse(start),
              )
            : ruleSetAtHere;
        // "This and all following" from the series' first occurrence on keeps
        // the rule the repeat field shows — its own from the cut on, moved
        // with a new date, unless the field changed — and takes the deleted
        // occurrences along as a split does (decisions 152, 188, 189, 197), and
        // so does a moved whole series (198). An untouched one moves them to a
        // new time of day, or the occurrences they cancel would come back at
        // that time. The zones go with the repeat (T1); from the cut, the
        // zones the core names, as a split's new series.
        const seriesWrite = wholeCut?.answered
          ? {
              // On the clock picked for it, the series from its cut is
              // rewritten from its own start as a whole series is (198,
              // K8): its changed occurrences stay, at their times (95a).
              ...tailSeriesForEdit(
                {
                  master: wholeCut.answered.series,
                  cutoffIso: wholeCut.answered.series.start,
                  plan: movesCalendar
                    ? asNewSeries(wholeCut.answered.plan)
                    : wholeCut.answered.plan,
                  tail: { start: times.start, all_day: allDay },
                },
                wholeCut.answered.series.start,
                {
                  from: wholeCut.answered.series.start,
                  setAt: cutSetAt,
                  refused: 'thisAndFuture',
                  whole: true,
                  zone: tailZones.tzid,
                },
              ),
              ...tailZones,
            }
          : wholeCut
          ? {
              ...tailSeriesForEdit(
                {
                  master: original,
                  cutoffIso: wholeCut.occIso,
                  plan: movesCalendar ? asNewSeries(wholeCut.plan) : wholeCut.plan,
                  tail: { start: times.start, all_day: allDay },
                },
                // Read as a change to the series from its cut, as its start is.
                wholeCut.occIso,
                {
                  from: wholeCut.occIso,
                  // The rule set at the form's start, read as that change
                  // too. Mirrors the desktop.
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
                    master: base,
                    cutoffIso: base.start,
                    plan: movesCalendar ? asNewSeries(wholePlan) : wholePlan,
                    tail: { start: times.start, all_day: allDay },
                  },
                  base.start,
                  {
                    from: base.start,
                    refused: 'series',
                    whole: true,
                    // A series that gets a time of day here stands on the
                    // zone the core names, which after "Ja" on "Ohne neue
                    // Zeitzone speichern?" is the one it took when all-day
                    // was switched off (H10): its rule, its bound and its
                    // exceptions are computed there.
                    zone: seriesToSend.tzid,
                  },
                ),
                // The whole series writes the zones the core names, an end
                // chosen by itself included (E9), also opened from an
                // occurrence (2g-3c). Mirrors the desktop.
                tzid: seriesToSend.tzid,
                end_tzid: seriesToSend.end_tzid,
              }
            : {
                recurrence: exceptionsAtSeriesTime(
                  keptRecurrence,
                  seriesToSend.tzid,
                  base.start,
                  times.start,
                  allDay || base.all_day,
                ),
                tzid: seriesToSend.tzid,
                end_tzid: seriesToSend.end_tzid,
              };
        // What the user saved. The row that comes back is the provider's,
        // and a provider that keeps what the edit left alone (Google leaves
        // a kept start out of the write, decision 205) answers with its own,
        // perhaps another device's newer one: no change of theirs to offer
        // the other copies. The desktop offers the request as well.
        const sent: CalendarEvent = {
          ...base,
          title: trimmedTitle,
          calendar_id: calId,
          all_day: allDay,
          start: times.start,
          end: times.end,
          location: location.trim() || null,
          description: description.trim() || null,
          ...colourSent(base, colorToSend),
          reminders: remindersForWire,
          ...seriesWrite,
          attendees,
          send_invitations: sendInvitations,
          invites_by_file: invitesByFile,
        };
        // The consent the question gave (decisions 243-253) rides this one
        // write and nothing else; what comes back never carries it.
        // Only when this is the save the question was about, unchanged; a save
        // changed in the meantime is counted and asked about again.
        lossAskable = true;
        sentSave = JSON.stringify(sent);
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
          !allDay &&
          !original.all_day &&
          !!sent.recurrence?.rrule
            ? { occurrence_shift_minutes: zoneShift }
            : {};
        // A whole event in its place can wait for its provider, unless
        // something is asked after the save that needs it to have arrived. One
        // that is not created yet can wait in another calendar just as well.
        // Mirrors the desktop.
        const mayWait =
          wholeFromCut === null &&
          (!movesCalendar || isToBeCreated(original)) &&
          (await isUngrouped(original, eventGroupsForEvents));
        const updated = await stepWriteWait(
          calId !== original.calendar_id &&
            movesInSteps(
              // One stored as invited by file moves with its account, even
              // where this save switches it back.
              {
                recurrence: sent.recurrence,
                invites_by_file: sent.invites_by_file || original.invites_by_file,
              },
              calendars.find((c) => c.id === original.calendar_id),
              calendars.find((c) => c.id === calId),
              moved?.changed,
            ),
          () =>
            updateEvent(
              {
                ...(consentSent ? { ...sent, accepts_exception_loss: true } : sent),
                ...shiftSent,
              },
              original.calendar_id,
              {
                changed: moved?.changed,
                before: openedWithLink(original, linkedRef.current),
                mayWait,
              },
            ),
        );
        lossAskable = false;
        await savePrivate(updated);
        if (!colorCapable) {
          await setEventColor(updated.id, calId, colorToSend);
        }
        // The appointment may exist several times over. Ask — after the save,
        // so the user's own change is never at stake — whether the other
        // copies should follow (DESIGN-event-groups.md, Stufe 2). A "this and
        // all following" that rewrote the whole series asks as what the user
        // chose: each copy is cut at the same point, and one with earlier
        // occurrences keeps them.
        // A save that moved the series onto another zone carries the zone to
        // the copies in the one question (stage 13, 143a; it replaces 137a):
        // each copy is asked of the core how it takes it. So does a "this and
        // all following" save, from each copy's own cut (K5, K8, 3.9d-2), as
        // at a split. A zone change the core was never asked about (no
        // answer) still offers no carry: the carry would write start and end
        // without zone and rule, and the copies could slip by an hour or a
        // day. Measured against the series from the cut where the save
        // rewrote it from there. Mirrors the desktop.
        const zoneMove =
          wholeFromCut === null
            ? zoneMoveOf(original, sent, zoneAnswer)
            : wholeCut === null || wholeCut.answered === undefined
              ? null
              : tailZoneMove({
                  master: original,
                  plan: wholeCut.plan,
                  cutoffIso: wholeCut.occIso,
                  saved: sent,
                  answer: zoneAnswer,
                });
        const zoneChanged = seriesZoneChanged(wholeFromCut ?? original, sent);
        // A cancellation to the guests the save removed comes first, then the
        // update (stage 7). Mirrors the desktop.
        const followUp = sendsAfterSave(updated, wholeFromCut ?? original);
        const carry = () =>
          zoneChanged && zoneMove === null
            ? Promise.resolve(false)
            : wholeFromCut && occurrence != null
              ? offerToCarry(
                  occurrenceBefore(original, occurrence),
                  updated,
                  'future',
                  occurrence,
                  sent,
                  zoneMove,
                  followUp,
                )
              : offerToCarry(original, updated, 'series', null, sent, zoneMove, followUp);
        // Deleted occurrences the provider brought back and Aperio could not
        // delete again (253): the save stands, and the days are said on screen,
        // focused, before the editor goes on. Mirrors the desktop.
        const back = deletionsNotRestoredSentence(
          updated.deletions_not_restored,
          trimmedTitle,
          i18n.language,
          t,
        );
        // A move to another calendar whose original the provider was too busy
        // to delete (277): the move stands, and so does the original, which
        // is said the same way. Mirrors the desktop.
        const kept = originalKeptSentence(
          [updated],
          (id) => calendars.find((c) => c.id === id)?.name,
          t,
        );
        const left = [back, kept].filter((part) => part != null).join(' ');
        if (left !== '') {
          if (!shown.current) {
            AccessibilityInfo.announceForAccessibility(left);
            return;
          }
          setSplitNotice({
            sentence: left,
            proceed: async () => {
              if (!(await carry()) && !offerInvitation(followUp)) navigation.goBack();
            },
          });
          return;
        }
        const said = t(
          wholeFromCut
            ? 'dialogs.event.thisAndFutureUpdatedWhole'
            : 'dialogs.event.updated',
          { title: updated.title },
        );
        AccessibilityInfo.announceForAccessibility(await withWaiting(said, [updated], t));
        if ((await carry()) || offerInvitation(followUp)) {
          return;
        }
      } else {
        // Someone else's meeting the calendar keeps goes in as theirs, as the
        // file has it; anything else carries what the form holds.
        const people = importEditorPeople(imported, importAs, attendees);
        const request = {
          calendar_id: calId,
          title: trimmedTitle,
          description: description.trim() || null,
          location: location.trim() || null,
          start,
          end,
          all_day: allDay,
          ...seriesToSend,
          color_label: colorToSend,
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
        // An imported series keeps the file's zone, or none, as a copy does
        // (decision 262), and a new one gets the form's. One whose calendar
        // writes its deletions one by one is created in steps (decisions 227,
        // 265), unless it goes in as someone else's meeting (I6).
        const created = await stepWriteWait(
          createRunsInSteps(
            calendars.find((c) => c.id === calId),
            request,
            importOwn,
          ),
          () => createEvent(request),
        );
        await savePrivate(created);
        if (!colorCapable) {
          await setEventColor(created.id, calId, colorToSend);
        }
        // Remember the calendar for the next new-event open. CREATES only:
        // an edit shouldn't bias future picks, since the user might have just
        // touched a series in a calendar they never write to.
        void writeLastUsedCalendar(calId);
        // The import list this came from marks its row.
        if (importToken != null && importIndex != null) {
          markImportedFromEditor(importToken, importIndex);
        }
        // A series that stands though the last look at it was missed: said on
        // screen, focused, as after a split. Mirrors the desktop.
        const missed = lastLookMissedSentence(created, trimmedTitle, t);
        if (missed) {
          if (!shown.current) {
            AccessibilityInfo.announceForAccessibility(missed);
            return;
          }
          leavingNotice.current = false;
          setSplitNotice({
            sentence: missed,
            proceed: async () => {
              navigation.goBack();
            },
          });
          return;
        }
        const said = t('dialogs.event.created', { title: created.title });
        AccessibilityInfo.announceForAccessibility(await withWaiting(said, [created], t));
        const offer = invitationOffer(created, null);
        if (offerInvitation(offer ? { event: created, offer } : null)) return;
      }
      navigation.goBack();
    } catch (err) {
      // An appointment from a file that may stand is not offered again by
      // its list (review round 16 of #128). Mirrors the desktop.
      if (
        !editing &&
        imported &&
        importToken != null &&
        importIndex != null &&
        !writeNeverLanded(err)
      ) {
        markImportedFromEditor(importToken, importIndex, true);
      }
      // A new series that may stand, beside the old one or in the other
      // calendar (decisions 203, 210): said on screen and only closed —
      // saving again would create another. Mirrors the desktop.
      const mayStand =
        err instanceof CloseOnlyNotice
          ? err.message
          : eventWriteLeftover(err)
            ? eventWriteErrorMessage(err, t)
            : null;
      if (mayStand != null) {
        if (!shown.current) {
          AccessibilityInfo.announceForAccessibility(mayStand);
          return;
        }
        leavingNotice.current = false;
        setSplitNotice({
          sentence: mayStand,
          proceed: async () => {
            navigation.goBack();
          },
        });
        return;
      }
      // A save that would drop occurrences of the series asks first
      // (decisions 243-253), in this screen; nothing was sent. A zone change
      // on Exchange comes here too (247).
      const loss = exceptionsLossOf(err);
      if (loss != null && lossAskable && !consentSent && shown.current) {
        askedSaveRef.current = sentSave;
        // A native alert (Toni, 2026-11-30): it lies above the editor sheet,
        // which the root dialog host could not (question 15 of stage 12).
        // Yes saves the same form again with the consent.
        void askNative(
          exceptionsLossQuestion(loss, trimmedTitle, t),
          t('dialogs.cancel'),
          true,
        ).then((saveAnyway) => {
          if (saveAnyway) void saveRef.current({ ...lastConsentRef.current, acceptsLoss: true });
        });
        return;
      }
      const message = eventWriteErrorMessage(err, t);
      setError(message);
      AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
    } finally {
      setSaving(false);
    }
  }, [
    allDay,
    attendees,
    calId,
    locked,
    placementOffered,
    viewOnly,
    asReceived,
    calendars,
    colorLabel,
    description,
    editScope,
    editing,
    isOccurrence,
    keepRemindersAsDefault,
    location,
    navigation,
    notifyAttendees,
    invitesByFile,
    rememberInvitationWay,
    offerInvitation,
    occurrence,
    offerToCarry,
    onlyTheOccurrence,
    original,
    recurrence,
    reminders,
    ruleSetAt,
    ruleSetAtHere,
    t,
    i18n.language,
    title,
    imported,
    importAs,
    importOwn,
    importHeld,
    importIsHeld,
    importCalendarName,
    importToken,
    importIndex,
    noticeOriginal,
    seriesLoadFailed,
    seriesGone,
    fields,
    view,
    zoneFormWith,
    zoneOpened,
    ruleFacts,
    applyZoneApplied,
    saveAgain,
    keepRuleZoneAndSave,
    formInstants,
    times.exceptions,
    times.zoneState,
    times.zoneReference,
    times.zoneBaseline,
    seriesZone,
    targetCalendar,
    zoneAnswer,
    storedRule,
    seriesEndsByDate,
  ]);
  // The question's yes saves again through the save of the latest render.
  saveRef.current = save;

  // Delete with recurrence scope — the same shared confirm the list rows pop
  // (occurrence-vs-series for a recurring event, plain delete otherwise). The
  // loaded `original` is the series MASTER (getEventById), unless a provider
  // override was opened in place: that row has no rule and names its own
  // occurrence, so the confirm offers this occurrence or the series for it as
  // it stands. The master carries no occurrence context, so when the
  // editor was opened FROM an occurrence row
  // re-attach the route's instant — gated on the freshly-loaded recurrence like
  // the edit-scope UI above (a stale occurrence param degrades to a plain
  // whole-event delete). On success announce + close, matching the row surfaces.
  const remove = useCallback(() => {
    if (original == null) return;
    const target: ExpandedOccurrence<CalendarEvent> | CalendarEvent =
      isOccurrence && occurrence != null && original.recurrence != null
        ? { ...original, series_id: original.id, occurrence_start: occurrence }
        : original;
    // The shared helper offers the cancel/silent choice for a meeting we
    // organize on a scheduling-capable provider, or says who informs the
    // attendees where the provider always does (decision 80a).
    const cal = calendars.find((c) => c.id === original.calendar_id);
    confirmDeleteEvent(
      target,
      t,
      (message) => {
        AccessibilityInfo.announceForAccessibility(message);
        navigation.goBack();
      },
      (message) => {
        setError(message);
        AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
      },
      {
        calendar: cal,
        language: i18n.language,
        // The scope this editor reaches, chosen when it opened: not asked
        // again (Toni, 2026-11-30: "Umfang übernehmen", as the desktop).
        scope: isOccurrence
          ? editScope === 'this_and_future'
            ? 'thisAndFuture'
            : editScope
          : undefined,
      },
    );
  }, [calendars, editScope, isOccurrence, navigation, occurrence, original, t, i18n.language]);

  // "Notify attendees", or the sentence that says who informs them: the rule
  // the desktop shares (decisions 70a, 74a, 76a).
  const noticeFor = (calendarId: string, people: string[]) => {
    const calendar = calendars.find((c) => c.id === calendarId);
    const byFile = savesInvitesByFile(invitation.wayFor(calendar, calendarId), people, noticeOriginal);
    const notice = attendeeNotice({ calendar, attendees: people, original: noticeOriginal, byFile });
    // Two sentences, one place they can appear: who informs the attendees, or
    // that nobody will (`scheduling_silenced`, decision 98).
    const spec =
      notice === 'silent'
        ? silentSentence(calendar, 'change')
        : notifierSentence(calendar, 'change');
    return { notice, sentence: t(spec.key, spec.values) };
  };
  /** A notice that shows a sentence rather than a switch. */
  const saysASentence = (value: AttendeeNotice) => value === 'always' || value === 'silent';
  const { notice, sentence: noticeSentence } = noticeFor(calId, attendees);
  // When the sentence appears while editing, it is said once, as part of what
  // the user just did, as the desktop does: nothing else tells VoiceOver or
  // TalkBack that saving will now mail the guests. On open it is simply there.
  // The first guest added says it with "X added" (`AttendeesEditor`); another
  // calendar chosen says it after VoiceOver has read the picker again.
  const noticeAfterAdding = (next: string[]): string | null => {
    const after = noticeFor(calId, next);
    return !saysASentence(notice) && saysASentence(after.notice) ? after.sentence : null;
  };
  const chooseCalendar = (next: string) => {
    // The user has answered the question the note asked.
    setPrefillNote(null);
    setCalId(next);
    // Another calendar may store other zones: the switch goes through as
    // the core moves the fields (H8), silently (question 8 of stage 12); the
    // sentences after the end time say what it means. Mirrors the desktop.
    // The calendar chosen again is no switch: the picker reports it too,
    // and the fields would only be spelled anew, which reads as a change
    // (the invitation's "save first").
    if (next !== calId) {
      setTimes(switchedTimes({ calendarId: next }).times);
      // What a save said about the calendar picked before ("Dieser Kalender
      // …") no longer speaks of this one, as in the move dialog. Mirrors the
      // desktop.
      setError(null);
    }
    const after = noticeFor(next, attendees);
    if (
      saysASentence(after.notice) &&
      (!saysASentence(notice) || after.sentence !== noticeSentence)
    ) {
      AccessibilityInfo.announceForAccessibilityWithOptions(after.sentence, { queue: true });
    }
  };
  /** A date or time field's name, naming the clock where it is not the
   *  device's: „Startzeit (New York)“. */
  const fieldLabel = (key: ClockFieldKey) =>
    clockFieldLabel(
      key,
      key === 'startDate' || key === 'startTime' ? fields.startClock : fields.endClock,
      deviceZone,
      t,
    );
  // The sentences after the end time: the times on this device where the
  // fields stand on another clock, then what the core says of the edges'
  // zones. Mirrors the desktop.
  const afterEndSentences = afterEndLines(fields, view, deviceZone, i18n.language, t);
  // All-day is a switch (H8): the dates stay; the times come back as typed
  // on the clock the form then stands on ("Ganztägig an", "Ganztägig aus"),
  // and a series made all-day here writes no zone. Mirrors the desktop.
  const toggleAllDay = () => {
    const next = switchedTimes({ allDay: !allDay }).times;
    setTimes(next);
    // Times typed back onto a clock that skips them say so (all-day has none).
    if (!next.allDay) sayNewGaps(next.fields);
  };
  // Repeat on or off is a switch too (H8): the fields go where the core puts
  // them. A tap commits once on the phone, so which clock they went to is
  // said once its choice closed (H2), queued behind VoiceOver's reading of
  // the field, and only where the start's clock really changed (134a).
  const changeRecurrence = (next: string | null) => {
    // The user's rule from here on, at the start it was set at — as it would
    // be written, or as the field showed it where no frame reads it: a later
    // new date moves it from there (197). Mirrors the desktop.
    setRuleSetAt(
      original
        ? notedRuleStart(ruleFrame, ruleSetAt, occurrence ?? original.start, original.all_day)
        : null,
    );
    setRecurrence(next);
    // The rule chosen again is no switch, as the calendar above.
    if (next === recurrence) return;
    const switched = switchedTimes({ rrule: next });
    setTimes(switched.times);
    if (
      switched.repeatClock === null ||
      sameFieldClock(fields.startClock, switched.times.fields.startClock)
    ) {
      return;
    }
    const said = repeatClockSentence(switched.repeatClock, switched.times.fields, i18n.language, t);
    if (said !== null) {
      AccessibilityInfo.announceForAccessibilityWithOptions(said, { queue: true });
    }
  };

  // Choosing each edge's zone (E2, E9): a button after the edge's time opens
  // the picker; a zone picked moves the fields as the core answers, and for
  // a stored series its rule and exceptions too, or asks the weekday
  // question first (138a) in a native alert. A pick asks or waits at once
  // (H8). The picker is rendered in this screen: a dialog at the app root
  // does not appear over the editor sheet on iOS. Mirrors the desktop.
  // Today from the phone's clock, once per opening: the picker's order and
  // the offsets read the year from it.
  const zoneToday = useMemo(() => new Date().toISOString(), []);
  /** Each edge's instant as its fields name it, where the picker's cities
   *  show their offsets; today where it names none. */
  const zoneStartAt = formInstants.start ?? zoneToday;
  const zoneEndAt = formInstants.end ?? zoneToday;
  const startShown = view.start.placement !== 'none';
  const endShown = view.end.placement !== 'none';
  // One synchronous call into the core per edge and instant.
  const zoneOffsetsAt = useMemo(() => {
    const at = (shown: boolean, instant: string) => {
      if (!shown) return null;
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
  const zoneEntryOf = (edge: ZoneEdge): string | null =>
    edgeZoneEntry(view, edge, zoneOffsetsAt[edge], t);
  const startZoneButtonRef = useRef<ViewInstance | null>(null);
  const endZoneButtonRef = useRef<ViewInstance | null>(null);
  const zoneButtonRef = (edge: ZoneEdge) =>
    edge === 'start' ? startZoneButtonRef : endZoneButtonRef;
  const [zonePickerOpen, setZonePickerOpen] = useState(false);
  /** The edge the picker chooses for, the last one opened. */
  const [zonePickerEdge, setZonePickerEdge] = useState<ZoneEdge>('start');
  /** The listed zones the picker marks as refused on this phone, where the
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
  const zoneSayTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (zoneSayTimer.current !== null) clearTimeout(zoneSayTimer.current);
    },
    [],
  );
  /** Once the picker or the question is gone: the focus back on `target`,
   *  the button that opened it, after the render that relabelled it, and
   *  what the choice did, said once, queued behind VoiceOver's reading of
   *  the button. */
  const afterZoneDialog = (target: RefObject<ViewInstance | null>, said: string | null) => {
    requestAnimationFrame(() => {
      const tag = findNodeHandle(target.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    });
    if (zoneSayTimer.current !== null) clearTimeout(zoneSayTimer.current);
    zoneSayTimer.current = null;
    if (said === null) return;
    zoneSayTimer.current = setTimeout(() => {
      zoneSayTimer.current = null;
      AccessibilityInfo.announceForAccessibilityWithOptions(said, { queue: true });
    }, ZONE_SAY_DELAY_MS);
  };
  /** "Anwenden auf", for the focus after a switch of the scope. */
  const scopeButtonRef = useRef<ViewInstance | null>(null);
  /** "Anwenden auf" set to `next` (2g-3e): a switch like the calendar's
   *  (H8). The core moves the zones and the fields onto the row and the
   *  clocks of the scope chosen; leaving the whole series or its tail takes
   *  their answers back (H11, K8) — the fields as they were shown before the
   *  first, the rule, its deletions, the start it was set at, the answers
   *  and what the save measures against — and its picks stay for a way
   *  back. Nothing waits:
   *  the editor holds the series itself and loads none. One sentence says
   *  what changed (H12), and that a rule changed elsewhere does not apply
   *  under "Nur dieser Termin" (H17), once the list is closed, with the
   *  focus on the field. An untouched form stays untouched (`setsTimes`):
   *  its fields are read on the clocks of the scope chosen, keeping their
   *  instants. Mirrors the desktop's `onScopeChange`. */
  const onScopeChange = (next: EditScope) => {
    if (next === editScope) return;
    const { switched, back, view: after, setsTimes, repeatLeft } = editorScopeSwitch({
      setting: zoneSetting,
      values: {
        calendars,
        calendarId: calId,
        rrule: recurrence,
        allDay,
        deviceZone,
        fields: times.fields,
        state: times.zoneState,
      },
      shown: fields,
      next,
      unanswered: times.zoneUnanswered,
      untouched: loadedForm.current != null && loadedForm.current === formNowRef.current,
    });
    setEditScope(next);
    // Times the core cannot read: the save refuses them. A rule left behind
    // is still said (H17).
    if (switched === null || after === null) {
      afterZoneDialog(scopeButtonRef, scopeSwitchAnnouncement(null, repeatLeft, t));
      return;
    }
    if (setsTimes) {
      setTimes({
        ...times,
        zoneState: switched.state,
        fields: switched.fields,
        ...(back === null
          ? {}
          : {
              exceptions: back.exceptions,
              zoneReference: back.zoneReference,
              zoneBaseline: back.zoneBaseline,
              zoneUnanswered: null,
            }),
      });
    }
    if (back !== null) {
      setRecurrence(back.rrule);
      setZoneAnswer(back.zoneAnswer);
      setRuleSetAt(back.ruleSetAt);
    }
    afterZoneDialog(
      scopeButtonRef,
      scopeSwitchAnnouncement(
        zoneScopeAnnouncement({
          view: after,
          switched,
          // A pick of no zone is named as the list showed it before.
          pickedIn: view.kind,
          timesBack: back !== null,
          allDay,
          fields: switched.fields,
          language: i18n.language,
          t,
        }),
        repeatLeft,
        t,
      ),
    );
  };
  /** What a pick at `edge` did once it applied, said after the picker or the
   *  question is gone, with the focus back on the edge's button. `rrule` is
   *  the rule the pick was asked against. Mirrors the desktop. */
  const sayZonePick = (
    edge: ZoneEdge,
    step: Extract<ZonePickStep, { kind: 'picked' }>,
    applied: ZoneApplied,
    rrule: string | null,
  ) => {
    const after = applied.series?.rrule ?? rrule;
    const now = zoneNowRef.current;
    const shown = editorZoneView(
      now.formWith({ rrule: after, state: applied.state, fields: applied.fields }),
    );
    // The fields hold the series' own start, or one event: for the whole
    // series opened from an occurrence the occurrence, with the day the
    // series now starts on where an answer moved it. Mirrors the desktop.
    const { subject, ruleDay } = pickSubject(zoneSetup, shown.kind, applied, allDay);
    afterZoneDialog(
      zoneButtonRef(edge),
      zonePickAnnouncement({
        edge,
        subject,
        ruleDay,
        clock: shown[edge].clock,
        follower: step.follower,
        moves: step.moves,
        fields: applied.fields,
        startMoved: applied.startMoved,
        rewritten: after !== rrule ? after : null,
        language: i18n.language,
        t,
      }),
    );
  };
  /** The picker's choice for its edge, once it is gone. */
  const pickZone = (pick: ZonePick | null) => {
    setZonePickerOpen(false);
    const edge = zonePickerEdge;
    const target = zoneButtonRef(edge);
    if (pick === null) {
      afterZoneDialog(target, null);
      return;
    }
    const asked = zoneFormWith();
    const entry = zoneEntryOf(edge) ?? '';
    const step = pickEdgeZone(asked, edge, pick, fields, ruleFacts);
    // No pick here: the button said why instead of opening the list.
    if (step.kind === 'none') {
      afterZoneDialog(target, null);
      return;
    }
    // The zone in effect again — "Aktuell", its city or its group: nothing
    // changes, not even its spelling (120a).
    if (step.kind === 'unchanged') {
      afterZoneDialog(target, edgeUnchangedAnnouncement(edge, entry, t));
      return;
    }
    // No answer can be written (20a): the zone stays, and why is said.
    if (step.kind === 'refused') {
      afterZoneDialog(
        target,
        edgeRefusedAnnouncement(edge, step.reason, pick.kind === 'zone' ? pick.zone : null, t),
      );
      return;
    }
    const rule = recurrence;
    if (step.applied !== null) {
      applyZoneApplied(step.applied);
      sayZonePick(edge, step, step.applied, rule);
      return;
    }
    const question = step.question;
    if (question === null) {
      afterZoneDialog(target, null);
      return;
    }
    // The weekday question (138a) in a native alert (`showWeekdayAlert`):
    // „Zeitzone nicht ändern“ changes nothing.
    const text = weekdayQuestion({
      change: question.change,
      start: question.start,
      rrule: question.rrule,
      zone: pick.kind === 'zone' ? pick.zone : null,
      language: i18n.language,
      t,
      ofSeries: question.occurrenceOf !== null,
    });
    showWeekdayAlert(text, (answer) => {
      if (answer === null) {
        afterZoneDialog(target, edgeUnchangedAnnouncement(edge, entry, t));
        return;
      }
      const applied = appliedAnswer(
        step.state,
        step.fields,
        answer === 'rule' ? question.change.asRule : question.change.asNow,
        question,
      );
      if (applied === null) {
        afterZoneDialog(target, null);
        return;
      }
      applyZoneApplied(applied);
      sayZonePick(edge, step, applied, rule);
    });
  };
  /**
   * An edge's zone after its time (E2, T12): a button "Zeitzone Beginn: …"
   * like the other select fields, that opens the picker or says why a pick
   * waits (138a); a line to read where the core shows the zone only (H4,
   * H13); nothing where it shows none, nor for all-day. A form only shown
   * never comes here: `lockedTimeLines` reads its zones with the same line
   * (`zoneReadLine`, H1). Mirrors the desktop.
   */
  const zoneControl = (edge: ZoneEdge) => {
    if (allDay) return null;
    const edgeView = view[edge];
    const entry = zoneEntryOf(edge);
    if (edgeView.placement === 'none' || entry === null) return null;
    const line = zoneReadLine(edge, view, entry, t);
    if (line !== null) return <ReadOnlyField label={line.label} value={line.value} />;
    const ref = zoneButtonRef(edge);
    return (
      <View style={styles.field}>
        {/* Shown; the button says it itself. */}
        <Text style={styles.label} importantForAccessibility="no" accessibilityElementsHidden>
          {edgeTitle(edge, t)}
        </Text>
        <Pressable
          ref={ref}
          accessibilityRole="button"
          accessibilityLabel={edgeButtonLabel(edge, entry, t)}
          accessibilityHint={t('mobile.selectFieldHint')}
          onPress={() => {
            if (saving) return;
            // The series no longer repeats (H15): said instead of the list,
            // as the desktop does.
            if (seriesGone !== null) {
              afterZoneDialog(ref, seriesGone);
              return;
            }
            // A start changed before the choice would be lost between the
            // answer and the save, and times without an instant give the
            // core nothing to answer: said instead (138a).
            if (edgeView.wait !== null) {
              afterZoneDialog(
                ref,
                edgeWaitAnnouncement(edge, edgeView.wait, t, view.start.unusable !== null),
              );
              return;
            }
            setZonePickerEdge(edge);
            setZonePickerOpen(true);
          }}
          style={({ pressed }) => [styles.selectButton, pressed && styles.pressed]}
        >
          <Text style={styles.selectButtonText}>{entry}</Text>
        </Pressable>
      </View>
    );
  };

  // Save in the header, always on screen: below the fold, with the keyboard
  // open, VoiceOver did not scroll down to it (useActionHeader). Not while
  // loading, nor for a birthday or a notice, which have nothing to save.
  const saveFromHeader = useCallback(() => void save(), [save]);
  useActionHeader(
    navigation,
    !loading &&
      !(eventId != null && isBirthdayEventId(eventId)) &&
      splitNotice == null
      ? { label: t('mobile.save'), onPress: saveFromHeader, disabled: saving }
      : null,
  );

  if (loading) {
    return (
      <View style={styles.screen}>
        <Text style={styles.muted} accessibilityLabel={t('mobile.loadingLabel')}>
          {t('mobile.loading')}
        </Text>
      </View>
    );
  }

  // Birthday events (DESIGN §10.3) are SYNTHESISED from contacts — there is no
  // row behind the id, so the load comes back empty and every field would be a
  // dead end whose save fails at the backend. Short-circuit to a read-only
  // summary the user can dismiss, exactly like the desktop EventDialog; the
  // contact is what they edit instead. The name comes from the row that opened
  // us (`initialTitle`) because the id can't be re-fetched.
  if (eventId != null && isBirthdayEventId(eventId)) {
    const name = original?.title ?? initialTitle ?? '';
    const age = original?.description ?? '';
    return (
      <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
        {name.length > 0 && <Text style={styles.birthdayName}>{name}</Text>}
        {age.length > 0 && (
          <Text style={styles.hint}>
            {t('dialogs.event.birthdayAge', { age })}
          </Text>
        )}
        <Text style={styles.hint}>{t('dialogs.event.birthdayHint')}</Text>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.event.birthdayClose')}
          onPress={() => navigation.goBack()}
          style={({ pressed }) => [styles.primaryButton, pressed && styles.primaryPressed]}
        >
          <Text style={styles.primaryButtonText}>
            {t('dialogs.event.birthdayClose')}
          </Text>
        </Pressable>
      </FormScrollView>
    );
  }

  if (splitNotice != null) {
    return (
      <CloseOnlyNoticeScreen
        title={headerTitle}
        sentence={splitNotice.sentence}
        onClose={closeNotice}
      />
    );
  }

  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {/* What the import left out, how the calendar takes it, and whether it
          holds it already — before the first field, so they are met first. */}
      {imported && importNote != null && importNote !== '' && (
        <Text style={styles.hint} accessibilityRole="text">
          {importNote}
        </Text>
      )}
      {importAsNote != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {importAsNote}
        </Text>
      )}

      {/* A change of it that has not arrived, before the first field. */}
      {original?.pending != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {pendingEditorNote(t, original, 'event')}
        </Text>
      )}

      {/* Why the fields below cannot be changed, before the first of them. */}
      {locked && (
        <Text style={styles.invitationHint} accessibilityRole="text">
          {t('dialogs.event.invitation.hint')}
        </Text>
      )}
      {viewOnly && (
        <Text style={styles.invitationHint} accessibilityRole="text">
          {t(
            viewOnDevice
              ? 'dialogs.event.readOnlyCalendar.hintDevice'
              : 'dialogs.event.readOnlyCalendar.hint',
          )}
        </Text>
      )}

      {fieldsLocked ? (
        <ReadOnlyField label={t('dialogs.event.fields.title')} value={title} />
      ) : (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>{t('dialogs.event.fields.title')}</Text>
          <TitleField
            style={styles.input}
            value={title}
            onChangeText={setTitle}
            accessibilityLabel={t('dialogs.event.fields.title')}
          />
          <TitleSuggestions
            options={titleOptions}
            onAccept={acceptTitleSuggestion}
            editable={!saving}
          />
        </View>
      )}

      {asReceived ? (
        <ReadOnlyField
          label={t('dialogs.event.fields.calendar')}
          value={calendars.find((c) => c.id === calId)?.name ?? ''}
        />
      ) : (
      calendars.length > 0 && (
        <SelectFieldButton<string>
          label={t('dialogs.event.fields.calendar')}
          value={calId}
          // Offer only calendars the user can write to AND hasn't hidden (the
          // Calendars-screen toggles), plus the event's own calendar so editing
          // one on a read-only / hidden source still shows it.
          options={selectableEventCalendars(calendars, {
            selectedIds: new Set(
              calendars
                .filter((c) => !hiddenCalendars.has(c.id))
                .map((c) => c.id),
            ),
            currentId: calId,
            includeHidden: showHiddenCalendarTargets,
          }).map((c) => ({ value: c.id, label: c.name }))}
          onChange={chooseCalendar}
        />
      )
      )}
      {!locked && prefillNote != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {prefillNote}
        </Text>
      )}

      {fieldsLocked ? (
        // The same labels as the editable editor, on the event's clocks; each
        // zone after its time to read, and the times on this device after
        // the end's zone (H1). An all-day invitation has no times, exactly
        // as there. Mirrors the desktop.
        lockedTimeLines({
          fields,
          allDay,
          view,
          deviceZone,
          entryOf: zoneEntryOf,
          language: i18n.language,
          t,
        }).map((line) => (
          <ReadOnlyField key={`${line.label}:${line.value}`} label={line.label} value={line.value} />
        ))
      ) : seriesLoadFailed ? (
        // 135a: the times have no clock to stand on; this says why they are
        // missing, where they would be, for as long as the editor is open.
        <ReadOnlyField
          label={edgeTitle('start', t)}
          value={t('dialogs.event.seriesLoadFailedOpen')}
        />
      ) : (
        <>
      {/* One switch node for SR (the Pressable carries role + checked + label and
          handles the tap); the inner Switch is the real visual toggle for
          sighted users, hidden from SR and non-interactive so the row stays a
          single accessible control. */}
      <Pressable
        accessibilityRole="switch"
        accessibilityState={{ checked: allDay }}
        accessibilityLabel={t('dialogs.event.fields.allDay')}
        onPress={toggleAllDay}
        style={({ pressed }) => [styles.switchRow, pressed && styles.pressed]}
      >
        <Text style={styles.switchLabel} importantForAccessibility="no">
          {t('dialogs.event.fields.allDay')}
        </Text>
        {/* The Switch is purely the visual indicator — the wrapping View's
            pointerEvents:'none' routes the tap to the Pressable (the one toggle
            owner), and it's hidden from SR so the row is a single switch node. */}
        <View style={styles.switchVisual}>
          <Switch
            value={allDay}
            trackColor={{ false: colors.border, true: colors.accent }}
            importantForAccessibility="no"
            accessibilityElementsHidden
          />
        </View>
      </Pressable>

      {/* Date/time FIELDS as accessible buttons (value in the label, picker in
          a dialog — DateTimeFieldButton): the inline compact picker never
          joined the VoiceOver swipe order. Each visible label is folded into
          its button's a11y label and hidden from the screen reader, so a field
          is one swipe stop, not two. */}
      <View style={styles.field}>
        <Text
          style={styles.label}
          accessibilityElementsHidden
          importantForAccessibility="no"
        >
          {fieldLabel('startDate')}
        </Text>
        <DateTimeFieldButton
          label={fieldLabel('startDate')}
          mode="date"
          value={startDate}
          onChange={(next) => setDateTime('startDate', next)}
        />
      </View>
      {!allDay && (
        <View style={styles.field}>
          <Text
            style={styles.label}
            accessibilityElementsHidden
            importantForAccessibility="no"
          >
            {fieldLabel('startTime')}
          </Text>
          <DateTimeFieldButton
            label={fieldLabel('startTime')}
            mode="time"
            value={startTime}
            onChange={(next) => setDateTime('startTime', next)}
          />
          {gaps.start !== null && (
            // Under its field, read on the way past it; a save is refused
            // until another time is picked.
            <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="polite">
              {gaps.start}
            </Text>
          )}
          <QuickTimeButton value={startTime} onPick={(next) => setDateTime('startTime', next)} />
        </View>
      )}
      {zoneControl('start')}

      <View style={styles.field}>
        <Text
          style={styles.label}
          accessibilityElementsHidden
          importantForAccessibility="no"
        >
          {fieldLabel('endDate')}
        </Text>
        <DateTimeFieldButton
          label={fieldLabel('endDate')}
          mode="date"
          value={endDate}
          onChange={(next) => setDateTime('endDate', next)}
        />
      </View>
      {!allDay && (
        <View style={styles.field}>
          <Text
            style={styles.label}
            accessibilityElementsHidden
            importantForAccessibility="no"
          >
            {fieldLabel('endTime')}
          </Text>
          <DateTimeFieldButton
            label={fieldLabel('endTime')}
            mode="time"
            value={endTime}
            onChange={(next) => setDateTime('endTime', next)}
          />
          {gaps.end !== null && (
            <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="polite">
              {gaps.end}
            </Text>
          )}
          <QuickTimeButton value={endTime} onPick={(next) => setDateTime('endTime', next)} />
        </View>
      )}
      {zoneControl('end')}
      {/* After the end's zone, each sentence about the clock its own field,
          one swipe stop that reads its label and its value: the times on
          this device where the fields stand on another clock, then an edge's
          zone this device cannot use, or the calendar cannot store (22a,
          139a). */}
      {afterEndSentences.map((sentence) => (
        <ReadOnlyField
          key={`${sentence.label}:${sentence.value}`}
          label={sentence.label}
          value={sentence.value}
        />
      ))}
        </>
      )}

      {fieldsLocked ? (
        location.trim() !== '' && (
          <ReadOnlyField label={t('dialogs.event.fields.location')} value={location} />
        )
      ) : (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>{t('dialogs.event.fields.location')}</Text>
          <TextInput
            style={styles.input}
            value={location}
            onChangeText={setLocation}
            accessibilityLabel={t('dialogs.event.fields.location')}
          />
        </View>
      )}

      {fieldsLocked ? (
        <>
          {description.trim() !== '' && (
            <ReadOnlyField
              label={t('dialogs.event.fields.description')}
              value={description}
            />
          )}
          <DescriptionLinks text={description} />
        </>
      ) : (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>{t('dialogs.event.fields.description')}</Text>
          <TextInput
            style={[styles.input, styles.multiline]}
            value={description}
            onChangeText={setDescription}
            accessibilityLabel={t('dialogs.event.fields.description')}
            multiline
          />
          {/* Beside the field, not inside it: a signature is an addition at the
              end, and the text above stays the user's. */}
          <SignatureButton
            boundTo={calendarId}
            description={description}
            onChange={setDescription}
          />
          <DescriptionLinks text={description} />
        </View>
      )}

      {/* Any conference in this event, whoever created it — an Outlook or eM
          Client invitation as readily as one Aperio made. Detection is shared
          with the desktop and reads URLs rather than prose, so it does not
          depend on the invitation's language. */}
      <ConferenceSection location={location} description={description} />
      {/* Creating one, as opposed to joining one. Only for a meeting Aperio
          owns — an event carrying someone else's link gets Join above and no
          Remove here. */}
      {!fieldsLocked && (
        <MeetingControls
          event={original}
          onEventChanged={(saved) => {
            linkedRef.current = saved;
            setLocation(saved.location ?? '');
            setDescription(saved.description ?? '');
          }}
        />
      )}

      {/* Colour — every calendar: a local or colour-capable external calendar
          stores it on the event (color_label); a non-capable external event
          keeps it as a host-local override (setEventColor on save). Real
          swatches for sighted users + the label name for SR. Not where the
          provider stores it and an attendee may not write one (77a). */}
      {(!asReceived ||
        calendars.find((c) => c.id === calId)?.supports_event_color !== true) && (
      <ColorLabelSelect
        value={colorLabel}
        labels={colorLabels}
        onChange={setColorLabel}
        disabled={saving}
      />
      )}

      {/* Edit scope — only when a single occurrence of a recurring series was
          opened. "This occurrence only" excludes it + saves a standalone; "Whole
          series" edits the master (incl. its recurrence rule). The scope is
          normally chosen in the up-front prompt (see eventEditScope), so the
          editor confirms it read-only — one clear choice beats a control a
          screen-reader user could miss. The segmented control stays as a fallback
          for any path that opens an occurrence without the prompt. */}
      {original != null &&
        // The whole series opens the series itself, no occurrence. A provider
        // override opened in place has no rule of its own; the scope the user
        // chose still applies, as on the desktop.
        (!isOccurrence ||
          original.recurrence != null ||
          isProviderOverride(original)) &&
        initialScope != null && (
        <Text style={styles.muted}>
          {t('dialogs.event.scope.label')}:{' '}
          {t(
            editScope === 'occurrence'
              ? 'dialogs.event.scope.occurrence'
              : editScope === 'this_and_future'
                ? 'dialogs.event.scope.thisAndFuture'
                : 'dialogs.event.scope.series',
          )}
        </Text>
      )}
      {scopeInForm && (
        <SelectFieldButton<EditScope>
          buttonRef={scopeButtonRef}
          label={t('dialogs.event.scope.label')}
          value={editScope}
          options={[
            { value: 'occurrence', label: t('dialogs.event.scope.occurrence') },
            {
              value: 'this_and_future',
              label: t('dialogs.event.scope.thisAndFuture'),
            },
            { value: 'series', label: t('dialogs.event.scope.series') },
          ]}
          onChange={onScopeChange}
        />
      )}

      {/* Editing a whole recurring series: say so, so a change to the times or
          the rule isn't mistaken for a one-off edit. Mirrors the desktop hint. */}
      {/* Not beside the scope line above, which says the same. */}
      {editing && original?.recurrence != null && !isOccurrence && initialScope == null && (
        <Text style={styles.hint}>
          {t('dialogs.event.recurrence.editsSeries')}
        </Text>
      )}

      {/* Recurrence — RRULE builder (freq / interval / weekly days / monthly
          mode / end), for new events, a series and its tail. "Nur dieser
          Termin" saves no rule: a line says the series' rule and where it can
          be changed (H14, H19); none for a row its provider changed (H18). */}
      {fieldsLocked ? (
        (asReceived ? repeatSentence : importRepeatSentence) !== '' && (
          <ReadOnlyField
            label={t('dialogs.event.recurrence.label')}
            value={asReceived ? repeatSentence : importRepeatSentence}
          />
        )
      ) : onlyTheOccurrence ? (
        occurrenceRepeat !== null && (
          <ReadOnlyField label={t('dialogs.event.recurrence.label')} value={occurrenceRepeat} />
        )
      ) : (
          <>
          {repeatSentence !== '' && (
            // Its own label: the controls below carry `recurrence.label`.
            <ReadOnlyField
              label={t(
                shownRule.rrule !== recurrence || zoneAnswer !== null
                  ? 'dialogs.event.recurrence.movedLabel'
                  : 'dialogs.event.recurrence.storedLabel',
              )}
              value={repeatSentence}
            />
          )}
          {shownRule.refused !== null && (
            // Before the controls, so it is read on the way to them: the rule
            // they show stays as it is, and saving will say so too (193).
            <Text style={styles.hint}>
              {t(
                isOccurrence
                  ? 'dialogs.event.recurrence.cannotMove'
                  : 'dialogs.event.recurrence.cannotMoveSeries',
                { reason: t(`dialogs.moveScope.refusal.${shownRule.refused}`) },
              )}
            </Text>
          )}
          <RecurrenceSelector
            value={shownRule.rrule}
            onChange={changeRecurrence}
            startDay={ruleStartDay}
            capabilities={calendars.find((c) => c.id === calId)?.recurrence_capabilities}
            endFacts={endFacts}
            clockName={seriesEndClockName(repeatEndZone, repeatEndAllDay, deviceZone)}
          />
          </>
      )}

      {zonePickerOpen && (
        <ZonePickerDialog
          title={edgeTitle(zonePickerEdge, t)}
          at={zonePickerEdge === 'start' ? zoneStartAt : zoneEndAt}
          today={zoneToday}
          stored={pickerEdgeView.zone}
          deviceZone={deviceZone}
          calendarZones={targetZones}
          kind={view.kind}
          keepsZone={pickerEdgeView.keepsZone}
          unusable={zoneUnusable}
          onDone={pickZone}
        />
      )}

      {/* Reminders — relative-to-start / absolute / app-start, the same editor
          as tasks (mode="event" labels the relative kind "Before start"). */}
      <RemindersEditor
        mode="event"
        // On a calendar Aperio cannot write to, the rows the calendar brought
        // are read, not edited: a change could never be saved there (Toni,
        // 2026-11-29). The editable rows are Aperio's own; on a calendar of
        // the phone's own there are none, as Aperio rings nothing for it:
        // its reminders are set in the phone's Calendar app.
        value={viewOnly ? reminders.filter((r) => r.attach === false) : reminders}
        fixed={viewOnly ? reminders.filter((r) => r.attach !== false) : undefined}
        lockedNote={viewOnDevice ? t('reminders.deviceCalendarNoReminders') : undefined}
        // Where each reminder lives is a real choice on a calendar somebody
        // else can read: attached, the provider stores it and every client of
        // the calendar rings; only in Aperio, it stays here. A LOCAL calendar
        // has no such audience, so the choice would be one without a
        // difference and is not offered.
        // A calendar Aperio cannot write to keeps no reminder of Aperio's:
        // every one added there is Aperio's own. Mirrors the desktop.
        placement={placementOffered && !viewOnly}
        placementSurface={viewOnly ? 'calendar' : 'event'}
        // The app-start collector reads an entry's own reminders from the
        // LOCAL store, and no wire format carries the kind — so anywhere else
        // it could never fire, attached or private. Same rule as the calendar
        // defaults: don't offer what stays silent.
        allowAppStart={targetAccountId === 'local'}
        allDay={allDay}
        // Whether "after the start" reaches this calendar: its adapter's
        // manifest says (TODO B7 222). A calendar not yet listed keeps nothing
        // more.
        // On a calendar Aperio cannot write to every row is Aperio's own and
        // rings here, as the calendar editor says for it.
        afterStartKept={
          viewOnly ||
          (calendars.find((c) => c.id === calId)?.reminder_capabilities?.after_start ?? false)
        }
        beforeEndKept={
          viewOnly ||
          (calendars.find((c) => c.id === calId)?.reminder_capabilities?.before_end ?? false)
        }
        onChange={(next) => {
          setReminders(
            viewOnly ? [...reminders.filter((r) => r.attach !== false), ...next] : next,
          );
          // The moment the user touches the editor the rows become REAL
          // per-event reminders — drop the "keep as default" gate so the save
          // actually sends them, and block a late-resolving overlay.
          remindersTouchedRef.current = true;
          setKeepRemindersAsDefault(false);
        }}
      />

      {/* Per-event sound override (§14.4 item level) — edit-only (a new event has
          no id to key the pref on yet; it inherits until re-edited). */}
      {editing && soundItem != null && !viewOnDevice && !itemSound.loading && (
        <SoundSelect
          label={t('reminders.sound.label')}
          value={itemSound.value}
          allowInherit
          onChange={(next) => void itemSound.save(next)}
          disabled={saving}
        />
      )}

      {/* Attendees — free-form people; the notify switch, or the sentence that
          says who informs them, follows the rule the desktop shares
          (`attendeeNotice`): a calendar that can invite, an event the account
          organizes, and someone to tell. */}
      <AttendeesEditor
        readOnly={fieldsLocked}
        value={attendees}
        onChange={setAttendees}
        notify={notifyAttendees}
        onNotifyChange={setNotifyAttendees}
        notice={notice}
        noticeSentence={noticeSentence}
        addedNote={noticeAfterAdding}
        wayChoice={
          invitation.asks ? (
            <RadioGroup<'provider' | 'file'>
              label={t('dialogs.event.invitationWay.legend')}
              value={invitation.way ?? 'provider'}
              options={[
                {
                  value: 'provider',
                  label: (() => {
                    const label = providerWayLabel(calendars.find((c) => c.id === calId));
                    return t(label.key, label.values);
                  })(),
                },
                { value: 'file', label: t('dialogs.event.invitationWay.byFile') },
              ]}
              onChange={(way) => {
                // A switch the provider answers with a cancellation is asked
                // first, as a question one cannot read past. Mirrors the
                // desktop.
                const ask =
                  way === 'file'
                    ? switchConfirmation(
                        calendars.find((c) => c.id === original?.calendar_id),
                        noticeOriginal,
                        'file',
                      )
                    : null;
                if (!ask) {
                  invitation.choose(way);
                  return;
                }
                Alert.alert(t('dialogs.event.invitationWay.confirmTitle'), t(ask.key, ask.values), [
                  { text: t('dialogs.event.invitationWay.confirmNo'), style: 'cancel' },
                  {
                    text: t('dialogs.event.invitationWay.confirmYes'),
                    style: 'destructive',
                    onPress: () => invitation.choose('file'),
                  },
                ]);
              }}
              disabled={saving}
            />
          ) : undefined
        }
      />
      {original != null && (
        <GuestAnswers
          event={original}
          occurrence={occurrence ?? null}
        />
      )}
      {original != null &&
        sendsByFile(original, calendars.find((c) => c.id === original.calendar_id)) &&
        !fieldsLocked && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('dialogs.sendInvitation.menu')}
            accessibilityState={{ disabled: saving }}
            disabled={saving}
            onPress={sendFromEditor}
            style={({ pressed }) => [styles.selectButton, pressed && styles.pressed]}
          >
            <Text style={styles.selectButtonText}>{t('dialogs.sendInvitation.menu')}</Text>
          </Pressable>
        )}

      {/* Free/busy — attendee availability over the entered window. Shown only
          when there are attendees AND the target calendar advertises scheduling
          (a local calendar / non-scheduling provider returns no slots anyway).
          The window honours the all-day end-exclusive convention. */}
      {attendees.length > 0 &&
        (calendars.find((c) => c.id === calId)?.supports_scheduling ?? false) && (
          <AvailabilityChecker
            calendarId={calId}
            attendees={attendees}
            start={formInstants.start}
            end={formInstants.end}
          />
        )}

      {/* RSVP — only meaningful for an existing meeting that carries per-attendee
          response data (external, scheduling-capable providers); renders nothing
          otherwise. A successful response closes the editor so the list refetches
          the new status. */}
      {/* Not on a calendar Aperio cannot write to: the answer would be written
          to it. Mirrors the desktop. */}
      {editing && original != null && !viewOnly && (
        <EventRsvp
          event={original}
          // The answer goes where the editor was opened: one occurrence or the
          // series (Toni, 2026-11-30). Mirrors the desktop.
          scope={isOccurrence ? editScope : null}
          occurrence={isOccurrence ? occurrence : null}
          // Answering leaves a locked invitation open: the reminders are the
          // only thing left to save there, and leaving would throw them away.
          onResponded={() => {
            if (!locked) navigation.goBack();
          }}
        />
      )}

      {/* Delete — edit-only (a new event has nothing to delete), at the end of
          the form (Save is in the header) and visually destructive; disabled while a save runs. Hidden on a
          READ-ONLY calendar: the row surfaces gate their delete action the same
          way, but Search + Reminders open this editor for ANY event — without
          the gate the button would just dead-end in a provider rejection. */}
      {editing &&
        original != null &&
        !(calendars.find((c) => c.id === original.calendar_id)?.read_only ?? false) && (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: saving }}
          accessibilityLabel={`${t('dialogs.event.delete')}: ${original.title}`}
          disabled={saving}
          onPress={remove}
          style={({ pressed }) => [
            styles.deleteButton,
            pressed && styles.pressed,
            saving && styles.deleteDisabled,
          ]}
        >
          <Text style={styles.deleteButtonText}>{t('dialogs.event.delete')}</Text>
        </Pressable>
      )}
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 14 },
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    multiline: { minHeight: 88, textAlignVertical: 'top' },
    switchRow: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      padding: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    switchLabel: { fontSize: 16, fontWeight: '600', color: c.textLabel },
    switchVisual: { pointerEvents: 'none' },
    primaryButton: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    primaryPressed: { backgroundColor: c.accentPressed },
    primaryButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    deleteButton: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
      alignItems: 'center',
    },
    deleteDisabled: { opacity: 0.5 },
    deleteButtonText: { fontSize: 16, fontWeight: '700', color: c.danger },
    muted: { fontSize: 15, color: c.textSecondary, padding: 16 },
    birthdayName: { fontSize: 22, fontWeight: '700', color: c.textPrimary },
    hint: { fontSize: 15, color: c.textSecondary },
    pressed: { opacity: 0.7 },
    // The reason a meeting somebody else organizes cannot be changed: a
    // paragraph above the fields it explains, not a field of its own.
    invitationHint: {
      fontSize: 15,
      color: c.textPrimary,
      padding: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceSubtle,
    },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    // The select fields' button (`SelectFieldButton`), for the zone button.
    selectButton: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'center',
      gap: 10,
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    selectButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
  });
