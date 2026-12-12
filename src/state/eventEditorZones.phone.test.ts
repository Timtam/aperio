import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  DEFAULT_RECURRENCE_CAPABILITIES,
  deviceZoneName,
  edgeClocksOf,
  eventZoneView,
  HELD_BACK_ZONE_VIEW,
  importedRule,
  onEdgeClocks,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  zoneChangesOf,
  zoneChoiceEntry,
  zoneOffsets,
  zoneSaveRefusalText,
  zoneSaveStep,
  type Calendar,
  type CalendarEvent,
  type ClockFields,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type ImportedEvent,
  type ZoneAnswer,
  type ZoneEdge,
  type ZoneSentence,
} from '@aperio/shared';

import i18n from '../i18n';

/**
 * A form the phone's event editor only shows stands on the event's clocks
 * (DESIGN-event-time-zone.md, H1, 2g-3a): someone else's meeting, an
 * appointment on a calendar Aperio cannot write to, and a file's invitation
 * the calendar keeps as sent. Each label names its clock, each zone is a line
 * to read after its time, and the times on this device and what the core
 * says of the zones follow the end's zone; a kept file invitation the
 * calendar cannot store is refused (E4). The same cases as the desktop's
 * `EventDialog.eventZones.test.tsx`, `EventDialog.import.test.tsx` and
 * `EventDialog.invitation.test.tsx`. The phone has no test runner of its own,
 * and its editor screen cannot be rendered here, so what it asks the core and
 * the lines it reads are tested through its module.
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
type ZonesModule = {
  editorZoneSetup: (setting: Setting) => { heldBack: boolean };
  editorZoneFormOf: (setting: Setting, values: Values) => EventZoneForm | null;
  openedFields: (ev: CalendarEvent, seedFrom: string | null) => ClockFields;
  seededFields: (start: string, end: string, allDay: boolean) => ClockFields;
  lockedTimeLines: (args: {
    fields: ClockFields;
    allDay: boolean;
    view: EventZoneView;
    deviceZone: string | null;
    entryOf: (edge: ZoneEdge) => string | null;
    language: string;
    t: Translate;
  }) => ZoneSentence[];
};
const zones = async () => (await import(/* @vite-ignore */ ZONES)) as ZonesModule;

const de = i18n.getFixedT('de') as unknown as Translate;

afterEach(() => {
  vi.restoreAllMocks();
});

/** Pretend the device is in `zone`, whatever zone the test machine is in. */
function deviceIn(zone: string) {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: zone,
  });
}

/** A calendar Aperio cannot write to: its appointments open to be read. */
const FEED = {
  id: 'cal-feed',
  name: 'Abo',
  read_only: true,
  account_id: 'acc-ical',
  recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
} as unknown as Calendar;

