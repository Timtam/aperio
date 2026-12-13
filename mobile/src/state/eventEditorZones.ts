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
  isProviderOverride,
  isSeriesOccurrence,
  occurrenceAsAnswered,
  occurrenceRepeatLine,
  occurrenceUpdateOffer,
  openedZoneRow,
  repeatLeftBehind,
  ruleStartDayOf,
  seriesDayKey,
  seriesTimesFromOccurrenceEdit,
  seriesZoneOf,
  switchScopeZones,
  timeInput,
  zoneChoiceEntry,
  type Calendar,
  type CalendarEvent,
  type ClockField,
  type ClockFields,
  type EventZoneEditor,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type FieldClock,
  type FromOccurrence,
  type ImportedEvent,
  type InvitationSendOffer,
  type RuleFrames,
  type RuleSetAt,
  type SeriesFromOccurrence,
  type SummaryRenderContext,
  type ZoneAnswer,
  type ZoneApplied,
  type ZoneEdge,
  type ZoneOffsets,
  type ZoneSentence,
  type ZoneUnanswered,
} from '@aperio/shared';

/**
 * What the phone's event editor asks the core about an event's zones, and
 * the lines it reads of them, apart from React: the editor screen cannot be
 * rendered under the tests, so what it asks and shows is tested here
 * (`src/state/eventEditorZones.phone.test.ts`; "Nur dieser Termin" in
 * `src/state/eventEditorOccurrence.phone.test.ts`, "Diesen und alle
 * folgenden" in `src/state/eventEditorFollowing.phone.test.ts`, the whole
 * series opened from an occurrence in
 * `src/state/eventEditorWholeSeries.phone.test.ts`, and the scope chosen in
 * the form, a switch, in `src/state/eventEditorScope.phone.test.ts`). Which
 * of these lines the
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
 * opens on the plain event's times; "Diesen und alle folgenden" and the
 * whole series of it refuse, H15, `seriesGone`).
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
  /** The scope as it stands, asked before the editor opened or chosen in
   *  the form: the core reads it as it stands either way (2g-3e). */
  editScope: EditScope;
  /** The fields are only shown: someone else's meeting, a calendar Aperio
   *  cannot write to, or a file's invitation the calendar keeps as sent. */
  fieldsLocked: boolean;
  /** The answers the zone choices applied in this session, as one. */
  zoneAnswer: ZoneAnswer | null;
  /** Where the last answer of the core put the start the fields hold
   *  (`ZoneApplied.baselineStart`): the series' new start, or the
   *  occurrence's new place where the whole series opened from one of its
   *  occurrences. `null` while no answer moved it. */
  zoneBaseline: string | null;
}

/** How the editor stands towards the core's answers about its zones. */
export interface EditorZoneSetup {
  /** The core reads the form as an occurrence of a series: one of a series
   *  still repeating, or one the provider keeps as its own row, however it
   *  opened (search opens such a row at no slot). An occurrence of a series
   *  that lost its rule on another device reads as the plain event it
   *  degrades to; its scope refuses (`seriesGone`). */
  isOccurrence: boolean;
  /** "Nur dieser Termin": the form carries its series' rule, which its save
   *  never writes (an occurrence owns none), so the rule's words and its end
   *  day stay on the series' zone and kind as the row opened, whatever the
   *  occurrence's own edges stand on and whether it is given times. Its
   *  invitations go the series' way. */
  onlyTheOccurrence: boolean;
  /** The whole series opened from one of its occurrences: its fields stand
   *  on the occurrence, its save writes the series (2g-2c). */
  wholeSeries: boolean;
  /** What the rule of the whole series opened from an occurrence is read
   *  against: the series' own start as the answers leave it. Never a
   *  changed occurrence on the phone: a provider's own row always opens as
   *  "Nur dieser Termin". `null` for every other form. */
  fromOccurrence: FromOccurrence | null;
  /** H15: an occurrence of a series that lost its rule on another device,
   *  opened as "Diesen und alle folgenden" or as the whole series. Its zone
   *  buttons and its save say so and write nothing (`seriesGoneRefusal`),
   *  as the desktop's `seriesOfOccurrence === 'gone'`. */
  seriesGone: boolean;
  /** What the core reads of the editor. */
  editor: EventZoneEditor;
  /** What something stored is measured against (138a): the start it opened
   *  with — for a row of a series the occurrence's — or the one an answer
   *  put the fields at; something new and a file's appointment against
   *  none. */
  baselineStart: string | null;
}

