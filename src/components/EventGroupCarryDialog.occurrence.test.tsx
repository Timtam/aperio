import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import {
  carryTargetKey,
  cutoffDay,
  overrideIdFor,
  type EventGroup,
  type OccurrenceCopiesAsked,
} from '@aperio/shared';

import type { Calendar } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * Carrying "only this occurrence" to a copy: its standalone is created first,
 * then the occurrence is left out of its series (decision 277).
 *
 * A create that fails leaves the copy whole, so it is "not changed". A skip
 * that fails after the standalone landed is never that: a busy provider that
 * kept the occurrence is said as the carve-out's own sentence, any other
 * failure as a later step's, and either way the copy counts as written and is
 * not offered again — a retry would make a second standalone.
 */

const { invokeMock, createFails, slotKept, announced, copyRow, seriesRows, rowsFail, updatedAs, updateLost } = vi.hoisted(() => {
  /** What a write hands back, where a test says the provider changed it. */
  const updatedAs: { current: Record<string, unknown> | null } = { current: null };
  /** A write that lands and whose answer is lost, once: the copy reads as
   *  written afterwards. */
  const updateLost: { current: unknown } = { current: null };
  /** The copy as read, where a test reads another than `COPY`. */
  const copyRow: { current: Record<string, unknown> | null } = { current: null };
  /** Its series' rows besides the master (3.9b), and whether reading them fails. */
  const seriesRows: { current: unknown[] } = { current: [] };
  const rowsFail: { current: unknown } = { current: null };
  /** What creating the copy's standalone fails with, when a test says so. */
  const createFails: { current: unknown } = { current: null };
  /** Why the occurrence of the copy's series is still there, if it is. */
  const slotKept: { current: string | null } = { current: null };
  /** What the dialog announced, in order. */
  const announced: string[] = [];
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'get_event_by_id') return Promise.resolve(copyRow.current ?? COPY);
    if (command === 'get_series_rows') {
      if (rowsFail.current != null) return Promise.reject(rowsFail.current);
      return Promise.resolve({ rows: seriesRows.current, reach: { kind: 'complete' } });
    }
    if (command === 'update_event') {
      if (updateLost.current != null) {
        const lost = updateLost.current;
        updateLost.current = null;
        copyRow.current = { ...(payload as { event: Record<string, unknown> }).event };
        return Promise.reject(lost);
      }
      return Promise.resolve(updatedAs.current ?? (payload as { event: unknown }).event);
    }
    if (command === 'detach_occurrence') {
      if (createFails.current != null) return Promise.reject(createFails.current);
      const { detach } = payload as { detach: { calendar_id: string; event: object } };
      const left = { container: detach.calendar_id, deletion: slotKept.current };
      const original_left_in = slotKept.current ? left : null;
      return Promise.resolve({ ...detach.event, id: 'ev-b-single', original_left_in });
    }
    if (command === 'event_groups_for_events') return Promise.resolve([]);
    if (command === 'group_events') return Promise.resolve({ id: 'g-new', members: [] });
    return Promise.resolve(null);
  });
  return { invokeMock, createFails, slotKept, announced, copyRow, seriesRows, rowsFail, updatedAs, updateLost };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS = [
  { id: 'work', name: 'Arbeit', read_only: false, account_id: 'acc-a' },
  { id: 'private', name: 'Privat', read_only: false, account_id: 'acc-b' },
] as unknown as Calendar[];
const STORE = { calendars: CALENDARS, colorLabels: [], selectedCalendarIds: new Set(['work']) };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));

const OCCURRENCE = '2026-08-24T08:00:00.000Z';

/** The private copy: a weekly series with an occurrence at OCCURRENCE. */
const COPY = {
  id: 'ev-b',
  calendar_id: 'private',
  title: 'Wochenplanung',
  description: null,
  location: 'Raum 3',
  start: '2026-08-17T08:00:00.000Z',
  end: '2026-08-17T09:00:00.000Z',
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
      starts_at: '2026-08-17T08:00:00.000Z',
      added_at: '2026-08-09T12:00:00Z',
    },
    {
      calendar_id: 'private',
      event_id: 'ev-b',
      title: 'Wochenplanung',
      starts_at: '2026-08-17T08:00:00.000Z',
      added_at: '2026-08-09T12:00:01Z',
    },
  ],
};

