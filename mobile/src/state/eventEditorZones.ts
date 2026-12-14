import {
  allDayFormEndDate,
  bothOn,
  calendarZoneFacts,
  clockFieldLabel,
  dateInput,
  DEVICE_CLOCK,
  deviceHint,
  deviceZoneFacts,
  edgeReadOnlyLine,
  edgeZoneSentences,
  eventZoneFormOf,
  eventZoneView,
  fieldsAt,
  HELD_BACK_ZONE_VIEW,
  heldBackZoneView,
  isProviderOverride,
  isSeriesOccurrence,
  occurrenceUpdateOffer,
  occurrenceZonesToSave,
  openedZoneRow,
  timeInput,
  zoneChoiceEntry,
  zoneEditingFor,
  type Calendar,
  type CalendarEvent,
  type ClockField,
  type ClockFields,
  type EventZoneEditor,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type FieldClock,
  type ImportedEvent,
  type InvitationSendOffer,
  type SavedZones,
  type ZoneAnswer,
  type ZoneEdge,
  type ZoneEditing,
  type ZoneOffsets,
  type ZoneSentence,
} from '@aperio/shared';

/**
 * What the phone's event editor asks the core about an event's zones, and
 * the lines it reads of them, apart from React: the editor screen cannot be
 * rendered under the tests, so what it asks and shows is tested here
 * (`src/state/eventEditorZones.phone.test.ts`, and "Nur dieser Termin" in
 * `src/state/eventEditorOccurrence.phone.test.ts`). Which of these lines the
 * screen draws where is the screen's own, and no test sees it. Mirrors the
 * desktop's `EventDialog` (DESIGN-event-time-zone.md, Stufe 2).
 */

type Translate = (key: string, values?: Record<string, unknown>) => string;
export type EditScope = 'occurrence' | 'series' | 'this_and_future';

/** A field that names nothing yet. */
export const NO_FIELD: ClockField = { date: '', time: '', at: null };

/** Both edges of a pair of fields on `clock`, as `ClockFields` names them. */
export function bothOnClocks(clock: FieldClock): Pick<ClockFields, 'startClock' | 'endClock'> {
  const clocks = bothOn(clock);
  return { startClock: clocks.start, endClock: clocks.end };
}

/** Split a stored RFC-3339 instant into the device's `YYYY-MM-DD` and
 *  `HH:MM`. Built on the shared formatters (local components, never
 *  `toISOString`, which would shift the day east of GMT). */
function isoToLocalParts(iso: string): { date: string; time: string } {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return { date: '', time: '' };
  return { date: dateInput(d), time: timeInput(d) };
}

/**
 * Fields showing a stored start and end: on the device's clock for a timed
 * event, holding both instants, which the form reads on the clocks the core
 * names; as the device's days for an all-day one, the end as the last day it
 * covers (`allDayFormEndDate`), typed.
 */
export function seededFields(start: string, end: string, allDay: boolean): ClockFields {
  if (!allDay) return fieldsAt(start, end, DEVICE_CLOCK);
  const s = isoToLocalParts(start);
  const e = isoToLocalParts(end);
  return {
    ...bothOnClocks(DEVICE_CLOCK),
    start: { date: s.date, time: s.time, at: null },
    end: {
      date: e.date === '' ? '' : allDayFormEndDate(new Date(start), new Date(end)),
      time: e.time,
      at: null,
    },
  };
}

/**
 * The fields a loaded event opens with: the occurrence `seedFrom` names, at
 * the series' length, where the event is a series; the event's own times
 * otherwise, a series that lost its rule on another device included (it
 * opens as the plain event it degrades to).
 */
export function openedFields(ev: CalendarEvent, seedFrom: string | null): ClockFields {
  if (seedFrom == null || ev.recurrence == null) return seededFields(ev.start, ev.end, ev.all_day);
  const occStart = new Date(seedFrom);
  const dur = new Date(ev.end).getTime() - new Date(ev.start).getTime();
  const occEnd = new Date(occStart.getTime() + (Number.isFinite(dur) ? dur : 0));
  // All-day: the (exclusive) end maps back to the last inclusive day, else
  // the editor shows one day too many (see the shared allDayFormEndDate).
  return Number.isNaN(occStart.getTime())
    ? { ...bothOnClocks(DEVICE_CLOCK), start: NO_FIELD, end: NO_FIELD }
    : seededFields(occStart.toISOString(), occEnd.toISOString(), ev.all_day);
}

