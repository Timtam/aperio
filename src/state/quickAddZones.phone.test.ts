import { describe, expect, it, vi } from 'vitest';

/**
 * The zones the phone's quick add writes (E1, DESIGN-event-time-zone.md,
 * 3.1), run here because the phone has no test runner: the core's default for
 * this device and the chosen calendar, read from the calendars the screen
 * loaded, or read once more where that load has not landed yet. Magic Tap and
 * every "+ new event" land in this screen. Mirrors the desktop's quick add.
 *
 * Loaded through a path the type checker does not follow: the desktop's tsc
 * must not pull the phone's module graph in (CI has no mobile packages).
 */
const ZONES_MODULE = '../../mobile/src/state/quickAddZones';

interface Row {
  id: string;
  time_zones: 'all' | 'none' | string[];
  end_zone: boolean;
  occurrence_zone: boolean;
  clears_zone: boolean;
}
type Zones = { tzid: string | null; end_tzid: string | null };
type Times =
  | { kind: 'save'; start: string; end: string; zones: Zones }
  | { kind: 'refuse'; typed: { kind: string } };
interface ZonesModule {
  quickAddZones: (calendarId: string, loaded: readonly Row[], list: () => Promise<Row[]>) => Promise<Zones>;
  quickAddTimes: (
    calendarId: string,
    loaded: readonly Row[],
    list: () => Promise<Row[]>,
    date: string,
    time: string,
  ) => Promise<Times>;
}
const zones = async () => (await import(/* @vite-ignore */ ZONES_MODULE)) as ZonesModule;

const row = (id: string, time_zones: Row['time_zones']): Row => ({
  id,
  time_zones,
  end_zone: true,
  occurrence_zone: true,
  clears_zone: true,
});

/** The runtime reports `zone` as this device's, for the length of `body`. */
async function onDevice<T>(zone: string, body: () => Promise<T>): Promise<T> {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  const spy = vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: zone,
  });
  try {
    return await body();
  } finally {
    spy.mockRestore();
  }
}

describe('the zones of a quick-added appointment on the phone (E1)', () => {
  it("gives both edges the device's zone from the calendar the screen loaded", async () => {
    const { quickAddZones } = await zones();
    const list = vi.fn(async () => [] as Row[]);
    const got = await onDevice('Europe/Berlin', () =>
      quickAddZones('work', [row('home', ['Asia/Tokyo']), row('work', 'all')], list),
    );
    expect(got).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    expect(list).not.toHaveBeenCalled();
  });

  it('gives none, without a question, where the chosen calendar cannot store it (T10)', async () => {
    const { quickAddZones } = await zones();
    const got = await onDevice('Europe/Berlin', () =>
      quickAddZones('home', [row('home', ['Asia/Tokyo']), row('work', 'all')], async () => []),
    );
    expect(got).toEqual({ tzid: null, end_tzid: null });
  });

  it("reads the calendars once more where the screen's load has not landed", async () => {
    const { quickAddZones } = await zones();
    const list = vi.fn(async () => [row('home', ['Asia/Tokyo'])]);
    const got = await onDevice('Europe/Berlin', () => quickAddZones('home', [], list));
    // The calendar's facts decide, not the core's "every zone" for a
    // calendar it was never told about.
    expect(got).toEqual({ tzid: null, end_tzid: null });
    expect(list).toHaveBeenCalledTimes(1);
  });

  it('lets the core decide without the calendar where no read finds it', async () => {
    const { quickAddZones } = await zones();
    const got = await onDevice('Europe/Berlin', () =>
      quickAddZones('gone', [], async () => {
        throw new Error('offline');
      }),
    );
    expect(got).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it('gives none on a device on UTC (26a)', async () => {
    const { quickAddZones } = await zones();
    const got = await onDevice('UTC', () => quickAddZones('work', [row('work', 'all')], async () => []));
    expect(got).toEqual({ tzid: null, end_tzid: null });
  });
});

describe("the hour a quick add saves on the phone (\"Nach Stufe 3: kleine Reste\", R1)", () => {
  const none = async () => [] as Row[];

  it("reads the typed time on the zone's clock it gets, for an hour", async () => {
    const { quickAddTimes } = await zones();
    const got = await onDevice('Europe/Berlin', () =>
      quickAddTimes('work', [row('work', 'all')], none, '2026-06-20', '10:00'),
    );
    expect(got).toEqual({
      kind: 'save',
      start: '2026-06-20T08:00:00.000Z',
      end: '2026-06-20T09:00:00.000Z',
      zones: { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' },
    });
  });

  it('refuses a time that zone skips, as the editor does (H5)', async () => {
    const { quickAddTimes } = await zones();
    const got = await onDevice('Europe/Berlin', () =>
      quickAddTimes('work', [row('work', 'all')], none, '2026-03-29', '02:30'),
    );
    expect(got).toEqual({ kind: 'refuse', typed: expect.objectContaining({ kind: 'gap' }) });
  });

  it("reads it on the device's clock where the calendar stores no zone", async () => {
    const { quickAddTimes } = await zones();
    // Berlin's skipped hour exists on the runner's own clock (UTC, New York,
    // Auckland), which is the clock a calendar without zones reads on.
    const got = await onDevice('Europe/Berlin', () =>
      quickAddTimes('home', [row('home', 'none')], none, '2026-03-29', '02:30'),
    );
    expect(got).toMatchObject({ kind: 'save', zones: { tzid: null, end_tzid: null } });
    expect(got.kind === 'save' && new Date(got.start).getTime()).toBe(new Date(2026, 2, 29, 2, 30).getTime());
  });

  it('refuses a date that is no date', async () => {
    const { quickAddTimes } = await zones();
    const got = await onDevice('Europe/Berlin', () =>
      quickAddTimes('work', [row('work', 'all')], none, '2026-02-30', '10:00'),
    );
    expect(got.kind).toBe('refuse');
  });
});
