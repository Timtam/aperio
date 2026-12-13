import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  clockFieldLabel,
  DEFAULT_RECURRENCE_CAPABILITIES,
  deviceZoneName,
  edgeClocksOf,
  occurrenceWrite,
  onEdgeClocks,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  pickEdgeZone,
  switchEdgeZones,
  zoneChangesOf,
  zoneOffsets,
  zoneSaveRefusalText,
  zoneSaveStep,
  zoneSituationOf,
  type Calendar,
  type CalendarEvent,
  type ClockFields,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type FieldClock,
  type ImportedEvent,
  type InvitationSendOffer,
  type RuleFacts,
  type SavedZones,
  type ZoneAnswer,
  type ZoneEdge,
  type ZoneSaveStep,
  type ZoneSentence,
} from '@aperio/shared';

import i18n from '../i18n';

/**
 * "Nur dieser Termin" in the phone's event editor (DESIGN-event-time-zone.md,
 * E11, H6, H13, T9, E14; 2g-3b), as the desktop since 2g-2b: the core reads
 * the occurrence's own row, its fields stand on its clocks, with pickers
 * where the calendar keeps an occurrence's zone and lines to read with the
 * reason where it does not; the save writes the core's zones in place and
 * carved out, and an occurrence of a meeting invited by file offers the
 * update where only its zone changed. The same cases as the desktop's
 * `EventDialog.eventZones.test.tsx` ("Nur dieser Termin" on the occurrence's
 * own row) and `EventDialog.inviteByFile.test.tsx` (E14), except the scope
 * chosen in the form, which the phone holds back until 2g-3e; from what the
 * phone holds: an expanded occurrence opens the series itself at the
 * occurrence's slot, a changed one its own row, also where search opens it
 * at no slot. The phone's editor screen cannot be rendered here; what it
 * asks the core is in its module, and a pick, a switch and the save run
 * through the same shared steps the screen runs.
 */

/** The phone's module, through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const ZONES = '../../mobile/src/state/eventEditorZones';

type Translate = (key: string, values?: Record<string, unknown>) => string;
type EditScope = 'occurrence' | 'series' | 'this_and_future';
interface Setting {
  editing: boolean;
  original: CalendarEvent | null;
  imported: ImportedEvent | null;
  isOccurrence: boolean;
  occurrence: string | null;
  initialScope: EditScope | null | undefined;
  editScope: EditScope;
  fieldsLocked: boolean;
  zoneAnswer: ZoneAnswer | null;
  zoneBaseline: string | null;
}
interface Values {
  calendars: readonly Calendar[];
  calendarId: string;
  rrule: string | null;
  allDay: boolean;
  deviceZone: string | null;
  fields: ClockFields;
  state: EventZoneState;
}
type Zones = { tzid: string | null; end_tzid: string | null };
type ZonesModule = {
  editorZoneSetup: (setting: Setting) => {
    isOccurrence: boolean;
    editing: string;
    heldBack: boolean;
    onlyTheOccurrence: boolean;
  };
  editorZoneFormOf: (setting: Setting, values: Values) => EventZoneForm | null;
  editorZoneView: (asked: EventZoneForm | null, heldBack: FieldClock | null) => EventZoneView;
  openedFields: (ev: CalendarEvent, seedFrom: string | null) => ClockFields;
  zoneReadLine: (
    edge: ZoneEdge,
    view: EventZoneView,
    entry: string | null,
    t: Translate,
  ) => ZoneSentence | null;
  edgeZoneEntry: (
    view: EventZoneView,
    edge: ZoneEdge,
    offsets: ReturnType<typeof zoneOffsets> | null,
    t: Translate,
  ) => string | null;
  occurrenceZonesOf: (saved: SavedZones | null, row: CalendarEvent, allDay: boolean) => Zones;
  occurrenceInPlaceFollowUp: (args: {
    original: CalendarEvent;
    slot: string;
    landed: CalendarEvent;
    written: Zones;
  }) => { before: CalendarEvent; followUp: InvitationSendOffer<CalendarEvent> | null };
};
const zones = async () => (await import(/* @vite-ignore */ ZONES)) as ZonesModule;

const de = i18n.getFixedT('de') as unknown as Translate;

