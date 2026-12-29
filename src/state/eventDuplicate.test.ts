import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  type DuplicateCalendar,
  type DuplicateQuestion,
  type StepWriteWait,
  duplicateAnew,
  duplicatedSentence,
  duplicateFailedSentence,
  markShownInNotice,
} from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import i18n from '../i18n';

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import { moveOrCopyEvent, prepareWrite } from './moveActions';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * "Duplicate" on an appointment (Ctrl+D, the phone's action) duplicates the
 * whole series from its own start (decision 260), with its real deletions only
 * (259) and its zone as the source has it (262); a failure is said in words
 * (261). Run with the desktop's writer; the phone's is checked in
 * `duplicateEvent.phone.test.tsx`.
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

const keys = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;

/** Runs the flow on a surface that says yes, and answers with what it did. */
async function duplicate(
  event: CalendarEvent,
  calendar: DuplicateCalendar | null = null,
  {
    t = keys,
    answer = true,
    wait,
  }: { t?: typeof keys; answer?: boolean | null; wait?: StepWriteWait } = {},
) {
  const did = {
    asked: [] as DuplicateQuestion[],
    landed: [] as string[],
    failed: [] as string[],
    /** The failures after which something stands. */
    stands: [] as string[],
    reloads: 0,
  };
  await duplicateAnew<CalendarEvent>(event, calendar, {
    t,
    prepare: prepareWrite,
    ask: (question) => {
      did.asked.push(question);
      return Promise.resolve(answer);
    },
    copy: (row, prepared) =>
      moveOrCopyEvent(row, prepared.row.calendar_id, 'copy', 'series', {
        wait: wait ?? ((_inSteps, write) => write()),
        target: calendar,
        source: calendar,
        prepared,
      }),
    reload: () => {
      did.reloads += 1;
    },
    landed: (sentence) => {
      did.landed.push(sentence);
    },
    failed: (sentence, stands) => {
      did.failed.push(sentence);
      if (stands) did.stands.push(sentence);
    },
  });
  return did;
}

/** A calendar that takes the changed occurrences with a new series. */
const TAKES = {
  recurrence_capabilities: { deletions_in_steps: false, takes_changed_occurrences: true },
} as DuplicateCalendar;

describe('duplicateAnew', () => {
  it('keeps a meeting invited by file one (review round 1, finding 15)', async () => {
    serving({ ...MASTER, attendees: ['ana@example.org'], invites_by_file: true } as CalendarEvent);
    await duplicate(OCCURRENCE);
    const { request } = callsTo('create_event')[0][1] as {
      request: { invites_by_file?: boolean; send_invitations?: boolean };
    };
    expect(request.invites_by_file).toBe(true);
    // A duplicate never asks the provider to invite anyone (checked
    // 2026-11-30: every adapter then stays silent).
    expect(request.send_invitations).toBeUndefined();
  });

  it('duplicates the whole series from its own start, with its real deletions only', async () => {
    serving(MASTER);
    const did = await duplicate(OCCURRENCE);
    const creates = callsTo('create_event');
    expect(creates).toHaveLength(1);
    const { request } = creates[0][1];
    expect(request.calendar_id).toBe('c1');
    expect(request.start).toBe('2026-06-01T09:00:00.000Z');
    expect(request.recurrence.rrule).toBe('FREQ=DAILY;COUNT=10');
    // The changed occurrence comes back at its time; the deleted one stays away.
    expect(request.recurrence.exceptions).toEqual(['2026-06-03T09:00:00Z']);
    // Nothing goes out without its answer: the copy may wait.
    expect(request.may_wait).toBe(true);
    // A copy may be made from a complete cache: nothing is deleted after it.
    expect(callsTo('get_whole_series').map((call) => call[1].live)).toEqual([false]);
    expect(did).toMatchObject({
      landed: ['actions.duplicatedSeries {"title":"Standup"}'],
      failed: [],
      reloads: 1,
    });
  });

  it('keeps a colour no label here has', async () => {
    const colour = { color_label: null, color_hex: '#123456' };
    serving({ ...MASTER, ...colour } as CalendarEvent);
    await duplicate(OCCURRENCE);
    expect(callsTo('create_event')[0][1].request).toMatchObject(colour);
  });

  it('asks first where the copy loses the changed occurrence, and writes only on a yes', async () => {
    serving(MASTER);
    const { asked } = await duplicate(OCCURRENCE);
    expect(asked).toHaveLength(1);
    expect(callsTo('create_event')).toHaveLength(1);

    invokeMock.mockClear();
    const refused = await duplicate(OCCURRENCE, null, { answer: false });
    expect(refused).toMatchObject({ landed: [], failed: [], reloads: 0 });
    expect(callsTo('create_event')).toHaveLength(0);
  });

  it('says so where nobody can be asked any more', async () => {
    serving(MASTER);
    const did = await duplicate(OCCURRENCE, null, { answer: null });
    expect(did).toMatchObject({
      landed: [],
      failed: ['actions.duplicateDropped {"title":"Standup"}'],
    });
    expect(callsTo('create_event')).toHaveLength(0);
  });

  it('brings the changed occurrence where the calendar takes it with a new series', async () => {
    serving(MASTER);
    const { asked } = await duplicate(OCCURRENCE, TAKES);
    expect(asked).toEqual([]);
    const { request } = callsTo('create_event')[0][1];
    expect(request.changed_occurrences).toMatchObject([{ id: CHANGED.id, start: CHANGED.start }]);
  });

  it('keeps the series without a zone, as the source has it, on a device with one', async () => {
    serving(MASTER);
    const zone = vi
      .spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions')
      .mockReturnValue({ timeZone: 'Europe/Berlin' } as Intl.ResolvedDateTimeFormatOptions);
    try {
      await duplicate(OCCURRENCE);
    } finally {
      zone.mockRestore();
    }
    expect(callsTo('create_event')[0][1].request.tzid).toBeNull();
  });

  it('duplicates the whole series from the row of a changed occurrence too, and says the series', async () => {
    serving(MASTER);
    // The row's own title differs from the series'.
    const did = await duplicate({ ...CHANGED, title: 'Standup (verlegt)' } as CalendarEvent);
    const { request } = callsTo('create_event')[0][1];
    expect(request.start).toBe('2026-06-01T09:00:00.000Z');
    expect(request.recurrence).not.toBeNull();
    expect(request.title).toBe('Standup');
    expect(did.landed).toEqual(['actions.duplicatedSeries {"title":"Standup"}']);
  });

  it('says a single appointment as itself', async () => {
    const single = { ...MASTER, recurrence: null } as CalendarEvent;
    serving(single);
    expect(duplicatedSentence(single, keys)).toBe('actions.duplicated {"title":"Standup"}');
    const did = await duplicate(single);
    expect(did).toMatchObject({ asked: [], landed: ['actions.duplicated {"title":"Standup"}'] });
  });

  it('refuses in a calendar Aperio cannot write to, and reads nothing', async () => {
    serving(MASTER);
    const did = await duplicate(OCCURRENCE, { ...TAKES, read_only: true });
    expect(did).toMatchObject({
      landed: [],
      failed: ['views.readOnlyCalendar.duplicateRefused {"title":"Standup"}'],
    });
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('writes nothing when the series cannot be loaded, and says so', async () => {
    serving(null);
    const did = await duplicate(OCCURRENCE);
    expect(callsTo('create_event')).toHaveLength(0);
    expect(did.failed).toHaveLength(1);
    expect(did.failed[0]).toMatch(/^dialogs\.event\.seriesLoadFailed/);
  });

  it('refuses a zone its own calendar cannot store, writes nothing, and says the way out (K2)', async () => {
    serving({ ...MASTER, tzid: 'America/New_York', end_tzid: 'America/New_York' } as CalendarEvent);
    // Its calendar creates a series in steps: no "please wait" dialog opens
    // for a refusal (decisions 227, 265).
    const berlinOnly = {
      time_zones: ['Europe/Berlin'],
      end_zone: true,
      recurrence_capabilities: { deletions_in_steps: true },
    } as DuplicateCalendar;
    const waited = vi.fn();
    const wait: StepWriteWait = (inSteps, write) => {
      waited(inSteps);
      return write();
    };
    const did = await duplicate(OCCURRENCE, berlinOnly, { t: i18n.getFixedT('de'), wait });
    expect(callsTo('create_event')).toHaveLength(0);
    expect(waited).not.toHaveBeenCalled();
    // And no question about a copy that cannot be written anyway.
    expect(did.asked).toEqual([]);
    // Its own calendar: no other calendar to pick, only the zone in the event.
    expect(did.failed).toEqual([
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Ändere die Zeitzone im Termin.',
    ]);
  });

  it('writes nothing where its calendar takes no new series, and says so', async () => {
    serving(MASTER);
    const did = await duplicate(OCCURRENCE, {
      ...TAKES,
      recurrence_capabilities: { frequencies: [] },
    } as unknown as DuplicateCalendar);
    expect(callsTo('create_event')).toHaveLength(0);
    expect(did).toMatchObject({
      asked: [],
      landed: [],
      failed: ['dialogs.event.writeError.seriesNotStorable undefined'],
    });
  });

  it("writes the core's zones: as the series carries them, none in a calendar without zones (K7)", async () => {
    serving({ ...MASTER, tzid: 'America/New_York', end_tzid: 'Europe/Berlin' } as CalendarEvent);
    await duplicate(OCCURRENCE, { time_zones: 'all', end_zone: true } as DuplicateCalendar);
    await duplicate(OCCURRENCE, { time_zones: 'none' } as DuplicateCalendar);
    const [kept, none] = callsTo('create_event').map((call) => call[1].request);
    expect({ tzid: kept.tzid, end_tzid: kept.end_tzid }).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'Europe/Berlin',
    });
    expect({ tzid: none.tzid, end_tzid: none.end_tzid }).toEqual({ tzid: null, end_tzid: null });
  });

  it('says a failed write once, and reads again: it may have written', async () => {
    const single = { ...MASTER, recurrence: null } as CalendarEvent;
    const failing = (err: unknown) =>
      invokeMock.mockImplementation((cmd: string) =>
        cmd === 'create_event' ? Promise.reject(err) : Promise.resolve(single),
      );
    failing(coreError(Facts.busy()));
    const did = await duplicate(single);
    expect(did).toMatchObject({ landed: [], reloads: 1 });
    expect(did.failed).toHaveLength(1);
    expect(did.failed[0]).toMatch(/^actions\.duplicateFailed/);
    expect(did.stands).toEqual([]);
    // The "please wait" dialog said it already (210).
    const wait: StepWriteWait = async (_inSteps, write) => {
      try {
        return await write();
      } catch (err) {
        throw markShownInNotice(err);
      }
    };
    expect(await duplicate(single, null, { wait })).toMatchObject({ landed: [], failed: [], reloads: 1 });
    // A copy that may stand: said as one that did more than fail.
    failing(coreError(Facts.createdMayStand('time')));
    expect((await duplicate(single)).stands).toEqual(['actions.copyMayStand {"title":"Standup"}']);
  });
});

describe('duplicateFailedSentence', () => {
  it('says another failure with its reason', () => {
    const said = duplicateFailedSentence(new Error('Der Server antwortet nicht'), 'Standup', keys);
    expect(said).toMatch(/^actions\.duplicateFailed/);
    expect(said).toMatch(/Der Server antwortet nicht/);
  });

  it('says to try later for a copy taken back because the provider was busy (276)', () => {
    const takenBack = coreError(Facts.deletionsNotKept('busy'));
    const said = duplicateFailedSentence(takenBack, 'Standup', keys);
    expect(said).toMatch(/^actions\.duplicateFailed/);
    expect(said).toContain('dialogs.event.writeError.reason.deletionsNotKeptBusy');
    expect(said).toMatch(/ common\.tryAgainLater /);
    // Taken back for another reason: nothing to wait for.
    const late = coreError(Facts.deletionsNotKept('time'));
    expect(duplicateFailedSentence(late, 'Standup', keys)).not.toContain('common.tryAgainLater');
  });

  it('says a copy that may stand only for a new series that may stand', () => {
    const mayStand = coreError(Facts.createdMayStand('time'));
    expect(duplicateFailedSentence(mayStand, 'Standup', keys)).toMatch(/^actions\.copyMayStand/);
    const inPart = coreError(Facts.partlySaved('children', Facts.busy()));
    expect(duplicateFailedSentence(inPart, 'Standup', keys)).toMatch(
      /^dialogs\.event\.writeError\.partlySaved/,
    );
  });
});
