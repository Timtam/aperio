import { describe, expect, it, vi } from 'vitest';

import {
  carryPass,
  carryTargetKey,
  NOTHING_CARRIED,
  planCarry,
  type CalendarEvent,
  type Calendar,
  type CarryHost,
  type CarryRequest,
  type EventGroup,
} from '@aperio/shared';

import i18n from '../i18n';
import { coreError, Facts } from '../testing/coreErrors';

/**
 * One pass of the group carry as both surfaces run it. What each copy gets is tested
 * through the desktop's dialog (`EventGroupCarryDialog.*.test.tsx`); here is what a pass
 * leaves for the next one, and what it answers the surface.
 */

const t = i18n.getFixedT('de');

const calendar = (id: string, name: string, account: string) =>
  ({
    id,
    name,
    read_only: false,
    account_id: account,
    invitations_reply_only: true,
  }) as unknown as Calendar;
const CALENDARS = [
  calendar('work', 'Arbeit', 'a'),
  calendar('private', 'Privat', 'b'),
  calendar('club', 'Verein', 'c'),
];

const copy = (calendar_id: string, id: string, over: object = {}) =>
  ({
    id,
    calendar_id,
    title: 'Planung',
    description: null,
    location: null,
    start: '2026-08-17T08:00:00.000Z',
    end: '2026-08-17T09:00:00.000Z',
    all_day: false,
    recurrence: null,
    tzid: null,
    color_label: null,
    color_hex: null,
    reminders: [],
    attendees: [],
    ...over,
  }) as unknown as CalendarEvent;

const member = (calendar_id: string, event_id: string) => ({
  calendar_id,
  event_id,
  title: 'Planung',
  starts_at: '2026-08-17T08:00:00.000Z',
});
const GROUP: EventGroup = {
  id: 'g1',
  created_at: '2026-08-09T12:00:00Z',
  updated_at: '2026-08-09T12:00:00Z',
  members: [member('work', 'ev-a'), member('private', 'ev-b'), member('club', 'ev-c')].map(
    (each) => ({ ...each, added_at: '2026-08-09T12:00:00Z' }),
  ),
};

/** Stands in for `waitingWords`: how many of the saves wait. */
const waiting: CarryHost['withWaiting'] = (sentence, saved) => {
  const count = saved.filter((each) => each.pending).length;
  return Promise.resolve(count ? `${sentence} ${count} warten.` : sentence);
};

/** The copies as their providers have them, and what happens to each. */
function surface(copies: CalendarEvent[], over: Partial<CarryHost> = {}) {
  const host: CarryHost = {
    getEventById: vi.fn((id: string) =>
      Promise.resolve(copies.find((each) => each.id === id) ?? null),
    ),
    getSeriesRows: vi.fn(() => Promise.resolve({ rows: [], reach: { kind: 'complete' as const } })),
    getWholeSeries: vi.fn((series: CalendarEvent) => Promise.resolve({ series, rows: [] })),
    updateEvent: vi.fn((event: CalendarEvent) => Promise.resolve(event)),
    detachOccurrence: vi.fn((detach) =>
      Promise.resolve({ ...detach.event, id: `${detach.series}-own` } as unknown as CalendarEvent),
    ),
    splitSeries: vi.fn(() => Promise.reject(new Error('not asked for'))),
    ungroupEvent: vi.fn(() => Promise.resolve(null)),
    eventGroupsForEvents: vi.fn(() => Promise.resolve([])),
    groupEvents: vi.fn(() => Promise.resolve(null)),
    withWaiting: waiting,
    wait: (_steps, run) => run(),
    hold: () => () => Promise.resolve(),
    stillOpen: () => true,
    failed: vi.fn(),
    ...over,
  };
  return host;
}

const BEFORE = copy('work', 'ev-a');
const AFTER = copy('work', 'ev-a', { title: 'Jahresplanung' });

function request(over: Partial<CarryRequest> = {}): CarryRequest {
  const before = over.before ?? BEFORE;
  const after = over.after ?? AFTER;
  const plan = planCarry(
    GROUP,
    { calendar_id: 'work', event_id: 'ev-a' },
    before,
    after,
    () => true,
    () => 'Planung',
  );
  return {
    groupId: 'g1',
    scope: 'series',
    occurrence: null,
    successor: null,
    plan,
    targets: plan.targets,
    before,
    after,
    zoneMove: null,
    zoneOffered: false,
    copyZones: null,
    occurrences: null,
    future: null,
    zonesTo: null,
    calendars: CALENDARS,
    language: 'de',
    t,
    ...over,
  };
}