afterEach(() => {
  vi.restoreAllMocks();
});

/** Pretend the device is in Berlin, whatever zone the test machine is in. */
function deviceInBerlin() {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: 'Europe/Berlin',
  });
}

/** A calendar Aperio writes to, with what it says of an occurrence's zone. */
const calendar = (facts: Record<string, unknown> = {}, id = 'cal-work') =>
  ({
    id,
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-caldav',
    recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
    ...facts,
  }) as unknown as Calendar;
/** A second calendar, which keeps New York's zone only. */
const NEW_YORK_ONLY = calendar({ time_zones: ['America/New_York'] }, 'cal-ny');

/** A weekly series on New York's clock, Wednesdays 09:00 to 10:00, from 4
 *  November 2026 through 30 December: the row the phone opens for one of its
 *  occurrences. */
const SERIES = {
  id: 'ev-ny',
  calendar_id: 'cal-work',
  title: 'Abstimmung',
  description: null,
  location: null,
  start: '2026-11-04T14:00:00.000Z',
  end: '2026-11-04T15:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=WE;UNTIL=20261231T045959Z', exceptions: [] },
  tzid: 'America/New_York',
  end_tzid: 'America/New_York',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
/** Wednesday 25 November 2026, 09:00 in New York. */
const SLOT = '2026-11-25T14:00:00.000Z';
/** That occurrence moved to Tokyo's evening once: the provider's own row for
 *  the slot, which the phone opens by its own id. */
const TOKYO = {
  ...SERIES,
  id: 'ev-ny::rid::2026-11-25T14:00:00Z',
  start: '2026-11-25T11:00:00.000Z',
  end: '2026-11-25T12:00:00.000Z',
  recurrence: null,
  tzid: 'Asia/Tokyo',
  end_tzid: 'Asia/Tokyo',
} as unknown as CalendarEvent;
/** Why an occurrence's zone is only read where its calendar keeps none (H13). */
const NO_OCCURRENCE_ZONE =
  'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone; ändern lässt sie sich für die ganze Serie.';

/**
 * The phone's "Nur dieser Termin" opened on `row` at `slot`, with a pick, a
 * switch of the calendar or of all-day, and the save's zone step, each as the
 * screen runs it: the form asked through the module, the fields on the clocks
 * of its view. At no slot, a changed occurrence as search opens it: by its
 * own id, with no scope chosen before.
 */
