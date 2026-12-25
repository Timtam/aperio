import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  IntoCalendarRefusedError,
  SeriesNotLoadedError,
  type StepWriteWait,
} from '@aperio/shared';

import type { CalendarEvent, Task } from '../api/types';
import i18n from '../i18n';

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import {
  duplicateEvent,
  duplicatedSentence,
  duplicateFailedSentence,
  duplicateTaskAndSay,
} from './duplicateActions';
import { Facts, coreError } from '../testing/coreErrors';
import { taskCopied } from '../testing/taskFamily';

/**
 * Ctrl+D duplicates the whole series from its own start (decision 260), with
 * its real deletions only (259) and its zone as the source has it (262); a
 * failure is said in words (261).
 */

/** Daily from 1 June at 09:00 UTC: the 3 June deleted, the 5 June changed
 *  elsewhere (Exchange lists its slot and keeps its row). */
const MASTER = {
  id: 'e1',
  calendar_id: 'c1',
  title: 'Standup',
  description: null,
  location: null,
  start: '2026-06-01T09:00:00.000Z',
  end: '2026-06-01T09:30:00.000Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=DAILY;COUNT=10',
    exceptions: ['2026-06-03T09:00:00Z', '2026-06-05T09:00:00Z'],
  },
  tzid: null,
  color_label: null,
  reminders: [],
  sound: null,
  attendees: [],
} as unknown as CalendarEvent;
const CHANGED = {
  ...MASTER,
  id: 'e1::rid::2026-06-05T09:00:00Z',
  start: '2026-06-05T11:00:00.000Z',
  end: '2026-06-05T11:30:00.000Z',
  recurrence: null,
} as unknown as CalendarEvent;
/** What the views hand in: the 8 June occurrence, expanded. */
const OCCURRENCE = {
  ...MASTER,
  id: 'e1@2026-06-08T09:00:00.000Z',
  series_id: 'e1',
  occurrence_start: '2026-06-08T09:00:00.000Z',
  start: '2026-06-08T09:00:00.000Z',
  end: '2026-06-08T09:30:00.000Z',
} as unknown as CalendarEvent;

function serving(master: CalendarEvent | null) {
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd === 'get_event_by_id') return Promise.resolve(master);
    if (cmd === 'get_whole_series') return Promise.resolve({ series: master, rows: [CHANGED] });
    return Promise.resolve({});
  });
}
const callsTo = (cmd: string) => invokeMock.mock.calls.filter((call) => call[0] === cmd);

afterEach(() => {
  invokeMock.mockReset();
});

