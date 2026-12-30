import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CalendarEvent } from '../api/types';
import {
  answerTargetId,
  seenToAnswer,
  isExpandedOccurrence,
  isProviderOverride,
  isSeriesOccurrence,
  localTimeZone,
  occurrenceIsoOf,
  occurrenceOfSeries,
  seriesIdOf,
} from '@aperio/shared';

function mkEvent(overrides: Partial<CalendarEvent> = {}): CalendarEvent {
  const start = '2026-05-19T09:00:00.000Z';
  const end = '2026-05-19T10:00:00.000Z';
  return {
    id: 'evt-1',
    calendar_id: 'cal-1',
    title: 'Standup',
    description: null,
    location: null,
    start,
    end,
    all_day: false,
    recurrence: null,
    tzid: null,
    end_tzid: null,
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
    created_at: start,
    updated_at: start,
    etag: null,
    ...overrides,
  };
}

describe('the occurrences of a series its provider has named', () => {
  const recurrence = { rrule: 'FREQ=WEEKLY;COUNT=2', exceptions: [] };
  const second = (series: Partial<CalendarEvent>) =>
    occurrenceOfSeries(mkEvent({ recurrence, ...series }), '2026-05-26T09:00:00.000Z');

  it('go by the names they had before', () => {
    const waiting = second({ id: 'aperio-new-1' });
    const stands = second({ id: 'series-1', was: 'aperio-new-1' });
    expect(stands.was).toBe(waiting.id);
    expect(stands.id.startsWith('series-1@')).toBe(true);
  });

  it('have no other name where the series never had one', () => {
    expect(second({}).was ?? null).toBeNull();
  });
});