async function openedAt(
  row: CalendarEvent,
  slot: string | null,
  calendars: Calendar[],
  { fieldsLocked = false }: { fieldsLocked?: boolean } = {},
) {
  const m = await zones();
  const setting: Setting = {
    editing: true,
    original: row,
    imported: null,
    isOccurrence: slot !== null,
    occurrence: slot,
    initialScope: slot === null ? undefined : 'occurrence',
    editScope: 'occurrence',
    fieldsLocked,
    zoneAnswer: null,
    zoneBaseline: null,
  };
  const seeded = m.openedFields(row, slot);
  const rrule = row.recurrence?.rrule ?? null;
  let values: Values = {
    calendars,
    calendarId: row.calendar_id,
    rrule,
    allDay: row.all_day,
    deviceZone: deviceZoneName(),
    fields: seeded,
    state: openEventZones(openedZoneRow(row)),
  };
  const reference = openedZoneReference(seeded, rrule);
  const rule: RuleFacts = {
    rrule: rrule ?? '',
    exceptions: row.recurrence?.exceptions ?? [],
    endsByDate: false,
    fromOccurrence: null,
  };
  const asked = (change: Partial<Values> = {}) => {
    const form = m.editorZoneFormOf(setting, { ...values, ...change });
    if (form === null) throw new Error('held back');
    return form;
  };
  const now = () => {
    const form = asked();
    const view = m.editorZoneView(form, null);
    return { form, view, fields: onEdgeClocks(values.fields, edgeClocksOf(view)) };
  };
  return {
    setup: m.editorZoneSetup(setting),
    now,
    /** A field's label and value, as the screen names them. */
    field(key: 'startTime' | 'endTime') {
      const { fields } = now();
      const clock = key === 'startTime' ? fields.startClock : fields.endClock;
      return {
        label: clockFieldLabel(key, clock, values.deviceZone, de),
        value: key === 'startTime' ? fields.start.time : fields.end.time,
      };
    },
    /** The line to read of an edge, its zone named as the screen names it
     *  (on the edge's own instant, so the test reads the same any day). */
    line(edge: ZoneEdge) {
      const { view, fields } = now();
      const at = fields[edge].at;
      if (at === null) throw new Error('no instant');
      return m.zoneReadLine(edge, view, m.edgeZoneEntry(view, edge, zoneOffsets(at, at), de), de);
    },
    pick(edge: ZoneEdge, zone: string) {
      const { form, fields } = now();
      const step = pickEdgeZone(form, edge, { kind: 'zone', zone }, fields, rule);
      if (step.kind !== 'picked' || step.applied === null) throw new Error(`no pick: ${step.kind}`);
      values = { ...values, state: step.applied.state, fields: step.applied.fields };
    },
    /** A switch of the calendar or of all-day (H8), as `switchedTimes`. */
    switch(change: Partial<Pick<Values, 'calendarId' | 'allDay'>>) {
      const { form, fields } = now();
      const switched = switchEdgeZones(form, zoneSituationOf(asked(change)), fields);
      values = {
        ...values,
        ...change,
        ...(switched === null ? { fields } : { state: switched.state, fields: switched.fields }),
      };
    },
    save(): { step: ZoneSaveStep; zones: Zones | null; fields: ClockFields } {
      const { form, fields } = now();
      const step = zoneSaveStep(
        form,
        zoneChangesOf({
          fields,
          reference,
          allDay: values.allDay,
          openedAllDay: row.all_day,
          rrule,
        }),
        fields,
        rule,
      );
      return {
        step,
        zones: step.kind === 'write' ? m.occurrenceZonesOf(step.saved, row, values.allDay) : null,
        fields,
      };
    },
    /** Where the save writes the occurrence. */
    write() {
      return occurrenceWrite({
        row,
        occurrence: slot,
        calendar: calendars.find((c) => c.id === row.calendar_id),
        scope: 'occurrence',
        destination: values.calendarId !== row.calendar_id ? 'another-calendar' : 'in-series',
      });
    },
  };
}

