import { afterEach, describe, expect, it, vi } from 'vitest';

import type { CalendarEvent } from '../api/types';

/**
 * "Delete this and all following" (decision 118).
 *
 * Cut at a later occurrence, the series ends just before it. Cut where nothing
 * comes before — the first occurrence — the series is deleted: truncating it
 * wrote a rule that ends before it starts, which the views hide and the
 * reminders fall back from, so the deleted series went on ringing.
 */

const { invokeMock, onFile } = vi.hoisted(() => {
  const onFile: {
    master: unknown;
    rows: unknown[];
    saved?: unknown;
    /** The series as it is shown, where its deletion waits. */
    deleted?: unknown;
    /** What the provider holds, where the cache does not (a window). */
    provider?: unknown[];
    providerFails?: boolean;
    /** The meeting that could go with the series. */
    meeting?: unknown;
  } = { master: null, rows: [] };
  const invokeMock = vi.fn((command: string, _payload?: unknown) => {
    void _payload;
    if (command === 'get_event_by_id') return Promise.resolve(onFile.master);
    if (command === 'meeting_before_deletion') return Promise.resolve(onFile.meeting ?? null);
    if (command === 'list_accounts') {
      return Promise.resolve([{ id: 'w', adapter_kind: 'webex', kind_short_name: 'Webex' }]);
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: onFile.rows, reach: { kind: 'complete' } });
    }
    if (command === 'invitation_series_rows') {
      return onFile.providerFails
        ? Promise.reject({ code: 'network', message: 'offline' })
        : Promise.resolve(onFile.provider ?? onFile.rows);
    }
    if (command === 'delete_event') return Promise.resolve(onFile.deleted ?? null);
    if (command === 'update_event') return Promise.resolve(onFile.saved ?? onFile.master);
    return Promise.resolve(null);
  });
  return { invokeMock, onFile };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