describe('the zone of this device', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  /** Pretend the device reports `timeZone`, whatever zone the test machine is in. */
  const deviceZone = (timeZone: string) => {
    const real = new Intl.DateTimeFormat().resolvedOptions();
    vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
      ...real,
      timeZone,
    });
  };

  it.each(['UTC', 'Etc/UTC', 'GMT', 'Zulu', 'Etc/Unknown', '+00:00'])(
    'reads a device reporting %s as having no zone',
    (zone) => {
      deviceZone(zone);
      expect(localTimeZone()).toBeNull();
    },
  );

  it.each(['Asia/Calcutta', 'Europe/Kiev', 'Europe/Berlin'])(
    'keeps the spelling a device reports for %s',
    (zone) => {
      deviceZone(zone);
      expect(localTimeZone()).toBe(zone);
    },
  );

  // A device that changes zone while Aperio runs reads its series of days on
  // the new one, as `Date` places the days (DESIGN-event-time-zone.md, „Nach
  // Stufe 3: kleine Reste“, R2). Before, the first formatter's zone stayed
  // until the app started again. The runtime here is faked as browsers and
  // Node run it: a formatter keeps the zone it was built in, `Date` reads the
  // zone of now (or `device.clock`, for a `Date` that still holds an old
  // zone). Time stands still at `at` until a test moves it; each test stands
  // at its own instant, so its first read builds under its own fakes.
  function runningDevice(from: string, at: string) {
    // Minutes west of UTC in winter and in summer, and the day of the year
    // (0-based month, day) summer runs from and to.
    const zones: Record<string, { winter: number; summer: number; from: [number, number]; to: [number, number] }> = {
      'America/New_York': { winter: 300, summer: 240, from: [2, 8], to: [10, 1] },
      'Europe/Berlin': { winter: -60, summer: -120, from: [2, 29], to: [9, 25] },
      'Africa/Lagos': { winter: -60, summer: -60, from: [0, 1], to: [0, 1] },
      'Europe/Athens': { winter: -120, summer: -180, from: [2, 29], to: [9, 25] },
      'Africa/Cairo': { winter: -120, summer: -180, from: [3, 24], to: [9, 29] },
      'Africa/Johannesburg': { winter: -120, summer: -120, from: [0, 1], to: [0, 1] },
    };
    const device: { zone: string; clock: string | null } = { zone: from, clock: null };
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(at));
    const RealFormat = Intl.DateTimeFormat;
    const built = vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(((
      ...args: ConstructorParameters<typeof RealFormat>
    ) => {
      const zone = device.zone;
      const formatter = new RealFormat(...args);
      const options = formatter.resolvedOptions();
      return Object.assign(formatter, { resolvedOptions: () => ({ ...options, timeZone: zone }) });
    }) as unknown as typeof Intl.DateTimeFormat);
    vi.spyOn(Date.prototype, 'getTimezoneOffset').mockImplementation(function (this: Date) {
      const zone = zones[device.clock ?? device.zone];
      const day = [this.getUTCMonth(), this.getUTCDate()];
      const after = (a: number[], b: number[]) => a[0] > b[0] || (a[0] === b[0] && a[1] >= b[1]);
      return after(day, zone.from) && !after(day, zone.to) ? zone.summer : zone.winter;
    });
    // A device formatter is built without arguments; the zone formatters the
    // recheck reads offsets with are not counted.
    const deviceBuilds = () => built.mock.calls.filter((call) => call.length === 0).length;
    return { device, deviceBuilds };
  }

  afterEach(() => {
    vi.useRealTimers();
  });

  it.each([
    // Apart all year.
    ['America/New_York', 'Europe/Berlin', '2026-01-15T12:00:00Z'],
    // Alike now, in winter: apart in July.
    ['Europe/Berlin', 'Africa/Lagos', '2026-01-16T12:00:00Z'],
    // Alike on 1 January and 1 July: apart now, in April.
    ['Europe/Athens', 'Africa/Cairo', '2026-04-10T12:00:00Z'],
    // Alike now and on 1 July, in summer: apart on 1 January.
    ['Europe/Berlin', 'Africa/Johannesburg', '2026-07-15T12:00:00Z'],
  ])('follows the device from %s to %s at once, by the clock Date reads', (from, to, at) => {
    const { device } = runningDevice(from, at);
    expect(localTimeZone()).toBe(from);
    device.zone = to;
    expect(localTimeZone()).toBe(to);
  });

  it('keeps one formatter while nothing changes, and finds a change the clock hides a second after the last build', () => {
    // In December, Athens and Cairo read alike now, on 1 January and on 1
    // July; their days part from 29 March to 24 April and from 25 to 29
    // October.
    const { device, deviceBuilds } = runningDevice('Europe/Athens', '2026-12-10T12:00:00Z');
    expect(localTimeZone()).toBe('Europe/Athens');
    expect(localTimeZone()).toBe('Europe/Athens');
    expect(deviceBuilds()).toBe(1);
    device.zone = 'Africa/Cairo';
    expect(localTimeZone()).toBe('Europe/Athens');
    // Reads within the second share the formatter, and do not push the
    // recheck on: it counts from the build.
    vi.setSystemTime(new Date('2026-12-10T12:00:00.600Z'));
    expect(localTimeZone()).toBe('Europe/Athens');
    vi.setSystemTime(new Date('2026-12-10T12:00:00.999Z'));
    expect(localTimeZone()).toBe('Europe/Athens');
    expect(deviceBuilds()).toBe(1);
    vi.setSystemTime(new Date('2026-12-10T12:00:01Z'));
    expect(localTimeZone()).toBe('Africa/Cairo');
    expect(deviceBuilds()).toBe(2);
  });

  it('stays on the clock Date reads when only a fresh formatter has the new zone', () => {
    // A runtime whose `Date` still holds New York while `Intl` reads Berlin:
    // the views place the days on New York, so the series stays there.
    const { device } = runningDevice('America/New_York', '2026-01-20T12:00:00Z');
    expect(localTimeZone()).toBe('America/New_York');
    device.zone = 'Europe/Berlin';
    device.clock = 'America/New_York';
    vi.setSystemTime(new Date('2026-01-20T12:00:01Z'));
    expect(localTimeZone()).toBe('America/New_York');
    vi.setSystemTime(new Date('2026-01-20T12:00:02Z'));
    expect(localTimeZone()).toBe('America/New_York');
    // `Date` catches up: the series follows at once.
    device.clock = null;
    expect(localTimeZone()).toBe('Europe/Berlin');
  });
});

