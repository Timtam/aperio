import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
  type AnewOptions,
  type AnewWrite,
  IntoCalendarRefusedError,
  stoppedOf,
  movedRowsOf,
  NOTHING_LOST,
  type PreparedAnew,
  SeriesNotLoadedError,
  type StepWriteOptions,
  type StepWriteWait,
  writeErrorOf,
} from '@aperio/shared';

import type { CalendarEvent, Task } from '../api/types';

const { invokeMock, phone } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  phone: {
    createEvent: vi.fn(),
    detachOccurrence: vi.fn(),
    getEventById: vi.fn(),
    getWholeSeries: vi.fn(),
    updateEvent: vi.fn(),
    updateTask: vi.fn(),
  },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../../mobile/src/api/calendar', () => phone);
vi.mock('../../mobile/src/api/client', () => ({
  createTask: vi.fn(),
  updateTask: phone.updateTask,
}));

import {
  moveEventToDay,
  moveOrCopyEvent as desktopMoveOrCopy,
  moveTaskToList as desktopMoveTaskToList,
  OriginalKeptError,
  prepareWrite as desktopPrepareWrite,
} from './moveActions';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * The phone's module, loaded through a path the type checker does not follow,
 * as `taskSettings.contractSupport.ts` does: a static import pulls the mobile
 * sources — and through them the Expo bridge — into the desktop's `tsc`, which
 * runs without the mobile packages installed. The test runner resolves it next
 * to this file at run time.
 */
const PHONE_MOVE_ACTIONS = '../../mobile/src/state/moveActions';
type MoveOrCopy = (
  event: CalendarEvent,
  targetCalendarId: string,
  mode: 'move' | 'copy',
  scope: 'occurrence' | 'series',
  steps?: AnewOptions<CalendarEvent>,
) => Promise<CalendarEvent | null>;
async function phoneMoveOrCopy(...args: Parameters<MoveOrCopy>): Promise<CalendarEvent | null> {
  const phoneModule = (await import(/* @vite-ignore */ PHONE_MOVE_ACTIONS)) as {
    moveOrCopyEvent: MoveOrCopy;
  };
  return phoneModule.moveOrCopyEvent(...args);
}

/**
 * Moving and copying a whole series, on both surfaces (decisions 224, 259,
 * 262): the same series written as a new one, with its real deletions only and
 * the source's zone. The phone has no test runner of its own, so this runs its
 * module here, next to the desktop's, on every case.
 */

/** Daily from 1 June at 09:00 UTC. */
const BASE = {
  id: 'e1',
  calendar_id: 'c1',
  title: 'Standup',
  description: null,
  location: null,
  start: '2026-06-01T09:00:00.000Z',
  end: '2026-06-01T09:30:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=DAILY;COUNT=10', exceptions: [] as string[] },
  tzid: null,
  color_label: null,
  reminders: [],
  sound: null,
  attendees: [],
};
const asEvent = (e: object) => e as unknown as CalendarEvent;
/** The row a provider keeps for one occurrence of the series. */
const rowAt = (slot: string, extra: object = {}) =>
  asEvent({
    ...BASE,
    id: `e1::rid::${slot}`,
    start: slot,
    end: slot,
    recurrence: null,
    ...extra,
  });

const BUSY_IN_C1 = { container: 'c1', deletion: 'busy' };
const BUSY_IN_L1 = { container: 'L1', deletion: 'busy' };

const SHAPES = {
  // Exchange lists the changed 5 June's slot among the exceptions and keeps
  // its row; the 3 June is deleted.
  exchange: {
    master: asEvent({
      ...BASE,
      recurrence: {
        ...BASE.recurrence,
        exceptions: ['2026-06-03T09:00:00Z', '2026-06-05T09:00:00Z'],
      },
    }),
    rows: [rowAt('2026-06-05T09:00:00Z', { start: '2026-06-05T11:00:00.000Z' })],
    carried: ['2026-06-03T09:00:00Z'],
  },
  // Google keeps the deleted 7 June as a cancelled row, with no exception.
  google: {
    master: asEvent(BASE),
    rows: [rowAt('2026-06-07T09:00:00Z', { cancelled: true })],
    carried: ['2026-06-07T09:00:00.000Z'],
  },
};
/** Where a move or copy starts from: the master, an occurrence the views
 *  expanded, or the provider's row for a changed occurrence. */