/** A weekly Monday series, ten times, from 2026-08-03 09:00 UTC. */
const MASTER = {
  id: 'series-1',
  calendar_id: 'cal-work',
  title: 'Standup',
  description: null,
  location: null,
  start: '2026-08-03T09:00:00.000Z',
  end: '2026-08-03T09:15:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] },
  tzid: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

/** One occurrence of MASTER, as a view hands it over. */
const occurrenceAt = (iso: string) =>
  ({
    ...MASTER,
    id: `series-1@${iso}`,
    series_id: 'series-1',
    occurrence_start: iso,
    start: iso,
  }) as unknown as CalendarEvent;

const calls = (command: string) => invokeMock.mock.calls.filter((call) => call[0] === command);

afterEach(() => {
  invokeMock.mockClear();
  onFile.master = null;
  onFile.rows = [];
  onFile.saved = undefined;
  onFile.deleted = undefined;
  onFile.provider = undefined;
  onFile.providerFails = undefined;
  onFile.meeting = undefined;
});

describe('deleteThisAndFuture', () => {
  it('deletes the whole series at its first occurrence', async () => {
    onFile.master = MASTER;
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const outcome = await deleteThisAndFuture(occurrenceAt(MASTER.start), MASTER.start, true);
    expect(outcome).toEqual({ outcome: 'deleted', shown: null });
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('delete_event').map((call) => call[1])).toEqual([
      { id: 'series-1', calendarId: 'cal-work', sendCancellations: true, mayWait: true },
    ]);
  });

  it('ends the series before a later occurrence', async () => {
    onFile.master = MASTER;
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-24T09:00:00.000Z';
    const outcome = await deleteThisAndFuture(occurrenceAt(cut), cut, false);
    expect(outcome).toMatchObject({ outcome: 'truncated', shown: { id: 'series-1' } });
    expect(calls('delete_event')).toHaveLength(0);
    const { event: sent, mayWait } = calls('update_event')[0][1] as {
      event: CalendarEvent & { truncate_tail_overrides: boolean };
      mayWait: boolean;
    };
    expect(mayWait).toBe(true);
    expect(sent.id).toBe('series-1');
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;UNTIL=20260824T085959Z');
    expect(sent.truncate_tail_overrides).toBe(true);
  });

  it('hands the cut, as the provider saved it, to the caller (253)', async () => {
    // Cutting the series can make Exchange bring deleted occurrences back;
    // they ride on the saved series, for the caller to say. A delete of the
    // whole series cuts nothing.
    onFile.master = MASTER;
    onFile.saved = { ...MASTER, deletions_not_restored: ['2026-08-17T09:00:00Z'] };
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-24T09:00:00.000Z';
    const done = await deleteThisAndFuture(occurrenceAt(cut), cut, false);
    expect(done.shown?.deletions_not_restored).toEqual(['2026-08-17T09:00:00Z']);

    const whole = await deleteThisAndFuture(occurrenceAt(MASTER.start), MASTER.start, false);
    expect(whole.shown).toBeNull();
  });

  it('hands a cut that waits to the caller, with its mark', async () => {
    onFile.master = MASTER;
    onFile.saved = { ...MASTER, pending: 'not_sent' };
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-24T09:00:00.000Z';
    const done = await deleteThisAndFuture(occurrenceAt(cut), cut, false);
    expect(done.shown?.pending).toBe('not_sent');
  });

  it('keeps the head when an earlier occurrence was changed elsewhere, not deleted', async () => {
    // Exchange lists the slot of an occurrence changed in Outlook among the
    // master's exceptions and shows it as a row of its own. Deleting "this and
    // all following" at the next one must not delete that one too (125).
    onFile.master = {
      ...MASTER,
      recurrence: { ...MASTER.recurrence, exceptions: [MASTER.start] },
    };
    onFile.rows = [
      {
        ...MASTER,
        id: `series-1::rid::${MASTER.start}`,
        start: '2026-08-04T13:00:00.000Z',
        end: '2026-08-04T13:15:00.000Z',
        recurrence: null,
      },
    ];
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-10T09:00:00.000Z';
    expect(await deleteThisAndFuture(occurrenceAt(cut), cut, false)).toMatchObject({
      outcome: 'truncated',
    });
    expect(calls('delete_event')).toHaveLength(0);
    // The rows were asked for by the series, in its own calendar.
    expect(calls('get_series_rows')[0][1]).toEqual({
      request: { calendar_id: 'cal-work', series_id: 'series-1' },
    });
  });

  it('deletes the series when its earlier occurrences were all deleted', async () => {
    onFile.master = {
      ...MASTER,
      recurrence: { ...MASTER.recurrence, exceptions: [MASTER.start] },
    };
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-10T09:00:00.000Z';
    expect(await deleteThisAndFuture(occurrenceAt(cut), cut, false)).toMatchObject({
      outcome: 'deleted',
    });
  });

  it('leaves a series that is to be deleted already to its deletion', async () => {
    // A cut would keep its start, and take back the deletion that waits.
    onFile.master = { ...MASTER, pending: 'deleting' };
    onFile.deleted = onFile.master;
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-24T09:00:00.000Z';
    const done = await deleteThisAndFuture(occurrenceAt(cut), cut, false);
    expect(done).toEqual({ outcome: 'deleted', shown: onFile.master });
    expect(calls('update_event')).toHaveLength(0);
  });

  it('does not decide for you where you are asked about the deletion of the series', async () => {
    // Deleting it whole would say yes, and take what you mean to keep. The host
    // refuses the cut until you have decided.
    onFile.master = { ...MASTER, pending: 'deletion_question' };
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-24T09:00:00.000Z';
    await deleteThisAndFuture(occurrenceAt(cut), cut, false);
    expect(calls('delete_event')).toHaveLength(0);
    expect(calls('update_event')).toHaveLength(1);
  });

  it('writes nothing when the cut cannot be read', async () => {
    // Written anyway, the unreadable instant became the series' end.
    onFile.master = MASTER;
    const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
    await expect(
      deleteThisAndFuture(occurrenceAt(MASTER.start), 'not a date', false),
    ).rejects.toThrow();
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('delete_event')).toHaveLength(0);
  });
});

