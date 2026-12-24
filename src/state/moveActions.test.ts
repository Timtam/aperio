import { beforeEach, describe, expect, it, vi } from 'vitest';

import { SeriesNotLoadedError } from '@aperio/shared';

import type { CalendarEvent, Task, TaskList } from '../api/types';

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import {
  EVENT_DND_TYPE,
  SeriesShiftRefusedError,
  moveEventToDay,
  moveEventToSlot,
  moveOrCopyEvent,
  moveTaskToBacklog,
  readEventDrag,
  readTaskDrag,
  scheduleTaskOnDay,
  setEventDrag,
  setTaskDrag,
  TASK_DND_TYPE,
  InvitationLockedError,
  CalendarReadOnlyError,
} from './moveActions';

/** An expanded recurring occurrence (what the views/dialog hand in). */
function occurrence(): CalendarEvent {
  return {
    id: 'e1@2026-06-15T09:00:00.000Z',
    series_id: 'e1',
    occurrence_start: '2026-06-15T09:00:00.000Z',
    calendar_id: 'c1',
    title: 'Standup',
    description: null,
    location: null,
    start: '2026-06-15T09:00:00.000Z',
    end: '2026-06-15T09:30:00.000Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
  } as unknown as CalendarEvent;
}

/** Minimal DataTransfer stand-in (jsdom doesn't supply one). */
function fakeDataTransfer(): DataTransfer {
  const store = new Map<string, string>();
  return {
    effectAllowed: '',
    setData(type: string, val: string) {
      store.set(type, val);
    },
    getData(type: string) {
      return store.get(type) ?? '';
    },
    get types() {
      return Array.from(store.keys());
    },
  } as unknown as DataTransfer;
}

describe('a calendar Aperio cannot write to', () => {
  it('refuses a drag before anything is written', async () => {
    // An iCal subscription or a read-only share: the adapter would refuse,
    // and an occurrence carved out would write a new event and an EXDATE.
    const feed = { read_only: true };
    await expect(
      moveEventToDay(occurrence(), '2026-07-21', 'occurrence', feed),
    ).rejects.toBeInstanceOf(CalendarReadOnlyError);
    await expect(
      moveEventToSlot(occurrence(), '2026-07-21', 600, 'series', feed),
    ).rejects.toBeInstanceOf(CalendarReadOnlyError);
    expect(invokeMock).not.toHaveBeenCalled();
  });
});

describe('a meeting somebody else organizes', () => {
  const invitation = {
    ...occurrence(),
    calendar_id: 'cal-icloud',
    organized_elsewhere: true,
  } as unknown as CalendarEvent;
  const icloud = { invitations_reply_only: true };

  it('refuses a drag to another day before anything is written (77a)', async () => {
    // Carving an occurrence out writes a NEW event and an EXDATE — no update
    // the host or the adapter could refuse — so this is the only guard, and
    // the organizer would otherwise get a decline for a drag.
    await expect(
      moveEventToDay(invitation, '2026-07-21', 'occurrence', icloud),
    ).rejects.toBeInstanceOf(InvitationLockedError);
    await expect(
      moveEventToSlot(invitation, '2026-07-21', 600, 'series', icloud),
    ).rejects.toBeInstanceOf(InvitationLockedError);
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('lets your own meeting move, and one whose calendar takes edits', async () => {
    // A one-off row, so the move writes instead of loading a series first.
    const oneOff = {
      id: 'p1',
      calendar_id: 'cal-icloud',
      title: 'Einzeln',
      start: '2026-06-15T09:00:00.000Z',
      end: '2026-06-15T10:00:00.000Z',
      recurrence: null,
      organized_elsewhere: true,
    } as unknown as CalendarEvent;
    await expect(
      moveEventToDay(
        { ...oneOff, organized_elsewhere: false } as unknown as CalendarEvent,
        '2026-07-21',
        'series',
        icloud,
      ),
    ).resolves.toBe(true);
    invokeMock.mockClear();
    // The same meeting on a provider that takes an invitee's edits.
    await expect(
      moveEventToDay(oneOff, '2026-07-21', 'series', { invitations_reply_only: false }),
    ).resolves.toBe(true);
  });
});

describe('moveActions drag payloads', () => {
  it('round-trips a task drag (incl. its family + legacy id)', () => {
    const dt = fakeDataTransfer();
    const task = { id: 't1', list_id: 'L1', title: 'A' } as Task;
    const child = { id: 't2', list_id: 'L2', parent_id: 't1' } as Task;
    const grandchild = { id: 't3', list_id: 'L1', parent_id: 't2' } as Task;
    const other = { id: 't4', list_id: 'L1', parent_id: null } as Task;
    // Another server's task may have the same number as this one.
    const foreign = { id: 't5', list_id: 'M1', parent_id: 't1' } as Task;
    const lists = [
      { id: 'L1', account_id: 'home' },
      { id: 'L2', account_id: 'home' },
      { id: 'M1', account_id: 'work' },
    ] as TaskList[];
    setTaskDrag(dt, task, [grandchild, other, foreign, child, task], lists);

    // The custom type is visible on dragover (via `types`), and the legacy
    // text/aperio-task id keeps the week-planner day-drop working.
    expect(dt.types).toContain(TASK_DND_TYPE);
    expect(dt.getData('text/aperio-task')).toBe('t1');

    const payload = readTaskDrag(dt);
    expect(payload?.task.id).toBe('t1');
    expect(payload?.family.map((row) => row.id)).toEqual(['t2', 't3']);
  });

  it('returns null for a missing/invalid task payload', () => {
    expect(readTaskDrag(fakeDataTransfer())).toBeNull();
  });

  it('round-trips an event drag', () => {
    const dt = fakeDataTransfer();
    const event = { id: 'e1', calendar_id: 'c1', title: 'X' } as CalendarEvent;
    setEventDrag(dt, event);

    expect(dt.types).toContain(EVENT_DND_TYPE);
    const back = readEventDrag(dt);
    expect(back?.id).toBe('e1');
    expect(back?.calendar_id).toBe('c1');
  });

  it('returns null for a missing event payload', () => {
    expect(readEventDrag(fakeDataTransfer())).toBeNull();
  });
});

describe('moveActions time-axis moves', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation(
      (_cmd: string, args: { task: Task }) => args.task,
    );
  });

  it('scheduleTaskOnDay sets scheduled_date on the day', async () => {
    await scheduleTaskOnDay({ id: 't', scheduled_date: null } as Task, '2026-06-15');
    const [cmd, args] = invokeMock.mock.calls[0];
    expect(cmd).toBe('update_task');
    expect(args.task.scheduled_date).toBe('2026-06-15');
  });

  it('moveTaskToBacklog unschedules + reopens a completed task but KEEPS the deadline', async () => {
    await moveTaskToBacklog({
      id: 't',
      scheduled_date: '2026-06-15',
      scheduled_time: '09:00',
      deadline_date: '2026-06-20',
      deadline_time: '17:00',
      status: 'completed',
    } as Task);
    const { task } = invokeMock.mock.calls[0][1];
    expect(task.scheduled_date).toBeNull();
    expect(task.scheduled_time).toBeNull();
    // The deadline is independent data — unscheduling must not drop it.
    expect(task.deadline_date).toBe('2026-06-20');
    expect(task.deadline_time).toBe('17:00');
    expect(task.status).toBe('open');
  });

  it('moveTaskToBacklog preserves a non-completed status', async () => {
    await moveTaskToBacklog({
      id: 't',
      status: 'in_progress',
      scheduled_date: '2026-06-15',
    } as Task);
    expect(invokeMock.mock.calls[0][1].task.status).toBe('in_progress');
  });
});