/**
 * How the editor stands towards the core's answers. A form only shown is
 * asked too, on the event's clocks with its zones to read (H1, as the
 * desktop since 2g-2a), "Nur dieser Termin" on the occurrence's own row
 * (T9), with pickers where its calendar keeps an occurrence's zone and lines
 * to read with the reason where it does not (E11, H6, H13; as the desktop
 * since 2g-2b), and the whole series opened from an occurrence on the
 * occurrence, measured against where the answers put it (as the desktop
 * since 2g-2c). The scope chosen in the form is asked as the scope it
 * stands on (2g-3e, as the desktop since 2g-2d): nothing is held back.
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
  const wholeSeries = isOccurrence && !override && setting.editScope === 'series';
  return {
    isOccurrence,
    onlyTheOccurrence: (setting.isOccurrence || override) && setting.editScope === 'occurrence',
    wholeSeries,
    fromOccurrence:
      wholeSeries && ev?.recurrence?.rrule
        ? { seriesStart: setting.zoneAnswer?.start ?? ev.start, changed: false }
        : null,
    // A series without a rule, opened at a slot it no longer has: nothing to
    // split or to rewrite from there. Not before it loaded, nor for a
    // provider's own row, which has no rule by nature, nor for a form only
    // shown. The scope as it stands, as the desktop reads it.
    seriesGone:
      setting.editing &&
      setting.isOccurrence &&
      ev != null &&
      !override &&
      !ev.recurrence?.rrule &&
      !setting.fieldsLocked &&
      (setting.editScope === 'this_and_future' || setting.editScope === 'series'),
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
      ? (setting.zoneBaseline ??
        (setting.isOccurrence && setting.occurrence != null
          ? setting.occurrence
          : (ev?.start ?? null)))
      : null,
  };
}

/** What the zone buttons and the save say where the series an occurrence
 *  opened from no longer repeats (H15), named by its stored title as the
 *  desktop names it; `null` elsewhere. */
export function seriesGoneRefusal(setting: EditorZoneSetting, t: Translate): string | null {
  return editorZoneSetup(setting).seriesGone && setting.original != null
    ? t('dialogs.event.thisAndFutureNotRepeating', { title: setting.original.title })
    : null;
}

/** What a pick says of the start it moved: the series' own on its own form;
 *  for the whole series opened from an occurrence the event's, with the day
 *  the series now starts on where an answer moved it. Mirrors the desktop. */