describe('the meeting of a series that is ended (S5)', () => {
  const MEETING = { account_id: 'w', preselected: true, tells_guests: false };

  it('can go where nothing of the series stays, and goes with it', async () => {
    onFile.master = MASTER;
    onFile.meeting = MEETING;
    const { deleteThisAndFuture, meetingOfFollowing } = await import(
      './deleteSeriesFromOccurrence'
    );
    const first = occurrenceAt(MASTER.start);
    expect(await meetingOfFollowing(first, MASTER.start)).toMatchObject({ service: 'Webex' });
    await deleteThisAndFuture(first, MASTER.start, false, true);
    expect(calls('delete_event')[0][1]).toMatchObject({ withMeeting: true });
  });

  it('stays with a series that keeps its start, and where that cannot be read', async () => {
    onFile.master = MASTER;
    onFile.meeting = MEETING;
    const { meetingOfFollowing } = await import('./deleteSeriesFromOccurrence');
    const cut = '2026-08-24T09:00:00.000Z';
    expect(await meetingOfFollowing(occurrenceAt(cut), cut)).toBeNull();
    onFile.master = null;
    expect(await meetingOfFollowing(occurrenceAt(MASTER.start), MASTER.start)).toBeNull();
  });
});

describe('deleteThisAndFuture → a series invited by file (2026-11-30)', () => {
  it("offers the update, and the cancellation of the changed occurrences it cut to their own guests", async () => {
    const byFile = { ...MASTER, attendees: ['ana@example.org'], invites_by_file: true } as CalendarEvent;
    onFile.master = byFile;
    const kept = {
      ...byFile,
      id: 'series-1::rid::2026-08-10T09:00:00Z',
      recurrence: null,
      attendees: ['carl@example.org'],
    };
    const cut = {
      ...byFile,
      id: 'series-1::rid::2026-08-24T09:00:00Z',
      recurrence: null,
      attendees: ['dora@example.org'],
    };
    onFile.rows = [kept, cut];
    const offers = await import('./invitationSendOffers');
    const seen: unknown[] = [];
    const stop = offers.onInvitationSendOffer((offer) => seen.push(offer));
    try {
      const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
      await deleteThisAndFuture(occurrenceAt('2026-08-17T09:00:00.000Z'), '2026-08-17T09:00:00.000Z', false);
      await new Promise((resolve) => setTimeout(resolve, 5));
    } finally {
      stop();
    }
    expect(seen).toEqual([{ event: byFile, offer: 'update', gone: [cut] }]);
  });

  it('reads the occurrences the cut takes as a send does, before the cut', async () => {
    const byFile = { ...MASTER, attendees: ['ana@example.org'], invites_by_file: true } as CalendarEvent;
    onFile.master = byFile;
    // Outside the cache's window: only the provider has it.
    const far = {
      ...byFile,
      id: 'series-1::rid::2026-09-28T09:00:00Z',
      recurrence: null,
      attendees: ['dora@example.org'],
    };
    onFile.provider = [far];
    const offers = await import('./invitationSendOffers');
    const seen: unknown[] = [];
    const stop = offers.onInvitationSendOffer((offer) => seen.push(offer));
    try {
      const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
      await deleteThisAndFuture(occurrenceAt('2026-08-17T09:00:00.000Z'), '2026-08-17T09:00:00.000Z', false);
      await new Promise((resolve) => setTimeout(resolve, 5));
    } finally {
      stop();
    }
    expect(seen).toEqual([{ event: byFile, offer: 'update', gone: [far] }]);
    const order = invokeMock.mock.calls.map((call) => call[0]);
    expect(order.indexOf('invitation_series_rows')).toBeLessThan(order.indexOf('update_event'));

    // One that cannot be read: the cut goes on, and the offer says so.
    seen.length = 0;
    onFile.providerFails = true;
    const again = offers.onInvitationSendOffer((offer) => seen.push(offer));
    try {
      const { deleteThisAndFuture } = await import('./deleteSeriesFromOccurrence');
      await deleteThisAndFuture(occurrenceAt('2026-08-17T09:00:00.000Z'), '2026-08-17T09:00:00.000Z', false);
      await new Promise((resolve) => setTimeout(resolve, 5));
    } finally {
      again();
    }
    expect(seen).toEqual([{ event: byFile, offer: 'update', goneUnread: true }]);
  });
});
