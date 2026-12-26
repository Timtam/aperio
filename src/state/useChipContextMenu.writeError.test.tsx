import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { eventWriteErrorMessage, writeErrorMessage } from '@aperio/shared';

import type { Calendar, CalendarEvent, Task } from '../api/types';
import i18n from '../i18n';

/**
 * A write from a chip's or a row's context menu that failed reads the view
 * again (decision 277): a delete may have landed in part — a calendar walk
 * that lost an answer, a meeting cancelled before its DELETE failed — and the
 * view's own Delete key already reads again. Before, the menu only said the
 * failure, and the grid kept showing what may be gone.
 */

/** The meeting that could go with the event. */
const { meeting } = vi.hoisted(() => ({ meeting: { current: null as unknown } }));
const { invokeMock, invalidateData, announced, menuPick, writeFails, waits, series } = vi.hoisted(() => {
  const announced: string[] = [];
  /** The entry the native menu answers with. */
  const menuPick: { current: string | null } = { current: null };
  /** What every write fails with. */
  const writeFails: { current: unknown } = { current: null };
  /** The provider cannot take a write now, and one that may wait does. */
  const waits = { current: false };
  /** The series a colour change reads before it writes. */
  const series: { current: unknown } = { current: null };
  const invokeMock = vi.fn((command: string, args?: unknown) => {
    if (command === 'show_context_menu') return Promise.resolve(menuPick.current);
    if (command === 'event_groups_for_events') return Promise.resolve([]);
    if (command === 'pending_changes') return Promise.resolve({ accounts: [], changes: [] });
    if (command === 'list_accounts') {
      return Promise.resolve([{ id: 'webex', kind_short_name: 'Webex' }]);
    }
    if (command === 'meeting_before_deletion') return Promise.resolve(meeting.current);
    if (['delete_event', 'set_event_color', 'update_event', 'delete_task'].includes(command)) {
      if (writeFails.current) return Promise.reject(writeFails.current);
      if (waits.current && (args as { mayWait?: boolean }).mayWait) {
        const { event } = args as { event?: Record<string, unknown> };
        const pending = event ? 'not_sent' : 'deleting';
        return Promise.resolve({ ...(event ?? (EVENT as object)), pending });
      }
      // A written event comes back with the resource's new ETag, as a
      // CalDAV server answers.
      if (command === 'update_event') {
        const sent = (args as { event: Record<string, unknown> }).event;
        return Promise.resolve({ ...sent, etag: `${String(sent.etag)}+1` });
      }
      return Promise.resolve(null);
    }
    if (command === 'get_event_by_id') return Promise.resolve(series.current);
    return Promise.resolve(null);
  });
  return { invokeMock, invalidateData: vi.fn(), announced, menuPick, writeFails, waits, series };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({
    openEventDialog: () => {},
    openTaskDialog: () => {},
    openMoveCopy: () => {},
    openEventGroup: () => {},
    openPlanTask: () => {},
    invalidateData,
  }),
}));
const CALENDAR = {
  id: 'work',
  name: 'Arbeit',
  read_only: false,
  account_id: 'acc-google',
} as unknown as Calendar;
const LOCAL = {
  id: 'home',
  name: 'Zuhause',
  read_only: false,
  account_id: 'local',
} as unknown as Calendar;
const FEED = {
  id: 'feed',
  name: 'Feiertage',
  read_only: true,
  account_id: 'acc-ical',
} as unknown as Calendar;
const STORE = {
  colorLabels: [{ id: 'blue', name: 'Blau', ad_hoc: false }],
  calendars: [CALENDAR, LOCAL, FEED],
};
vi.mock('./calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('./useTaskStatusToggle', () => ({ useTaskStatusActions: () => ({ set: vi.fn() }) }));
vi.mock('./useTaskPriority', () => ({ useTaskPriorityAction: () => vi.fn() }));
vi.mock('./taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ priorityScale: 'two-level' }),
}));

import { useChipContextMenu } from './useChipContextMenu';