const STOOD = {
  title: 'Wochenplanung',
  start: OCCURRENCE,
  end: '2026-08-24T09:00:00.000Z',
  all_day: false,
  location: 'Raum 3',
  description: null,
};
const MOVED = { ...STOOD, start: '2026-08-24T09:00:00.000Z', end: '2026-08-24T10:00:00.000Z' };

/** The anchor's occurrence, carved out of its own series as a standalone. */
const SUCCESSOR = {
  calendar_id: 'work',
  event_id: 'ev-a-single',
  title: 'Wochenplanung',
  starts_at: MOVED.start,
};

const calls = (command: string) => invokeMock.mock.calls.filter((call) => call[0] === command);
const BUSY = coreError(Facts.busy());
/** What the one request that detaches the copy's occurrence was given. */
const detach = () =>
  (
    calls('detach_occurrence')[0][1] as {
      detach: {
        calendar_id: string;
        series: string;
        occurrence: string;
        event: Record<string, unknown>;
      };
    }
  ).detach;

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  createFails.current = null;
  slotKept.current = null;
  announced.length = 0;
  copyRow.current = null;
  seriesRows.current = [];
  rowsFail.current = null;
  updatedAs.current = null;
  updateLost.current = null;
  delete (CALENDARS[1] as { stores_occurrence_exceptions?: boolean }).stores_occurrence_exceptions;
  delete (CALENDARS[1] as { occurrence_zone?: boolean }).occurrence_zone;
});

type Fields = typeof STOOD & { zone?: { tzid: string | null; end_tzid: string | null } };

async function open(
  options: {
    before?: Fields;
    after?: Fields;
    occurrence?: string;
    occurrences?: OccurrenceCopiesAsked | null;
  } = {},
) {
  const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
  render(
    <EventGroupCarryDialog
      isOpen
      onClose={() => {}}
      group={GROUP}
      anchor={{ calendar_id: 'work', event_id: 'ev-a' }}
      before={options.before ?? STOOD}
      after={options.after ?? MOVED}
      scope="occurrence"
      occurrence={options.occurrence ?? OCCURRENCE}
      successor={SUCCESSOR}
      occurrences={options.occurrences ?? null}
    />,
  );
}

async function carry(options: Parameters<typeof open>[0] = {}) {
  await open(options);
  fireEvent.click(await screen.findByRole('button', { name: /mitziehen|carry over/i }));
}