const FROM = {
  master: (shape: (typeof SHAPES)['exchange']) => shape.master,
  occurrence: (shape: (typeof SHAPES)['exchange']) =>
    asEvent({
      ...shape.master,
      id: 'e1@2026-06-08T09:00:00.000Z',
      series_id: 'e1',
      occurrence_start: '2026-06-08T09:00:00.000Z',
      start: '2026-06-08T09:00:00.000Z',
      end: '2026-06-08T09:30:00.000Z',
    }),
  override: () => rowAt('2026-06-05T09:00:00Z', { start: '2026-06-05T11:00:00.000Z' }),
};

function serve(master: CalendarEvent, rows: CalendarEvent[]) {
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd === 'get_event_by_id') return Promise.resolve(master);
    if (cmd === 'get_whole_series') return Promise.resolve({ series: master, rows });
    return Promise.resolve({});
  });
  phone.getEventById.mockResolvedValue(master);
  phone.getWholeSeries.mockResolvedValue({ series: master, rows });
  phone.updateEvent.mockResolvedValue({});
  phone.createEvent.mockResolvedValue({});
  phone.detachOccurrence.mockResolvedValue({});
}

/** What each surface wrote: the series' start, recurrence and zone. */
function desktopWrote(mode: 'move' | 'copy') {
  const call = invokeMock.mock.calls.find((c) => c[0] === (mode === 'move' ? 'update_event' : 'create_event'));
  const written = mode === 'move' ? call?.[1].event : call?.[1].request;
  return { start: written?.start, recurrence: written?.recurrence, tzid: written?.tzid };
}
function phoneWrote(mode: 'move' | 'copy') {
  const call = (mode === 'move' ? phone.updateEvent : phone.createEvent).mock.calls[0];
  return {
    start: call?.[0].start,
    recurrence: call?.[0].recurrence,
    tzid: call?.[0].tzid,
  };
}

beforeEach(() => {
  invokeMock.mockReset();
  for (const fn of Object.values(phone)) fn.mockReset();
});

describe('a whole series moved or copied, on the desktop and the phone alike', () => {
  for (const [shapeName, shape] of Object.entries(SHAPES)) {
    for (const [fromName, from] of Object.entries(FROM)) {
      for (const mode of ['move', 'copy'] as const) {
        it(`${mode} from the ${fromName}, ${shapeName}: the real deletions only`, async () => {
          serve(shape.master, shape.rows);
          await desktopMoveOrCopy(from(shape), 'c2', mode, 'series');
          await phoneMoveOrCopy(from(shape), 'c2', mode, 'series');
          const desktop = desktopWrote(mode);
          const onPhone = phoneWrote(mode);
          expect(desktop.start).toBe('2026-06-01T09:00:00.000Z');
          expect(desktop.recurrence?.exceptions).toEqual(shape.carried);
          expect(onPhone.start).toBe(desktop.start);
          expect(onPhone.recurrence).toEqual(desktop.recurrence);
          expect(onPhone.tzid ?? null).toBe(desktop.tzid ?? null);
        });
      }
    }
  }
});

describe('the changed occurrences of a series, on the desktop and the phone alike', () => {
  const target = {
    recurrence_capabilities: { deletions_in_steps: false, takes_changed_occurrences: true },
  };
  const { master, rows } = SHAPES.exchange;

  it('go to the host beside a move, and only where the calendar takes them', async () => {
    serve(master, rows);
    const updates = () => invokeMock.mock.calls.filter(([cmd]) => cmd === 'update_event');
    await desktopMoveOrCopy(master, 'c2', 'move', 'series', { target });
    await phoneMoveOrCopy(master, 'c2', 'move', 'series', { target });
    const sent = updates()[0][1].changedOccurrences as CalendarEvent[];
    expect(sent).toMatchObject([
      { id: 'e1::rid::2026-06-05T09:00:00Z', start: '2026-06-05T11:00:00.000Z' },
    ]);
    expect(phone.updateEvent.mock.calls[0][2]).toEqual({ changed: sent });
    await desktopMoveOrCopy(master, 'c2', 'move', 'series');
    await phoneMoveOrCopy(master, 'c2', 'move', 'series');
    expect(updates()[1][1]).not.toHaveProperty('changedOccurrences');
    expect(phone.updateEvent.mock.calls[1][2]).toEqual({ changed: [] });
  });

  it('go into the create of a copy', async () => {
    serve(master, rows);
    const creates = () => invokeMock.mock.calls.filter(([cmd]) => cmd === 'create_event');
    await desktopMoveOrCopy(master, 'c2', 'copy', 'series', { target });
    await phoneMoveOrCopy(master, 'c2', 'copy', 'series', { target });
    const sent = creates()[0][1].request.changed_occurrences as CalendarEvent[];
    expect(sent.map((row) => row.id)).toEqual(['e1::rid::2026-06-05T09:00:00Z']);
    expect(phone.createEvent.mock.calls[0][0].changed_occurrences).toEqual(sent);
    await desktopMoveOrCopy(master, 'c2', 'copy', 'series');
    await phoneMoveOrCopy(master, 'c2', 'copy', 'series');
    expect(creates()[1][1].request).not.toHaveProperty('changed_occurrences');
    expect(phone.createEvent.mock.calls[1][0]).not.toHaveProperty('changed_occurrences');
  });

  it('stay with their series where one occurrence is taken out of it', async () => {
    serve(master, rows);
    const one = FROM.occurrence(SHAPES.exchange);
    await desktopMoveOrCopy(one, 'c2', 'copy', 'occurrence', { target });
    await phoneMoveOrCopy(one, 'c2', 'copy', 'occurrence', { target });
    const sent = invokeMock.mock.calls.find(([cmd]) => cmd === 'create_event');
    expect(sent?.[1].request).not.toHaveProperty('changed_occurrences');
    expect(phone.createEvent.mock.calls[0][0]).not.toHaveProperty('changed_occurrences');
  });
});