const EVENT = {
  id: 'ev-1',
  calendar_id: 'work',
  title: 'Planung',
  description: null,
  location: null,
  start: '2026-06-15T08:00:00.000Z',
  end: '2026-06-15T09:00:00.000Z',
  all_day: false,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

const TASK = {
  id: 't-1',
  list_id: 'L1',
  title: 'Bericht',
  status: 'open',
  priority: 'medium',
  parent_id: null,
  assignees: [],
} as unknown as Task;

afterEach(() => {
  invokeMock.mockClear();
  invalidateData.mockClear();
  announced.length = 0;
  menuPick.current = null;
  writeFails.current = null;
  waits.current = false;
  series.current = null;
  meeting.current = null;
});

const LOST = { code: 'network', message: 'connection reset' };
const t = (key: string, values?: Record<string, unknown>): string =>
  i18n.t(key, values as never) as unknown as string;

describe('the colour menu on one occurrence', () => {
  it('writes the series as stored, with only its colour changed', async () => {
    // A calendar that stores the colour on the event: the whole row goes
    // back, and the occurrence's start must not become the series' (TODO
    // B14, "Farbmenü am Termin-Chip bei einem Vorkommen").
    const master = {
      ...EVENT,
      id: 'series-1',
      calendar_id: 'home',
      start: '2026-06-01T08:00:00.000Z',
      end: '2026-06-01T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
      tzid: null,
    };
    series.current = master;
    menuPick.current = 'color:blue';
    const occurrence = {
      ...master,
      id: 'series-1@2026-06-15T08:00:00.000Z',
      series_id: 'series-1',
      occurrence_start: '2026-06-15T08:00:00.000Z',
      start: '2026-06-15T08:00:00.000Z',
      end: '2026-06-15T09:00:00.000Z',
    } as unknown as CalendarEvent;
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForEvent(occurrence);
    });
    const write = invokeMock.mock.calls.find((call) => call[0] === 'update_event');
    const sent = (write as unknown as [string, { event: CalendarEvent }])[1].event;
    expect(sent.id).toBe('series-1');
    expect(sent.start).toBe('2026-06-01T08:00:00.000Z');
    expect(sent.end).toBe('2026-06-01T09:00:00.000Z');
    expect(sent.color_label).toBe('blue');
  });

  it('writes the single change of the series too, so the chip used shows it', async () => {
    // Toni, 2026-11-29: "Serie und dieses Vorkommen".
    const master = {
      ...EVENT,
      id: 'series-1',
      calendar_id: 'home',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
      tzid: null,
    };
    series.current = master;
    menuPick.current = 'color:blue';
    const moved = {
      ...master,
      id: 'series-1::rid::2026-06-15T08:00:00Z',
      recurrence: null,
      start: '2026-06-15T10:00:00.000Z',
      end: '2026-06-15T11:00:00.000Z',
      // One CalDAV resource holds both, under one ETag.
      etag: 'E1',
    } as unknown as CalendarEvent;
    series.current = { ...master, etag: 'E1' };
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForEvent(moved);
    });
    const written = invokeMock.mock.calls
      .filter((call) => call[0] === 'update_event')
      .map((call) => ((call as unknown[])[1] as { event: CalendarEvent }).event);
    expect(written.map((e) => [e.id, e.start, e.color_label, e.etag])).toEqual([
      ['series-1', master.start, 'blue', 'E1'],
      // Without the ETag the series' write made stale: the adapter matches
      // against the resource as it reads it now (review rounds 2 and 3).
      ['series-1::rid::2026-06-15T08:00:00Z', '2026-06-15T10:00:00.000Z', 'blue', null],
    ]);
  });

  it('lets the colour of a series wait, and that of a changed occurrence behind it', async () => {
    const rule = { rrule: 'FREQ=WEEKLY', exceptions: [] };
    const master = { ...EVENT, id: 'series-1', calendar_id: 'home', recurrence: rule };
    const moved = { ...master, id: 'series-1::rid::2026-06-15T08:00:00Z', recurrence: null };
    series.current = master;
    menuPick.current = 'color:blue';
    waits.current = true;
    const { result } = renderHook(() => useChipContextMenu());
    const pick = async (event: unknown) => {
      invokeMock.mockClear();
      await act(async () => {
        await result.current.openForEvent(event as CalendarEvent);
      });
      const writes = invokeMock.mock.calls.filter(([command]) => command === 'update_event');
      return writes.map((call) => (call as unknown[])[1] as { before?: unknown; mayWait?: boolean });
    };
    const isKept = /^Farbe für „Planung" gesetzt\. Auf diesem Gerät gespeichert\. /;
    const [write] = await pick(master);
    expect(write).toMatchObject({ before: master, mayWait: true });
    expect(announced).toEqual([expect.stringMatching(isKept)]);
    // Its own colour is written right behind, against what the first one left. Said once.
    const both = await pick(moved);
    expect(both).toMatchObject([
      { before: master, mayWait: true },
      { before: moved, mayWait: true },
    ]);
    expect(announced.slice(1)).toEqual([expect.stringMatching(isKept)]);
  });

  it('takes away a colour no label here matches', async () => {
    // The host keeps such a colour when a save only carries it along; "none"
    // was chosen, so it goes out as none.
    menuPick.current = 'color:none';
    const event = { ...EVENT, calendar_id: 'home', color_hex: '#123456' } as CalendarEvent;
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForEvent(event);
    });
    const write = invokeMock.mock.calls.find((call) => call[0] === 'update_event');
    const sent = (write as unknown as [string, { event: CalendarEvent }])[1].event;
    expect([sent.color_label, sent.color_hex]).toEqual([null, null]);
  });

  it('offers no Move and no Delete on a calendar Aperio cannot write to', async () => {
    menuPick.current = null;
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForEvent({ ...EVENT, calendar_id: 'feed' } as CalendarEvent);
    });
    const menu = invokeMock.mock.calls.find((call) => call[0] === 'show_context_menu');
    const shown = JSON.stringify((menu as unknown[])[1]);
    expect(shown).toContain('"edit"');
    expect(shown).not.toContain('"move"');
    expect(shown).not.toContain('"delete"');
    expect(shown).not.toContain('"cancel-notify"');
  });

  it('writes nothing when the series cannot be read', async () => {
    series.current = null;
    menuPick.current = 'color:blue';
    const occurrence = {
      ...EVENT,
      id: 'series-1@2026-06-15T08:00:00.000Z',
      series_id: 'series-1',
      occurrence_start: '2026-06-15T08:00:00.000Z',
      calendar_id: 'home',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
      tzid: null,
    } as unknown as CalendarEvent;
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForEvent(occurrence);
    });
    expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(false);
    expect(announced.length).toBe(1);
  });
});