describe('moveOrCopyEvent recurrence scope (§7.5)', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue({});
  });

  it('copy + occurrence → one standalone create, recurrence stripped, no EXDATE', async () => {
    await moveOrCopyEvent(occurrence(), 'c2', 'copy', 'occurrence');
    expect(invokeMock.mock.calls).toHaveLength(1);
    const [cmd, args] = invokeMock.mock.calls[0];
    expect(cmd).toBe('create_event');
    expect(args.request.calendar_id).toBe('c2');
    expect(args.request.recurrence).toBeNull();
    // The occurrence's concrete time, not the master's stored start.
    expect(args.request.start).toBe('2026-06-15T09:00:00.000Z');
  });

  it('move + occurrence → create standalone, THEN EXDATE the source series', async () => {
    await moveOrCopyEvent(occurrence(), 'c2', 'move', 'occurrence');
    // What waits of the series arrives before the first of the two writes, but no
    // deletion of it is taken back for one occurrence that leaves it.
    const [settled, ...calls] = invokeMock.mock.calls;
    expect(settled).toEqual(['settle_event', { id: 'e1', calendarId: 'c1', opened: null }]);
    expect(calls).toHaveLength(2);
    expect(calls[0][0]).toBe('create_event');
    expect(calls[0][1].request.recurrence).toBeNull();
    // EXDATE targets the MASTER series id + the occurrence date on the source.
    expect(calls[1][0]).toBe('add_event_exdate');
    expect(calls[1][1]).toMatchObject({
      id: 'e1',
      occurrence: '2026-06-15T09:00:00.000Z',
      calendarId: 'c1',
    });
  });

  /** The series `occurrence()` belongs to: it starts two weeks earlier. */
  const seriesMaster = () =>
    ({
      ...occurrence(),
      id: 'e1',
      series_id: null,
      occurrence_start: null,
      start: '2026-06-01T09:00:00.000Z',
      end: '2026-06-01T09:30:00.000Z',
    }) as unknown as CalendarEvent;
  /** The master `get_event_by_id` answers, and the whole series
   *  `get_whole_series` answers with its rows, or a read that fails. */
  const serving = (
    series: CalendarEvent | null,
    rows: CalendarEvent[] = [],
    rowsFail = false,
  ) =>
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === 'get_event_by_id') return Promise.resolve(series);
      if (cmd === 'get_whole_series') {
        return rowsFail
          ? Promise.reject({ code: 'network', message: 'offline' })
          : Promise.resolve({ series, rows });
      }
      return Promise.resolve({});
    });
  const callsTo = (cmd: string) => invokeMock.mock.calls.filter((call) => call[0] === cmd);

  it('copy + series → copies the series from its own start with its rule, no EXDATE', async () => {
    serving(seriesMaster());
    await moveOrCopyEvent(occurrence(), 'c2', 'copy', 'series');
    const creates = callsTo('create_event');
    expect(creates).toHaveLength(1);
    expect(creates[0][1].request.recurrence).toMatchObject({ rrule: 'FREQ=DAILY' });
    // From an occurrence the copy used to start at that occurrence.
    expect(creates[0][1].request.start).toBe('2026-06-01T09:00:00.000Z');
    expect(callsTo('add_event_exdate')).toHaveLength(0);
  });

  it('move + series → moves the master as it is via update_event, no create/EXDATE', async () => {
    serving(seriesMaster());
    await moveOrCopyEvent(occurrence(), 'c2', 'move', 'series');
    const updates = callsTo('update_event');
    expect(updates).toHaveLength(1);
    const { event } = updates[0][1];
    expect(event.id).toBe('e1'); // master series id, not the occurrence id
    expect(event.calendar_id).toBe('c2');
    expect(event.start).toBe('2026-06-01T09:00:00.000Z');
    expect(callsTo('create_event')).toHaveLength(0);
  });

  it('move + series from a provider override keeps the rule of the master', async () => {
    // An override carries no rule; written as the series it dropped the rule.
    serving(seriesMaster());
    const override = {
      ...occurrence(),
      id: 'e1::rid::2026-06-15T09:00:00Z',
      series_id: null,
      occurrence_start: null,
      recurrence: null,
    } as unknown as CalendarEvent;
    await moveOrCopyEvent(override, 'c2', 'move', 'series');
    const { event } = callsTo('update_event')[0][1];
    expect(event.id).toBe('e1');
    expect(event.recurrence).toMatchObject({ rrule: 'FREQ=DAILY' });
    expect(event.start).toBe('2026-06-01T09:00:00.000Z');
  });

  it('writes nothing when the series cannot be loaded', async () => {
    serving(null);
    await expect(moveOrCopyEvent(occurrence(), 'c2', 'move', 'series')).rejects.toBeInstanceOf(
      SeriesNotLoadedError,
    );
    await expect(moveOrCopyEvent(occurrence(), 'c2', 'copy', 'series')).rejects.toThrow(
      /could not be loaded/,
    );
    expect(callsTo('update_event')).toHaveLength(0);
    expect(callsTo('create_event')).toHaveLength(0);
  });

  /** The series from 1 June with the 3 June deleted and the 5 June changed
   *  elsewhere: Exchange lists the changed slot too, and keeps its row. */
  const withDeletions = () =>
    ({
      ...seriesMaster(),
      recurrence: {
        rrule: 'FREQ=DAILY',
        exceptions: ['2026-06-03T09:00:00Z', '2026-06-05T09:00:00Z'],
      },
      tzid: null,
    }) as unknown as CalendarEvent;
  const changedRow = () =>
    ({
      ...seriesMaster(),
      id: 'e1::rid::2026-06-05T09:00:00Z',
      start: '2026-06-05T11:00:00.000Z',
      end: '2026-06-05T11:30:00.000Z',
      recurrence: null,
    }) as unknown as CalendarEvent;

  it('move + series carries only the real deletions: the changed occurrence comes back (224, 259)', async () => {
    serving(withDeletions(), [changedRow()]);
    await moveOrCopyEvent(occurrence(), 'c2', 'move', 'series');
    const { event } = callsTo('update_event')[0][1];
    expect(event.recurrence.exceptions).toEqual(['2026-06-03T09:00:00Z']);
    // From its provider: the original is deleted afterwards.
    expect(callsTo('get_whole_series')).toHaveLength(1);
    expect(callsTo('get_whole_series')[0][1]).toMatchObject({
      event: { calendar_id: 'c1', id: 'e1' },
      live: true,
    });
  });

  it('copy + series carries only the real deletions, and keeps the series without a zone (262)', async () => {
    serving(withDeletions(), [changedRow()]);
    // On a Berlin device the copy still goes without a zone: nothing on the
    // way stamps the device's.
    const zone = vi
      .spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions')
      .mockReturnValue({ timeZone: 'Europe/Berlin' } as Intl.ResolvedDateTimeFormatOptions);
    try {
      await moveOrCopyEvent(occurrence(), 'c2', 'copy', 'series');
    } finally {
      zone.mockRestore();
    }
    const { request } = callsTo('create_event')[0][1];
    expect(request.recurrence.exceptions).toEqual(['2026-06-03T09:00:00Z']);
    expect(request.tzid).toBeNull();
  });

  it('writes nothing when the series cannot be read whole', async () => {
    serving(withDeletions(), [], true);
    await expect(moveOrCopyEvent(occurrence(), 'c2', 'move', 'series')).rejects.toBeInstanceOf(
      SeriesNotLoadedError,
    );
    await expect(moveOrCopyEvent(occurrence(), 'c2', 'copy', 'series')).rejects.toBeInstanceOf(
      SeriesNotLoadedError,
    );
    expect(callsTo('update_event')).toHaveLength(0);
    expect(callsTo('create_event')).toHaveLength(0);
  });

  it('a non-recurring event ignores occurrence scope (whole-row move)', async () => {
    const plain = {
      id: 'p1',
      calendar_id: 'c1',
      title: 'One-off',
      start: '2026-06-15T09:00:00.000Z',
      end: '2026-06-15T10:00:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    await moveOrCopyEvent(plain, 'c2', 'move', 'occurrence');
    // Not an expanded occurrence → falls back to whole-series move (update).
    expect(invokeMock.mock.calls).toHaveLength(1);
    expect(invokeMock.mock.calls[0][0]).toBe('update_event');
  });
});