describe('a colour no label here has, on the desktop and the phone alike', () => {
  const colour = { color_label: null, color_hex: '#123456' };
  const shape = { ...SHAPES.exchange, master: asEvent({ ...SHAPES.exchange.master, ...colour }) };
  for (const scope of ['series', 'occurrence'] as const) {
    for (const mode of ['move', 'copy'] as const) {
      it(`goes along: ${mode} of the ${scope}`, async () => {
        serve(shape.master, shape.rows);
        const source = scope === 'series' ? shape.master : FROM.occurrence(shape);
        await desktopMoveOrCopy(source, 'c2', mode, scope);
        await phoneMoveOrCopy(source, 'c2', mode, scope);
        const written = (command: string) =>
          invokeMock.mock.calls.find(([cmd]) => cmd === command)?.[1];
        const [onDesktop, onPhone] =
          mode === 'copy'
            ? [written('create_event').request, phone.createEvent.mock.calls[0][0]]
            : scope === 'series'
              ? [written('update_event').event, phone.updateEvent.mock.calls[0][0]]
              : [
                  written('detach_occurrence').detach.event,
                  phone.detachOccurrence.mock.calls[0][0].event,
                ];
        expect(onDesktop).toMatchObject(colour);
        expect(onPhone).toMatchObject(colour);
      });
    }
  }

  it('goes along to another day', async () => {
    invokeMock.mockResolvedValue({});
    await moveEventToDay(FROM.occurrence(shape), '2026-06-10', 'occurrence', null);
    const detached = invokeMock.mock.calls.find(([cmd]) => cmd === 'detach_occurrence');
    expect(detached?.[1].detach.event).toMatchObject(colour);
  });
});

describe('a series made ready for the question, on the desktop and the phone alike', () => {
  const reads = [phone.getEventById, phone.getWholeSeries];
  for (const mode of ['move', 'copy'] as const) {
    // Read again after the yes, it could be another series than the one that
    // was counted.
    it(`${mode}: is what is written, and nothing is read again`, async () => {
      const shape = SHAPES.exchange;
      serve(shape.master, shape.rows);
      const counted = asEvent({ ...BASE, start: '2026-06-02T09:00:00.000Z', tzid: 'Europe/Berlin' });
      const steps = { prepared: { row: counted, changed: [], loss: NOTHING_LOST } };
      const expected = {
        start: counted.start,
        recurrence: BASE.recurrence,
        tzid: 'Europe/Berlin',
      };
      await desktopMoveOrCopy(shape.master, 'c2', mode, 'series', steps);
      expect(desktopWrote(mode)).toMatchObject(expected);
      expect(invokeMock.mock.calls.filter(([cmd]) => String(cmd).startsWith('get_'))).toEqual([]);
      await phoneMoveOrCopy(shape.master, 'c2', mode, 'series', steps);
      expect(phoneWrote(mode)).toMatchObject(expected);
      for (const read of reads) expect(read).not.toHaveBeenCalled();
    });
  }
});

/**
 * One occurrence moved to another calendar, on both surfaces, and one dragged
 * to another day where its calendar keeps no exceptions (decision 277): one
 * request, whose answer names the slot that is still in its series.
 */
