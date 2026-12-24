import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import {
  answeredTail,
  carryTargetKey,
  futureCopiesBeforeOffer,
  planSeriesSplit,
  tailZoneMove,
  type CarryableFields,
  type EventGroup,
  type ExceptionsLoss,
  type FutureCopiesAsked,
  type ZoneAnswer,
  type ZoneMove,
} from '@aperio/shared';

import type { Calendar } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * Carrying "this and all following" to a copy with nothing before its cut
 * point (decision 118).
 *
 * Cut like the others, such a copy was left with a head that ends before it
 * starts — hidden from the views, still ringing. It is rewritten in place
 * instead and, like a single event, joins the new rows. And when the anchor
 * itself was rewritten in place, it is still in the group of heads: it leaves
 * that group first — only if it is still there — or the new rows would be
 * pulled into it.
 */

const { invokeMock, groupOfAnchor, copyOnFile, truncateFails, truncateBack, savedId, lossUnlessConsent, deleteFails, createFails, readGate, announced, rowsOnFile, otherCopy } = vi.hoisted(() => {
  /** The copy's own provider-kept rows, as `get_series_rows` answers. */
  const rowsOnFile: { current: unknown[] } = { current: [] };
  /** What the dialog announced, in order. */
  const announced: string[] = [];
  const groupOfAnchor: { current: unknown[] } = { current: [] };
  /** The copy as `get_event_by_id` answers; COPY unless a test says otherwise. */
  const copyOnFile: { current: unknown } = { current: null };
  /** What cutting a copy's series short fails with, when a test says so. */
  const truncateFails: { current: unknown } = { current: null };
  // Deleted occurrences the cut brought back and could not delete again.
  const truncateBack: { current: string[] | null } = { current: null };
  /** The id an update comes back under, where it is a new one (Exchange
   *  folds its ChangeKey into the id). */
  const savedId: { current: string | null } = { current: null };
  /** A series write refused as one that would lose these occurrences,
   *  unless it carries the user's yes. */
  const lossUnlessConsent: { current: ExceptionsLoss | null } = { current: null };
  /** What deleting a copy's new part fails with, when a test says so. */
  const deleteFails: { current: unknown } = { current: null };
  /** What creating a copy's new part fails with, when a test says so. */
  const createFails: { current: unknown } = { current: null };
  /** Holds the next copy's read until it opens, when a test says so. */
  const readGate: { current: Promise<void> | null } = { current: null };
  /** A third copy, in its own calendar, and what writing it fails with. */
  const otherCopy: {
    current: { event: Record<string, unknown> & { calendar_id: string }; fails: unknown } | null;
  } = {
    current: null,
  };
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'delete_event' && deleteFails.current != null) {
      return Promise.reject(deleteFails.current);
    }
    if (command === 'get_event_by_id' && readGate.current) {
      const gate = readGate.current;
      readGate.current = null;
      return gate.then(() => copyOnFile.current ?? COPY);
    }
    if (command === 'get_event_by_id') {
      const { calendarId } = payload as { calendarId: string | null };
      if (otherCopy.current && calendarId === otherCopy.current.event.calendar_id) {
        return Promise.resolve(otherCopy.current.event);
      }
      return Promise.resolve(copyOnFile.current ?? COPY);
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: rowsOnFile.current, reach: { kind: 'complete' } });
    }
    if (command === 'create_event') {
      if (createFails.current != null) return Promise.reject(createFails.current);
      const request = (payload as { request: Record<string, unknown> }).request;
      return Promise.resolve({ ...request, id: 'ev-b-tail' });
    }
    if (command === 'update_event') {
      if (truncateFails.current != null) return Promise.reject(truncateFails.current);
      const sent = (payload as { event: Record<string, unknown> }).event;
      const event = savedId.current ? { ...sent, id: savedId.current } : sent;
      if (otherCopy.current && event.calendar_id === otherCopy.current.event.calendar_id) {
        return Promise.reject(otherCopy.current.fails);
      }
      if (lossUnlessConsent.current != null && !event.accepts_exception_loss) {
        return Promise.reject(
          coreError(Facts.exceptionsWouldBeLost(lossUnlessConsent.current)),
        );
      }
      return Promise.resolve(
        truncateBack.current ? { ...event, deletions_not_restored: truncateBack.current } : event,
      );
    }
    if (command === 'event_groups_for_events') {
      return Promise.resolve(groupOfAnchor.current);
    }
    if (command === 'group_events') {
      return Promise.resolve({ id: 'g-new', members: [] });
    }
    return Promise.resolve(null);
  });
  return { invokeMock, groupOfAnchor, copyOnFile, truncateFails, truncateBack, savedId, lossUnlessConsent, deleteFails, createFails, readGate, announced, rowsOnFile, otherCopy };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS = [
  { id: 'work', name: 'Arbeit', read_only: false, account_id: 'acc-a' },
  { id: 'private', name: 'Privat', read_only: false, account_id: 'acc-b' },
  { id: 'family', name: 'Familie', read_only: false, account_id: 'acc-c' },
  // Takes only its attendee's own changes: a copy somebody else organizes
  // there is not written (77a).
  { id: 'team', name: 'Team', read_only: false, account_id: 'acc-d', invitations_reply_only: true },
] as unknown as Calendar[];
const STORE = { calendars: CALENDARS, colorLabels: [], selectedCalendarIds: new Set(['work']) };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));

const CUT = '2026-08-24T08:00:00.000Z';

/** The private copy: a weekly series that starts on the day of the cut. */
const COPY = {
  id: 'ev-b',
  calendar_id: 'private',
  title: 'Wochenplanung',
  description: null,
  location: 'Raum 3',
  start: CUT,
  end: '2026-08-24T09:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] },
  tzid: null,
  color_label: 'blue',
  color_hex: '#0000ff',
  reminders: [],
  attendees: [],
};

const GROUP: EventGroup = {
  id: 'g1',
  created_at: '2026-08-09T12:00:00Z',
  updated_at: '2026-08-09T12:00:00Z',
  members: [
    {
      calendar_id: 'work',
      event_id: 'ev-a',
      title: 'Wochenplanung',
      starts_at: CUT,
      added_at: '2026-08-09T12:00:00Z',
    },
    {
      calendar_id: 'private',
      event_id: 'ev-b',
      title: 'Wochenplanung',
      starts_at: CUT,
      added_at: '2026-08-09T12:00:01Z',
    },
  ],
};

const STOOD = {
  title: 'Wochenplanung',
  start: CUT,
  end: '2026-08-24T09:00:00.000Z',
  all_day: false,
  location: 'Raum 3',
  description: null,
};
const MOVED = { ...STOOD, start: '2026-08-24T09:00:00.000Z', end: '2026-08-24T10:00:00.000Z' };