describe('moveEventToDay (planner drag-and-drop)', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue({});
  });

  /** Local YYYY-MM-DD of an instant (mirrors the views' day keys). */
  const localKey = (iso: string, plusDays = 0) => {
    const d = new Date(iso);
    d.setDate(d.getDate() + plusDays);
    const mm = String(d.getMonth() + 1).padStart(2, '0');
    const dd = String(d.getDate()).padStart(2, '0');
    return `${d.getFullYear()}-${mm}-${dd}`;
  };

  it('moves a plain event to another day, keeping time + duration', async () => {
    const plain = {
      id: 'p1',
      calendar_id: 'c1',
      title: 'One-off',
      start: '2026-06-15T09:00:00.000Z',
      end: '2026-06-15T10:30:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    const target = localKey(plain.start, 2);
    const moved = await moveEventToDay(plain, target);
    expect(moved).toBe(true);
    const [cmd, args] = invokeMock.mock.calls[0];
    expect(cmd).toBe('update_event');
    const newStart = new Date(args.event.start);
    const newEnd = new Date(args.event.end);
    // Landed on the target local day…
    expect(localKey(args.event.start)).toBe(target);
    // …with the wall-clock time preserved…
    const old = new Date(plain.start);
    expect(newStart.getHours()).toBe(old.getHours());
    expect(newStart.getMinutes()).toBe(old.getMinutes());
    // …and the duration intact (90 min).
    expect(newEnd.getTime() - newStart.getTime()).toBe(90 * 60 * 1000);
  });

  it('lets a dragged event wait for its provider, and says how its save came back', async () => {
    const plain = {
      id: 'p1',
      calendar_id: 'c1',
      title: 'One-off',
      start: '2026-06-15T09:00:00.000Z',
      end: '2026-06-15T10:30:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    invokeMock.mockImplementation((_cmd: string, args: { event: object }) =>
      Promise.resolve({ ...args.event, pending: 'not_sent' }),
    );
    const saved: CalendarEvent[] = [];
    await moveEventToDay(plain, localKey(plain.start, 2), 'series', null, {
      onSaved: (event) => saved.push(event),
    });
    expect(invokeMock.mock.calls[0][1]).toMatchObject({ before: plain, mayWait: true });
    expect(saved.map((event) => event.pending)).toEqual(['not_sent']);
  });

  it('same-day drop is a no-op', async () => {
    const plain = {
      id: 'p1',
      calendar_id: 'c1',
      start: '2026-06-15T09:00:00.000Z',
      end: '2026-06-15T10:00:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    const moved = await moveEventToDay(plain, localKey(plain.start));
    expect(moved).toBe(false);
    expect(invokeMock.mock.calls).toHaveLength(0);
  });

  it('occurrence scope detaches: standalone create on the target day, then EXDATE', async () => {
    const occ = occurrence();
    const target = localKey(occ.start, 3);
    const moved = await moveEventToDay(occ, target, 'occurrence');
    expect(moved).toBe(true);
    // What waits of the series arrives before the first of the two writes.
    const [settled, ...calls] = invokeMock.mock.calls;
    expect(settled).toEqual(['settle_event', { id: 'e1', calendarId: 'c1', opened: null }]);
    expect(calls).toHaveLength(2);
    expect(calls[0][0]).toBe('create_event');
    expect(calls[0][1].request.calendar_id).toBe('c1'); // same calendar
    expect(calls[0][1].request.recurrence).toBeNull(); // detached
    expect(localKey(calls[0][1].request.start)).toBe(target);
    expect(calls[1][0]).toBe('add_event_exdate');
    expect(calls[1][1]).toMatchObject({
      id: 'e1',
      occurrence: '2026-06-15T09:00:00.000Z',
      calendarId: 'c1',
    });
  });

  /**
   * Decision 79b: where the provider can keep a changed occurrence inside its
   * series, a drag writes that occurrence — not a copy beside a hole. The
   * calendar says whether it can; a calendar that says nothing keeps the
   * carve-out above, which is what every calendar did before.
   */
  it('occurrence scope writes the occurrence itself where the calendar holds one', async () => {
    const occ = occurrence();
    const target = localKey(occ.start, 3);
    const moved = await moveEventToDay(occ, target, 'occurrence', {
      stores_occurrence_exceptions: true,
    });
    expect(moved).toBe(true);
    const calls = invokeMock.mock.calls;
    // One write, and no hole in the series.
    expect(calls.map(([cmd]) => cmd)).toEqual(['update_event']);
    const [, args] = calls[0];
    // The id ADDRESSES the occurrence: the series, and the slot it stands in.
    expect(args.event.id).toBe('e1::rid::2026-06-15T09:00:00Z');
    expect(args.event.recurrence).toBeNull();
    expect(localKey(args.event.start)).toBe(target);
    // The copy it was made from goes under the id its provider knows.
    expect(args.before).toMatchObject({ id: 'e1', start: occ.start });
  });

  it("a detached occurrence names its series' organizer, so the host keeps it out", async () => {
    // Decision 72a: the standalone copy is a create, and the provider may still
    // list the organizer among the invitees the copy takes along.
    const occ = {
      ...occurrence(),
      attendees: ['Boss <boss@example.com>', 'bob@example.com'],
      organizer: 'boss@example.com',
      organized_elsewhere: true,
    } as unknown as CalendarEvent;
    await moveEventToDay(occ, localKey(occ.start, 3), 'occurrence');
    const created = invokeMock.mock.calls.find(([cmd]) => cmd === 'create_event');
    const request = created?.[1].request;
    expect(request.organizer).toBe('boss@example.com');
    expect(request.organized_elsewhere).toBe(true);
    // A copy never asks the provider to invite anyone (checked 2026-11-30:
    // every adapter then stays silent).
    expect(request.send_invitations).toBeUndefined();
  });

  it('occurrence scope moves a provider override in place, by its own id', async () => {
    // An occurrence changed before: the provider's row for slot 09:00, which
    // now sits at 14:00. Dragging it must move that row, not create a copy
    // and carve the slot out again.
    const override = {
      id: 'e1::rid::2026-06-15T09:00:00.000Z',
      calendar_id: 'c1',
      title: 'Standup, moved',
      description: null,
      location: null,
      start: '2026-06-15T14:00:00.000Z',
      end: '2026-06-15T14:30:00.000Z',
      all_day: false,
      recurrence: null,
      color_label: null,
      reminders: [],
      sound: null,
      attendees: [],
    } as unknown as CalendarEvent;
    const target = localKey(override.start, 3);
    expect(await moveEventToDay(override, target, 'occurrence')).toBe(true);
    const calls = invokeMock.mock.calls;
    expect(calls.map(([cmd]) => cmd)).toEqual(['update_event']);
    const [, args] = calls[0];
    expect(args.event.id).toBe(override.id);
    expect(args.before).toEqual(override);
    expect(args.event.recurrence).toBeNull();
    expect(localKey(args.event.start)).toBe(target);
    expect(new Date(args.event.end).getTime() - new Date(args.event.start).getTime()).toBe(
      30 * 60 * 1000,
    );
  });

  it('a colour kept on the device follows an exception Exchange detaches', async () => {
    // Exchange will not move an exception past a neighbouring occurrence; the
    // adapter answers with a new single. The colour sat under the override's
    // id, which names nothing afterwards.
    const override = {
      id: 'M:MASTER|MCK::rid::2026-06-15T09:00:00Z',
      calendar_id: 'c1',
      title: 'Standup, moved',
      description: null,
      location: null,
      start: '2026-06-15T09:00:00.000Z',
      end: '2026-06-15T09:30:00.000Z',
      all_day: false,
      recurrence: null,
      color_label: 'red',
      reminders: [],
      sound: null,
      attendees: [],
    } as unknown as CalendarEvent;
    invokeMock.mockImplementation((cmd: string, args: { event?: CalendarEvent }) =>
      Promise.resolve(
        cmd === 'update_event' ? { ...args.event, id: 'S:NEW|NCK' } : undefined,
      ),
    );
    expect(await moveEventToDay(override, localKey(override.start, 3), 'occurrence')).toBe(true);
    const colours = invokeMock.mock.calls
      .filter(([cmd]) => cmd === 'set_event_color')
      .map(([, args]) => args);
    expect(colours).toEqual([
      { eventId: 'S:NEW|NCK', calendarId: 'c1', colorLabelId: 'red' },
      { eventId: override.id, calendarId: 'c1', colorLabelId: null },
    ]);
  });
});