describe('an override is an occurrence of its series', () => {
  /** What every adapter emits for a modified occurrence: a real row whose id
   *  is `{master}::rid::{the slot it replaces}`, carrying no rule of its own. */
  const override = mkEvent({
    id: 'master-1::rid::2026-05-26T09:00:00.000Z',
    start: '2026-05-26T14:00:00.000Z',
    end: '2026-05-26T15:00:00.000Z',
  });

  /** The bug Toni hit: an edited occurrence stopped being part of its series.
   *  The editor gates its scope prompt on this, so `false` here means the
   *  prompt silently disappears the moment an occurrence is edited once. */
  it('counts as a series occurrence', () => {
    expect(isSeriesOccurrence(override)).toBe(true);
  });

  /** …but is NOT the synthetic shape. The type guard has to stay narrow:
   *  an override has no `occurrence_start` field, so widening it would let
   *  callers read one that is not there. */
  it('is not an expanded occurrence', () => {
    expect(isExpandedOccurrence(override)).toBe(false);
  });

  /** "Whole series" has to reach the MASTER. This returned the override's own
   *  id, so acting on the series acted on the single row instead. */
  it('resolves to the master, not to itself', () => {
    expect(seriesIdOf(override)).toBe('master-1');
  });

  /** The instant an EXDATE must name is the slot the override REPLACES, not
   *  where the user moved it to — 09:00, not the 14:00 it now sits at. */
  it('reports the slot it replaces, not its own start', () => {
    expect(occurrenceIsoOf(override)).toBe('2026-05-26T09:00:00.000Z');
  });

  /** Editing "just this one" on it updates the override itself, by its own
   *  id. Desktop and phone both ask this; the phone used to open the series
   *  instead and replace the provider's exception with a detached copy. */
  it('is a provider override', () => {
    expect(isProviderOverride(override)).toBe(true);
  });

  /** A plain event is untouched by any of it. */
  it('leaves a standalone event alone', () => {
    const plain = mkEvent();
    expect(isSeriesOccurrence(plain)).toBe(false);
    expect(isProviderOverride(plain)).toBe(false);
    expect(seriesIdOf(plain)).toBe('evt-1');
    expect(occurrenceIsoOf(plain)).toBeNull();
  });

  /** A master keeps answering for itself — it IS the series. */
  it('leaves a master alone', () => {
    const master = mkEvent({
      recurrence: { rrule: 'FREQ=DAILY;COUNT=3', exceptions: [] },
      tzid: null,
    });
    expect(isSeriesOccurrence(master)).toBe(false);
    expect(isProviderOverride(master)).toBe(false);
    expect(seriesIdOf(master)).toBe('evt-1');
  });

  /** An occurrence we expanded from a master is an occurrence, but not an
   *  override: "just this one" carves it out of the series. */
  it('does not take an expanded occurrence for an override', () => {
    const master = mkEvent({
      recurrence: { rrule: 'FREQ=DAILY;COUNT=3', exceptions: [] },
      tzid: null,
    });
    const first = occurrenceOfSeries(master, master.start);
    expect(isSeriesOccurrence(first)).toBe(true);
    expect(isProviderOverride(first)).toBe(false);
  });
});