/** The anchor, rewritten in place: its successor is itself. */
const ANCHOR = { calendar_id: 'work', event_id: 'ev-a' };
const SUCCESSOR = { ...ANCHOR, title: 'Wochenplanung', starts_at: MOVED.start };

const calls = (command: string) => invokeMock.mock.calls.filter((call) => call[0] === command);

/**
 * The day `iso` is on by this machine's clock, as the dialog names it in
 * either language. The instants named here are 08:00 UTC in mid-August: still
 * the day before in Honolulu, that day from Anchorage east to Kiritimati.
 */
const augustDay = (iso: string) => {
  const day = new Date(iso).getDate();
  return new RegExp(`\\b${day}\\. August 2026|August ${day}, 2026`);
};

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  groupOfAnchor.current = [];
  copyOnFile.current = null;
  truncateFails.current = null;
  truncateBack.current = null;
  savedId.current = null;
  lossUnlessConsent.current = null;
  deleteFails.current = null;
  createFails.current = null;
  readGate.current = null;
  announced.length = 0;
  rowsOnFile.current = [];
  otherCopy.current = null;
});

async function carry() {
  const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
  render(
    <EventGroupCarryDialog
      isOpen
      onClose={() => {}}
      group={GROUP}
      anchor={ANCHOR}
      before={STOOD}
      after={MOVED}
      scope="future"
      occurrence={CUT}
      successor={SUCCESSOR}
    />,
  );
  fireEvent.click(await screen.findByRole('button', { name: /mitziehen|carry over/i }));
  await waitFor(() => expect(calls('group_events')).toHaveLength(1));
}

describe('EventGroupCarryDialog → "this and all following" to a copy with no head', () => {
  it('rewrites the copy in place and ties it to the anchor in a new group', async () => {
    groupOfAnchor.current = [GROUP];
    await carry();

    expect(calls('create_event')).toHaveLength(0);
    const sent = (calls('update_event')[0][1] as { event: typeof COPY & { send_invitations: boolean } })
      .event;
    expect(sent.id).toBe('ev-b');
    expect(sent.start).toBe('2026-08-24T09:00:00.000Z');
    expect(sent.recurrence.rrule).toBe('FREQ=WEEKLY;COUNT=10');
    expect(sent.send_invitations).toBe(false);
    // The copy leaves the heads' group, and so does the anchor that is still
    // in it — as bookkeeping, recording no "not the same appointment".
    expect(calls('ungroup_event').map((call) => call[1])).toEqual([
      { calendarId: 'private', eventId: 'ev-b', bookkeeping: true },
      { calendarId: 'work', eventId: 'ev-a', bookkeeping: true },
    ]);
    const members = (calls('group_events')[0][1] as { members: { event_id: string }[] }).members;
    expect(members.map((m) => m.event_id)).toEqual(['ev-a', 'ev-b']);
  });

  it('moves the copy under the id its save came back with', async () => {
    // Exchange folds its ChangeKey into the id, and the host moves the copy's
    // membership onto the new one: taken out and grouped under the old id,
    // the copy stayed among the heads and the new group held an id that no
    // longer exists (review of the group fix, 2026-11-28).
    groupOfAnchor.current = [GROUP];
    savedId.current = 'ev-b|ck2';
    try {
      await carry();
      expect(calls('ungroup_event').map((call) => call[1])).toContainEqual({
        calendarId: 'private',
        eventId: 'ev-b|ck2',
        bookkeeping: true,
      });
      const members = (calls('group_events')[0][1] as { members: { event_id: string }[] }).members;
      expect(members.map((m) => m.event_id)).toEqual(['ev-a', 'ev-b|ck2']);
    } finally {
      savedId.current = null;
    }
  });

  it('rewrites a copy whose earlier occurrences were all deleted from its cut on', async () => {
    // Two Mondays before the cut, both deleted: nothing of it is shown before,
    // so it is written whole — from the cut, with what is left of its COUNT.
    groupOfAnchor.current = [GROUP];
    copyOnFile.current = {
      ...COPY,
      start: '2026-08-10T08:00:00.000Z',
      end: '2026-08-10T09:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;COUNT=10',
        exceptions: ['2026-08-10T08:00:00.000Z', '2026-08-17T08:00:00.000Z'],
      },
      tzid: null,
    };
    await carry();

    expect(calls('create_event')).toHaveLength(0);
    const sent = (calls('update_event')[0][1] as { event: typeof COPY }).event;
    expect(sent.id).toBe('ev-b');
    expect(sent.start).toBe('2026-08-24T09:00:00.000Z');
    expect(sent.recurrence).toEqual({ rrule: 'FREQ=WEEKLY;COUNT=8', exceptions: [] });
    expect(sent.tzid).toBeNull();
  });

  it("moves the copy's exceptions with its new time", async () => {
    // Left at 08:00, the excluded Monday came back at 09:00.
    groupOfAnchor.current = [GROUP];
    copyOnFile.current = {
      ...COPY,
      recurrence: { ...COPY.recurrence, exceptions: ['2026-08-31T08:00:00.000Z'] },
    };
    await carry();

    const sent = (calls('update_event')[0][1] as { event: typeof COPY }).event;
    expect(sent.recurrence.exceptions).toEqual(['2026-08-31T09:00:00.000Z']);
  });

  it('leaves the anchor where it is when it is no longer in the carried group', async () => {
    // A retry: the anchor is already in the new group, and taking it out of
    // that one would undo it.
    groupOfAnchor.current = [{ ...GROUP, id: 'g-new' }];
    await carry();

    expect(calls('ungroup_event').map((call) => call[1])).toEqual([
      { calendarId: 'private', eventId: 'ev-b', bookkeeping: true },
    ]);
  });
});