describe('one pass of the carry', () => {
  it('writes every copy with the copy it read, and has nothing left to say', async () => {
    const theirs = copy('private', 'ev-b', { location: 'Raum 3' });
    const host = surface([theirs, copy('club', 'ev-c')]);
    const pass = await carryPass(host, request(), NOTHING_CARRIED);

    expect(host.updateEvent).toHaveBeenCalledTimes(2);
    expect(host.updateEvent).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'ev-b', title: 'Jahresplanung', location: 'Raum 3' }),
      'private',
      { before: theirs, mayWait: true },
    );
    expect(pass.outcome).toBeNull();
    expect(pass.sentence).toBe(t('dialogs.eventGroupCarry.done', { count: 2 }));
    expect(pass.tail).toBe('');
    expect(host.groupEvents).not.toHaveBeenCalled();
  });

  it('leaves a copy somebody else organizes alone, and says why', async () => {
    const invited = copy('private', 'ev-b', { organized_elsewhere: true });
    const host = surface([invited, copy('club', 'ev-c')]);
    const pass = await carryPass(host, request(), NOTHING_CARRIED);

    expect(host.updateEvent).toHaveBeenCalledTimes(1);
    expect(pass.outcome?.kind).toBe('partly');
    expect(pass.soFar.pending).toEqual([expect.objectContaining({ calendar_id: 'private' })]);
    expect(pass.tail).toContain(
      t('dialogs.eventGroupCarry.skippedInvitation', { calendar: 'Privat' }),
    );
    expect(pass.soFar.foreign).toEqual(pass.soFar.pending);

    // A pass over other copies still names it; one that finds it again names it once.
    const others = { only: request().targets.filter((each) => each.calendar_id === 'club') };
    const beside = await carryPass(host, request(), pass.soFar, others);
    expect(beside.soFar.foreign).toEqual(pass.soFar.foreign);
    const again = await carryPass(host, request(), beside.soFar);
    expect(again.soFar.foreign).toEqual(pass.soFar.foreign);
  });

  it('goes on with what is left, and keeps the count', async () => {
    const copies = [copy('private', 'ev-b'), copy('club', 'ev-c')];
    let refuses = true;
    const updateEvent = vi.fn((event: CalendarEvent) =>
      refuses && event.id === 'ev-b'
        ? Promise.reject(coreError(Facts.refused('server-refused')))
        : Promise.resolve(event),
    );
    const host = surface(copies, { updateEvent });
    const first = await carryPass(host, request(), NOTHING_CARRIED);
    expect(first.soFar.done).toBe(1);
    expect(first.outcome).toEqual({
      kind: 'partly',
      sentence: t('dialogs.eventGroupCarry.partly', { done: 1, failed: 'Privat' }),
    });
    expect(host.failed).toHaveBeenCalledTimes(1);
    expect(first.rest).not.toBe('');
    expect(first.tail).toBe('');

    refuses = false;
    updateEvent.mockClear();
    const second = await carryPass(host, request(), first.soFar);
    expect(updateEvent.mock.calls.map(([event]) => event.id)).toEqual(['ev-b']);
    expect(second.outcome).toBeNull();
    expect(second.sentence).toBe(t('dialogs.eventGroupCarry.done', { count: 2 }));
  });

  it('counts a copy that waits for its provider as written, and says that it waits', async () => {
    let refuses = true;
    const host = surface([copy('private', 'ev-b'), copy('club', 'ev-c')], {
      updateEvent: vi.fn((event: CalendarEvent) =>
        refuses && event.id === 'ev-c'
          ? Promise.reject(coreError(Facts.refused('server-refused')))
          : Promise.resolve({ ...event, pending: refuses ? ('not_sent' as const) : null }),
      ),
    });
    const first = await carryPass(host, request(), NOTHING_CARRIED);
    expect(first.soFar.done).toBe(1);
    expect(first.sentence).toBe(
      t('dialogs.eventGroupCarry.partly', { done: 1, failed: 'Verein' }),
    );
    expect(first.outcome?.sentence).toBe(`${first.sentence} 1 warten.`);
    expect(first.tail).toBe(' 1 warten.');
    // Also where nobody sees the outcome any more.
    expect(first.closed).toContain('1 warten.');

    // By the next pass it may have arrived.
    refuses = false;
    const second = await carryPass(host, request(), first.soFar);
    expect(second.outcome).toBeNull();
    expect(second.tail).toBe('');
  });

  it('lets an occurrence of a copy wait too, with a row or as an event of its own', async () => {
    const slot = '2026-08-24T08:00:00.000Z';
    const weekly = { recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] } };
    const series = copy('private', 'ev-b', weekly);
    const changed = copy('private', `ev-b::rid::${slot}`, { start: slot, location: 'Raum 3' });
    const stood = copy('work', 'ev-a', { start: slot, end: '2026-08-24T09:00:00.000Z' });
    const asked = request({
      scope: 'occurrence',
      occurrence: slot,
      before: stood,
      after: { ...stood, title: 'Jahresplanung' },
    });
    const host = surface([series, copy('club', 'ev-c', weekly)], {
      getSeriesRows: vi.fn(({ series_id }) =>
        Promise.resolve({
          rows: series_id === 'ev-b' ? [changed] : [],
          reach: { kind: 'complete' as const },
        }),
      ),
    });
    await carryPass(host, asked, NOTHING_CARRIED);
    expect(host.updateEvent).toHaveBeenCalledWith(
      expect.objectContaining({ title: 'Jahresplanung', location: 'Raum 3' }),
      'private',
      { before: changed, mayWait: true },
    );
    expect(host.detachOccurrence).toHaveBeenCalledWith(
      expect.objectContaining({
        series: 'ev-c',
        event: expect.objectContaining({ may_wait: true }),
      }),
    );
  });

  it('ties the new rows together, those of an earlier pass included', async () => {
    const slot = '2026-08-24T08:00:00.000Z';
    const weekly = { recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] } };
    const stood = copy('work', 'ev-a', { start: slot, end: '2026-08-24T09:00:00.000Z' });
    let refuses = true;
    const host = surface([copy('private', 'ev-b', weekly), copy('club', 'ev-c', weekly)], {
      detachOccurrence: vi.fn((detach) =>
        refuses && detach.series === 'ev-c'
          ? Promise.reject(coreError(Facts.refused('server-refused')))
          : Promise.resolve({
              ...detach.event,
              id: `${detach.series}-own`,
            } as unknown as CalendarEvent),
      ),
    });
    const asked = request({
      scope: 'occurrence',
      occurrence: slot,
      before: stood,
      after: { ...stood, title: 'Jahresplanung' },
    });
    const first = await carryPass(host, asked, NOTHING_CARRIED);
    expect(host.groupEvents).not.toHaveBeenCalled();

    refuses = false;
    await carryPass(host, asked, first.soFar);
    expect(host.groupEvents).toHaveBeenCalledTimes(1);
    expect(host.groupEvents).toHaveBeenCalledWith([
      expect.objectContaining({ event_id: 'ev-b-own' }),
      expect.objectContaining({ event_id: 'ev-c-own' }),
    ]);
  });

  it('asks where a copy loses more changed dates than the offer named', async () => {
    const [cut, next] = ['2026-08-24T08:00:00.000Z', '2026-08-31T08:00:00.000Z'];
    const weekly = { recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] } };
    const changed = copy('private', `ev-b::rid::${next}`, { start: next, location: 'Raum 3' });
    const kept = { series: copy('private', 'ev-b', weekly), rows: [] };
    const host = surface([copy('private', 'ev-b', weekly), copy('club', 'ev-c', weekly)], {
      getWholeSeries: vi.fn((series) =>
        Promise.resolve({ series, rows: series.id === 'ev-b' ? [changed] : [], kept }),
      ),
      splitSeries: vi.fn((split) =>
        Promise.resolve({
          cut: 'done' as const,
          head: split.opened,
          tail: { ...split.opened, id: `${split.opened.id}-new` },
        } as unknown as Awaited<ReturnType<CarryHost['splitSeries']>>),
      ),
    });
    const stood = copy('work', 'ev-a', { start: cut, end: '2026-08-24T09:00:00.000Z' });
    const asked = request({
      scope: 'future',
      occurrence: cut,
      before: stood,
      after: { ...stood, title: 'Jahresplanung' },
      future: { repeats: true, kinds: {}, verdicts: {}, rules: {}, lost: {} },
    });
    const first = await carryPass(host, asked, NOTHING_CARRIED);
    expect(host.getWholeSeries).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'ev-b' }),
      true,
      'private',
    );
    expect(host.splitSeries).toHaveBeenCalledTimes(1);
    expect(first.asked).toEqual([
      {
        target: expect.objectContaining({ event_id: 'ev-b' }),
        lost: t('dialogs.eventGroupCarry.changedLost', { calendar: 'Privat', count: 1 }),
      },
    ]);

    const only = first.asked.map(({ target }) => target);
    const consent = new Set(only.map(carryTargetKey));
    const second = await carryPass(host, asked, first.soFar, { only, consent });
    expect(host.splitSeries).toHaveBeenCalledTimes(2);
    expect(host.splitSeries).toHaveBeenLastCalledWith(expect.objectContaining({ kept }));
    expect(second.asked).toEqual([]);
    expect(second.soFar.pending).toEqual([]);
  });

  it('tries the tying alone again where only that failed', async () => {
    const slot = '2026-08-24T08:00:00.000Z';
    const weekly = { recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] } };
    const stood = copy('work', 'ev-a', { start: slot, end: '2026-08-24T09:00:00.000Z' });
    const groupEvents = vi
      .fn<Parameters<CarryHost['groupEvents']>, Promise<unknown>>()
      .mockRejectedValueOnce(new Error('locked'))
      .mockResolvedValue(null);
    const host = surface([copy('private', 'ev-b', weekly), copy('club', 'ev-c', weekly)], {
      groupEvents,
    });
    const asked = request({
      scope: 'occurrence',
      occurrence: slot,
      before: stood,
      after: { ...stood, title: 'Jahresplanung' },
    });
    const first = await carryPass(host, asked, NOTHING_CARRIED);
    expect(host.detachOccurrence).toHaveBeenCalledTimes(2);
    expect(first.outcome).toEqual({
      kind: 'regroup',
      sentence: t('dialogs.eventGroupCarry.regroupFailed', { count: 2 }),
    });
    expect(first.soFar.pending).toEqual([]);

    const second = await carryPass(host, asked, first.soFar);
    expect(host.detachOccurrence).toHaveBeenCalledTimes(2);
    expect(groupEvents.mock.calls[1]).toEqual(groupEvents.mock.calls[0]);
    expect(groupEvents.mock.calls[1][0].map((row) => row.event_id)).toEqual([
      'ev-b-own',
      'ev-c-own',
    ]);
    expect(second.outcome).toBeNull();
  });

  it('writes no further copy once nobody looks any more', async () => {
    let open = true;
    const updateEvent = vi.fn((event: CalendarEvent) => {
      open = false;
      return Promise.resolve(event);
    });
    const host = surface([copy('private', 'ev-b'), copy('club', 'ev-c')], {
      updateEvent,
      stillOpen: () => open,
    });
    await carryPass(host, request(), NOTHING_CARRIED);
    expect(updateEvent).toHaveBeenCalledTimes(1);
  });

  it('still ties what it wrote before nobody looked any more', async () => {
    const slot = '2026-08-24T08:00:00.000Z';
    const weekly = { recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] } };
    const stood = copy('work', 'ev-a', { start: slot, end: '2026-08-24T09:00:00.000Z' });
    let open = true;
    const host = surface([copy('private', 'ev-b', weekly), copy('club', 'ev-c', weekly)], {
      detachOccurrence: vi.fn((detach) => {
        open = false;
        return Promise.resolve({
          ...detach.event,
          id: `${detach.series}-own`,
        } as unknown as CalendarEvent);
      }),
      stillOpen: () => open,
    });
    const own = { calendar_id: 'work', event_id: 'ev-a-own', title: 'x', starts_at: slot };
    const asked = request({
      scope: 'occurrence',
      occurrence: slot,
      successor: own,
      before: stood,
      after: { ...stood, title: 'Jahresplanung' },
    });
    await carryPass(host, asked, NOTHING_CARRIED);
    expect(host.detachOccurrence).toHaveBeenCalledTimes(1);
    expect(host.groupEvents).toHaveBeenCalledWith([
      own,
      expect.objectContaining({ event_id: 'ev-b-own' }),
    ]);
  });
});