describe('an occurrence moved is detached from its series', () => {
  const occurrence = FROM.occurrence(SHAPES.google);
  const detached = { id: 'copy', title: 'Standup', calendar_id: 'c2' };
  const kept = { ...detached, original_left_in: BUSY_IN_C1 };
  const slot = {
    calendar_id: 'c1',
    series: 'e1',
    occurrence: '2026-06-08T09:00:00.000Z',
  };

  it('desktop: names where the original stayed', async () => {
    invokeMock.mockResolvedValue(kept);
    const moved = desktopMoveOrCopy(occurrence, 'c2', 'move', 'occurrence');
    await expect(moved).resolves.toEqual(kept);
    expect(invokeMock.mock.calls.map((c) => c[0])).toEqual(['detach_occurrence']);
    const { detach } = invokeMock.mock.calls[0][1];
    expect(detach).toMatchObject({ ...slot, event: { may_wait: true } });
  });

  it('phone: names where the original stayed', async () => {
    phone.detachOccurrence.mockResolvedValue(kept);
    const moved = phoneMoveOrCopy(occurrence, 'c2', 'move', 'occurrence');
    await expect(moved).resolves.toEqual(kept);
    expect(phone.detachOccurrence).toHaveBeenCalledTimes(1);
    const [detach] = phone.detachOccurrence.mock.calls[0];
    expect(detach).toMatchObject({ ...slot, event: { may_wait: true } });
    expect(phone.createEvent).not.toHaveBeenCalled();
  });

  it('hands the event over, which can wait for its provider, and so can a copy', async () => {
    const waiting = { ...detached, pending: 'not_sent' };
    invokeMock.mockResolvedValue(waiting);
    phone.detachOccurrence.mockResolvedValue(waiting);
    phone.createEvent.mockResolvedValue(waiting);
    for (const mode of ['move', 'copy'] as const) {
      expect(await desktopMoveOrCopy(occurrence, 'c2', mode, 'occurrence')).toEqual(waiting);
      expect(await phoneMoveOrCopy(occurrence, 'c2', mode, 'occurrence')).toEqual(waiting);
    }
    expect(invokeMock.mock.lastCall?.[1].request).toMatchObject({ may_wait: true });
    expect(phone.createEvent.mock.lastCall?.[0]).toMatchObject({ may_wait: true });
  });

  it('desktop, dragged to another day', async () => {
    invokeMock.mockResolvedValue({ ...kept, calendar_id: 'c1' });
    // The event stands; the slot it left stayed, which the view says as a move
    // whose original stayed.
    const dragged = moveEventToDay(occurrence, '2026-06-10', 'occurrence', null);
    await expect(dragged).rejects.toBeInstanceOf(OriginalKeptError);
    await expect(dragged).rejects.toMatchObject({ detached: { original_left_in: BUSY_IN_C1 } });
    expect(invokeMock.mock.calls.map((c) => c[0])).toEqual(['detach_occurrence']);
  });

  it('desktop, dragged to another day while it waits', async () => {
    const waiting = { ...detached, calendar_id: 'c1', pending: 'not_sent' };
    invokeMock.mockResolvedValue(waiting);
    const onSaved = vi.fn();
    const dragged = moveEventToDay(occurrence, '2026-06-10', 'occurrence', null, { onSaved });
    await expect(dragged).resolves.toBe(true);
    expect(onSaved.mock.calls).toEqual([[waiting]]);
    expect(invokeMock.mock.calls[0][1].detach.event.may_wait).toBe(true);
  });
});

/**
 * One occurrence moved or copied to another calendar keeps the zones it stood
 * on, on both surfaces (T9, E6): an expanded occurrence its series', a changed
 * one its own.
 */