export function pickSubject(
  setup: EditorZoneSetup,
  shownKind: EventZoneView['kind'],
  applied: ZoneApplied,
  allDay: boolean,
): { subject: 'series' | 'event'; ruleDay: string | null } {
  return {
    subject: shownKind === 'series' && !setup.wholeSeries ? 'series' : 'event',
    ruleDay:
      setup.wholeSeries && applied.answer !== null
        ? seriesDayKey(applied.answer.start, applied.state.ruleClock?.tzid ?? null, allDay)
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

/** The form as the core reads it. */
export function editorZoneFormOf(
  setting: EditorZoneSetting,
  values: EditorZoneValues,
): EventZoneForm {
  const setup = editorZoneSetup(setting);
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

/**
 * The whole series opened at its occurrence `slot`, as an edit of that
 * occurrence carries onto it (`SeriesFromOccurrence`): `series` as the
 * answers leave it (`seriesAsAnswered`), or the series from a cut where
 * "this and all following" from the first occurrence rewrites it
 * (`seriesFromCut`); and the occurrence where the answers put it
 * (`occurrenceAsAnswered`), from the slot at the series' length
 * (`occurrenceBefore`). The phone opens the series itself, never the
 * occurrence's row, so the occurrence is always the series' own at the slot.
 * Mirrors the desktop (2g-2c, 2g-3d).
 */
export function seriesFromSlot(args: {
  series: CalendarEvent;
  original: CalendarEvent;
  slot: string;
  baseline: string | null;
  allDay: boolean;
  startClock: FieldClock;
}): SeriesFromOccurrence {
  return {
    series: args.series,
    occurrence: occurrenceAsAnswered(occurrenceBefore(args.original, args.slot), args.baseline),
    allDay: args.allDay,
    startClock: args.startClock,
  };
}

/**
 * The day the repeat field derives the parts a rule leaves to its start
 * from (a monthly or yearly day it does not name, the end it offers), as
 * the desktop reads it (`ruleStartDayOf`): the form's start date where the
 * rule is written from it, the series' own start where the whole series
 * opened from an occurrence writes it there, and where no frame reads it
 * the start it is noted at: on the series' clock (`zone`), on this
 * device's days where the form's kind is not the series' (TODO.md B14).
 * The desktop also reads the noted start for any occurrence, whose row may
 * carry no rule; the phone opens the series itself, so an occurrence's rule
 * is the stored one, and a series that lost it (H15) is the single event
 * its fields show, read from them. `null` frames where none reads the
 * rule.
 */
export function editorRuleStartDay(args: {
  editing: boolean;
  original: CalendarEvent | null;
  occurrence: string | null;
  frames: RuleFrames | null;
  ruleSetAt: RuleSetAt | null;
  fields: ClockFields;
  allDay: boolean;
  zone: string | null;
}): string {
  const { original } = args;
  if (!args.editing || !original) return args.fields.start.date;
  return ruleStartDayOf({
    frames: args.frames,
    ruleSetAt: args.ruleSetAt,
    opened: args.occurrence ?? original.start,
    fieldsDate: args.fields.start.date,
    readsNoted: !!original.recurrence?.rrule,
    allDay: args.allDay,
    seriesAllDay: original.all_day ?? false,
    zone: args.zone,
  });
}

/**
 * The series' times a save of the whole series opened from an occurrence
 * writes: the edit of the fields read against the occurrence and carried
 * onto `series` (`seriesFromSlot`). Mirrors the desktop (2g-2c).
 */
export function occurrenceEditTimes(args: {
  series: CalendarEvent;
  original: CalendarEvent;
  slot: string;
  baseline: string | null;
  edited: { start: string; end: string };
  allDay: boolean;
  startClock: FieldClock;
}): { start: string; end: string } {
  const from = seriesFromSlot(args);
  return seriesTimesFromOccurrenceEdit(
    from.series,
    seriesZoneOf(from.series),
    from.occurrence,
    args.edited,
    from.allDay,
    from.startClock,
  );
}

/** What the core shows of `asked`, the form as the core reads it
 *  (`editorZoneFormOf`): where an instant is not RFC 3339, both edges on
 *  this device's clock with nothing to choose or read, and the save refuses
 *  the times. Mirrors the desktop. */
export function editorZoneView(asked: EventZoneForm): EventZoneView {
  return eventZoneView(asked) ?? HELD_BACK_ZONE_VIEW;
}

/**
 * "Anwenden auf" set to `next` (2g-3e), as the desktop's `onScopeChange`
 * makes it (H8, H11): the core moves the zones and the fields onto the row
 * and the clocks of the scope chosen, from the fields as shown (`shown`;
 * `values` and `setting` as the form stands). Leaving the whole series takes its answers
 * back where the form kept itself as it stood before the first
 * (`unanswered`): `back` is that, which the screen puts back — the fields as
 * they were shown, the rule, its deletions, the start it was set at, the
 * answers and what the save measures against — and its picks stay for a way
 * back. `view` is what the scope chosen shows of the form the switch leaves,
 * for the one sentence it says (H12, `zoneScopeAnnouncement`). `setsTimes`
 * says whether the screen writes the switched zones and fields: where the
 * answers come back, and where the form was changed since it loaded. An
 * untouched form (`untouched`) keeps what it loaded, so it still reads as
 * untouched (the private reminders that land later move its baseline, and
 * "Einladung senden" sends without saving first); its fields are read on
 * the clocks of the scope chosen, keeping their instants. `repeatLeft`
 * says whether "Nur dieser Termin" is chosen with a rule the series does not
 * have, changed under another scope: it stays in the form for a switch back,
 * and the sentence says it does not apply here (H17,
 * `scopeSwitchAnnouncement`), also where the times cannot be read. Mirrors
 * the desktop's `onScopeChange`. `switched` is `null` where an instant is
 * not RFC 3339: the save refuses the times then.
 */
export function editorScopeSwitch(args: {
  setting: EditorZoneSetting;
  values: EditorZoneValues;
  /** The fields as shown, on the clocks the view names. */
  shown: ClockFields;
  next: EditScope;
  unanswered: ZoneUnanswered | null;
  /** The form stands as it loaded. */
  untouched: boolean;
}): ReturnType<typeof switchScopeZones> & {
  view: EventZoneView | null;
  setsTimes: boolean;
  repeatLeft: boolean;
} {
  const { setting, values, next, unanswered } = args;
  const to: EditorZoneSetting = { ...setting, editScope: next };
  const { switched, back } = switchScopeZones({
    from: editorZoneFormOf(setting, values),
    toWith: (rrule) => editorZoneFormOf(to, { ...values, rrule }),
    rrule: values.rrule,
    fields: args.shown,
    unanswered,
  });
  const repeatLeft =
    editorZoneSetup(to).onlyTheOccurrence &&
    setting.original != null &&
    repeatLeftBehind(setting.original, back?.rrule ?? values.rrule);
  if (switched === null) return { switched, back, view: null, setsTimes: false, repeatLeft };
  const after: EditorZoneSetting =
    back === null ? to : { ...to, zoneAnswer: back.zoneAnswer, zoneBaseline: back.zoneBaseline };
  return {
    switched,
    back,
    repeatLeft,
    setsTimes: back !== null || !args.untouched,
    view: editorZoneView(
      editorZoneFormOf(after, {
        ...values,
        rrule: back === null ? values.rrule : back.rrule,
        state: switched.state,
        fields: switched.fields,
      }),
    ),
  };
}

/** The repeat under "Nur dieser Termin" as a line to read (H14, H18, H19,
 *  `occurrenceRepeatLine`), on the series the phone holds: `null` in any
 *  other scope, and for a row its provider changed. Mirrors the desktop. */
export function editorRepeatLine(
  setting: EditorZoneSetting,
  context: SummaryRenderContext,
): string | null {
  if (!editorZoneSetup(setting).onlyTheOccurrence || setting.original == null) return null;
  return occurrenceRepeatLine(setting.original, context);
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