describe('the phone editor → "Nur dieser Termin" on the occurrence\'s own row (E11, H6, H13, T9)', () => {
  it("has both pickers where the calendar keeps an occurrence's zone, and writes the one picked in place (E11)", async () => {
    deviceInBerlin();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true });
    const form = await openedAt({ ...SERIES, calendar_id: keeps.id }, SLOT, [keeps]);
    expect(form.setup.heldBack).toBe(false);
    expect(form.setup.onlyTheOccurrence).toBe(true);
    // On the occurrence's own clock, not the device's (T9).
    expect(form.field('startTime')).toEqual({ label: 'Startzeit (New York)', value: '09:00' });
    expect(form.now().view.start).toMatchObject({ placement: 'picker', zone: 'America/New_York' });
    expect(form.now().view.end).toMatchObject({ placement: 'picker', zone: 'America/New_York' });
    form.pick('start', 'Europe/London');
    // The instant stays; the end goes along (E9).
    expect(form.field('startTime')).toEqual({ label: 'Startzeit (London)', value: '14:00' });
    expect(form.now().view.end.zone).toBe('Europe/London');
    const saved = form.save();
    expect(saved.step.kind).toBe('write');
    expect(saved.zones).toEqual({ tzid: 'Europe/London', end_tzid: 'Europe/London' });
    expect(form.write()).toMatchObject({ kind: 'in-place', id: 'ev-ny::rid::2026-11-25T14:00:00Z' });
  });

  it('carves it out with the zone picked where the calendar holds no changed occurrence (E6)', async () => {
    deviceInBerlin();
    const carves = calendar({ occurrence_zone: true, stores_occurrence_exceptions: false });
    const form = await openedAt(SERIES, SLOT, [carves]);
    form.pick('start', 'Europe/London');
    expect(form.write().kind).toBe('carve-out');
    expect(form.save().zones).toEqual({ tzid: 'Europe/London', end_tzid: 'Europe/London' });
  });

  it("opens a changed occurrence on its own zone, not the series', and writes a pick through its own id", async () => {
    deviceInBerlin();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true });
    const form = await openedAt(TOKYO, SLOT, [keeps]);
    expect(form.now().view.start).toMatchObject({ placement: 'picker', zone: 'Asia/Tokyo' });
    expect(form.field('startTime').value).toBe('20:00');
    form.pick('start', 'Europe/London');
    expect(form.write()).toMatchObject({ kind: 'in-place', id: 'ev-ny::rid::2026-11-25T14:00:00Z' });
    const saved = form.save();
    expect(saved.zones).toEqual({ tzid: 'Europe/London', end_tzid: 'Europe/London' });
    // The instant stays.
    expect(saved.fields.start.at).toBe('2026-11-25T11:00:00.000Z');
  });

  it('carves it out into another calendar with pickers, and refuses a zone that calendar cannot store', async () => {
    deviceInBerlin();
    const series = { ...SERIES, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' } as CalendarEvent;
    const form = await openedAt(series, SLOT, [calendar(), NEW_YORK_ONLY]);
    expect(form.now().view.start.placement).not.toBe('picker');
    form.switch({ calendarId: 'cal-ny' });
    // A single there: its zones can be chosen (H6 asks only the calendar it
    // stays in).
    expect(form.now().view.start).toMatchObject({ placement: 'picker', zone: 'Europe/Berlin' });
    expect(form.write().kind).toBe('carve-out');
    const refused = form.save();
    expect(refused.step.kind).toBe('refused');
    if (refused.step.kind !== 'refused') return;
    expect(
      zoneSaveRefusalText({
        fields: refused.fields,
        refusal: refused.step.refusal,
        readOnly: refused.step.readOnly,
        language: 'de',
        t: de,
      }),
    ).toBe('Dieser Kalender kann die Zeitzone Berlin nicht speichern. Wähle eine andere Zeitzone oder einen anderen Kalender.');
    form.pick('start', 'America/New_York');
    const saved = form.save();
    expect(saved.zones).toEqual({ tzid: 'America/New_York', end_tzid: 'America/New_York' });
    expect(saved.fields.start.at).toBe(SLOT);
  });

  it("shows the series' zone to read with the reason and the way out where the calendar keeps none of an occurrence (H6, H13)", async () => {
    deviceInBerlin();
    const form = await openedAt(SERIES, SLOT, [calendar()]);
    expect(form.now().view.start.placement).toBe('read_only');
    expect(form.now().view.end.placement).toBe('read_only');
    expect(form.field('startTime')).toEqual({ label: 'Startzeit (New York)', value: '09:00' });
    // The zones named are the series' own, not the device's.
    const entry = 'New York, Amerika, UTC−05:00';
    expect(form.line('start')).toEqual({
      label: 'Zeitzone Beginn',
      value: `${entry}. ${NO_OCCURRENCE_ZONE}`,
    });
    expect(form.line('end')).toEqual({ label: 'Zeitzone Ende', value: `${entry}. ${NO_OCCURRENCE_ZONE}` });
    // Carved out where the calendar holds no changed occurrence: the single
    // that takes its place keeps the zones it stood on (E6, T9).
    expect(form.write().kind).toBe('carve-out');
    expect(form.save().zones).toEqual({ tzid: 'America/New_York', end_tzid: 'America/New_York' });
  });

  it('reads a changed occurrence search opens at no slot as "Nur dieser Termin" too, as the desktop does (H13)', async () => {
    deviceInBerlin();
    // Keeps no zone of a changed occurrence, as Exchange: the row the
    // provider sent is written through its own id all the same.
    const form = await openedAt(TOKYO, null, [calendar()]);
    expect(form.setup).toMatchObject({
      isOccurrence: true,
      editing: 'occurrence',
      heldBack: false,
      onlyTheOccurrence: true,
    });
    expect(form.now().view.start).toMatchObject({ placement: 'read_only', zone: 'Asia/Tokyo' });
    expect(form.now().view.readOnly).toBe('occurrence');
    expect(form.field('startTime')).toEqual({ label: 'Startzeit (Tokyo)', value: '20:00' });
    expect(form.line('start')).toEqual({
      label: 'Zeitzone Beginn',
      value: `Tokyo, Asien, UTC+09:00. ${NO_OCCURRENCE_ZONE}`,
    });
    // Written in place through its own id, on the zones it has.
    expect(form.write()).toMatchObject({ kind: 'in-place', id: TOKYO.id });
    expect(form.save().zones).toEqual({ tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' });
  });

  it('has the pickers for it where its calendar keeps an occurrence\'s zone', async () => {
    deviceInBerlin();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true });
    const form = await openedAt(TOKYO, null, [keeps]);
    expect(form.setup).toMatchObject({ isOccurrence: true, editing: 'occurrence', onlyTheOccurrence: true });
    expect(form.now().view.start).toMatchObject({ placement: 'picker', zone: 'Asia/Tokyo' });
    form.pick('start', 'Europe/London');
    expect(form.save().zones).toEqual({ tzid: 'Europe/London', end_tzid: 'Europe/London' });
  });

  it('carves one search opens out into another calendar with pickers, and refuses a zone that calendar cannot store', async () => {
    deviceInBerlin();
    const form = await openedAt(TOKYO, null, [calendar(), NEW_YORK_ONLY]);
    form.switch({ calendarId: 'cal-ny' });
    expect(form.setup.editing).toBe('occurrence');
    expect(form.now().view.start).toMatchObject({ placement: 'picker', zone: 'Asia/Tokyo' });
    expect(form.write().kind).toBe('carve-out');
    expect(form.save().step.kind).toBe('refused');
    form.pick('start', 'America/New_York');
    const saved = form.save();
    expect(saved.zones).toEqual({ tzid: 'America/New_York', end_tzid: 'America/New_York' });
    expect(saved.fields.start.at).toBe(TOKYO.start);
  });

  it("shows one search opens in someone else's meeting to read, as a form only shown (H1)", async () => {
    deviceInBerlin();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true });
    const form = await openedAt(TOKYO, null, [keeps], { fieldsLocked: true });
    expect(form.setup).toMatchObject({ isOccurrence: true, editing: 'occurrence', heldBack: false });
    expect(form.now().view.start).toMatchObject({ placement: 'read_only', zone: 'Asia/Tokyo' });
    expect(form.now().view.readOnly).toBe('fixed');
    expect(form.field('startTime')).toEqual({ label: 'Startzeit (Tokyo)', value: '20:00' });
  });

  it("keeps the row's zones where the form is held back, and none where it is all-day", async () => {
    const { occurrenceZonesOf } = await zones();
    expect(occurrenceZonesOf(null, SERIES, false)).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
    expect(occurrenceZonesOf(null, SERIES, true)).toEqual({ tzid: null, end_tzid: null });
  });

  it("takes this device's zone where an occurrence opened all-day is given times (E1)", async () => {
    deviceInBerlin();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true });
    const days = {
      ...SERIES,
      all_day: true,
      start: '2026-11-04T00:00:00.000Z',
      end: '2026-11-05T00:00:00.000Z',
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent;
    const form = await openedAt(days, '2026-11-25T00:00:00.000Z', [keeps]);
    expect(form.now().view.start.placement).toBe('none');
    form.switch({ allDay: false });
    expect(form.now().view.start).toMatchObject({ placement: 'picker', zone: 'Europe/Berlin' });
    expect(form.save().zones).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });
});