describe('an occurrence moved, copied or dragged keeps the zones it stood on (T9, E6)', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue({});
  });

  /** Local YYYY-MM-DD of an instant, a few days on. */
  const localKey = (iso: string, plusDays = 0) => {
    const d = new Date(iso);
    d.setDate(d.getDate() + plusDays);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  };
  /** An occurrence of a series that starts in Berlin and ends in New York. */
  const zoned = (extra: object = {}) =>
    ({
      ...occurrence(),
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
      ...extra,
    }) as unknown as CalendarEvent;
  const sent = (cmd: string) => {
    const args = invokeMock.mock.calls.find((call) => call[0] === cmd)?.[1];
    return (args?.event ?? args?.request) as CalendarEvent;
  };

  it("copies and moves an occurrence to another calendar with its series' zones", async () => {
    for (const mode of ['copy', 'move'] as const) {
      invokeMock.mockClear();
      await moveOrCopyEvent(zoned(), 'c2', mode, 'occurrence');
      const created = sent('create_event');
      expect(created.recurrence).toBeNull();
      expect(created.tzid).toBe('Europe/Berlin');
      expect(created.end_tzid).toBe('America/New_York');
    }
  });

  it('carves a dragged occurrence out as a single with its zones', async () => {
    const occ = zoned();
    await moveEventToDay(occ, localKey(occ.start, 3), 'occurrence');
    const created = sent('create_event');
    expect(created.tzid).toBe('Europe/Berlin');
    expect(created.end_tzid).toBe('America/New_York');
  });

  it('writes a dragged occurrence in place with its zones, an exception with its own', async () => {
    const occ = zoned();
    await moveEventToDay(occ, localKey(occ.start, 3), 'occurrence', {
      stores_occurrence_exceptions: true,
    });
    expect(sent('update_event').tzid).toBe('Europe/Berlin');
    expect(sent('update_event').end_tzid).toBe('America/New_York');
    invokeMock.mockClear();
    // A changed occurrence the provider holds: its own zones, as read.
    const exception = zoned({
      id: 'e1::rid::2026-06-15T09:00:00.000Z',
      series_id: null,
      occurrence_start: null,
      recurrence: null,
      tzid: 'Asia/Calcutta',
      end_tzid: null,
    });
    await moveEventToDay(exception, localKey(exception.start, 3), 'occurrence');
    expect(sent('update_event').tzid).toBe('Asia/Calcutta');
    expect(sent('update_event').end_tzid).toBeNull();
  });

  it('gives an all-day occurrence no zone', async () => {
    const occ = zoned({
      all_day: true,
      start: '2026-06-15T00:00:00.000Z',
      end: '2026-06-16T00:00:00.000Z',
    });
    await moveEventToDay(occ, localKey(occ.start, 3), 'occurrence');
    expect(sent('create_event').tzid ?? null).toBeNull();
    expect(sent('create_event').end_tzid ?? null).toBeNull();
    invokeMock.mockClear();
    // Dragged in place, where the calendar holds a changed occurrence.
    await moveEventToDay(occ, localKey(occ.start, 3), 'occurrence', {
      stores_occurrence_exceptions: true,
    });
    expect(sent('update_event').tzid ?? null).toBeNull();
    expect(sent('update_event').end_tzid ?? null).toBeNull();
    invokeMock.mockClear();
    await moveOrCopyEvent(occ, 'c2', 'copy', 'occurrence');
    expect(sent('create_event').tzid ?? null).toBeNull();
    expect(sent('create_event').end_tzid ?? null).toBeNull();
  });
});