/** What the editor holds that decides how the core reads an event's zones. */
export interface EditorZoneSetting {
  /** A stored event is edited (not a new one nor a file's). */
  editing: boolean;
  /** The stored event the editor loaded: for a row of a series, the series. */
  original: CalendarEvent | null;
  /** The appointment read from a file, where the editor holds one. */
  imported: ImportedEvent | null;
  /** The editor opened at one occurrence of a series. */
  isOccurrence: boolean;
  /** That occurrence's instant, `null` where it opened at none. */
  occurrence: string | null;
  /** The scope the editor opened with, `null` where the form chooses it. */
  initialScope: EditScope | null | undefined;
  /** The scope as it stands. */
  editScope: EditScope;
  /** The fields are only shown: someone else's meeting, a calendar Aperio
   *  cannot write to, or a file's invitation the calendar keeps as sent. */
  fieldsLocked: boolean;
  /** The answers the zone choices applied in this session, as one. */
  zoneAnswer: ZoneAnswer | null;
}

/** How the editor stands towards the core's answers about its zones. */
export interface EditorZoneSetup {
  /** The core reads the form as an occurrence of a series: one of a series
   *  still repeating, or one the provider keeps as its own row, however it
   *  opened (search opens such a row at no slot). An
   *  occurrence of a series that lost its rule on another device reads as
   *  the plain event it degrades to. */
  isOccurrence: boolean;
  /** The row of the table in "Wo die Auswahl erscheint" the form stands on,
   *  for a form held back. */
  editing: ZoneEditing;
  /** "Nur dieser Termin": the form carries its series' rule, which its save
   *  never writes (an occurrence owns none), so the rule's words and its end
   *  day stay on the series' zone and kind as the row opened, whatever the
   *  occurrence's own edges stand on and whether it is given times. Its
   *  invitations go the series' way. */
  onlyTheOccurrence: boolean;
  /** The core does not answer this form yet (2g): it stands on the clock its
   *  old path gives it, with nothing to choose or read. */
  heldBack: boolean;
  /** What the core reads of the editor. */
  editor: EventZoneEditor;
  /** What something stored is measured against (138a): the start it opened
   *  with — for a row of a series the occurrence's — or the one an answer
   *  gave it; something new and a file's appointment against none. */
  baselineStart: string | null;
}

/**
 * How the editor stands towards the core's answers. A form only shown is
 * asked too, on the event's clocks with its zones to read (H1, as the
 * desktop since 2g-2a), and "Nur dieser Termin" on the occurrence's own row
 * (T9), with pickers where its calendar keeps an occurrence's zone and lines
 * to read with the reason where it does not (E11, H6, H13; as the desktop
 * since 2g-2b). The scope chosen in the form and a whole series opened from
 * an occurrence are held back until the rest of 2g-3.
 */
export function editorZoneSetup(setting: EditorZoneSetting): EditorZoneSetup {
  const { original: ev, imported } = setting;
  // A provider's own row for one changed occurrence is that occurrence
  // however it opened: search opens it by its own id at no slot, and its save
  // writes it in place as "Nur dieser Termin" all the same. The desktop reads
  // such a row as an occurrence too (`isSeriesOccurrence`). It has no rule,
  // so the phone's form offers it no other scope: the scope it saves with is
  // the one it stands on.
  const override = ev != null && isProviderOverride(ev);
  const isOccurrence = override || (setting.isOccurrence && ev?.recurrence != null);
  const editing =
    zoneEditingFor({
      isEdit: setting.editing,
      isOccurrence,
      repeats: !!(ev?.recurrence?.rrule ?? imported?.recurrence?.rrule)?.trim(),
      scope: setting.initialScope ?? (override ? setting.editScope : null),
      imported: imported != null,
      // The row of a form only shown would be none: it is never held back.
      readOnly: false,
    }) ?? 'new';
  const heldBack =
    !setting.fieldsLocked &&
    (editing === 'scope-in-form' || (isOccurrence && editing === 'series'));
  return {
    isOccurrence,
    editing,
    onlyTheOccurrence: (setting.isOccurrence || override) && setting.editScope === 'occurrence',
    heldBack,
    // The scope as it stands: what the form edits of an occurrence's series;
    // the core reads it only for an occurrence.
    editor: {
      isEdit: setting.editing,
      isOccurrence,
      scope: isOccurrence ? setting.editScope : 'series',
      imported: imported != null,
      readOnly: setting.fieldsLocked,
    },
    baselineStart: setting.editing
      ? (setting.zoneAnswer?.start ??
        (setting.isOccurrence && setting.occurrence != null
          ? setting.occurrence
          : (ev?.start ?? null)))
      : null,
  };
}