describe('EventGroupCarryDialog → a copy whose split fails half way', () => {
  /** The copy from two Mondays before the cut: it keeps a head, so it is split. */
  const SPLIT_COPY = {
    ...COPY,
    start: '2026-08-10T08:00:00.000Z',
    end: '2026-08-10T09:00:00.000Z',
  };

  async function carryWhileTheCutFailsWith(failure: unknown) {
    copyOnFile.current = SPLIT_COPY;
    truncateFails.current = failure;
    const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
    render(
      <EventGroupCarryDialog
        isOpen
        onClose={() => {}}
        group={GROUP}
        anchor={ANCHOR}
        before={STOOD}
        after={MOVED}
        scope="future"
        occurrence={CUT}
        successor={SUCCESSOR}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: /mitziehen|carry over/i }));
  }

  it('says, not asks, when cutting the copy short would drop its occurrences (251)', async () => {
    // A yes would write the new part a second time: the cut is refused with
    // the sentence, the new part is taken back, and nothing is asked.
    await carryWhileTheCutFailsWith(
      coreError(Facts.exceptionsWouldBeLost({ rewrite: 'zone', changed: 1, deleted: 0 })),
    );
    await waitFor(() => expect(calls('delete_event')).toHaveLength(1));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toMatch(/eine andere Zeitzone/);
    expect(alert.textContent).not.toMatch(/exceptions-would-be-lost/);
    expect(screen.queryByRole('dialog', { name: /vorkommen gehen verloren/i })).toBeNull();
    expect(screen.getByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeTruthy();
  });

  it('creates the new part first, then cuts the copy short (136)', async () => {
    copyOnFile.current = SPLIT_COPY;
    await carry();

    const order = invokeMock.mock.calls
      .map((call) => call[0])
      .filter((command) => /^(settle|create|update)_event$/.test(command));
    expect(order).toEqual(['settle_event', 'create_event', 'update_event']);
    expect(calls('settle_event')[0][1]).toMatchObject({ opened: SPLIT_COPY });
    // Settled, it has another version: the cut says from which copy it was made.
    expect(calls('update_event')[0][1]).toMatchObject({ before: SPLIT_COPY });
  });

  it('deletes the new part again when cutting the copy short was refused', async () => {
    await carryWhileTheCutFailsWith({ code: 'conflict', message: 'etag mismatch' });
    await waitFor(() => expect(calls('delete_event')).toHaveLength(1));

    expect(calls('delete_event')[0][1]).toEqual({
      id: 'ev-b-tail',
      calendarId: 'private',
      // The copies' writes tell nobody; neither does their undo.
      sendCancellations: false,
    });
    expect(screen.queryByText(/möglicherweise doppelt|may now show twice/)).toBeNull();
  });

  it('counts a copy written when its cut may have landed, and names its calendar and day (144, 145)', async () => {
    await carryWhileTheCutFailsWith({ code: 'network', message: 'connection reset' });
    const said = await screen.findByText(/möglicherweise doppelt|may show twice/);

    expect(said.textContent).toMatch(/Privat/);
    expect(said.textContent).toMatch(augustDay(CUT));
    expect(calls('delete_event')).toHaveLength(0);
    // Written: its new part joins the new group, and nothing offers to write
    // it again — that would put the new series there twice.
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const members = (calls('group_events')[0][1] as { members: { event_id: string }[] }).members;
    expect(members.map((m) => m.event_id)).toEqual(['ev-a', 'ev-b-tail']);
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
    // The dialog stays, or the only words that name the copy would go with it,
    // counting the copy as written.
    expect(screen.getByRole('dialog')).toBeTruthy();
    expect(screen.getByText(/Eine Kopie aktualisiert|One copy updated/)).toBeTruthy();
    // Said once, the count and the doubt together.
    const doubt = announced.filter((line) => /möglicherweise doppelt|may show twice/.test(line));
    expect(doubt).toHaveLength(1);
    expect(doubt[0]).toMatch(/Eine Kopie aktualisiert|One copy updated/);
    expect(doubt[0]).toMatch(/Privat/);
  });

  it("names a copy's deleted occurrences its cut brought back and could not delete again (253)", async () => {
    copyOnFile.current = SPLIT_COPY;
    const back = '2026-08-17T08:00:00Z';
    truncateBack.current = [back];
    await carry();
    const said = await screen.findByText(/zurückgebracht|brought back/);
    expect(said.textContent).toMatch(/Privat/);
    expect(said.textContent).toMatch(augustDay(back));
  });

  it('does not offer a copy again whose new part could not be deleted', async () => {
    deleteFails.current = { code: 'network', message: 'connection reset' };
    await carryWhileTheCutFailsWith({ code: 'conflict', message: 'etag mismatch' });
    const said = await screen.findByText(/möglicherweise doppelt|may now show twice/);

    expect(said.textContent).toMatch(/Privat/);
    expect(calls('delete_event')).toHaveLength(1);
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
  });

  it('does not offer a copy again whose new part may stand, and cuts nothing (203, 210)', async () => {
    // Created in steps, its deletions failed, and it could not be deleted
    // again: the copy's old series runs on uncut.
    createFails.current = coreError(Facts.createdMayStand('no-occurrence'));
    await carryWhileTheCutFailsWith(null);
    const said = await screen.findByText(/neuer Teil ließ sich weder|new part could neither/);

    expect(said.textContent).toMatch(/Privat/);
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('delete_event')).toHaveLength(0);
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
  });

  it('does not offer a copy again whose new part lost its answer, and cuts nothing', async () => {
    // Review round 18 of #128: "not changed", and trying again wrote the new
    // series a second time.
    createFails.current = { code: 'network', message: 'connection reset' };
    await carryWhileTheCutFailsWith(null);
    const said = await screen.findByText(/Ob ihr neuer Teil angelegt wurde|whether its new part was created/);

    expect(said.textContent).toMatch(/Privat/);
    expect(calls('update_event')).toHaveLength(0);
    expect(screen.queryByText(/Nicht geändert|Not changed/)).toBeNull();
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
  });
});

describe('EventGroupCarryDialog → where a copy with rows of its own is cut (141)', () => {
  /** The copy from two Mondays before the cut: it keeps a head, so it is split. */
  const SPLIT_COPY = {
    ...COPY,
    start: '2026-08-10T08:00:00.000Z',
    end: '2026-08-10T09:00:00.000Z',
  };

  it('passes over the copy\'s cut-day occurrence Google keeps deleted', async () => {
    // The row says the occurrence on the cut day is gone: the copy's own next
    // one is a week later, and that is where its new part starts.
    copyOnFile.current = SPLIT_COPY;
    rowsOnFile.current = [
      {
        ...SPLIT_COPY,
        id: 'ev-b::rid::2026-08-24T08:00:00Z',
        start: CUT,
        end: CUT,
        recurrence: null,
        cancelled: true,
      },
    ];
    await carry();

    const tail = (calls('create_event')[0][1] as { request: { start: string } }).request;
    expect(tail.start).toBe('2026-08-31T09:00:00.000Z');
    const head = (calls('update_event')[0][1] as { event: typeof COPY }).event;
    expect(head.recurrence.rrule).toContain('UNTIL=20260831T075959Z');
    // Read once, before the anchor: one read serves both.
    expect(calls('get_series_rows')).toHaveLength(1);
  });
});

