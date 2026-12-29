import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { afterEach, describe, expect, it, vi } from 'vitest';

/**
 * The zones of an event Siri asked for (E1, DESIGN-event-time-zone.md, 3.1),
 * run here because the phone has no test runner: the intent records the zone
 * the phone was on when the speaker spoke, and the app gives the event the
 * core's default for that zone and the target calendar, at both edges, or
 * none. A request an older build queued has no zone; the phone's zone now
 * stands in for it. The quick add's rule.
 *
 * Loaded through a path the type checker does not follow: the desktop's tsc
 * must not pull the phone's module graph in (CI has no mobile packages).
 */
const QUEUE_MODULE = '../../mobile/src/state/queuedActions';

const phone = vi.hoisted(() => ({
  pending: [] as unknown[],
  calendars: [] as unknown[],
  created: [] as { tzid: string | null; end_tzid: string | null; calendar_id: string }[],
}));
vi.mock('../../mobile/modules/cal-ffi', () => ({
  default: {
    pendingWidgetActionsJson: async () => JSON.stringify(phone.pending),
    clearWidgetAction: async () => undefined,
  },
}));
vi.mock('../../mobile/src/api/calendar', () => ({
  listCalendars: async () => phone.calendars,
  createEvent: async (request: { tzid: string | null; end_tzid: string | null; calendar_id: string }) => {
    phone.created.push(request);
    return request;
  },
}));
vi.mock('../../mobile/src/api/client', () => ({
  createTask: async () => undefined,
  getTasks: async () => [],
  listTaskLists: async () => [],
}));
vi.mock('../../mobile/src/state/lastUsedCalendar', () => ({ readLastUsedCalendar: async () => null }));
vi.mock('../../mobile/src/state/lastUsedTaskList', () => ({ readLastUsedTaskList: async () => null }));
vi.mock('../../mobile/i18n', () => ({ default: { t: (key: string) => key } }));
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => undefined }));
vi.mock('../../mobile/src/state/requestNotice', () => ({
  noteRequest: () => undefined,
  tellOfRequest: async () => undefined,
}));
vi.mock('../../mobile/src/state/taskToggle', () => ({ checkOff: async () => null }));
vi.mock('../../mobile/src/api/syncTriggers', () => ({ scheduleBackgroundPush: () => undefined }));

interface Queue {
  drainQueuedActions: () => Promise<boolean>;
}
const queue = async () => (await import(/* @vite-ignore */ QUEUE_MODULE)) as Queue;

const calendar = (id: string, time_zones: 'all' | 'none' | string[]) => ({
  id,
  name: id,
  read_only: false,
  time_zones,
  end_zone: true,
  occurrence_zone: true,
  clears_zone: true,
});

const spoken = (extra: Record<string, unknown>) => ({
  id: 'a1',
  version: 1,
  action: 'createEvent',
  at: '2026-12-14T09:00:00.000Z',
  title: 'Zahnarzt',
  startsAt: '2026-12-15T10:00:00.000Z',
  ...extra,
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

afterEach(() => {
  phone.pending = [];
  phone.calendars = [];
  phone.created = [];
});

describe('the zones of an event Siri asked for (E1)', () => {
  it('gives both edges the zone the phone was on when the speaker spoke', async () => {
    const { drainQueuedActions } = await queue();
    phone.calendars = [calendar('work', 'all')];
    phone.pending = [spoken({ calendarId: 'work', zone: 'America/New_York' })];
    // Drained after the phone moved on to Berlin: the spoken clock stays.
    expect(await onDevice('Europe/Berlin', drainQueuedActions)).toBe(true);
    expect(phone.created).toHaveLength(1);
    expect(phone.created[0]).toMatchObject({
      calendar_id: 'work',
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
  });

  it("takes the phone's zone now for a request an older build queued without one", async () => {
    const { drainQueuedActions } = await queue();
    phone.calendars = [calendar('work', 'all')];
    phone.pending = [spoken({ calendarId: 'work' })];
    await onDevice('Europe/Berlin', drainQueuedActions);
    expect(phone.created[0]).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it('gives none, without a question, where the calendar cannot store the zone (T10)', async () => {
    const { drainQueuedActions } = await queue();
    phone.calendars = [calendar('work', ['Asia/Tokyo'])];
    phone.pending = [spoken({ calendarId: 'work', zone: 'Europe/Berlin' })];
    await onDevice('Europe/Berlin', drainQueuedActions);
    expect(phone.created[0]).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('gives none where the phone was on UTC when the speaker spoke (26a)', async () => {
    const { drainQueuedActions } = await queue();
    phone.calendars = [calendar('work', 'all')];
    phone.pending = [spoken({ calendarId: 'work', zone: 'UTC' })];
    await onDevice('Europe/Berlin', drainQueuedActions);
    expect(phone.created[0]).toMatchObject({ tzid: null, end_tzid: null });
  });
});

describe('the spoken zone crosses from Swift to the app by one name', () => {
  // The intent writes the queue in Swift and the app reads it in TypeScript;
  // nothing but this compares the two. A name that drifted would fall back
  // to the zone the phone is on at drain time, unnoticed until a request is
  // drained after the phone changed zone.
  const read = (relative: string) => readFileSync(resolve(process.cwd(), relative), 'utf8');

  it('names the zone "zone" in the intent\'s request and in the queue the app reads', () => {
    const swift = read('mobile/ios-app/AperioShortcuts.swift');
    const intent = swift.slice(swift.indexOf('struct CreateEventIntent'), swift.indexOf('struct CreateTaskIntent'));
    // Anchored to the line's start, so a line commented out with `//` does
    // not count.
    expect(intent).toMatch(/^\s*"action": "createEvent",/m);
    expect(intent).toMatch(/^\s*"zone": TimeZone\.current\.identifier,/m);
    const queue = read('mobile/src/state/queuedActions.ts');
    expect(queue).toMatch(/\n {2}zone\?: string;/);
    expect(queue).toMatch(/newEventZones\(target, action\.zone\)/);
  });
});