/** What the form holds that the core reads, as it stands or as a switch, a
 *  pick or an answer is about to leave it. */
export interface EditorZoneValues {
  calendars: readonly Calendar[];
  calendarId: string;
  /** The rule the form holds; `null` or blank for none. */
  rrule: string | null;
  allDay: boolean;
  /** The device's zone as its runtime reports it. */
  deviceZone: string | null;
  fields: ClockFields;
  state: EventZoneState;
}

/** The form as the core reads it; `null` for a form held back. */
export function editorZoneFormOf(
  setting: EditorZoneSetting,
  values: EditorZoneValues,
): EventZoneForm | null {
  const setup = editorZoneSetup(setting);
  if (setup.heldBack) return null;
  const { original, imported } = setting;
  // The row the core reads as opened: the stored event — for a row of a
  // series, the series this editor loads — or a file's appointment; none for
  // a new event.
  const opened = openedZoneRow(setting.editing ? original : imported);
  const { state } = values;
  return eventZoneFormOf({
    editor: setup.editor,
    opened,
    calendar: calendarZoneFacts(values.calendars.find((c) => c.id === values.calendarId)),
    rrule: values.rrule,
    allDay: values.allDay,
    // Another calendar than the one the event opened in; an appointment
    // from a file comes from none, so its zone counts as moved (136a).
    calendarMoved:
      imported != null || (original != null && values.calendarId !== original.calendar_id),
    device: deviceZoneFacts(values.deviceZone, [
      opened?.tzid,
      opened?.end_tzid,
      state.start.chosen?.tzid,
      state.end.chosen?.tzid,
      state.ruleClock?.tzid,
      state.tookDefault?.tzid,
    ]),
    fields: values.fields,
    baselineStart: setup.baselineStart,
    state,
  });
}

/**
 * The master as the EDITED OCCURRENCE looked, for the carry's "what changed"
 * and the update a series invited by file offers.
 *
 * `master` is the series here — for any occurrence that is not a provider
 * override, `editEventWithScope` navigates with `seriesIdOf(ev)` and the
 * editor loads that — so its start is the series' DTSTART, weeks or months
 * before the occurrence on screen. Handed to the carry as the "before",
 * every occurrence edit therefore looked like a move of both start and end,
 * and the copies had those instants written onto them even when the user
 * had only renamed the appointment.
 */
export function occurrenceBefore(master: CalendarEvent, occurrenceIso: string): CalendarEvent {
  const duration = Math.max(0, new Date(master.end).getTime() - new Date(master.start).getTime());
  const startMs = new Date(occurrenceIso).getTime();
  if (!Number.isFinite(startMs)) return master;
  return {
    ...master,
    start: new Date(startMs).toISOString(),
    end: new Date(startMs + duration).toISOString(),
  };
}

/** The zones "Nur dieser Termin" writes, in place or carved out: the core's
 *  (`SavedZones`) — the row's as read while untouched, the series' on an
 *  expanded occurrence and its own on an exception (T9), else the ones
 *  picked. A form held back keeps the row's. Mirrors the desktop. */
export function occurrenceZonesOf(
  saved: SavedZones | null,
  row: CalendarEvent,
  allDay: boolean,
): { tzid: string | null; end_tzid: string | null } {
  return saved !== null
    ? { tzid: saved.tzid, end_tzid: saved.end_tzid }
    : occurrenceZonesToSave({ row, allDay, openedAllDay: row.all_day });
}

/**
 * After "Nur dieser Termin" was written in place: the occurrence as it was
 * before, and the update a series invited by file offers its guests (stage
 * 7, E14).
 *
 * `before` is the override itself, or the series at the slot
 * (`occurrenceBefore`). The update carries the row the editor loaded
 * (`original`), the override itself or the series row: the slot's row keeps
 * the master's id with the slot's times, which would be sent as a series
 * starting there (review round 8). The zones the save wrote count against
 * the row's, so a change of the zone alone is offered too (E14). Nothing
 * where the change left the series (an occurrence Exchange detached is a
 * meeting of its own). Mirrors the desktop.
 */