describe('the context menu and a deletion that waits', () => {
  it('says that the event goes later', async () => {
    menuPick.current = 'delete';
    waits.current = true;
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForEvent(EVENT);
    });
    expect(announced).toEqual([expect.stringMatching(/^„Planung“ wird gelöscht, sobald /)]);
    expect(invalidateData).toHaveBeenCalledTimes(1);
  });
});

describe('the context menu on an event with a meeting (S5)', () => {
  it('lets the view ask before it deletes', async () => {
    menuPick.current = 'delete';
    const requestDelete = vi.fn();
    const { result } = renderHook(() => useChipContextMenu({ requestDelete }));
    const pick = () => act(async () => void (await result.current.openForEvent(EVENT)));
    const deleted = () => invokeMock.mock.calls.filter((call) => call[0] === 'delete_event');
    meeting.current = { account_id: 'webex', preselected: false, tells_guests: false };
    await pick();
    expect(requestDelete).toHaveBeenCalledWith(EVENT, undefined);
    // The entry said already whether the guests are told.
    for (const [entry, tells] of [['cancel-silent', false], ['cancel-notify', true]] as const) {
      menuPick.current = entry;
      await pick();
      expect(requestDelete).toHaveBeenLastCalledWith(EVENT, tells);
    }
    expect(deleted()).toHaveLength(0);
    meeting.current = null;
    await pick();
    expect(requestDelete).toHaveBeenCalledTimes(3);
    expect(deleted()).toHaveLength(1);
  });
});

describe('the context menu after a write that failed (277)', () => {
  it.each(['delete', 'color:blue'])('reads the view again after an event %s failed', async (pick) => {
    menuPick.current = pick;
    writeFails.current = LOST;
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForEvent(EVENT);
    });
    expect(announced).toEqual([eventWriteErrorMessage(LOST, t)]);
    expect(invalidateData).toHaveBeenCalledTimes(1);
  });

  it('reads the view again after a task delete failed', async () => {
    menuPick.current = 'delete';
    writeFails.current = LOST;
    const { result } = renderHook(() => useChipContextMenu());
    await act(async () => {
      await result.current.openForTask(TASK);
    });
    expect(announced).toEqual([writeErrorMessage(LOST, t)]);
    expect(invalidateData).toHaveBeenCalledTimes(1);
  });
});