/** A stored single on Monday 23 November 2026, 08:00 to 09:00 UTC. */
const SINGLE = {
  id: 'ev-single',
  calendar_id: 'cal-feed',
  title: 'Flug',
  description: null,
  location: null,
  start: '2026-11-23T08:00:00.000Z',
  end: '2026-11-23T09:00:00.000Z',
  all_day: false,
  recurrence: null,
  tzid: null,
  end_tzid: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

/** A series without a zone, Sundays and Wednesdays at 23:30 UTC: on Berlin's
 *  clock its start falls on Monday. */
const UTC_SERIES = {
  ...SINGLE,
  id: 'ev-utc',
  title: 'Abendrunde',
  start: '2026-11-22T23:30:00.000Z',
  end: '2026-11-23T00:30:00.000Z',
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE', exceptions: [] },
} as unknown as CalendarEvent;

/** The phone editor's setting for a stored event opened to be read. */
function toRead(original: CalendarEvent, scope: EditScope = 'series', occurrence: string | null = null): Setting {
  return {
    editing: true,
    original,
    imported: null,
    isOccurrence: occurrence !== null,
    occurrence,
    initialScope: scope,
    editScope: scope,
    fieldsLocked: true,
    zoneAnswer: null,
  };
}

/**
 * What the phone shows of a form only shown: the core's view, the fields on
 * the clocks it names, and the lines of the times in the order they are read,
 * the zones named as the editor's `zoneEntryOf` names them.
 */
async function shown(setting: Setting, values: Omit<Values, 'deviceZone'>) {
  const { editorZoneSetup, editorZoneFormOf, lockedTimeLines } = await zones();
  const deviceZone = deviceZoneName();
  const form = editorZoneFormOf(setting, { ...values, deviceZone });
  const view = (form && eventZoneView(form)) ?? HELD_BACK_ZONE_VIEW;
  const fields = onEdgeClocks(values.fields, edgeClocksOf(view));
  const today = new Date().toISOString();
  const entryOf = (edge: ZoneEdge) =>
    view[edge].placement === 'none'
      ? null
      : zoneChoiceEntry(view[edge].zone, zoneOffsets(fields[edge].at ?? today, today), de, view.kind);
  const lines = lockedTimeLines({
    fields,
    allDay: values.allDay,
    view,
    deviceZone,
    entryOf,
    language: 'de',
    t: de,
  });
  return { heldBack: editorZoneSetup(setting).heldBack, form, view, fields, lines };
}

/** A stored event's values as the phone's load seeds them. */
async function loaded(ev: CalendarEvent, seedFrom: string | null = null): Promise<Omit<Values, 'deviceZone'>> {
  const { openedFields } = await zones();
  return {
    calendars: [FEED],
    calendarId: ev.calendar_id,
    rrule: ev.recurrence?.rrule ?? null,
    allDay: ev.all_day,
    fields: openedFields(ev, seedFrom),
    state: openEventZones(openedZoneRow(ev)),
  };
}

const labels = (lines: ZoneSentence[]) => lines.map((line) => line.label);
const valueOf = (lines: ZoneSentence[], label: string | RegExp) =>
  lines.find((line) => (typeof label === 'string' ? line.label === label : label.test(line.label)))?.value;

describe('the phone editor → a form only shown stands on the event\'s clocks (H1)', () => {
  it('names the clock in each label, each zone to read after its time, and the times on this device', async () => {
    deviceIn('Europe/Berlin');
    const ev = { ...SINGLE, tzid: 'America/New_York', end_tzid: 'America/New_York' } as CalendarEvent;
    const { heldBack, view, lines } = await shown(toRead(ev), await loaded(ev));
    expect(heldBack).toBe(false);
    expect(view.readOnly).toBe('fixed');
    // In the order they are read: each zone after its time, the times on
    // this device after the end's zone.
    expect(labels(lines)).toEqual([
      'Startdatum (New York)',
      'Startzeit (New York)',
      'Zeitzone Beginn',
      'Enddatum (New York)',
      'Endzeit (New York)',
      'Zeitzone Ende',
      'Auf diesem Gerät (Berlin)',
    ]);
    // 08:00Z is 03:00 in New York in November.
    expect(valueOf(lines, 'Startzeit (New York)')).toBe('03:00');
    expect(valueOf(lines, 'Endzeit (New York)')).toBe('04:00');
    // A form only shown gives no reason and no way out: nothing changes there.
    expect(valueOf(lines, 'Zeitzone Beginn')).toBe('New York, Amerika, UTC−05:00');
    expect(valueOf(lines, 'Zeitzone Ende')).toBe('New York, Amerika, UTC−05:00');
    expect(valueOf(lines, 'Auf diesem Gerät (Berlin)')).toBe('Montag, 23. November, 09:00 bis 10:00');
  });

  it('reads an occurrence the provider changed on its own zone, not on the device\'s clock (H1, H6)', async () => {
    deviceIn('Europe/Berlin');
    // A locked or read-only override opens on itself, as "Nur diesen Termin".
    const override = {
      ...SINGLE,
      id: 'ev-feed::rid::2026-11-25T08:00:00Z',
      start: '2026-11-25T14:00:00.000Z',
      end: '2026-11-25T15:00:00.000Z',
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as CalendarEvent;
    const { heldBack, lines } = await shown(
      toRead(override, 'occurrence', override.start),
      await loaded(override, override.start),
    );
    expect(heldBack).toBe(false);
    // 14:00Z is 09:00 in New York in November.
    expect(valueOf(lines, 'Startzeit (New York)')).toBe('09:00');
    expect(valueOf(lines, 'Zeitzone Beginn')).toBe('New York, Amerika, UTC−05:00');
    expect(valueOf(lines, 'Auf diesem Gerät (Berlin)')).toBe('Mittwoch, 25. November, 15:00 bis 16:00');
  });

  it('reads a series without a zone on UTC, as when it is edited (T2)', async () => {
    deviceIn('Europe/Berlin');
    const { lines } = await shown(toRead(UTC_SERIES), await loaded(UTC_SERIES));
    expect(valueOf(lines, 'Startzeit (UTC)')).toBe('23:30');
    expect(valueOf(lines, 'Zeitzone Beginn')).toMatch(/^UTC/);
    expect(valueOf(lines, 'Auf diesem Gerät (Berlin)')).toMatch(/^Montag, 23\. November, 00:30 bis 01:30/);
  });

  it('shows no zone of an all-day appointment', async () => {
    deviceIn('Europe/Berlin');
    const ev = {
      ...SINGLE,
      all_day: true,
      start: '2026-11-23T00:00:00.000Z',
      end: '2026-11-24T00:00:00.000Z',
    } as CalendarEvent;
    const { lines } = await shown(toRead(ev), await loaded(ev));
    expect(labels(lines)).not.toContain('Zeitzone Beginn');
    expect(labels(lines).some((label) => /^Startzeit/.test(label))).toBe(false);
  });

  it("shows the day of the occurrence a locked series was opened at, on the series' clock (A5, T2)", async () => {
    // Someone else's weekly meeting without a zone, opened from the reminder
    // of its third occurrence: the series, showing that occurrence's times.
    const THIRD = '2026-11-23T15:00:00.000Z';
    const series = {
      ...SINGLE,
      id: 'ev-inv',
      start: '2026-11-09T15:00:00.000Z',
      end: '2026-11-09T15:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=4', exceptions: [] },
    } as CalendarEvent;
    const { lines } = await shown(toRead(series), await loaded(series, THIRD));
    // On UTC, whatever clock this machine runs on, unless it runs on UTC
    // itself: 15:00Z is the next day east of UTC+9 (Auckland).
    const start = lines.find((line) => /^Startdatum( \(UTC\))?$/.test(line.label));
    expect(start?.value).toMatch(new RegExp(`\\b${new Date(THIRD).getUTCDate()}\\.`));
    expect(start?.value).not.toMatch(new RegExp(`\\b${new Date(series.start).getUTCDate()}\\.`));
  });
});

describe("the phone editor → a file's invitation the calendar keeps as sent (H1, E4)", () => {
  /** Someone else's weekly meeting from a file, on Berlin's clock. */
  const INVITATION: ImportedEvent = {
    uid: 'teams-series-0001@example.org',
    title: 'Jour fixe',
    description: 'Teams-Besprechung',
    location: 'Raum 3.14',
    start: '2026-11-02T09:00:00Z',
    end: '2026-11-02T09:30:00Z',
    all_day: false,
    recurrence: {
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      exceptions: ['2026-11-09T09:00:00Z', '2026-11-16T09:00:00Z'],
    },
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
    reminders: [],
    attendees: ['Toni <toni@example.org>', 'gast@example.org'],
    organizer: 'boss@example.org',
  };
  const keeping = (facts: Record<string, unknown>) =>
    ({
      id: 'cal-local',
      name: 'Lokal',
      read_only: false,
      account_id: 'local',
      invitation_import: 'kept',
      recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
      ...facts,
    }) as unknown as Calendar;
  /** The phone editor's setting for the file's invitation, kept as sent. */
  const KEPT: Setting = {
    editing: false,
    original: null,
    imported: INVITATION,
    isOccurrence: false,
    occurrence: null,
    initialScope: undefined,
    editScope: 'occurrence',
    fieldsLocked: true,
    zoneAnswer: null,
  };

  /** The file's appointment as the phone seeds it, and its save step. */
  async function opened(calendar: Calendar) {
    const { seededFields } = await zones();
    const seeded = seededFields(INVITATION.start, INVITATION.end, INVITATION.all_day);
    const rrule = importedRule(INVITATION);
    const values = {
      calendars: [calendar],
      calendarId: calendar.id,
      rrule,
      allDay: false,
      fields: seeded,
      state: openEventZones(openedZoneRow(INVITATION)),
    };
    const shownForm = await shown(KEPT, values);
    if (shownForm.form === null) throw new Error('the core was not asked');
    const step = zoneSaveStep(
      shownForm.form,
      zoneChangesOf({
        fields: shownForm.fields,
        reference: openedZoneReference(seeded, rrule),
        allDay: false,
        openedAllDay: false,
        rrule,
      }),
      shownForm.fields,
      {
        rrule: rrule ?? '',
        exceptions: INVITATION.recurrence?.exceptions ?? [],
        endsByDate: false,
        fromOccurrence: null,
      },
    );
    return { ...shownForm, step };
  }

  it('stands on its own clock with its zone to read, and is refused where the calendar cannot store that zone', async () => {
    // The device in New York: the file's Berlin is another clock.
    deviceIn('America/New_York');
    const { lines, step, fields } = await opened(keeping({ time_zones: ['America/New_York'] }));
    // 09:00Z is 10:00 in Berlin: the file's own clock, named in the label.
    expect(valueOf(lines, 'Startzeit (Berlin)')).toBe('10:00');
    expect(valueOf(lines, 'Zeitzone Beginn')).toMatch(/^Berlin, Europa, UTC\+01:00/);
    // Said after the end's zone before the save, too: only another calendar.
    const sentence = 'Dieser Kalender kann die Zeitzone Berlin nicht speichern. Wähle einen anderen Kalender.';
    expect(valueOf(lines, 'Zeitzone Beginn und Ende')).toBe(sentence);
    expect(labels(lines).indexOf('Zeitzone Beginn und Ende')).toBeGreaterThan(
      labels(lines).indexOf('Zeitzone Ende'),
    );
    // No zone can be chosen in an invitation as received: the save refuses
    // with the same words, and writes nothing.
    expect(step.kind).toBe('refused');
    if (step.kind !== 'refused') return;
    expect(
      zoneSaveRefusalText({ fields, refusal: step.refusal, readOnly: step.readOnly, language: 'de', t: de }),
    ).toBe(sentence);
  });

  it("is saved with the file's zones where the calendar stores them", async () => {
    deviceIn('America/New_York');
    const { step } = await opened(keeping({}));
    expect(step.kind).toBe('write');
    if (step.kind !== 'write') return;
    expect(step.saved).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });
});