describe('seenToAnswer', () => {
  const series = {
    id: 'M:series',
    title: 'PUM Runde',
    start: '2026-12-07T09:00:00Z',
    end: '2026-12-07T10:00:00Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  };
  const slot = '2026-12-14T09:00:00.000Z';
  const named = 'M:series::rid::2026-12-14T09:00:00Z';
  const at = (event: { id: string; start: string; end: string }) => [
    event.id,
    Date.parse(event.start),
    Date.parse(event.end),
  ];
  const slotAt = [named, Date.parse(slot), Date.parse('2026-12-14T10:00:00Z')];

  it('is the occurrence that was opened, at the time it was shown at', () => {
    const expanded = {
      ...series,
      id: `M:series@${slot}`,
      series_id: 'M:series',
      occurrence_start: slot,
      start: slot,
      end: '2026-12-14T10:00:00.000Z',
    };
    expect(at(seenToAnswer(expanded))).toEqual(slotAt);
    // One the provider holds apart, at another time than its slot.
    const own = { ...series, id: named, start: '2026-12-14T15:00:00Z', end: '2026-12-14T16:00:00Z' };
    expect(seenToAnswer(own)).toEqual(own);
  });

  it('is a series itself', () => {
    expect(seenToAnswer(series)).toBe(series);
  });
});

describe('answerTargetId', () => {
  const series = {
    id: 'M:series',
    calendar_id: 'c',
    start: '2026-12-07T09:00:00Z',
    end: '2026-12-07T10:00:00Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  } as unknown as CalendarEvent;
  const expanded = {
    ...series,
    id: 'M:series@2026-12-14T09:00:00.000Z',
    series_id: 'M:series',
    occurrence_start: '2026-12-14T09:00:00.000Z',
  } as unknown as CalendarEvent;
  const override = {
    ...series,
    id: 'M:series::rid::2026-12-21T09:00:00Z',
    start: '2026-12-21T11:00:00Z',
    recurrence: null,
  } as unknown as CalendarEvent;

  it('names one occurrence by its series and slot, opened as such or without a scope', () => {
    expect(answerTargetId(expanded, 'occurrence')).toBe('M:series::rid::2026-12-14T09:00:00Z');
    expect(answerTargetId(expanded, null)).toBe('M:series::rid::2026-12-14T09:00:00Z');
    // A provider's changed occurrence by the slot it fills, not where it moved.
    expect(answerTargetId(override, 'occurrence')).toBe('M:series::rid::2026-12-21T09:00:00Z');
  });

  it('names the series where the series was opened, and nothing for "this and all following"', () => {
    expect(answerTargetId(expanded, 'series')).toBe('M:series');
    expect(answerTargetId(series, null)).toBe('M:series');
    expect(answerTargetId(expanded, 'this_and_future')).toBeNull();
  });
});

describe('occurrenceOfSeries', () => {
  /** Mondays, ten times, from 3 August. */
  const mondays = {
    id: 'ev-1',
    start: '2026-08-03T08:00:00.000Z',
    end: '2026-08-03T09:00:00.000Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] as string[] },
    tzid: null as string | null,
  };

  it('is the occurrence at the slot, shaped as the views expand it', () => {
    const occ = occurrenceOfSeries(mondays, '2026-08-24T08:00:00.000Z');
    expect(occ).toMatchObject({
      id: 'ev-1@2026-08-24T08:00:00.000Z',
      series_id: 'ev-1',
      occurrence_start: '2026-08-24T08:00:00.000Z',
      start: '2026-08-24T08:00:00.000Z',
      end: '2026-08-24T09:00:00.000Z',
      recurrence: mondays.recurrence,
    });
  });

  it('opens a series of days on the day the slot names, however it was spelled', () => {
    // Decision 95: another writer may spell the day hours off this device's
    // local midnight. The occurrence opens on the series' own day, as the
    // views show it — not a day early west of Greenwich.
    const localMidnight = (y: number, m: number, d: number) =>
      new Date(y, m - 1, d).toISOString();
    const days = {
      ...mondays,
      all_day: true,
      start: localMidnight(2026, 8, 3),
      end: localMidnight(2026, 8, 4),
    };
    const day = new Date(2026, 7, 24).getTime();
    for (const offsetHours of [-5, 0, 5]) {
      const spelled = new Date(day + offsetHours * 3_600_000).toISOString();
      expect(occurrenceOfSeries(days, spelled).start).toBe(localMidnight(2026, 8, 24));
    }
  });
});