describe('EventGroupCarryDialog → a copy whose rule names its days (189, 193)', () => {
  /** The anchor moved a day on, to Tuesday, at the same time. */
  const NEXT_DAY = { ...STOOD, start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z' };

  async function carryNextDay(
    copy: Omit<typeof COPY, 'recurrence' | 'tzid'> & {
      recurrence: { rrule: string; exceptions: string[] };
      tzid: string | null;
    },
  ) {
    copyOnFile.current = copy;
    const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
    render(
      <EventGroupCarryDialog
        isOpen
        onClose={() => {}}
        group={GROUP}
        anchor={ANCHOR}
        before={STOOD}
        after={NEXT_DAY}
        scope="future"
        occurrence={CUT}
        successor={{ ...ANCHOR, title: 'Wochenplanung', starts_at: NEXT_DAY.start }}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: /mitziehen|carry over/i }));
  }

  it('moves "every Monday" to Tuesday with the anchor, and its deletion in its place', async () => {
    await carryNextDay({
      ...COPY,
      start: '2026-08-10T08:00:00.000Z',
      end: '2026-08-10T09:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-09-07T08:00:00.000Z'],
      },
      tzid: null,
    });
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    const tail = (
      calls('create_event')[0][1] as {
        request: { start: string; recurrence: { rrule: string; exceptions: string[] } };
      }
    ).request;
    expect(tail.start).toBe('2026-08-25T08:00:00.000Z');
    expect(tail.recurrence.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(tail.recurrence.exceptions).toEqual(['2026-09-08T08:00:00.000Z']);
  });

  it('says a copy whose rule cannot move, and writes nothing for it', async () => {
    // The fourth Monday of each month cannot move by a day.
    await carryNextDay({
      ...COPY,
      start: '2026-07-27T08:00:00.000Z',
      end: '2026-07-27T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=MONTHLY;BYDAY=4MO', exceptions: [] },
      tzid: null,
    });
    expect(
      await screen.findByText(
        /Die Kopie in Privat bleibt, wie sie ist, denn ihre Wiederholung kann nicht mit dem neuen Datum oder der neuen Uhrzeit wandern|The copy in Privat stays as it is, because its repeat cannot move with the new date or time/,
      ),
    ).toBeTruthy();
    expect(calls('create_event')).toHaveLength(0);
    expect(calls('update_event')).toHaveLength(0);
    // Named once, never offered again: a retry would meet the same rule
    // (3.9d), and it is not among the ones not changed, nor the ones written,
    // nor an error.
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(screen.queryByRole('button', { name: /Rest erneut versuchen|Try the rest again/ })).toBeNull();
    expect(screen.queryByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeNull();
    expect(announced[0]).not.toMatch(/Eine Kopie aktualisiert|One copy updated/);
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

describe('EventGroupCarryDialog → "this and all following" through the core (3.9d)', () => {
  const BERLIN = 'Europe/Berlin';
  const LONDON = 'Europe/London';
  const NEW_YORK = 'America/New_York';
  const ON_BERLIN = { ...STOOD, zone: { tzid: BERLIN, end_tzid: BERLIN } };
  /** The tail's end moved onto London alone (E7). */
  const END_LONDON = { ...STOOD, zone: { tzid: BERLIN, end_tzid: LONDON } };
  /** A weekly series of the copy's from two weeks before the cut, in Berlin. */
  const EARLIER = {
    ...COPY,
    start: '2026-08-10T08:00:00.000Z',
    end: '2026-08-10T09:00:00.000Z',
    tzid: BERLIN,
    end_tzid: BERLIN,
  };

  async function carryTail(
    before: Record<string, unknown>,
    after: Record<string, unknown>,
    future: FutureCopiesAsked | null = null,
  ) {
    const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
    render(
      <EventGroupCarryDialog
        isOpen
        onClose={() => {}}
        group={GROUP}
        anchor={ANCHOR}
        before={before as unknown as CarryableFields}
        after={after as unknown as CarryableFields}
        scope="future"
        occurrence={CUT}
        successor={SUCCESSOR}
        future={future}
      />,
    );
  }
  const carryButton = () => screen.findByRole('button', { name: /mitziehen|carry over/i });
  const retryButton = () => screen.queryByRole('button', { name: /Rest erneut versuchen|Try the rest again/ });
  const key = carryTargetKey({ calendar_id: 'private', event_id: 'ev-b' });

  it("gives a copy's new part the end's zone changed alone (E7), asked for field by field", async () => {
    copyOnFile.current = EARLIER;
    await carryTail(ON_BERLIN, END_LONDON);
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const request = (calls('create_event')[0][1] as { request: Record<string, unknown> }).request;
    expect(request).toMatchObject({
      start: CUT,
      tzid: BERLIN,
      end_tzid: LONDON,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' },
      color_label: 'blue',
      color_hex: '#0000ff',
      send_invitations: false,
    });
    // Never the copy's own id: the new part is a row of its own.
    expect(request).not.toHaveProperty('id');
    // The head keeps its zones; only its rule is cut short.
    const head = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(head).toMatchObject({ id: 'ev-b', tzid: BERLIN, end_tzid: BERLIN, truncate_tail_overrides: true });
  });

  it("keeps a series copy's own zones where the tail stopped repeating, as the offer named it (K4)", async () => {
    copyOnFile.current = EARLIER;
    await carryTail(ON_BERLIN, END_LONDON, {
      repeats: false,
      kinds: { [key]: 'split' },
      verdicts: { [key]: { outcome: 'refused', reason: 'a_series' } },
      rules: {},
    });
    // Named once, before the carry (K4)...
    expect(
      await screen.findByText(
        /Die Kopie in Privat ist dort eine Serie; die Zeitzone gilt für sie nicht|The copy in Privat is a series there; the time zone does not apply to it/,
      ),
    ).toBeTruthy();
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    // ...and cut on its own zones: the end's zone was the tail's, a single's.
    const request = (calls('create_event')[0][1] as { request: Record<string, unknown> }).request;
    expect(request).toMatchObject({ start: CUT, tzid: BERLIN, end_tzid: BERLIN });
  });

  it('writes a single copy on the zones of a tail that stopped repeating (K4)', async () => {
    copyOnFile.current = { ...COPY, recurrence: null, tzid: BERLIN, end_tzid: BERLIN };
    await carryTail(ON_BERLIN, END_LONDON, {
      repeats: false,
      kinds: { [key]: 'single' },
      verdicts: { [key]: { outcome: 'changed', tzid: BERLIN, end_tzid: LONDON } },
      rules: {},
    });
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const sent = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(sent).toMatchObject({ id: 'ev-b', tzid: BERLIN, end_tzid: LONDON, send_invitations: false });
  });

  it('rewrites a whole copy in place with its zones, and moves no occurrence where no clock moved', async () => {
    copyOnFile.current = { ...COPY, tzid: BERLIN, end_tzid: BERLIN };
    await carryTail(ON_BERLIN, END_LONDON);
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    expect(calls('create_event')).toHaveLength(0);
    const sent = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(sent).toMatchObject({ id: 'ev-b', tzid: BERLIN, end_tzid: LONDON, send_invitations: false });
    expect(sent).not.toHaveProperty('occurrence_shift_minutes');
  });

  it('writes a single copy by its own id, on its own zones, telling nobody (K4)', async () => {
    copyOnFile.current = { ...COPY, recurrence: null, tzid: BERLIN, end_tzid: BERLIN };
    await carryTail(ON_BERLIN, { ...END_LONDON, start: MOVED.start, end: MOVED.end }, {
      repeats: true,
      kinds: { [key]: 'single' },
      verdicts: { [key]: { outcome: 'refused', reason: 'not_a_series' } },
      rules: {},
    });
    // Named once, before the carry (K4).
    expect(
      await screen.findByText(
        /Die Kopie in Privat ist dort keine Serie; die Zeitzone gilt für sie nicht|The copy in Privat is not a series there; the time zone does not apply to it/,
      ),
    ).toBeTruthy();
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    expect(calls('create_event')).toHaveLength(0);
    const sent = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(sent).toMatchObject({
      id: 'ev-b',
      start: MOVED.start,
      end: MOVED.end,
      tzid: BERLIN,
      end_tzid: BERLIN,
      send_invitations: false,
    });
    // Said once, in the offer: the report does not say it again.
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).not.toMatch(/keine Serie|not a series/);
  });

  it('keeps an all-day copy all-day with the texts where its calendar cannot take the zone (T10, K12)', async () => {
    const day = '2026-08-24T00:00:00.000Z';
    const nextDay = '2026-08-25T00:00:00.000Z';
    copyOnFile.current = {
      ...COPY,
      start: '2026-08-10T00:00:00.000Z',
      end: '2026-08-11T00:00:00.000Z',
      all_day: true,
      tzid: null,
    };
    const privat = CALENDARS[1] as unknown as Record<string, unknown>;
    privat.time_zones = [BERLIN];
    try {
      const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
      render(
        <EventGroupCarryDialog
          isOpen
          onClose={() => {}}
          group={GROUP}
          anchor={ANCHOR}
          before={{ ...STOOD, start: day, end: nextDay, all_day: true }}
          after={{
            ...STOOD,
            title: 'Wochenplanung kurz',
            start: '2026-08-24T14:00:00.000Z',
            end: '2026-08-24T15:00:00.000Z',
            all_day: false,
            zone: { tzid: NEW_YORK, end_tzid: NEW_YORK },
          }}
          scope="future"
          occurrence={day}
          successor={SUCCESSOR}
        />,
      );
      fireEvent.click(await carryButton());
      await waitFor(() => expect(calls('group_events')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as { request: Record<string, unknown> }).request;
      expect(request).toMatchObject({ title: 'Wochenplanung kurz', all_day: true });
      expect(Date.parse(request.start as string)).toBe(Date.parse(day));
      // Said with its reason: it got the texts, not the zone.
      expect(
        await screen.findByText(
          /Die Kopie in Privat wurde ohne die Zeitzone geändert|The copy in Privat was changed without the time zone/,
        ),
      ).toBeTruthy();
    } finally {
      delete privat.time_zones;
    }
  });

  it('names a copy with nothing left from the cut in the offer, and writes nothing', async () => {
    copyOnFile.current = { ...EARLIER, recurrence: { rrule: 'FREQ=WEEKLY;COUNT=2', exceptions: [] } };
    await carryTail(STOOD, { ...STOOD, title: 'Wochenplanung kurz' }, {
      repeats: true,
      kinds: { [key]: 'no_occurrence' },
      verdicts: {},
      rules: {},
    });
    expect(
      await screen.findByText(
        /Die Kopie in Privat hat ab dieser Stelle keinen Termin mehr|The copy in Privat has no occurrence from this point on/,
      ),
    ).toBeTruthy();
    // No copy can take it: the dialog can only close.
    expect(screen.queryByRole('button', { name: /^(Mitziehen|Carry over)$/ })).toBeNull();
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
  });

  it('names a copy that has nothing left from the cut only when written once, never to retry (K11)', async () => {
    copyOnFile.current = { ...EARLIER, recurrence: { rrule: 'FREQ=WEEKLY;COUNT=2', exceptions: [] } };
    await carryTail(STOOD, { ...STOOD, title: 'Wochenplanung kurz' });
    fireEvent.click(await carryButton());
    expect(
      await screen.findByText(
        /Die Kopie in Privat hat ab dieser Stelle keinen Termin mehr|The copy in Privat has no occurrence from this point on/,
      ),
    ).toBeTruthy();
    expect(retryButton()).toBeNull();
    expect(screen.queryByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeNull();
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
    // Not counted as written either.
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).not.toMatch(/Eine Kopie aktualisiert|One copy updated/);
  });

  it('names a copy whose cut is no instant like a failure, and offers it again', async () => {
    copyOnFile.current = { ...EARLIER, start: 'kaputt' };
    await carryTail(STOOD, { ...STOOD, title: 'Wochenplanung kurz' });
    fireEvent.click(await carryButton());
    expect(
      (
        await screen.findAllByText(
          /Aperio kann ihren Termin an dieser Stelle nicht lesen|Aperio cannot read its occurrence there/,
        )
      ).length,
    ).toBeGreaterThan(0);
    expect(retryButton()).toBeTruthy();
    expect(calls('update_event')).toHaveLength(0);
  });

  it('counts a single whose answer was lost as written where a retry finds it moved before the cut', async () => {
    const single = { ...COPY, recurrence: null, tzid: BERLIN, end_tzid: BERLIN };
    const earlier = { ...ON_BERLIN, start: '2026-08-24T06:00:00.000Z', end: '2026-08-24T07:00:00.000Z' };
    copyOnFile.current = single;
    truncateFails.current = { code: 'network', message: 'connection reset' };
    await carryTail(ON_BERLIN, earlier);
    fireEvent.click(await carryButton());
    const retry = await screen.findByRole('button', { name: /Rest erneut versuchen|Try the rest again/ });
    // Its write went out: the retry finds it moved, before the cut.
    truncateFails.current = null;
    copyOnFile.current = { ...single, start: earlier.start, end: earlier.end };
    fireEvent.click(retry);
    await waitFor(() =>
      expect(announced.at(-1)).toMatch(/Eine Kopie aktualisiert|One copy updated/),
    );
    expect(announced.at(-1)).not.toMatch(/keinen Termin mehr|no occurrence from this point/);
    expect(calls('update_event')).toHaveLength(1);
    // Counted as written, it is also moved as a written single is: out of the
    // heads' group and into the tail's, which its lost pass never reached.
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    expect(calls('ungroup_event').map((call) => call[1])).toContainEqual({
      calendarId: 'private',
      eventId: 'ev-b',
      bookkeeping: true,
    });
    const members = (calls('group_events')[0][1] as { members: { event_id: string }[] }).members;
    expect(members.map((m) => m.event_id)).toEqual(['ev-a', 'ev-b']);
  });

  it('counts a whole copy whose answer was lost as written where a retry finds it moved before the cut', async () => {
    // One occurrence, at the cut: nothing before it, so it is rewritten whole.
    const whole = {
      ...COPY,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=1', exceptions: [] },
      tzid: BERLIN,
      end_tzid: BERLIN,
    };
    const earlier = { ...ON_BERLIN, start: '2026-08-24T06:00:00.000Z', end: '2026-08-24T07:00:00.000Z' };
    copyOnFile.current = whole;
    truncateFails.current = { code: 'network', message: 'connection reset' };
    await carryTail(ON_BERLIN, earlier);
    fireEvent.click(await carryButton());
    const retry = await screen.findByRole('button', { name: /Rest erneut versuchen|Try the rest again/ });
    // Its whole write went out: the series by its own id, two hours earlier.
    const lost = (calls('update_event')[0][1] as {
      event: { id: string; start: string; recurrence: { rrule: string } | null };
    }).event;
    expect(lost.id).toBe('ev-b');
    expect(lost.start).toBe(earlier.start);
    expect(lost.recurrence?.rrule).toMatch(/COUNT=1/);
    // The retry finds it moved, before the cut.
    truncateFails.current = null;
    copyOnFile.current = { ...whole, start: earlier.start, end: earlier.end };
    fireEvent.click(retry);
    await waitFor(() =>
      expect(announced.at(-1)).toMatch(/Eine Kopie aktualisiert|One copy updated/),
    );
    expect(announced.at(-1)).not.toMatch(/keinen Termin mehr|no occurrence from this point/);
    expect(calls('update_event')).toHaveLength(1);
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const members = (calls('group_events')[0][1] as { members: { event_id: string }[] }).members;
    expect(members.map((m) => m.event_id)).toEqual(['ev-a', 'ev-b']);
  });
});

describe('EventGroupCarryDialog → a whole series moved to another day (198)', () => {
  it('moves each copy that is a series as the anchor moved: its rule and its deletions', async () => {
    // The anchor, the whole series, moved from Monday to Tuesday: each copy
    // repeats on Tuesdays too, and its deleted Monday is the deleted Tuesday.
    copyOnFile.current = {
      ...COPY,
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-09-07T08:00:00.000Z'],
      },
      tzid: null,
    };
    const nextDay = { ...STOOD, start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z' };
    const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
    render(
      <EventGroupCarryDialog
        isOpen
        onClose={() => {}}
        group={GROUP}
        anchor={ANCHOR}
        before={STOOD}
        after={nextDay}
        scope="series"
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: /mitziehen|carry over/i }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = (calls('update_event')[0][1] as { event: typeof COPY & { end_tzid?: string | null } }).event;
    expect(sent.start).toBe('2026-08-25T08:00:00.000Z');
    expect(sent.recurrence).toEqual({
      rrule: 'FREQ=WEEKLY;BYDAY=TU',
      exceptions: ['2026-09-08T08:00:00.000Z'],
    });
    expect(sent.tzid).toBe(null);
    expect(sent.end_tzid).toBe(null);
  });
});

describe('EventGroupCarryDialog → a copy whose series would lose occurrences (251)', () => {
  const nextDay = { ...STOOD, start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z' };
  const weekly = { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [], tzid: null };
  /** The group with a third copy, in the calendar `other` names. */
  const withThird = (calendarId: string): EventGroup => ({
    ...GROUP,
    members: [
      ...GROUP.members,
      {
        calendar_id: calendarId,
        event_id: 'ev-c',
        title: 'Wochenplanung',
        starts_at: CUT,
        added_at: '2026-08-09T12:00:02Z',
      },
    ],
  });
  async function carrySeries(onClose: () => void = () => {}, group: EventGroup = GROUP) {
    copyOnFile.current = { ...COPY, recurrence: weekly };
    lossUnlessConsent.current = { rewrite: 'slot', changed: 1, deleted: 0 };
    const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
    render(
      <EventGroupCarryDialog
        isOpen
        onClose={onClose}
        group={group}
        anchor={ANCHOR}
        before={STOOD}
        after={nextDay}
        scope="series"
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: /mitziehen|carry over/i }));
    return screen.findByRole('dialog', { name: /vorkommen gehen verloren/i });
  }

  it('stops writing copies once the dialog is gone, and closes nothing opened after it', async () => {
    let release = () => {};
    readGate.current = new Promise<void>((resolve) => {
      release = resolve;
    });
    copyOnFile.current = { ...COPY, recurrence: weekly };
    otherCopy.current = {
      event: { ...COPY, id: 'ev-c', calendar_id: 'family', recurrence: weekly },
      fails: new Error('not reached'),
    };
    const onClose = vi.fn();
    const onChanged = vi.fn();
    const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
    const view = render(
      <EventGroupCarryDialog
        isOpen
        onClose={onClose}
        onChanged={onChanged}
        group={withThird('family')}
        anchor={ANCHOR}
        before={STOOD}
        after={nextDay}
        scope="series"
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: /mitziehen|carry over/i }));
    await waitFor(() => expect(calls('get_event_by_id')).toHaveLength(1));
    // The dialog host takes it away, as Escape does, while the first copy is
    // read.
    view.unmount();
    release();
    await new Promise((resolve) => setTimeout(resolve, 50));
    // The copy read before is written; the one after it is not read at all.
    expect(calls('get_event_by_id')).toHaveLength(1);
    expect(calls('update_event')).toHaveLength(1);
    expect(onClose).not.toHaveBeenCalled();
    // The views read again once that copy is written: the close made them
    // read before.
    expect(onChanged).toHaveBeenCalledTimes(1);
  });

  it('asks once after the loop, by calendar, and on yes writes that copy again with the consent', async () => {
    const onClose = vi.fn();
    const question = await carrySeries(onClose);
    expect(question.textContent).toMatch(/Privat/);
    expect(question.textContent).toMatch(/ein Vorkommen, das einzeln geändert wurde/);
    expect(calls('update_event')).toHaveLength(1);
    expect(
      (calls('update_event')[0][1] as { event: { accepts_exception_loss?: boolean } }).event
        .accepts_exception_loss,
    ).toBeFalsy();
    fireEvent.click(within(question).getByRole('button', { name: /trotzdem übertragen|carry over anyway/i }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(2));
    expect(
      (calls('update_event')[1][1] as { event: { accepts_exception_loss?: boolean } }).event
        .accepts_exception_loss,
    ).toBe(true);
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(announced.some((line) => /Eine Kopie aktualisiert|One copy updated/.test(line))).toBe(true);
  });

  it('leaves the copy among the ones not changed on Cancel, and writes nothing more', async () => {
    const question = await carrySeries();
    fireEvent.click(within(question).getByRole('button', { name: /^abbrechen$|^cancel$/i }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: /vorkommen gehen verloren/i })).toBeNull(),
    );
    expect(calls('update_event')).toHaveLength(1);
    const note = screen.getByText(/Nicht geändert: Privat|Not changed: Privat/);
    // The note takes the cursor once the question is answered, and keeps it:
    // the question's dialog gives the focus back to the button it came from,
    // which said nothing about the copy left out.
    await waitFor(() => expect(document.activeElement).toBe(note));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(document.activeElement).toBe(note);
  });

  it('says a refusal the yes meets again as a sentence, and does not ask twice', async () => {
    const question = await carrySeries();
    // A guard: the adapter does not refuse a write that carries the consent
    // (decision 246), but should one be refused anyway, the dialog says the
    // sentence instead of asking again in a loop.
    truncateFails.current = coreError(
      Facts.exceptionsWouldBeLost({ rewrite: 'slot', changed: 2, deleted: 0 }),
    );
    fireEvent.click(within(question).getByRole('button', { name: /trotzdem übertragen|carry over anyway/i }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(2));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toMatch(/Beginn und Ende der Serie neu/);
    expect(alert.textContent).toMatch(/2 Vorkommen, die einzeln geändert wurden/);
    expect(alert.textContent).not.toMatch(/exceptions-would-be-lost/);
    expect(screen.queryByRole('dialog', { name: /vorkommen gehen verloren/i })).toBeNull();
  });

  it('says the report the question held on Cancel: why a copy somebody else organizes was not changed', async () => {
    otherCopy.current = {
      event: { ...COPY, id: 'ev-c', calendar_id: 'team', recurrence: weekly, organized_elsewhere: true },
      fails: new Error('not reached'),
    };
    const question = await carrySeries(undefined, withThird('team'));
    // Nothing said while the question is open: it has the cursor.
    expect(announced).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: /^abbrechen$|^cancel$/i }));
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).toMatch(/Nicht geändert: Privat, Team|Not changed: Privat, Team/);
    expect(announced[0]).toMatch(/Die Kopie in Team wurde nicht geändert|The copy in Team was not changed/);
  });

  it("keeps a copy's failure on a yes, and says it with the outcome, though that copy is not written again", async () => {
    otherCopy.current = {
      event: { ...COPY, id: 'ev-c', calendar_id: 'family', recurrence: weekly },
      fails: new Error('Der Server antwortet nicht'),
    };
    const question = await carrySeries(undefined, withThird('family'));
    expect(screen.getByRole('alert').textContent).toMatch(/Der Server antwortet nicht/);
    const writes = calls('update_event').length;
    fireEvent.click(within(question).getByRole('button', { name: /trotzdem übertragen|carry over anyway/i }));
    await waitFor(() => expect(announced).toHaveLength(1));
    // Only the copy the question was about went out again.
    expect(calls('update_event')).toHaveLength(writes + 1);
    expect(
      (calls('update_event').at(-1)?.[1] as { event: { calendar_id: string } }).event.calendar_id,
    ).toBe('private');
    expect(announced[0]).toMatch(/Nicht geändert: Familie\.|Not changed: Familie\./);
    expect(announced[0]).toMatch(/Der Server antwortet nicht/);
    expect(screen.getByRole('alert').textContent).toMatch(/Der Server antwortet nicht/);
  });
});