describe('the phone editor → one occurrence of a meeting invited by file (E14)', () => {
  /** A weekly meeting the account invites to by file, Mondays 10:00 in
   *  Berlin: the series the phone opens for one of its occurrences. */
  const MEETING = {
    ...SERIES,
    id: 'S:SERIES',
    calendar_id: 'cal-dav',
    start: '2026-12-07T09:00:00.000Z',
    end: '2026-12-07T10:00:00.000Z',
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
    attendees: ['ana@example.org'],
    invites_by_file: true,
  } as unknown as CalendarEvent;
  /** Monday 14 December 2026, 10:00 in Berlin. */
  const MONDAY = '2026-12-14T09:00:00.000Z';
  /** The occurrence as the provider answers the write in place. */
  const landed = (written: Zones) =>
    ({
      ...MEETING,
      id: 'S:SERIES::rid::2026-12-14T09:00:00Z',
      start: MONDAY,
      end: '2026-12-14T10:00:00.000Z',
      recurrence: null,
      ...written,
    }) as unknown as CalendarEvent;

  it('offers the update where only its zone changed', async () => {
    deviceInBerlin();
    const { occurrenceInPlaceFollowUp } = await zones();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true }, 'cal-dav');
    const form = await openedAt(MEETING, MONDAY, [keeps]);
    form.pick('start', 'Asia/Tokyo');
    const written = form.save().zones;
    if (written === null) throw new Error('nothing written');
    expect(written).toEqual({ tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' });
    const { before, followUp } = occurrenceInPlaceFollowUp({
      original: MEETING,
      slot: MONDAY,
      landed: landed(written),
      written,
    });
    // The occurrence as it was: the series at the slot, on its zone.
    expect(before).toMatchObject({ start: MONDAY, tzid: 'Europe/Berlin' });
    // The update carries the series row the phone loaded (review round 8).
    expect(followUp).toEqual({ event: MEETING, offer: 'update' });
  });

  it('offers nothing where nothing changed', async () => {
    deviceInBerlin();
    const { occurrenceInPlaceFollowUp } = await zones();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true }, 'cal-dav');
    const form = await openedAt(MEETING, MONDAY, [keeps]);
    const written = form.save().zones;
    if (written === null) throw new Error('nothing written');
    expect(written).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    expect(
      occurrenceInPlaceFollowUp({ original: MEETING, slot: MONDAY, landed: landed(written), written })
        .followUp,
    ).toBeNull();
  });

  /** That Monday moved to Tokyo's evening once: the provider's own row. */
  const MOVED = {
    ...MEETING,
    id: 'S:SERIES::rid::2026-12-14T09:00:00Z',
    start: '2026-12-14T11:00:00.000Z',
    end: '2026-12-14T12:00:00.000Z',
    recurrence: null,
    tzid: 'Asia/Tokyo',
    end_tzid: 'Asia/Tokyo',
  } as unknown as CalendarEvent;

  it('offers a changed occurrence itself where only its zone changed', async () => {
    deviceInBerlin();
    const { occurrenceInPlaceFollowUp } = await zones();
    const keeps = calendar({ occurrence_zone: true, stores_occurrence_exceptions: true }, 'cal-dav');
    const form = await openedAt(MOVED, MONDAY, [keeps]);
    form.pick('start', 'Europe/London');
    const written = form.save().zones;
    if (written === null) throw new Error('nothing written');
    const landedHere = { ...MOVED, ...written } as CalendarEvent;
    const { before, followUp } = occurrenceInPlaceFollowUp({
      original: MOVED,
      slot: MONDAY,
      landed: landedHere,
      written,
    });
    // The occurrence as it was is the row itself, not the series at the slot.
    expect(before).toBe(MOVED);
    expect(followUp).toEqual({ event: MOVED, offer: 'update' });
    // Untouched, nothing.
    const untouched = (await openedAt(MOVED, MONDAY, [keeps])).save().zones;
    if (untouched === null) throw new Error('nothing written');
    expect(
      occurrenceInPlaceFollowUp({ original: MOVED, slot: MONDAY, landed: MOVED, written: untouched })
        .followUp,
    ).toBeNull();
  });

  it('offers nothing for one search opens, where its calendar keeps no zone of an occurrence (H13)', async () => {
    deviceInBerlin();
    const { occurrenceInPlaceFollowUp } = await zones();
    // As Exchange: no zone of a changed occurrence written, so none to pick.
    const form = await openedAt(MOVED, null, [calendar({}, 'cal-dav')]);
    expect(form.now().view.start.placement).toBe('read_only');
    expect(() => form.pick('start', 'Europe/London')).toThrow();
    const written = form.save().zones;
    if (written === null) throw new Error('nothing written');
    expect(written).toEqual({ tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' });
    const write = form.write();
    if (write.kind !== 'in-place') throw new Error(write.kind);
    expect(
      occurrenceInPlaceFollowUp({ original: MOVED, slot: write.occurrence, landed: MOVED, written })
        .followUp,
    ).toBeNull();
  });
});