describe('an occurrence moved or copied keeps its zones, on the desktop and the phone alike', () => {
  const zonedMaster = asEvent({ ...BASE, tzid: 'Europe/Berlin', end_tzid: 'America/New_York' });
  const FROM_ZONED = {
    expanded: {
      row: asEvent({
        ...zonedMaster,
        id: 'e1@2026-06-08T09:00:00.000Z',
        series_id: 'e1',
        occurrence_start: '2026-06-08T09:00:00.000Z',
        start: '2026-06-08T09:00:00.000Z',
        end: '2026-06-08T09:30:00.000Z',
      }),
      zones: { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' },
    },
    exception: {
      row: rowAt('2026-06-05T09:00:00Z', {
        start: '2026-06-05T11:00:00.000Z',
        end: '2026-06-05T11:30:00.000Z',
        tzid: 'Asia/Calcutta',
        end_tzid: null,
      }),
      zones: { tzid: 'Asia/Calcutta', end_tzid: null },
    },
    // An all-day series keeps its zones; one of its days goes without (T2).
    'all-day': {
      row: asEvent({
        ...zonedMaster,
        all_day: true,
        id: 'e1@2026-06-08',
        series_id: 'e1',
        occurrence_start: '2026-06-08T00:00:00.000Z',
        start: '2026-06-08T00:00:00.000Z',
        end: '2026-06-09T00:00:00.000Z',
      }),
      zones: { tzid: null, end_tzid: null },
    },
  };
  for (const [fromName, from] of Object.entries(FROM_ZONED)) {
    for (const mode of ['move', 'copy'] as const) {
      it(`${mode} an ${fromName} occurrence`, async () => {
        serve(zonedMaster, []);
        await desktopMoveOrCopy(from.row, 'c2', mode, 'occurrence');
        await phoneMoveOrCopy(from.row, 'c2', mode, 'occurrence');
        const [desktop, onPhone] =
          mode === 'copy'
            ? [
                invokeMock.mock.calls.find((c) => c[0] === 'create_event')?.[1].request,
                phone.createEvent.mock.calls[0]?.[0],
              ]
            : [
                invokeMock.mock.calls.find((c) => c[0] === 'detach_occurrence')?.[1].detach.event,
                phone.detachOccurrence.mock.calls[0]?.[0].event,
              ];
        expect({ tzid: desktop?.tzid, end_tzid: desktop?.end_tzid }).toEqual(from.zones);
        expect({ tzid: onPhone?.tzid, end_tzid: onPhone?.end_tzid }).toEqual(from.zones);
        expect(onPhone?.recurrence).toBeNull();
      });
    }
  }
});

/**
 * What the surface says before a move asks anything is what the move writes
 * (review round 6, K2): from a changed occurrence, the whole series' master's
 * reminders and zones; for only that occurrence, its own. Both surfaces.
 */
describe('prepareWrite', () => {
  type Prepare = (event: CalendarEvent, as: AnewWrite) => Promise<PreparedAnew<CalendarEvent>>;
  async function phonePrepareWrite(...args: Parameters<Prepare>) {
    const phoneModule = (await import(/* @vite-ignore */ PHONE_MOVE_ACTIONS)) as {
      prepareWrite: Prepare;
    };
    return phoneModule.prepareWrite(...args);
  }
  const move = (scope: AnewWrite['scope'], target?: AnewWrite['target']): AnewWrite => ({
    mode: 'move',
    scope,
    target,
  });
  const after = [{ kind: { type: 'relative', minutes_before: -10 }, sound: null }];
  const master = {
    id: 'ev-series',
    calendar_id: 'c1',
    title: 'Teamrunde',
    start: '2026-12-07T09:00:00Z',
    end: '2026-12-07T10:00:00Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY' },
    tzid: 'America/New_York',
    end_tzid: 'America/New_York',
    reminders: after,
  } as unknown as CalendarEvent;
  const changed = {
    ...master,
    id: 'ev-series::rid::20261214T090000Z',
    recurrence: null,
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
    reminders: [],
  } as unknown as CalendarEvent;
  const berlinOnly = { time_zones: ['Europe/Berlin'], end_zone: true };
  const surfaces = [
    ['desktop', desktopPrepareWrite as Prepare],
    ['phone', phonePrepareWrite],
  ] as const;
  const wholeReads = () =>
    invokeMock.mock.calls.filter((c) => c[0] === 'get_whole_series').length +
    phone.getWholeSeries.mock.calls.length;

  beforeEach(() => serve(master, [changed]));

  it.each(surfaces)("%s: the whole series from a changed occurrence writes the master's", async (_n, prepare) => {
    const ready = await prepare(changed, move('series'));
    expect(ready.row.id).toBe('ev-series');
    expect(ready.row.reminders).toEqual(after);
    expect(ready.loss).toEqual({ ...NOTHING_LOST, series: true, changed: 1 });
    expect(wholeReads()).toBe(1);
    // Judged on the master's zone, not the changed occurrence's (K2), and
    // before the series is read whole.
    const refused = await prepare(changed, move('series', berlinOnly));
    expect(refused.row.reminders).toEqual(after);
    expect(refused.refusal).toEqual({
      reason: 'not_storable',
      edge: 'start',
      zone: 'America/New_York',
    });
    expect(wholeReads()).toBe(1);
  });

  it.each(surfaces)('%s: only that occurrence writes its own, and reads nothing', async (_n, prepare) => {
    const ready = await prepare(changed, move('occurrence', berlinOnly));
    expect(ready).toEqual({ row: changed, changed: [], loss: NOTHING_LOST, refusal: undefined });
    const refused = await prepare(changed, move('occurrence', { time_zones: ['Asia/Tokyo'] }));
    expect(refused.refusal).toEqual({
      reason: 'not_storable',
      edge: 'start',
      zone: 'Europe/Berlin',
    });
    expect(invokeMock).not.toHaveBeenCalled();
    expect(phone.getEventById).not.toHaveBeenCalled();
    expect(wholeReads()).toBe(0);
  });

  it.each(surfaces)('%s: a master that cannot be loaded is an error before any question', async (_n, prepare) => {
    invokeMock.mockImplementation(() => Promise.resolve(null));
    phone.getEventById.mockResolvedValue(null);
    await expect(
      prepare(changed, move('series', { time_zones: ['Asia/Tokyo'] })),
    ).rejects.toBeInstanceOf(SeriesNotLoadedError);
  });

  // Decision 138: said before the questions about a move, not after them. The
  // phone's own calendars are the only ones that take no series.
  it('phone: a series into a calendar that takes none is said', async () => {
    const takesNone = { recurrence_capabilities: { deletions_in_steps: false, frequencies: [] } };
    const takesWeekly = {
      recurrence_capabilities: { deletions_in_steps: false, frequencies: ['weekly' as const] },
    };
    const refused = async (
      event: CalendarEvent,
      scope: AnewWrite['scope'],
      target: AnewWrite['target'],
    ) => (await phonePrepareWrite(event, move(scope, target))).seriesRefused ?? false;
    expect(await refused(master, 'series', takesNone)).toBe(true);
    // Its master's rule goes, though a changed occurrence carries none.
    expect(await refused(changed, 'series', takesNone)).toBe(true);
    // Only that occurrence: written as a single, without a rule.
    expect(await refused(changed, 'occurrence', takesNone)).toBe(false);
    expect(await refused({ ...master, recurrence: null }, 'series', takesNone)).toBe(false);
    expect(await refused(master, 'series', takesWeekly)).toBe(false);
    expect(await refused(master, 'series', null)).toBe(false);
  });
});