describe('moving a whole series (dragged with the whole-series scope)', () => {
  /** A weekly Monday series with an end date and one excluded Monday. */
  const master = {
    id: 'e1',
    calendar_id: 'c1',
    title: 'Standup',
    start: '2026-06-15T07:00:00.000Z',
    end: '2026-06-15T07:30:00.000Z',
    all_day: false,
    recurrence: {
      rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20260831T235959Z',
      exceptions: ['2026-06-29T07:00:00.000Z'],
    },
  } as unknown as CalendarEvent;

  const occurrenceOf = (series: CalendarEvent, iso: string) =>
    ({
      ...series,
      id: `e1@${iso}`,
      series_id: 'e1',
      occurrence_start: iso,
      start: iso,
      end: new Date(Date.parse(iso) + 30 * 60_000).toISOString(),
    }) as unknown as CalendarEvent;

  const localKey = (iso: string, plusDays = 0) => {
    const d = new Date(iso);
    d.setDate(d.getDate() + plusDays);
    const mm = String(d.getMonth() + 1).padStart(2, '0');
    const dd = String(d.getDate()).padStart(2, '0');
    return `${d.getFullYear()}-${mm}-${dd}`;
  };

  const serving = (series: CalendarEvent | null) =>
    invokeMock.mockImplementation((cmd: string) =>
      Promise.resolve(cmd === 'get_event_by_id' ? series : {}),
    );
  const written = () => invokeMock.mock.calls.find((call) => call[0] === 'update_event')?.[1].event;

  beforeEach(() => {
    invokeMock.mockReset();
    serving(master);
  });

  it('moves the start, the rule, the end date and the exceptions by the same number of days', async () => {
    // Dragged from a later Monday: the series must not start there.
    const occ = occurrenceOf(master, '2026-07-06T07:00:00.000Z');
    expect(await moveEventToDay(occ, localKey(occ.start, 1), 'series')).toBe(true);
    const row = written();
    expect(row.id).toBe('e1');
    expect(localKey(row.start)).toBe(localKey(master.start, 1));
    expect(row.recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=TU;UNTIL=20260901T235959Z');
    expect(row.recurrence.exceptions.map((e: string) => localKey(e))).toEqual([
      localKey('2026-06-29T07:00:00.000Z', 1),
    ]);
  });

  it('hands the saved series to the caller, so it can name deleted occurrences that came back (253)', async () => {
    invokeMock.mockImplementation((cmd: string, payload?: { event?: object }) =>
      Promise.resolve(
        cmd === 'get_event_by_id'
          ? master
          : cmd === 'update_event'
            ? { ...payload?.event, deletions_not_restored: ['2026-07-14T07:00:00.000Z'] }
            : {},
      ),
    );
    const occ = occurrenceOf(master, '2026-07-06T07:00:00.000Z');
    const saved: CalendarEvent[] = [];
    expect(
      await moveEventToDay(occ, localKey(occ.start, 1), 'series', null, {
        onSaved: (event) => saved.push(event),
      }),
    ).toBe(true);
    expect(saved.map((event) => event.deletions_not_restored)).toEqual([
      ['2026-07-14T07:00:00.000Z'],
    ]);
  });

  it('lets a dragged series wait, measured against the series as it is stored', async () => {
    const occ = occurrenceOf(master, '2026-07-06T07:00:00.000Z');
    await moveEventToDay(occ, localKey(occ.start, 1), 'series');
    const sent = invokeMock.mock.calls.find(([cmd]) => cmd === 'update_event');
    expect(sent?.[1]).toMatchObject({ before: master, mayWait: true });
  });

  it("sends the question's yes with the series' write only (250)", async () => {
    const occ = occurrenceOf(master, '2026-07-06T07:00:00.000Z');
    // Without it, a move asks nothing of the provider.
    expect(await moveEventToDay(occ, localKey(occ.start, 1), 'series')).toBe(true);
    expect(written().accepts_exception_loss).toBeUndefined();
    invokeMock.mockClear();
    serving(master);
    expect(
      await moveEventToDay(occ, localKey(occ.start, 1), 'series', null, { acceptsLoss: true }),
    ).toBe(true);
    expect(written().accepts_exception_loss).toBe(true);
    // One occurrence moved on its own rewrites no series: nothing to agree to.
    invokeMock.mockClear();
    serving(master);
    expect(
      await moveEventToDay(occ, localKey(occ.start, 1), 'occurrence', null, { acceptsLoss: true }),
    ).toBe(true);
    expect(
      invokeMock.mock.calls.some(
        (call) => (call[1] as { event?: { accepts_exception_loss?: boolean } })?.event?.accepts_exception_loss,
      ),
    ).toBe(false);
  });

    it('a new time of day keeps the days and moves the exceptions to that time', async () => {
    const occ = occurrenceOf(master, '2026-07-06T07:00:00.000Z');
    expect(await moveEventToSlot(occ, localKey(occ.start), 10 * 60 + 30, 'series')).toBe(true);
    const row = written();
    // The same day on the device. The series has no zone, so its rule is read
    // on UTC, and takes the UTC weekday of 10:30 on that day: Monday 07:00 UTC
    // is Sunday evening in Anchorage and Honolulu, and 10:30 on a Monday in
    // Auckland or Kiritimati is still Sunday in UTC. The UTC end bound moves by
    // as much as the start did.
    const dropped = new Date(occ.start);
    dropped.setHours(10, 30, 0, 0);
    const weekday = ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA'][dropped.getUTCDay()];
    const moved = Date.parse(row.start) - Date.parse(master.start);
    const until = new Date(Date.parse('2026-08-31T23:59:59.000Z') + moved)
      .toISOString()
      .replace(/[-:]/g, '')
      .replace(/\.\d{3}/, '');
    expect(row.recurrence.rrule).toBe(`FREQ=WEEKLY;BYDAY=${weekday};UNTIL=${until}`);
    expect(localKey(row.start)).toBe(localKey(master.start));
    expect([new Date(row.start).getHours(), new Date(row.start).getMinutes()]).toEqual([10, 30]);
    const exception = new Date(row.recurrence.exceptions[0]);
    expect([exception.getHours(), exception.getMinutes()]).toEqual([10, 30]);
    expect(new Date(row.end).getTime() - new Date(row.start).getTime()).toBe(30 * 60_000);
  });

  it('reads the rule on the series clock, where a new time can fall on another day', async () => {
    // 23:00 on a Monday in Kiritimati (UTC+14). Two hours later it is Tuesday
    // there, while the device (UTC on CI, Berlin here) still shows the same day.
    const zoned = {
      ...master,
      start: '2026-06-15T09:00:00.000Z',
      end: '2026-06-15T09:30:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-06-22T09:00:00.000Z'],
      },
      tzid: 'Pacific/Kiritimati',
    } as unknown as CalendarEvent;
    serving(zoned);
    const dropped = new Date('2026-06-15T11:00:00.000Z');
    const minute = dropped.getHours() * 60 + dropped.getMinutes();
    expect(await moveEventToSlot(zoned, localKey(dropped.toISOString()), minute, 'series')).toBe(true);
    const row = written();
    expect(row.start).toBe('2026-06-15T11:00:00.000Z');
    expect(row.recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(row.recurrence.exceptions).toEqual(['2026-06-22T11:00:00.000Z']);
    expect(row.tzid).toBe('Pacific/Kiritimati');
  });

  it('places an hour-grid drop by the dragged row on the series clock', async () => {
    // A New York series written in winter; the March occurrence is in summer
    // time. Placing the drop on the January date with the device's clock put
    // the series an hour off.
    const zoned = {
      ...master,
      start: '2026-01-05T14:00:00.000Z',
      end: '2026-01-05T14:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    serving(zoned);
    const occ = occurrenceOf(zoned, '2026-03-16T13:00:00.000Z');
    const dropped = new Date('2026-03-17T13:00:00.000Z'); // 09:00 in New York
    const minute = dropped.getHours() * 60 + dropped.getMinutes();
    expect(await moveEventToSlot(occ, localKey(dropped.toISOString()), minute, 'series')).toBe(true);
    const row = written();
    expect(row.start).toBe('2026-01-06T14:00:00.000Z');
    expect(row.recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
  });

  it('keeps the series time of day on a day-only drag across a clock change', async () => {
    // Fridays 09:00 in New York from a winter-time Friday; New York changes its
    // clocks between that Friday and the Monday the series moves to.
    const zoned = {
      ...master,
      start: '2026-03-06T14:00:00.000Z',
      end: '2026-03-06T14:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=FR', exceptions: [] },
      tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    serving(zoned);
    const occ = occurrenceOf(zoned, '2026-03-13T13:00:00.000Z');
    expect(await moveEventToDay(occ, localKey(occ.start, 3), 'series')).toBe(true);
    const row = written();
    // Monday 09:00 in New York, now in summer time.
    expect(row.start).toBe('2026-03-09T13:00:00.000Z');
    expect(row.recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
  });

  it('moves a UTC end bound with a new time of day', async () => {
    const bounded = {
      ...master,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20260831T070000Z', exceptions: [] },
    } as unknown as CalendarEvent;
    serving(bounded);
    const occ = occurrenceOf(bounded, '2026-07-06T07:00:00.000Z');
    // An hour later, on the day the device shows that hour on: in Anchorage
    // 07:00 UTC is 23:00 on Sunday and 08:00 UTC is midnight on Monday.
    const dropped = new Date('2026-07-06T08:00:00.000Z');
    const minute = dropped.getHours() * 60 + dropped.getMinutes();
    expect(await moveEventToSlot(occ, localKey(dropped.toISOString()), minute, 'series')).toBe(true);
    // The last Monday stays in: the bound moved by the same hour.
    expect(written().recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=MO;UNTIL=20260831T080000Z');
  });

  it('moves a UTC end bound on the series clock across a clock change', async () => {
    // Mondays 09:00 in Berlin, bounded just before October 26 (winter time),
    // moved a week earlier: the bound keeps its Berlin reading a week earlier,
    // now in summer time, so the series ends on October 12.
    const berlin = {
      ...master,
      start: '2026-09-07T07:00:00.000Z',
      end: '2026-09-07T07:30:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20261026T075959Z',
        exceptions: [],
      },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent;
    serving(berlin);
    expect(await moveEventToDay(berlin, localKey(berlin.start, -7), 'series')).toBe(true);
    expect(written().recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=MO;UNTIL=20261019T065959Z');
  });

  it('refuses a rule that cannot move by whole days and writes nothing', async () => {
    const secondMonday = {
      ...master,
      recurrence: { rrule: 'FREQ=MONTHLY;BYDAY=2MO', exceptions: [] },
    } as unknown as CalendarEvent;
    serving(secondMonday);
    const occ = occurrenceOf(secondMonday, '2026-07-13T07:00:00.000Z');
    const move = moveEventToDay(occ, localKey(occ.start, 1), 'series');
    await expect(move).rejects.toBeInstanceOf(SeriesShiftRefusedError);
    await expect(move).rejects.toMatchObject({ reason: 'ordinal_weekday' });
    expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(false);
  });

  it('moves a dragged master row without loading it again', async () => {
    expect(await moveEventToDay(master, localKey(master.start, 2), 'series')).toBe(true);
    expect(invokeMock.mock.calls.some((call) => call[0] === 'get_event_by_id')).toBe(false);
    expect(written().recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=WE;UNTIL=20260902T235959Z');
  });

  it('writes nothing when the series cannot be loaded', async () => {
    serving(null);
    const occ = occurrenceOf(master, '2026-07-06T07:00:00.000Z');
    await expect(moveEventToDay(occ, localKey(occ.start, 1), 'series')).rejects.toThrow(/could not be loaded/);
    expect(invokeMock.mock.calls.some((call) => call[0] === 'update_event')).toBe(false);
  });
});

describe('moveEventToSlot (dropping an event in the hour grid)', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue({});
  });

  const localKey = (iso: string, plusDays = 0) => {
    const d = new Date(iso);
    d.setDate(d.getDate() + plusDays);
    const mm = String(d.getMonth() + 1).padStart(2, '0');
    const dd = String(d.getDate()).padStart(2, '0');
    return `${d.getFullYear()}-${mm}-${dd}`;
  };

  const eventAt = (start: string, end: string, allDay = false) =>
    ({
      id: 'e1',
      calendar_id: 'c1',
      title: 'Standup',
      start,
      end,
      all_day: allDay,
      recurrence: null,
    }) as unknown as CalendarEvent;

  const written = () => invokeMock.mock.calls[0][1].event;

  it('carries the DURATION rather than recomputing it', async () => {
    // A drop names a START. An event that grew or shrank because it was
    // dragged would be a bug wearing a feature's clothes.
    const ev = eventAt('2026-06-15T09:00:00.000Z', '2026-06-15T10:30:00.000Z');
    expect(await moveEventToSlot(ev, localKey(ev.start), 14 * 60)).toBe(true);
    const row = written();
    expect(new Date(row.end).getTime() - new Date(row.start).getTime()).toBe(
      90 * 60_000,
    );
    expect(new Date(row.start).getHours()).toBe(14);
    expect(new Date(row.start).getMinutes()).toBe(0);
  });

  it('does nothing when neither the day nor the time changed', async () => {
    // The "dragged three pixels" misfire. A no-op write is not free: it bumps
    // updated_at at the provider and can lose a concurrent edit.
    const ev = eventAt('2026-06-15T09:00:00.000Z', '2026-06-15T10:00:00.000Z');
    const start = new Date(ev.start);
    const same = start.getHours() * 60 + start.getMinutes();
    expect(await moveEventToSlot(ev, localKey(ev.start), same)).toBe(false);
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('moves the day and the time together', async () => {
    const ev = eventAt('2026-06-15T09:00:00.000Z', '2026-06-15T10:00:00.000Z');
    const target = localKey(ev.start, 3);
    expect(await moveEventToSlot(ev, target, 7 * 60 + 30)).toBe(true);
    const row = written();
    expect(localKey(row.start)).toBe(target);
    expect(new Date(row.start).getHours()).toBe(7);
    expect(new Date(row.start).getMinutes()).toBe(30);
  });

  it('ignores the minute for an all-day event', async () => {
    // It has no time to place, and turning it into a timed event is a much
    // bigger decision than a drag can carry.
    const ev = eventAt('2026-06-15T00:00:00.000Z', '2026-06-16T00:00:00.000Z', true);
    const target = localKey(ev.start, 3);
    expect(await moveEventToSlot(ev, target, 15 * 60)).toBe(true);
    const row = written();
    expect(new Date(row.start).getHours()).toBe(new Date(ev.start).getHours());
    expect(localKey(row.start)).toBe(target);
  });

  it('a same-day drop with no minute is still a no-op', async () => {
    // `moveEventToDay` is this function with `null`, so its old contract has
    // to survive the generalisation.
    const ev = eventAt('2026-06-15T09:00:00.000Z', '2026-06-15T10:00:00.000Z');
    expect(await moveEventToSlot(ev, localKey(ev.start), null)).toBe(false);
  });
});

// Stage 12, part 3 (DESIGN-series-time-zone.md, 140a, D1, D4): a legacy end
// `…T235959Z` at New York's blind spot (19:00 in winter) is settled on the
// calendar the series is stored in before it moves or is carried.
describe('a legacy end at the blind spot moves as its calendar reads it', () => {
  const legacy = {
    id: 'ny',
    calendar_id: 'c1',
    title: 'Evening',
    description: null,
    location: null,
    start: '2026-11-03T00:00:00.000Z',
    end: '2026-11-03T01:00:00.000Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=DAILY;UNTIL=20261110T235959Z', exceptions: [] },
    tzid: 'America/New_York',
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
  } as unknown as CalendarEvent;
  const endsByDate = { recurrence_capabilities: { ends_by_date: true } };
  const localKey = (d: Date) =>
    `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  const callsTo = (cmd: string) => invokeMock.mock.calls.filter((call) => call[0] === cmd);

  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((cmd: string, payload?: { event?: object }) => {
      if (cmd === 'get_event_by_id') return Promise.resolve(legacy);
      if (cmd === 'get_series_rows') return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
      if (cmd === 'get_whole_series') return Promise.resolve({ series: legacy, rows: [] });
      if (cmd === 'update_event') return Promise.resolve(payload?.event ?? {});
      return Promise.resolve({});
    });
  });

  const dropAt1800 = (calendar?: typeof endsByDate) => {
    // 18:00 New York the same evening.
    const dropped = new Date('2026-11-02T23:00:00.000Z');
    const minute = dropped.getHours() * 60 + dropped.getMinutes();
    return moveEventToSlot(legacy, localKey(dropped), minute, 'series', null, { calendar });
  };

  it('keeps the real last day when dragged on an ends-by-date calendar', async () => {
    expect(await dropAt1800(endsByDate)).toBe(true);
    expect(callsTo('update_event')[0][1].event.recurrence.rrule).toBe('FREQ=DAILY;UNTIL=20261111T035959Z');
  });

  it('keeps the cut 105a reads without the capability', async () => {
    expect(await dropAt1800()).toBe(true);
    expect(callsTo('update_event')[0][1].event.recurrence.rrule).toBe('FREQ=DAILY;UNTIL=20261110T225958Z');
  });

  it('copies it from an ends-by-date calendar through its own date', async () => {
    await moveOrCopyEvent(legacy, 'c2', 'copy', 'series', { source: endsByDate });
    expect(callsTo('create_event')[0][1].request.recurrence.rrule).toBe('FREQ=DAILY;UNTIL=20261111T045959Z');
  });
});