describe('EventGroupCarryDialog → "only this occurrence" to a copy', () => {
  it('makes it an event of its own in one request', async () => {
    await carry();
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const writes = invokeMock.mock.calls
      .map((call) => call[0])
      .filter((command) =>
        /^(detach_occurrence|create_event|add_event_exdate)$/.test(command),
      );
    expect(writes).toEqual(['detach_occurrence']);
    expect(detach()).toMatchObject({ calendar_id: 'private', series: 'ev-b' });
    expect(Date.parse(detach().occurrence)).toBe(Date.parse(OCCURRENCE));
  });

  it.each([
    ['a label', { color_label: 'blue', color_hex: '#0000ff' }],
    ['a colour no label here has', { color_label: null, color_hex: '#123456' }],
  ])("gives the standalone the copy's own colour: %s", async (_, colour) => {
    const stood = { color_label: COPY.color_label, color_hex: COPY.color_hex };
    Object.assign(COPY, colour);
    try {
      await carry();
      await waitFor(() => expect(calls('detach_occurrence')).toHaveLength(1));
      const request = detach().event;
      expect(request).toMatchObject(colour);
    } finally {
      Object.assign(COPY, stood);
    }
  });

  it("gives the standalone the zones of the copy's series (E6, T9)", async () => {
    const stood = { tzid: COPY.tzid, end_tzid: (COPY as { end_tzid?: string | null }).end_tzid };
    Object.assign(COPY, { tzid: 'America/New_York', end_tzid: 'Europe/London' });
    try {
      await carry();
      await waitFor(() => expect(calls('detach_occurrence')).toHaveLength(1));
      const request = detach().event;
      expect(request.recurrence).toBeNull();
      expect(request.tzid).toBe('America/New_York');
      expect(request.end_tzid).toBe('Europe/London');
    } finally {
      Object.assign(COPY, stood);
    }
  });

  it('says a copy "not changed" when its standalone could not be created', async () => {
    createFails.current = BUSY;
    await carry();
    expect(await screen.findByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeTruthy();
  });

  it('says a standalone whose answer was lost as one that may stand, and offers it not again', async () => {
    // Review round 17 of #128: "not changed", and trying again made a second
    // standalone.
    createFails.current = { code: 'network', message: 'connection reset' };
    await carry();
    const mayStand = /In Privat steht der Termin am .* möglicherweise doppelt|In Privat, the appointment may now show twice/;
    await waitFor(() => expect(announced.some((line) => mayStand.test(line))).toBe(true));
    expect(screen.queryByText(/Nicht geändert|Not changed/)).toBeNull();
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
  });

  it("says the copy's kept occurrence where a busy provider did not delete it after its standalone (277)", async () => {
    slotKept.current = 'busy';
    await carry();
    const kept = /Termin der Serie in „Privat“ ließ sich nicht auslassen|series' occurrence in "Privat" could not be left out/;
    await waitFor(() => expect(announced.some((line) => kept.test(line))).toBe(true));
    // Written: its standalone joins the new rows, and nothing offers it again.
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const members = (calls('group_events')[0][1] as { members: { event_id: string }[] }).members;
    expect(members.map((m) => m.event_id)).toEqual(['ev-a-single', 'ev-b-single']);
    expect(screen.getByText(/Eine Kopie aktualisiert|One copy updated/)).toBeTruthy();
    expect(screen.queryByText(/Nicht geändert|Not changed/)).toBeNull();
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
    // Said once, the count and the kept occurrence together.
    const said = announced.filter((line) => kept.test(line));
    expect(said).toHaveLength(1);
    expect(said[0]).toMatch(/Eine Kopie aktualisiert|One copy updated/);
    expect(said[0]).not.toMatch(/nichts geändert|nothing was changed/i);
  });

  it('says the occurrence whose deletion the provider refused as one, never "not changed" (277)', async () => {
    slotKept.current = 'refused';
    await carry();
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    expect(screen.getByText(/Eine Kopie aktualisiert|One copy updated/)).toBeTruthy();
    expect(screen.queryByText(/Nicht geändert|Not changed/)).toBeNull();
    const refused = /Löschen des Termins der Serie in „Privat“ abgelehnt|refused to delete .* "Privat"/;
    const said = announced.find((line) => refused.test(line));
    expect(said).toBeDefined();
    expect(said).not.toMatch(/nichts geändert|nothing was changed/i);
  });

  // 3.9b: each copy gets the change at ITS occurrence that stands for this
  // one (K9 to K11).
  it('writes the occurrence inside its series where the calendar keeps changed ones (K9)', async () => {
    (CALENDARS[1] as { stores_occurrence_exceptions?: boolean }).stores_occurrence_exceptions = true;
    await carry();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const event = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(event.id).toBe(overrideIdFor('ev-b', OCCURRENCE));
    expect(event.recurrence).toBeNull();
    expect(event.send_invitations).toBe(false);
    expect(event.start).toBe(MOVED.start);
    expect(event).toMatchObject({ color_label: 'blue', color_hex: '#0000ff' });
    expect(calls('detach_occurrence')).toHaveLength(0);
    // Its id names its series: it joins no new group. A clean pass closes.
    await waitFor(() => expect(announced.at(-1)).toBe('Eine Kopie aktualisiert.'));
    expect(calls('group_events')).toHaveLength(0);
  });

  it('writes an occurrence the provider keeps changed under its own id', async () => {
    (CALENDARS[1] as { stores_occurrence_exceptions?: boolean }).stores_occurrence_exceptions = true;
    const id = overrideIdFor('ev-b', OCCURRENCE);
    seriesRows.current = [
      { ...COPY, id, recurrence: null, start: OCCURRENCE, end: '2026-08-24T09:00:00.000Z', title: 'Wochenplanung (früher)' },
    ];
    await carry();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const event = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(event.id).toBe(id);
    expect(event.start).toBe(MOVED.start);
    // Only what changed travels: its own title stays.
    expect(event.title).toBe('Wochenplanung (früher)');
  });

  it('joins an occurrence Exchange hands back as a single of its own to the new rows', async () => {
    (CALENDARS[1] as { stores_occurrence_exceptions?: boolean }).stores_occurrence_exceptions = true;
    updatedAs.current = { ...COPY, id: 'ev-b-detached', recurrence: null, start: MOVED.start, end: MOVED.end };
    await carry();
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const members = (calls('group_events')[0][1] as { members: { event_id: string }[] }).members;
    expect(members.map((m) => m.event_id)).toEqual(['ev-a-single', 'ev-b-detached']);
  });

  it("says that the copy's occurrence is still there where Exchange detached it and kept it", async () => {
    (CALENDARS[1] as { stores_occurrence_exceptions?: boolean }).stores_occurrence_exceptions = true;
    updatedAs.current = {
      ...COPY,
      id: 'ev-b-detached',
      recurrence: null,
      start: MOVED.start,
      end: MOVED.end,
      original_left_in: { container: 'private', deletion: 'busy' },
    };
    await carry();
    const kept = /Termin der Serie in „Privat“ ließ sich nicht auslassen|series' occurrence in "Privat" could not be left out/;
    await waitFor(() => expect(announced.filter((line) => kept.test(line))).toHaveLength(1));
    expect(screen.queryByText(/Nicht geändert|Not changed/)).toBeNull();
  });

  it('writes a single copy near the occurrence as that single (K10)', async () => {
    copyRow.current = { ...COPY, recurrence: null, start: OCCURRENCE, end: '2026-08-24T09:00:00.000Z' };
    await carry();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const event = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(event.id).toBe('ev-b');
    expect(event.start).toBe(MOVED.start);
    expect(calls('detach_occurrence')).toHaveLength(0);
    expect(calls('get_series_rows')).toHaveLength(0);
    await waitFor(() => expect(announced.at(-1)).toBe('Eine Kopie aktualisiert.'));
    // A member of this group already: it joins no new one.
    expect(calls('group_events')).toHaveLength(0);
  });

  it('counts a single whose write landed with its answer lost as written on the retry (K10)', async () => {
    // Moved to Tuesday: the single written there stands a day from the
    // slot, and pairs with nothing on the retry.
    const tuesday = { ...STOOD, start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z' };
    copyRow.current = { ...COPY, recurrence: null, start: OCCURRENCE, end: '2026-08-24T09:00:00.000Z' };
    updateLost.current = { code: 'network', message: 'connection reset' };
    await carry({ after: tuesday });
    expect(await screen.findByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /erneut|again/i }));
    await waitFor(() => expect(announced.at(-1)).toBe('Eine Kopie aktualisiert.'));
    expect(calls('update_event')).toHaveLength(1);
    expect(announced.some((line) => /keinen Termin, der diesem entspricht/.test(line))).toBe(false);
  });

  it('names a copy found with none there only on the retry, which nothing wrote to (K11)', async () => {
    // Fortnightly: nothing on the 24th. Its rows cannot be read on the first
    // pass, so nothing goes out; the retry reads them.
    copyRow.current = { ...COPY, recurrence: { rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=5', exceptions: [] } };
    rowsFail.current = { code: 'network', message: 'connection reset' };
    await carry();
    expect(await screen.findByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeTruthy();
    rowsFail.current = null;
    fireEvent.click(screen.getByRole('button', { name: /erneut|again/i }));
    const none = /Die Kopie in Privat hat keinen Termin, der diesem entspricht/;
    await waitFor(() => expect(announced.some((line) => none.test(line))).toBe(true));
    expect(announced.find((line) => none.test(line))).toMatch(/^0 Kopien aktualisiert\./);
    expect(calls('update_event')).toHaveLength(0);
  });

  it('names a series with no occurrence there once, writes nothing and offers nothing again (K11)', async () => {
    // Fortnightly from 17 August: 31 August is next, nothing on the 24th.
    copyRow.current = { ...COPY, recurrence: { rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=5', exceptions: [] } };
    await carry();
    const none = /Die Kopie in Privat hat keinen Termin, der diesem entspricht|The copy in Privat has no occurrence matching this one/;
    await waitFor(() => expect(announced.some((line) => none.test(line))).toBe(true));
    // Not counted as written.
    expect(announced.find((line) => none.test(line))).toMatch(/^0 Kopien aktualisiert\.|^0 copies updated\./);
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('detach_occurrence')).toHaveLength(0);
    expect(screen.queryByText(/Nicht geändert|Not changed/)).toBeNull();
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
  });

  it('names such a copy in the offer, which can only close where it is the only one (K11)', async () => {
    const key = carryTargetKey({ calendar_id: 'private', event_id: 'ev-b' });
    await open({ occurrences: { slotAllDay: false, kinds: { [key]: 'no_occurrence' }, verdicts: {} } });
    expect(await screen.findByText(/Keine Kopie kann die Änderung bekommen|No copy can take the change/)).toBeTruthy();
    expect(
      screen.getByText(/Die Kopie in Privat hat keinen Termin, der diesem entspricht|The copy in Privat has no occurrence matching this one/),
    ).toBeTruthy();
    expect(screen.queryByRole('button', { name: /mitziehen|carry over/i })).toBeNull();
  });

  it("carves out a copy at another hour at ITS occurrence, and skips that one", async () => {
    // The private copy meets at 07:45: its occurrence stands for the 08:00 one.
    const at = '2026-08-24T07:45:00.000Z';
    copyRow.current = { ...COPY, start: '2026-08-17T07:45:00.000Z', end: '2026-08-17T08:45:00.000Z' };
    await carry({ after: { ...STOOD, title: 'Wochenplanung neu' } });
    await waitFor(() => expect(calls('detach_occurrence')).toHaveLength(1));
    const request = detach().event;
    expect(request.start).toBe(at);
    expect(request.title).toBe('Wochenplanung neu');
    expect(Date.parse(detach().occurrence)).toBe(Date.parse(at));
  });

  it("names the day of the copy's own occurrence where its standalone may stand", async () => {
    // Sundays at 20:30: the occurrence eleven and a half hours before the
    // Monday 08:00 one stands for it, on the day before in most zones.
    const own = '2026-08-23T20:30:00.000Z';
    copyRow.current = { ...COPY, start: '2026-08-16T20:30:00.000Z', end: '2026-08-16T21:30:00.000Z' };
    createFails.current = { code: 'network', message: 'connection reset' };
    await carry();
    const mayStand = /In Privat steht der Termin am (.*) möglicherweise doppelt/;
    await waitFor(() => expect(announced.some((line) => mayStand.test(line))).toBe(true));
    const said = announced.find((line) => mayStand.test(line)) ?? '';
    expect(said).toContain(cutoffDay(own, 'de'));
    if (cutoffDay(own, 'de') !== cutoffDay(OCCURRENCE, 'de')) {
      expect(said).not.toContain(cutoffDay(OCCURRENCE, 'de'));
    }
  });

  it('names a copy whose occurrence names no instant like a failure, and writes nothing', async () => {
    await carry({ occurrence: 'nicht-lesbar' });
    expect(await screen.findByText(/Aperio kann ihren Termin an dieser Stelle nicht lesen|Aperio cannot read its occurrence there/)).toBeTruthy();
    // Counted as not changed, and offered again.
    expect(await screen.findByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeTruthy();
    expect(screen.getByRole('button', { name: /erneut|again/i })).toBeTruthy();
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('detach_occurrence')).toHaveLength(0);
  });

  it("writes nothing where its series' rows cannot be read", async () => {
    rowsFail.current = { code: 'network', message: 'connection reset' };
    await carry();
    expect(await screen.findByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeTruthy();
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('detach_occurrence')).toHaveLength(0);
  });
});

describe('EventGroupCarryDialog → the zone of "only this occurrence" (3.9c: K5, E11, K12)', () => {
  // The changed occurrence stood on the device's clock and now stands on
  // London's, both edges.
  const NO_ZONE = { ...STOOD, zone: { tzid: null, end_tzid: null } };
  const LONDON = { tzid: 'Europe/London', end_tzid: 'Europe/London' };
  const keepsOwn = (zone: boolean) => {
    Object.assign(CALENDARS[1], { stores_occurrence_exceptions: true, ...(zone ? { occurrence_zone: true } : {}) });
  };
  const line = (pattern: RegExp) => announced.find((said) => pattern.test(said));

  it("writes the zones onto the copy's occurrence where its calendar keeps an occurrence's own (E11)", async () => {
    keepsOwn(true);
    await carry({ before: NO_ZONE, after: { ...STOOD, zone: LONDON } });
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const event = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(event.id).toBe(overrideIdFor('ev-b', OCCURRENCE));
    expect(event.tzid).toBe('Europe/London');
    expect(event.end_tzid).toBe('Europe/London');
    // Its times stay: only the zones changed.
    expect(event.start).toBe(OCCURRENCE);
    await waitFor(() => expect(announced.at(-1)).toBe('Eine Kopie aktualisiert.'));
  });

  it("writes the other changes without the zones where its calendar keeps it on its series' zone, and says so (E11)", async () => {
    keepsOwn(false);
    await carry({ before: NO_ZONE, after: { ...MOVED, zone: LONDON } });
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const event = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    expect(event.start).toBe(MOVED.start);
    expect(event.tzid).toBeNull();
    const said = /Die Kopie in Privat wurde ohne die Zeitzone geändert: dieser Kalender hält einen Termin einer Serie auf der Zeitzone der Serie\./;
    await waitFor(() => expect(line(said)).toBeDefined());
    expect(line(said)).toMatch(/^Eine Kopie aktualisiert\./);
  });

  it('writes nothing where only the zones changed and its calendar cannot take them: named, never retried', async () => {
    keepsOwn(false);
    await carry({ before: NO_ZONE, after: { ...STOOD, zone: LONDON } });
    const said = /Die Kopie in Privat wurde nicht geändert: dieser Kalender hält einen Termin einer Serie auf der Zeitzone der Serie\./;
    await waitFor(() => expect(line(said)).toBeDefined());
    // Not counted as written, and its occurrence not written as it is.
    expect(line(said)).toMatch(/^0 Kopien aktualisiert\./);
    expect(calls('update_event')).toHaveLength(0);
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
  });

  it("carves an occurrence out on its series' zones, and says it changed without the new ones (K9, E6)", async () => {
    await carry({ before: NO_ZONE, after: { ...MOVED, zone: LONDON } });
    await waitFor(() => expect(calls('detach_occurrence')).toHaveLength(1));
    const request = detach().event;
    expect(request.start).toBe(MOVED.start);
    expect(request.tzid).toBeNull();
    const said = /Die Kopie in Privat wurde ohne die Zeitzone geändert: dieser Kalender löst einen einzeln geänderten Termin als eigenen Termin aus der Serie heraus\./;
    await waitFor(() => expect(line(said)).toBeDefined());
  });

  it('cuts nothing out where only the zones changed and the copy\'s calendar carves occurrences out (K9)', async () => {
    await carry({ before: NO_ZONE, after: { ...STOOD, zone: LONDON } });
    const said = /Die Kopie in Privat wurde nicht geändert: dieser Kalender löst einen einzeln geänderten Termin als eigenen Termin aus der Serie heraus\./;
    await waitFor(() => expect(line(said)).toBeDefined());
    expect(line(said)).toMatch(/^0 Kopien aktualisiert\./);
    expect(calls('detach_occurrence')).toHaveLength(0);
    expect(calls('update_event')).toHaveLength(0);
    expect(screen.queryByRole('button', { name: /erneut|again/i })).toBeNull();
  });

  it('says a carved-out copy without the zones even where its occurrence could not be deleted (277)', async () => {
    slotKept.current = 'refused';
    await carry({ before: NO_ZONE, after: { ...MOVED, zone: LONDON } });
    await waitFor(() => expect(calls('group_events')).toHaveLength(1));
    const said = /Die Kopie in Privat wurde ohne die Zeitzone geändert: dieser Kalender löst einen einzeln geänderten Termin als eigenen Termin aus der Serie heraus\./;
    await waitFor(() => expect(line(said)).toBeDefined());
    expect(line(said)).toMatch(/^Eine Kopie aktualisiert\./);
  });

  it("says a single the offer put on a new event's zone with it, where it stands there when written (K12)", async () => {
    // An earlier pass wrote it there and its answer was lost: asked again,
    // it stands on the zones, and only the offer's verdict knows why.
    const key = carryTargetKey({ calendar_id: 'private', event_id: 'ev-b' });
    copyRow.current = {
      ...COPY,
      recurrence: null,
      start: OCCURRENCE,
      end: '2026-08-24T09:00:00.000Z',
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    };
    await carry({
      before: NO_ZONE,
      after: { ...NO_ZONE, title: 'Wochenplanung neu' },
      occurrences: {
        slotAllDay: false,
        kinds: { [key]: 'single' },
        verdicts: {
          [key]: { outcome: 'onDefault', tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin', reason: 'zone_not_storable' },
        },
      },
    });
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const said = /Ihre Uhrzeiten stehen auf Berlin, wie bei einem neuen Termin dort\./;
    await waitFor(() => expect(line(said)).toBeDefined());
    expect(line(said)).toMatch(/Die Kopie in Privat wurde ohne die Zeitzone geändert: /);
  });

  it('counts an occurrence whose zones landed with the answer lost as written on the retry', async () => {
    keepsOwn(true);
    updateLost.current = { code: 'network', message: 'connection reset' };
    await carry({ before: NO_ZONE, after: { ...STOOD, zone: LONDON } });
    expect(await screen.findByText(/Nicht geändert: Privat|Not changed: Privat/)).toBeTruthy();
    // The write landed: the copy is the series again, its occurrence kept
    // changed on London's clock.
    const written = (calls('update_event')[0][1] as { event: Record<string, unknown> }).event;
    copyRow.current = null;
    seriesRows.current = [written];
    fireEvent.click(screen.getByRole('button', { name: /erneut|again/i }));
    await waitFor(() => expect(announced.at(-1)).toBe('Eine Kopie aktualisiert.'));
    expect(calls('update_event')).toHaveLength(1);
  });

  it('names the zones in the question by their city', async () => {
    const key = carryTargetKey({ calendar_id: 'private', event_id: 'ev-b' });
    await open({
      before: NO_ZONE,
      after: { ...STOOD, zone: LONDON },
      occurrences: {
        slotAllDay: false,
        kinds: { [key]: 'in-place' },
        verdicts: { [key]: { outcome: 'changed', ...LONDON } },
      },
    });
    expect(await screen.findByText(/Zeitzone: London/)).toBeTruthy();
    expect(screen.getByRole('button', { name: /mitziehen|carry over/i })).toBeTruthy();
  });

  it('names a copy that does not get the zones with its reason, and only closes where nothing else changed', async () => {
    const key = carryTargetKey({ calendar_id: 'private', event_id: 'ev-b' });
    await open({
      before: NO_ZONE,
      after: { ...STOOD, zone: LONDON },
      occurrences: {
        slotAllDay: false,
        kinds: { [key]: 'in-place' },
        verdicts: { [key]: { outcome: 'refused', reason: 'occurrence_zone' } },
      },
    });
    expect(
      (await screen.findByText(/Keine Kopie kann die Änderung bekommen/)).textContent,
    ).toBe(
      'Keine Kopie kann die Änderung bekommen. Die Kopie in Privat bekommt die Zeitzone nicht: dieser Kalender hält einen Termin einer Serie auf der Zeitzone der Serie.',
    );
    expect(screen.queryByRole('button', { name: /mitziehen|carry over/i })).toBeNull();
  });
});