/**
 * A calendar that cannot store the zones a move or a copy writes refuses it
 * before anything is written (K2): no update, no create, and for one
 * occurrence no deletion either. A calendar without zones takes the row
 * without them (K7). Both surfaces.
 */
describe('a move or copy into a calendar that cannot store its zones, on the desktop and the phone alike', () => {
  const zonedMaster = asEvent({ ...BASE, tzid: 'America/New_York', end_tzid: 'America/New_York' });
  const occurrence = asEvent({
    ...zonedMaster,
    id: 'e1@2026-06-08T09:00:00.000Z',
    series_id: 'e1',
    occurrence_start: '2026-06-08T09:00:00.000Z',
    start: '2026-06-08T09:00:00.000Z',
    end: '2026-06-08T09:30:00.000Z',
  });
  const steps = (target: StepWriteOptions['target']): StepWriteOptions => ({ target });
  const berlinOnly = { time_zones: ['Europe/Berlin'], end_zone: true };
  const desktopWrites = () =>
    invokeMock.mock.calls.map((c) => c[0]).filter((cmd) => cmd !== 'get_event_by_id' && cmd !== 'get_whole_series');
  const phoneWrites = () =>
    phone.updateEvent.mock.calls.length +
    phone.createEvent.mock.calls.length +
    phone.detachOccurrence.mock.calls.length;

  for (const [fromName, from] of [
    ['series', zonedMaster],
    ['occurrence', occurrence],
  ] as const) {
    for (const mode of ['move', 'copy'] as const) {
      it(`${mode} the ${fromName}: refused, nothing written`, async () => {
        serve(zonedMaster, []);
        const refusal = { reason: 'not_storable', edge: 'start', zone: 'America/New_York' };
        const desktop = desktopMoveOrCopy(from, 'c2', mode, fromName, steps(berlinOnly));
        await expect(desktop).rejects.toBeInstanceOf(IntoCalendarRefusedError);
        await expect(desktop).rejects.toEqual(expect.objectContaining({ refusal }));
        const onPhone = phoneMoveOrCopy(from, 'c2', mode, fromName, steps(berlinOnly));
        await expect(onPhone).rejects.toBeInstanceOf(IntoCalendarRefusedError);
        await expect(onPhone).rejects.toEqual(expect.objectContaining({ refusal }));
        expect(desktopWrites()).toEqual([]);
        expect(phoneWrites()).toBe(0);
      });
    }
  }

  it('refuses before the wait: no "please wait" dialog opens for a refusal', async () => {
    // A calendar that would create the series in steps (decisions 227, 265).
    const inSteps = {
      ...berlinOnly,
      recurrence_capabilities: { deletions_in_steps: true },
    };
    const withDeletion = asEvent({
      ...zonedMaster,
      recurrence: { ...BASE.recurrence, exceptions: ['2026-06-03T09:00:00Z'] },
    });
    serve(withDeletion, []);
    for (const mode of ['move', 'copy'] as const) {
      const waited = vi.fn();
      const wait: StepWriteWait = (inSteps, write) => {
        waited(inSteps);
        return write();
      };
      await expect(
        desktopMoveOrCopy(withDeletion, 'c2', mode, 'series', { target: inSteps, wait }),
      ).rejects.toBeInstanceOf(IntoCalendarRefusedError);
      await expect(
        phoneMoveOrCopy(withDeletion, 'c2', mode, 'series', { target: inSteps, wait }),
      ).rejects.toBeInstanceOf(IntoCalendarRefusedError);
      expect(waited).not.toHaveBeenCalled();
    }
    expect(desktopWrites()).toEqual([]);
    expect(phoneWrites()).toBe(0);
  });

  it('an end on another clock where the calendar keeps no end of its own: refused (T4)', async () => {
    const flight = asEvent({ ...BASE, recurrence: null, tzid: 'Europe/Berlin', end_tzid: 'America/New_York' });
    serve(flight, []);
    const iPhoneLike = { time_zones: 'all' as const, end_zone: false };
    await expect(desktopMoveOrCopy(flight, 'c2', 'copy', 'series', steps(iPhoneLike))).rejects.toEqual(
      expect.objectContaining({ refusal: { reason: 'end_zone' } }),
    );
    await expect(phoneMoveOrCopy(flight, 'c2', 'copy', 'series', steps(iPhoneLike))).rejects.toEqual(
      expect.objectContaining({ refusal: { reason: 'end_zone' } }),
    );
    expect(desktopWrites()).toEqual([]);
    expect(phoneWrites()).toBe(0);
  });

  for (const mode of ['move', 'copy'] as const) {
    it(`${mode} into a calendar without zones writes none (K7)`, async () => {
      serve(zonedMaster, []);
      await desktopMoveOrCopy(zonedMaster, 'c2', mode, 'series', steps({ time_zones: 'none' }));
      await phoneMoveOrCopy(zonedMaster, 'c2', mode, 'series', steps({ time_zones: 'none' }));
      const desktop = invokeMock.mock.calls.find((c) => c[0] === (mode === 'move' ? 'update_event' : 'create_event'));
      const written = mode === 'move' ? desktop?.[1].event : desktop?.[1].request;
      const onPhone = (mode === 'move' ? phone.updateEvent : phone.createEvent).mock.calls[0]?.[0];
      expect({ tzid: written?.tzid, end_tzid: written?.end_tzid }).toEqual({ tzid: null, end_tzid: null });
      expect({ tzid: onPhone?.tzid, end_tzid: onPhone?.end_tzid }).toEqual({ tzid: null, end_tzid: null });
    });
  }

  it('a calendar that stores the zone takes it as the row carries it', async () => {
    serve(zonedMaster, []);
    const newYork = { time_zones: ['America/New_York'], end_zone: true };
    await desktopMoveOrCopy(zonedMaster, 'c2', 'move', 'series', steps(newYork));
    await phoneMoveOrCopy(zonedMaster, 'c2', 'move', 'series', steps(newYork));
    const desktop = invokeMock.mock.calls.find((c) => c[0] === 'update_event')?.[1].event;
    const onPhone = phone.updateEvent.mock.calls[0]?.[0];
    expect({ tzid: desktop?.tzid, end_tzid: desktop?.end_tzid }).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
    expect({ tzid: onPhone?.tzid, end_tzid: onPhone?.end_tzid }).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
  });
});