export function occurrenceInPlaceFollowUp(args: {
  original: CalendarEvent;
  slot: string;
  landed: CalendarEvent;
  written: { tzid: string | null; end_tzid: string | null };
}): { before: CalendarEvent; followUp: InvitationSendOffer<CalendarEvent> | null } {
  const { original, slot, landed } = args;
  const before = isProviderOverride(original) ? original : occurrenceBefore(original, slot);
  return {
    before,
    // A guest taken off this occurrence alone gets its cancellation first.
    followUp: occurrenceUpdateOffer(
      landed,
      before,
      isSeriesOccurrence(landed),
      original,
      slot,
      args.written,
    ),
  };
}

/** What the core shows of `asked`, the form as the core reads it
 *  (`editorZoneFormOf`); for a form held back, its clock `heldBack` and
 *  nothing to choose or read. */
export function editorZoneView(
  asked: EventZoneForm | null,
  heldBack: FieldClock | null,
): EventZoneView {
  if (heldBack !== null) return heldBackZoneView(heldBack);
  return (asked && eventZoneView(asked)) ?? HELD_BACK_ZONE_VIEW;
}

/** The zone in effect at an edge as its button and its line name it, from
 *  the offsets of the zones at its instant; `null` without them. */
export function edgeZoneEntry(
  view: EventZoneView,
  edge: ZoneEdge,
  offsets: ZoneOffsets | null,
  t: Translate,
): string | null {
  return offsets === null ? null : zoneChoiceEntry(view[edge].zone, offsets, t, view.kind);
}

/** An edge's zone as a line to read, where the core shows it only (H4, 21a,
 *  H1); `null` where it shows none or offers a choice, or names no zone. */
export function zoneReadLine(
  edge: ZoneEdge,
  view: EventZoneView,
  entry: string | null,
  t: Translate,
): ZoneSentence | null {
  if (entry === null || view[edge].placement !== 'read_only') return null;
  return edgeReadOnlyLine(edge, entry, view.readOnly, t);
}

/** The sentences after the end time: the times on this device where the
 *  fields stand on another clock, then what the core says of the edges'
 *  zones. Mirrors the desktop. */
export function afterEndLines(
  fields: ClockFields,
  view: EventZoneView,
  deviceZone: string | null,
  language: string,
  t: Translate,
): ZoneSentence[] {
  const hint = deviceHint(fields, deviceZone, language, t);
  return [...(hint !== null ? [hint] : []), ...edgeZoneSentences(view, t)];
}

/** A day of a form only shown, written out, as the desktop writes it. */
export function readOnlyDay(dayKey: string, allDay: boolean, language: string, t: Translate): string {
  const date = new Date(`${dayKey}T00:00:00`);
  const text = Number.isNaN(date.getTime())
    ? dayKey
    : new Intl.DateTimeFormat(language, { dateStyle: 'long' }).format(date);
  return allDay ? t('dialogs.event.invitation.allDayValue', { date: text }) : text;
}

/**
 * The times of a form only shown, each a line to read, in the order they are
 * read (H1): the same labels as the editable form, naming the clock where it
 * is not the device's; each edge's zone after its time; then the times on
 * this device and what the core says of the zones, after the end's zone. An
 * all-day appointment has no times and no zones, exactly as the editable
 * form has none.
 */
export function lockedTimeLines(args: {
  fields: ClockFields;
  allDay: boolean;
  view: EventZoneView;
  deviceZone: string | null;
  /** The zone in effect at an edge as its line names it. */
  entryOf: (edge: ZoneEdge) => string | null;
  language: string;
  t: Translate;
}): ZoneSentence[] {
  const { fields, allDay, view, deviceZone, language, t } = args;
  const lines: ZoneSentence[] = [];
  for (const edge of ['start', 'end'] as const) {
    const field = fields[edge];
    const clock = edge === 'start' ? fields.startClock : fields.endClock;
    lines.push({
      label: clockFieldLabel(edge === 'start' ? 'startDate' : 'endDate', clock, deviceZone, t),
      value: readOnlyDay(field.date, allDay, language, t),
    });
    if (allDay) continue;
    lines.push({
      label: clockFieldLabel(edge === 'start' ? 'startTime' : 'endTime', clock, deviceZone, t),
      value: field.time,
    });
    const zone = zoneReadLine(edge, view, args.entryOf(edge), t);
    if (zone !== null) lines.push(zone);
  }
  return [...lines, ...afterEndLines(fields, view, deviceZone, language, t)];
}