describe('duplicateEvent', () => {
  it('keeps a meeting invited by file one (review round 1, finding 15)', async () => {
    serving({ ...MASTER, attendees: ['ana@example.org'], invites_by_file: true } as CalendarEvent);
    await duplicateEvent(OCCURRENCE);
    const request = (
      callsTo('create_event')[0][1] as {
        request: { invites_by_file?: boolean; send_invitations?: boolean };
      }
    ).request;
    expect(request.invites_by_file).toBe(true);
    // A duplicate never asks the provider to invite anyone (checked
    // 2026-11-30: every adapter then stays silent).
    expect(request.send_invitations).toBeUndefined();
  });

  it('duplicates the whole series from its own start, with its real deletions only', async () => {
    serving(MASTER);
    await duplicateEvent(OCCURRENCE);
    const creates = callsTo('create_event');
    expect(creates).toHaveLength(1);
    const { request } = creates[0][1];
    expect(request.calendar_id).toBe('c1');
    expect(request.start).toBe('2026-06-01T09:00:00.000Z');
    expect(request.recurrence.rrule).toBe('FREQ=DAILY;COUNT=10');
    // The changed occurrence comes back at its time; the deleted one stays away.
    expect(request.recurrence.exceptions).toEqual(['2026-06-03T09:00:00Z']);
    // A copy may be made from a complete cache: nothing is deleted after it.
    expect(callsTo('get_whole_series').map((call) => call[1].live)).toEqual([false]);
  });

  it('keeps a colour no label here has', async () => {
    const colour = { color_label: null, color_hex: '#123456' };
    serving({ ...MASTER, ...colour } as CalendarEvent);
    await duplicateEvent(OCCURRENCE);
    expect(callsTo('create_event')[0][1].request).toMatchObject(colour);
  });

  it('brings the changed occurrence where the calendar takes it with a new series', async () => {
    serving(MASTER);
    const takes = { deletions_in_steps: false, takes_changed_occurrences: true };
    await duplicateEvent(OCCURRENCE, { target: { recurrence_capabilities: takes } });
    const { request } = callsTo('create_event')[0][1];
    expect(request.changed_occurrences).toMatchObject([{ id: CHANGED.id, start: CHANGED.start }]);
  });

  it("keeps the series without a zone, as the source has it, on a device with one", async () => {
    serving(MASTER);
    const zone = vi
      .spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions')
      .mockReturnValue({ timeZone: 'Europe/Berlin' } as Intl.ResolvedDateTimeFormatOptions);
    try {
      await duplicateEvent(OCCURRENCE);
    } finally {
      zone.mockRestore();
    }
    expect(callsTo('create_event')[0][1].request.tzid).toBeNull();
  });

  it('duplicates the whole series from the row of a changed occurrence too, and says the series', async () => {
    serving(MASTER);
    // The row's own title differs from the series'.
    const { source } = await duplicateEvent({ ...CHANGED, title: 'Standup (verlegt)' } as CalendarEvent);
    const { request } = callsTo('create_event')[0][1];
    expect(request.start).toBe('2026-06-01T09:00:00.000Z');
    expect(request.recurrence).not.toBeNull();
    expect(request.title).toBe('Standup');
    const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
    expect(duplicatedSentence(source, t)).toBe('actions.duplicatedSeries {"title":"Standup"}');
  });

  it('says a single appointment as itself', () => {
    const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
    const single = { ...MASTER, recurrence: null } as CalendarEvent;
    expect(duplicatedSentence(single, t)).toBe('actions.duplicated {"title":"Standup"}');
  });

  it('writes nothing when the series cannot be loaded, and says so', async () => {
    serving(null);
    const failure = await duplicateEvent(OCCURRENCE).catch((err: unknown) => err);
    expect(failure).toBeInstanceOf(SeriesNotLoadedError);
    expect(callsTo('create_event')).toHaveLength(0);
    const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
    expect(duplicateFailedSentence(failure, 'Standup', t)).toMatch(/^dialogs\.event\.seriesLoadFailed/);
  });

  it('refuses a zone its own calendar cannot store, writes nothing, and says the way out (K2)', async () => {
    serving({ ...MASTER, tzid: 'America/New_York', end_tzid: 'America/New_York' } as CalendarEvent);
    // Its calendar creates a series in steps: no "please wait" dialog opens
    // for a refusal (decisions 227, 265).
    const berlinOnly = {
      time_zones: ['Europe/Berlin'],
      end_zone: true,
      recurrence_capabilities: { deletions_in_steps: true },
    };
    const waited = vi.fn();
    const wait: StepWriteWait = (inSteps, write) => {
      waited(inSteps);
      return write();
    };
    const failure = await duplicateEvent(OCCURRENCE, { target: berlinOnly, wait }).catch((err: unknown) => err);
    expect(failure).toBeInstanceOf(IntoCalendarRefusedError);
    expect(callsTo('create_event')).toHaveLength(0);
    expect(waited).not.toHaveBeenCalled();
    // Its own calendar: no other calendar to pick, only the zone in the event.
    expect(duplicateFailedSentence(failure, 'Standup', i18n.getFixedT('de'))).toBe(
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Ändere die Zeitzone im Termin.',
    );
  });

  it("writes the core's zones: as the series carries them, none in a calendar without zones (K7)", async () => {
    serving({ ...MASTER, tzid: 'America/New_York', end_tzid: 'Europe/Berlin' } as CalendarEvent);
    await duplicateEvent(OCCURRENCE, { target: { time_zones: 'all', end_zone: true } });
    await duplicateEvent(OCCURRENCE, { target: { time_zones: 'none' } });
    const [kept, none] = callsTo('create_event').map((call) => call[1].request);
    expect({ tzid: kept.tzid, end_tzid: kept.end_tzid }).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'Europe/Berlin',
    });
    expect({ tzid: none.tzid, end_tzid: none.end_tzid }).toEqual({ tzid: null, end_tzid: null });
  });

  it('says another failure with its reason', () => {
    const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
    const said = duplicateFailedSentence(new Error('Der Server antwortet nicht'), 'Standup', t);
    expect(said).toMatch(/^actions\.duplicateFailed/);
    expect(said).toMatch(/Der Server antwortet nicht/);
  });

  it('says to try later for a copy taken back because the provider was busy (276)', () => {
    const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
    const takenBack = coreError(Facts.deletionsNotKept('busy'));
    const said = duplicateFailedSentence(takenBack, 'Standup', t);
    expect(said).toMatch(/^actions\.duplicateFailed/);
    expect(said).toContain('dialogs.event.writeError.reason.deletionsNotKeptBusy');
    expect(said).toMatch(/ common\.tryAgainLater /);
    // Taken back for another reason: nothing to wait for.
    const late = coreError(Facts.deletionsNotKept('time'));
    expect(duplicateFailedSentence(late, 'Standup', t)).not.toContain('common.tryAgainLater');
  });

  it('says a copy that may stand only for a new series that may stand', () => {
    const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
    const mayStand = coreError(Facts.createdMayStand('time'));
    expect(duplicateFailedSentence(mayStand, 'Standup', t)).toMatch(/^actions\.copyMayStand/);
    const inPart = coreError(Facts.partlySaved('children', Facts.busy()));
    expect(duplicateFailedSentence(inPart, 'Standup', t)).toMatch(
      /^dialogs\.event\.writeError\.partlySaved/,
    );
  });
});

describe('duplicateTaskAndSay (Ctrl+D on a task)', () => {
  const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
  const TASK = { id: 't1', list_id: 'L1', title: 'Einkaufen', assignees: [] } as unknown as Task;

  it('says a busy provider in words, and reads the list again (273)', async () => {
    invokeMock.mockReset();
    invokeMock.mockRejectedValue(coreError(Facts.busy()));
    const announce = vi.fn();
    const invalidateData = vi.fn();
    // Resolves: a failure is said, never an unhandled rejection.
    await expect(duplicateTaskAndSay(TASK, { announce, invalidateData, t })).resolves.toBeUndefined();
    expect(announce).toHaveBeenCalledTimes(1);
    expect(announce.mock.calls[0][0]).toMatch(/^actions\.duplicateFailed /);
    expect(announce.mock.calls[0][0]).toContain('dialogs.event.writeError.reason.providerBusy');
    // A busy sentence always says to try later (decisions 272, 278).
    expect(announce.mock.calls[0][0]).toMatch(/ common\.tryAgainLater /);
    expect(invalidateData).toHaveBeenCalled();
  });

  it('says the copy when it lands', async () => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((_command: string, args: unknown) =>
      Promise.resolve(taskCopied(args, 't2')),
    );
    const announce = vi.fn();
    await duplicateTaskAndSay(TASK, { announce, invalidateData: () => {}, t });
    expect(announce.mock.calls[0][0]).toMatch(/^actions\.duplicated /);
  });
});