describe('EventGroupCarryDialog → a zone picked for "this and all following" (3.9d-2: K5, K8, K13)', () => {
  const BERLIN = 'Europe/Berlin';
  const NEW_YORK = 'America/New_York';
  const HOUR = 60 * 60 * 1000;
  /** The anchor: weekly from two weeks before the cut, 10:00 in Berlin. */
  const SERIES = {
    ...COPY,
    id: 'ev-a',
    calendar_id: 'work',
    start: '2026-08-10T08:00:00.000Z',
    end: '2026-08-10T09:00:00.000Z',
    tzid: BERLIN,
    end_tzid: BERLIN,
  };
  const later = (iso: string, ms: number) => new Date(Date.parse(iso) + ms).toISOString();

  /** The tail moved onto New York at the cut, its instants kept (or its
   *  wall time, 10:00 there), then `laterMin` minutes later, retitled: the
   *  move the editor hands the carry, and the fields before and after. */
  function tailOntoNewYork(options: { keepWall?: boolean; laterMin?: number } = {}) {
    const { keepWall = false, laterMin = 0 } = options;
    const plan = planSeriesSplit(SERIES, CUT, []);
    if (plan === null) throw new Error('plan');
    const answer: ZoneAnswer = {
      start: keepWall ? later(CUT, 6 * HOUR) : CUT,
      rrule: 'FREQ=WEEKLY;COUNT=10',
      exceptions: [],
      movedMinutes: keepWall ? 0 : -360,
    };
    const answered = answeredTail({
      master: SERIES,
      plan,
      cutoffIso: CUT,
      rows: [],
      answer,
      ruleClock: { tzid: NEW_YORK },
      endsByDate: false,
    });
    if (answered === undefined) throw new Error('answered');
    const saved = {
      ...answered.series,
      start: later(answered.series.start, laterMin * 60_000),
      end: later(answered.series.end, laterMin * 60_000),
      tzid: NEW_YORK,
      end_tzid: NEW_YORK,
    };
    const move = tailZoneMove({ master: SERIES, plan, cutoffIso: CUT, saved, answer });
    if (move === null) throw new Error('move');
    const before: CarryableFields = {
      ...STOOD,
      start: move.appliedStart,
      end: later(move.appliedStart, HOUR),
      zone: { tzid: BERLIN, end_tzid: BERLIN },
    };
    const after: CarryableFields = {
      ...STOOD,
      title: 'Wochenplanung kurz',
      start: saved.start,
      end: saved.end,
      zone: { tzid: NEW_YORK, end_tzid: NEW_YORK },
    };
    return { move, before, after };
  }

  /** What the editor asks before the offer, through the core, for the copy
   *  on file. */
  async function asked(move: ZoneMove, before: CarryableFields, after: CarryableFields) {
    return futureCopiesBeforeOffer({
      plan: {
        changed: [
          'title',
          'start_zone',
          'end_zone',
          ...(Date.parse(after.start) !== Date.parse(before.start) ? (['start', 'end'] as const) : []),
        ],
        targets: [{ calendar_id: 'private', event_id: 'ev-b', title: 'Wochenplanung', writable: true }],
      },
      cutoffIso: CUT,
      before,
      after,
      repeats: true,
      zoneMove: move,
      calendarOf: (id) => CALENDARS.find((c) => c.id === id),
      read: async () => copyOnFile.current as typeof COPY & { end: string },
      rowsOf: async () => [],
      today: '2026-08-01T12:00:00.000Z',
      device: { zone: BERLIN, unusable: [] },
    });
  }

  async function carryOnto(
    { move, before, after }: ReturnType<typeof tailOntoNewYork>,
    future: FutureCopiesAsked | null,
  ) {
    const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
    render(
      <EventGroupCarryDialog
        isOpen
        onClose={() => {}}
        group={GROUP}
        anchor={ANCHOR}
        before={before as unknown as CarryableFields}
        after={after as unknown as CarryableFields}
        scope="future"
        occurrence={CUT}
        successor={SUCCESSOR}
        zoneMove={move}
        future={future}
      />,
    );
  }
  const carryButton = () => screen.findByRole('button', { name: /mitziehen|carry over/i });
  const key = carryTargetKey({ calendar_id: 'private', event_id: 'ev-b' });

  it("cuts a copy at its own cut and writes its new part on the clock picked, the zone named first", async () => {
    copyOnFile.current = { ...SERIES, id: 'ev-b', calendar_id: 'private' };
    const tail = tailOntoNewYork();
    const future = await asked(tail.move, tail.before, tail.after);
    expect(future.kinds).toEqual({ [key]: 'split' });
    expect(future.verdicts[key]).toMatchObject({ outcome: 'changed', tzid: NEW_YORK });
    await carryOnto(tail, future);
    const message = screen.getByText(/^Diese Verabredung liegt noch ein weiteres Mal vor|^This appointment exists/);
    expect(message.textContent).toMatch(/Zeitzone: New York|time zone: New York/);
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const request = (calls('create_event')[0][1] as { request: Record<string, unknown> }).request;
    expect(request).toMatchObject({
      title: 'Wochenplanung kurz',
      start: CUT,
      tzid: NEW_YORK,
      end_tzid: NEW_YORK,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=8' },
      send_invitations: false,
    });
    expect(request).not.toHaveProperty('id');
    // The head keeps its clock; only its rule is cut short.
    const head = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(head).toMatchObject({ id: 'ev-b', tzid: BERLIN, end_tzid: BERLIN, truncate_tail_overrides: true });
  });

  it('rewrites a whole copy on the clock picked, how far its occurrences move in the same write (95a)', async () => {
    copyOnFile.current = { ...COPY, tzid: BERLIN, end_tzid: BERLIN };
    const tail = tailOntoNewYork();
    const future = await asked(tail.move, tail.before, tail.after);
    expect(future.kinds).toEqual({ [key]: 'whole' });
    await carryOnto(tail, future);
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    expect(calls('create_event')).toHaveLength(0);
    const sent = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    // Where it stands, on New York's clock: six hours earlier there, and its
    // occurrences changed on their own with it.
    expect(sent).toMatchObject({ id: 'ev-b', tzid: NEW_YORK, end_tzid: NEW_YORK, send_invitations: false });
    expect(Date.parse(sent.start as string)).toBe(Date.parse(CUT));
    expect(sent.occurrence_shift_minutes).toBe(-360);
  });

  it('gives a single copy your own move and keeps its zone, named once (K13)', async () => {
    copyOnFile.current = { ...COPY, recurrence: null, tzid: BERLIN, end_tzid: BERLIN };
    // The answer keeps the wall time: the tail's occurrences move six hours
    // on, and you moved it half an hour more.
    const tail = tailOntoNewYork({ keepWall: true, laterMin: 30 });
    expect(Date.parse(tail.move.appliedStart)).toBe(Date.parse(later(CUT, 6 * HOUR)));
    const future = await asked(tail.move, tail.before, tail.after);
    expect(future.kinds).toEqual({ [key]: 'single' });
    expect(future.verdicts[key]).toEqual({ outcome: 'refused', reason: 'not_a_series' });
    await carryOnto(tail, future);
    expect(
      await screen.findByText(
        /Die Kopie in Privat ist dort keine Serie; die Zeitzone gilt für sie nicht|The copy in Privat is not a series there; the time zone does not apply to it/,
      ),
    ).toBeTruthy();
    fireEvent.click(await carryButton());
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    expect(calls('create_event')).toHaveLength(0);
    const sent = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    // Half an hour later, as you moved it; not the six hours the zone's
    // answer would have moved it by.
    expect(sent).toMatchObject({ id: 'ev-b', tzid: BERLIN, end_tzid: BERLIN, title: 'Wochenplanung kurz' });
    expect(Date.parse(sent.start as string)).toBe(Date.parse(later(CUT, 30 * 60_000)));
  });

  it("cuts a series whose calendar cannot store the zone with the texts only, its times kept, and says so (146a)", async () => {
    copyOnFile.current = { ...SERIES, id: 'ev-b', calendar_id: 'private' };
    const privat = CALENDARS[1] as unknown as Record<string, unknown>;
    privat.time_zones = [BERLIN];
    try {
      const tail = tailOntoNewYork({ keepWall: true });
      const future = await asked(tail.move, tail.before, tail.after);
      expect(future.verdicts[key]).toMatchObject({ outcome: 'refused', reason: 'zone_not_storable' });
      await carryOnto(tail, future);
      expect(
        await screen.findByText(
          /Die Kopie in Privat bekommt die Zeitzone nicht: .*New York.*\. Ihre Zeiten bleiben\.|The copy in Privat will not get the time zone: .*New York.*\. Its times stay as they are\./,
        ),
      ).toBeTruthy();
      fireEvent.click(await carryButton());
      await waitFor(() => expect(calls('group_events')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as { request: Record<string, unknown> }).request;
      expect(request).toMatchObject({ title: 'Wochenplanung kurz', start: CUT, tzid: BERLIN, end_tzid: BERLIN });
      expect(
        await screen.findByText(
          /Die Kopie in Privat wurde ohne die Zeitzone geändert|The copy in Privat was changed without the time zone/,
        ),
      ).toBeTruthy();
    } finally {
      delete privat.time_zones;
    }
  });
});