describe('a task moved to another list leaves its people behind, on the desktop and the phone alike', () => {
  // The people a task names are members of the list it leaves; the target's
  // differ. The host now carries whom a moved row names (the editor's picks
  // from the target list, Toni 2026-12-16), so a drag or the move dialog
  // sends nobody, for the task and each subtask that goes along.
  const bob = { id: '3', name: 'bob', email: null };
  const task = {
    id: 't1',
    list_id: 'L1',
    title: 'Einkaufen',
    assignees: [bob],
    parent_id: null,
    section_id: null,
  } as unknown as Task;
  const child = { ...task, id: 't2', parent_id: 't1' } as Task;
  type MoveTask = typeof desktopMoveTaskToList;
  const phoneMoveTask: MoveTask = async (...args) => {
    const phoneModule = (await import(/* @vite-ignore */ PHONE_MOVE_ACTIONS)) as {
      moveOrCopyTask: (...args: [...Parameters<MoveTask>, 'move']) => Promise<Task[]>;
    };
    return phoneModule.moveOrCopyTask(...args, 'move');
  };
  const desktopWrites = () =>
    invokeMock.mock.calls
      .filter(([cmd]) => cmd === 'update_task')
      .map(([, args]) => (args as { task: Task }).task.assignees.map((a) => a.id));
  const phoneWrites = () =>
    phone.updateTask.mock.calls.map(([row]) => (row as Task).assignees.map((a) => a.id));

  beforeEach(() => {
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      Promise.resolve({ ...args.task, id: `${args.task.id}-new` }),
    );
    phone.updateTask.mockImplementation((row: Task) =>
      Promise.resolve({ ...row, id: `${row.id}-new` }),
    );
  });

  it('desktop: to another list, nobody', async () => {
    await desktopMoveTaskToList(task, [child], { listId: 'L2', sectionId: null });
    expect(desktopWrites()).toEqual([[], []]);
  });

  it('phone: to another list, nobody', async () => {
    await phoneMoveTask(task, [child], { listId: 'L2', sectionId: null });
    expect(phoneWrites()).toEqual([[], []]);
  });

  it('within its own list, its people stay, on both', async () => {
    await desktopMoveTaskToList(task, [child], { listId: 'L1', sectionId: 's1' });
    await phoneMoveTask(task, [child], { listId: 'L1', sectionId: 's1' });
    expect(desktopWrites()).toEqual([['3'], ['3']]);
    expect(phoneWrites()).toEqual([['3'], ['3']]);
  });
  it('a subtask that fails after the task moved keeps the rows that came back, on both', async () => {
    // B14 (round 5 of #128): the task's copy stood and a busy provider kept
    // its original; then a subtask failed. The failure carries the task's
    // row, so the surface still says where the original stayed.
    const busy = coreError(Facts.busy());
    const kept = (row: Task) =>
      row.id === 't1'
        ? Promise.resolve({ ...row, id: 't1-new', original_left_in: BUSY_IN_L1 })
        : Promise.reject(busy);
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) => kept(args.task));
    phone.updateTask.mockImplementation(kept);
    for (const move of [desktopMoveTaskToList, phoneMoveTask]) {
      const err = await move(task, [child], { listId: 'L2', sectionId: null }).then(
        () => null,
        (e: unknown) => e,
      );
      expect(writeErrorOf(err)).toEqual(Facts.partlySaved('subtasks', Facts.busy()));
      expect(movedRowsOf(err)).toEqual([
        expect.objectContaining({ id: 't1-new', original_left_in: BUSY_IN_L1 }),
      ]);
    }
  });

  it('a busy stop at the subtasks names the failing one and every one after it, on both', async () => {
    // TODO B14: the sentence names the subtasks that did not go, so the
    // failure carries their titles; one that went before is not among them.
    const busy = coreError(Facts.busy());
    const milch = { ...child, title: 'Milch' } as Task;
    const brot = { ...child, id: 't3', title: 'Brot' } as Task;
    const hafer = { ...child, id: 't4', title: 'Hafer' } as Task;
    const stopAt = (failing: string) => (row: Task) =>
      row.id === failing
        ? Promise.reject(busy)
        : Promise.resolve({ ...row, id: `${row.id}-new` });
    for (const move of [desktopMoveTaskToList, phoneMoveTask]) {
      invokeMock.mockImplementation((_cmd: string, args: { task: Task }) => stopAt('t2')(args.task));
      phone.updateTask.mockImplementation(stopAt('t2'));
      const first = await move(task, [milch, brot], { listId: 'L2', sectionId: null }).then(
        () => null,
        (e: unknown) => e,
      );
      expect(stoppedOf(first).missing).toEqual(['Milch', 'Brot']);
      invokeMock.mockImplementation((_cmd: string, args: { task: Task }) => stopAt('t3')(args.task));
      phone.updateTask.mockImplementation(stopAt('t3'));
      const later = await move(task, [milch, brot, hafer], { listId: 'L2', sectionId: null }).then(
        () => null,
        (e: unknown) => e,
      );
      expect(stoppedOf(later).missing).toEqual(['Brot', 'Hafer']);
    }
  });
});
