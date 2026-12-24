import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import { occurrenceOfSeries } from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * "This and all following", edited or deleted in the editor.
 *
 * At a later occurrence the series is cut in two: the head ends just before
 * it, and a new series carries the change from there — with the repeat rule
 * the user set, if they changed it (decision 121), and with its exceptions at
 * a new time of day.
 *
 * Where nothing comes before — the first occurrence — there is no head
 * (decision 118). Cutting anyway wrote a rule that ends before it starts: the
 * views showed nothing, and the reminders fell back to the series start and
 * went on ringing. So an edit rewrites the whole series in place, keeping its
 * id, and a delete deletes it — and the sentence says why.
 */

const { invokeMock, onFile, announced, announce, openEventGroupCarry } = vi.hoisted(() => {
  const announced: string[] = [];
  const announce = (message: string) => {
    announced.push(message);
  };
  const onFile: {
    series: unknown;
    groups: unknown[];
    truncateFails: unknown;
    truncateBack: string[] | null;
    /** Why the last look at the new series brought no answer. */
    lastLook: unknown;
    deleteFails: unknown;
    createFails: unknown;
    settleFails: unknown;
    createGate: Promise<void> | null;
    /** The id an update comes back under, where it is a new one. */
    savedId: string | null;
  } = {
    series: null,
    groups: [],
    truncateFails: null,
    truncateBack: null,
    lastLook: null,
    deleteFails: null,
    createFails: null,
    settleFails: null,
    createGate: null,
    savedId: null,
  };
  const openEventGroupCarry = vi.fn();
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_event') {
      // The truncate of a split: the only update these tests make after a
      // create.
      if (onFile.truncateFails != null) return Promise.reject(onFile.truncateFails);
      const sent = (payload as { event: Record<string, unknown> }).event;
      // A provider that folds a version into the id (Exchange's ChangeKey).
      const event = onFile.savedId ? { ...sent, id: onFile.savedId } : sent;
      // Deleted occurrences the cut brought back and could not delete again.
      return Promise.resolve(
        onFile.truncateBack ? { ...event, deletions_not_restored: onFile.truncateBack } : event,
      );
    }
    if (command === 'create_event') {
      const request = (payload as { request: Record<string, unknown> }).request;
      if (onFile.createFails != null) return Promise.reject(onFile.createFails);
      const missed = onFile.lastLook ? { last_look_error: onFile.lastLook } : {};
      const created = { ...request, id: 'tail-1', ...missed };
      if (onFile.createGate) return onFile.createGate.then(() => created);
      return Promise.resolve(created);
    }
    if (command === 'get_event_by_id') {
      return Promise.resolve(onFile.series);
    }
    if (command === 'settle_event' && onFile.settleFails != null) {
      return Promise.reject(onFile.settleFails);
    }
    if (command === 'delete_event') {
      return onFile.deleteFails != null ? Promise.reject(onFile.deleteFails) : Promise.resolve(null);
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    if (command === 'event_groups_for_events') {
      return Promise.resolve(onFile.groups);
    }
    if (command === 'calendar_current_user_email' || command === 'get_user_pref') {
      return Promise.resolve(null);
    }
    return Promise.resolve([]);
  });
  return { invokeMock, onFile, announced, announce, openEventGroupCarry };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS: Calendar[] = [
  { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'acc-icloud' } as unknown as Calendar,
  // A calendar whose server tells the attendees of every change.
  {
    id: 'cal-meet',
    name: 'Besprechungen',
    read_only: false,
    account_id: 'acc-exchange',
    supports_scheduling: true,
    always_notifies_attendees: true,
  } as unknown as Calendar,
  // A calendar whose provider can keep quiet, and offers the file's way.
  {
    id: 'cal-ex',
    name: 'Exchange',
    read_only: false,
    account_id: 'acc-ews',
    supports_scheduling: true,
    always_notifies_attendees: false,
    invites_by_file: true,
  } as unknown as Calendar,
];

/** A weekly Monday 09:00 series in Berlin summer time; one July Monday excluded. */
const SERIES: CalendarEvent = {
  id: 'ev-series',
  calendar_id: 'cal-work',
  title: 'Teamrunde',
  description: null,
  location: null,
  start: '2026-06-15T07:00:00.000Z',
  end: '2026-06-15T08:00:00.000Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=WEEKLY;BYDAY=MO',
    exceptions: ['2026-07-13T07:00:00.000Z'],
  },
  tzid: 'Europe/Berlin',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

/** An occurrence of SERIES, as the views expand it. */
const occurrenceAt = (iso: string, end: string) =>
  ({
    ...SERIES,
    id: `ev-series@${iso}`,
    series_id: 'ev-series',
    occurrence_start: iso,
    start: iso,
    end,
  }) as unknown as CalendarEvent;
const FIRST = occurrenceAt(SERIES.start, SERIES.end);
const JULY = occurrenceAt('2026-07-06T07:00:00.000Z', '2026-07-06T08:00:00.000Z');

const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [] as object[],
  selectedCalendarIds: new Set(['cal-work']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry };
const REMINDERS = { getDefaultsFor: () => [] };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});
// The rule picker, reduced to the rule it shows and three buttons: a plain
// weekly rule, a fortnightly one that ends after ten times, and none.
vi.mock('./RecurrenceSelector', () => ({
  RecurrenceSelector: ({
    value,
    onChange,
  }: {
    value: string | null;
    onChange: (rrule: string | null) => void;
  }) => (
    <>
      <output aria-label="rule shown">{value ?? ''}</output>
      <button type="button" onClick={() => onChange('FREQ=WEEKLY')}>
        weekly
      </button>
      <button type="button" onClick={() => onChange('FREQ=WEEKLY;INTERVAL=2;COUNT=10')}>
        fortnightly ten
      </button>
      <button type="button" onClick={() => onChange(null)}>
        never
      </button>
    </>
  ),
}));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  onFile.series = null;
  onFile.groups = [];
  onFile.truncateFails = null;
  onFile.truncateBack = null;
  onFile.lastLook = null;
  onFile.deleteFails = null;
  onFile.createFails = null;
  onFile.settleFails = null;
  onFile.createGate = null;
  onFile.savedId = null;
  STORE.colorLabels = [];
  delete (CALENDARS[0] as { recurrence_capabilities?: unknown }).recurrence_capabilities;
  delete (CALENDARS[0] as { time_zones?: unknown }).time_zones;
  openEventGroupCarry.mockClear();
  announced.length = 0;
  vi.restoreAllMocks();
});

/** Pretend the device is in Berlin, whatever zone the test machine is in. */
function deviceInBerlin() {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: 'Europe/Berlin',
  });
}

const calls = (command: string) => invokeMock.mock.calls.filter((call) => call[0] === command);

async function open(event: CalendarEvent, onClose: () => void = () => {}) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={onClose} event={event} initialScope="this_and_future" />
    </StrictMode>,
  );
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
  // The series it loads settles first: an untouched form takes its edges
  // (E9, K8), and a field typed in the same commit would be reset with it.
  await act(async () => {});
}

/** The notice of a new series the last look at was missed. */
const LOOK_MISSED = /nicht noch einmal ansehen|look at the series once more/;

const setStartTime = (value: string) =>
  fireEvent.change(screen.getByLabelText(/startzeit|start time/i), { target: { value } });

const save = () => fireEvent.click(screen.getByRole('button', { name: /speichern|save/i }));

/** The day the form shows for an instant, `days` on: "this and all following"
 *  stands on the series' clock (21a), Berlin here, whatever clock this
 *  machine runs on. */
const dayOn = (iso: string, days = 0) =>
  new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Europe/Berlin',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(new Date(Date.parse(iso) + days * 86_400_000));

const WHOLE = /Davor war kein Termin mehr übrig|No earlier occurrence was left/;

describe('EventDialog → "this and all following" at the first occurrence', () => {
  it('rewrites the whole series in place, keeping its id', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(FIRST);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Teamrunde neu' },
    });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));

    expect(calls('create_event')).toHaveLength(0);
    const sent = (calls('update_event')[0][1] as {
      event: CalendarEvent & { truncate_tail_overrides?: boolean };
    }).event;
    expect(sent.id).toBe('ev-series');
    expect(sent.title).toBe('Teamrunde neu');
    expect(sent.start).toBe(SERIES.start);
    expect(sent.recurrence).toEqual(SERIES.recurrence);
    expect(sent.tzid ?? null).toBe(SERIES.tzid ?? null);
    expect(sent.truncate_tail_overrides).toBeUndefined();
    await waitFor(() => expect(announced.some((m) => WHOLE.test(m))).toBe(true));
  });

  it.each([
    { part: 'the series', occurrence: FIRST, command: 'update_event', sent: 'event' },
    { part: 'its new part', occurrence: JULY, command: 'create_event', sent: 'request' },
  ])('keeps a colour no label here has, for $part', async ({ occurrence, command, sent }) => {
    const colour = { color_label: null, color_hex: '#123456' };
    onFile.series = { ...SERIES, ...colour } as CalendarEvent;
    await open({ ...occurrence, ...colour } as CalendarEvent);
    save();
    await waitFor(() => expect(calls(command)).toHaveLength(1));
    expect(calls(command)[0][1]).toMatchObject({ [sent]: colour });
  });

  // The host keeps a colour that comes without a label, so both have to go.
  it.each([
    { part: 'the series', occurrence: FIRST, command: 'update_event', sent: 'event' },
    { part: 'its new part', occurrence: JULY, command: 'create_event', sent: 'request' },
  ])('takes a colour away once "none" is chosen, for $part', async ({ occurrence, command, sent }) => {
    STORE.colorLabels = [{ id: 'blue', name: 'Blau', hex: '#0000ff' }];
    const colour = { color_label: 'blue', color_hex: '#0000ff' };
    onFile.series = { ...SERIES, ...colour } as CalendarEvent;
    await open({ ...occurrence, ...colour } as CalendarEvent);
    fireEvent.change(screen.getByLabelText(/^(farbe|farb-label|colou?r)/i, { selector: 'select' }), {
      target: { value: '' },
    });
    save();
    await waitFor(() => expect(calls(command)).toHaveLength(1));
    expect(calls(command)[0][1]).toMatchObject({ [sent]: { color_label: null, color_hex: null } });
  });

  it('moves the rule of a series rewritten whole to the start it writes (189)', async () => {
    // Monday 15 June to Tuesday 16 June: the whole series from there repeats on
    // Tuesdays, its deleted 13 July is the deleted 14 July.
    deviceInBerlin();
    onFile.series = SERIES;
    await open(FIRST);
    fireEvent.change(screen.getByLabelText(/^beginnt am$|^start date$|^startdatum$/i), {
      target: { value: dayOn(FIRST.start, 1) },
    });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = (calls('update_event')[0][1] as { event: CalendarEvent }).event;
    expect(sent.start).toBe('2026-06-16T07:00:00.000Z');
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(sent.recurrence?.exceptions).toEqual(['2026-07-14T07:00:00.000Z']);
  });

  it('takes a new time for the whole series, and its exceptions along', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(FIRST);
    setStartTime('10:30');
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));

    // The time field is read on the series' clock (21a): its first day at
    // 10:30 in Berlin, whatever clock this machine runs on, and the excluded
    // Monday moved by as much.
    const sent = (calls('update_event')[0][1] as { event: CalendarEvent }).event;
    expect(sent.start).toBe('2026-06-15T08:30:00.000Z');
    const moved = Date.parse(sent.start) - Date.parse(SERIES.start);
    expect(sent.recurrence?.exceptions).toEqual([
      new Date(Date.parse('2026-07-13T07:00:00.000Z') + moved).toISOString(),
    ]);
  });

  it('tells the host what the form showed where somebody changed the series since', async () => {
    deviceInBerlin();
    onFile.series = { ...SERIES, title: 'Sync', location: 'Raum 5', etag: '2' };
    await open({ ...FIRST, etag: '1' });
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Retro' },
    });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));

    // Both changed the title, so the provider turns the older version away, and the
    // host sees which title the form showed. The place is theirs alone.
    expect(calls('update_event')[0][1]).toMatchObject({
      event: { id: 'ev-series', title: 'Retro', location: 'Raum 5', etag: '1' },
      before: { id: 'ev-series', title: 'Teamrunde', location: 'Raum 5', etag: '1' },
    });
  });

  it('is made from the series as it was when the form opened', async () => {
    deviceInBerlin();
    onFile.series = { ...SERIES, etag: '1' };
    await open({ ...FIRST, etag: '1' });
    // Somebody moves the series while the form is open, and a refresh brings it.
    onFile.series = {
      ...SERIES,
      start: '2026-06-15T11:00:00.000Z',
      end: '2026-06-15T12:00:00.000Z',
      etag: '2',
    };
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Retro' },
    });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));

    // The host sees that only the title was changed here.
    const stood = { id: 'ev-series', start: SERIES.start, end: SERIES.end, etag: '1' };
    expect(calls('update_event')[0][1]).toMatchObject({
      event: { ...stood, title: 'Retro' },
      before: { ...stood, title: 'Teamrunde' },
    });
  });

  it('offers the copies the change from the cut, not a move nobody made', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.groups = [
      {
        id: 'g1',
        created_at: '2026-06-01T00:00:00Z',
        updated_at: '2026-06-01T00:00:00Z',
        members: [
          { calendar_id: 'cal-work', event_id: 'ev-series', title: 'Teamrunde', starts_at: SERIES.start, added_at: '2026-06-01T00:00:00Z' },
          { calendar_id: 'cal-work', event_id: 'ev-copy', title: 'Teamrunde', starts_at: SERIES.start, added_at: '2026-06-01T00:00:01Z' },
        ],
      },
    ];
    await open(FIRST);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Teamrunde neu' },
    });
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));

    const offer = openEventGroupCarry.mock.calls[0][0] as {
      scope: string;
      occurrence: string;
      before: { start: string; title: string };
      after: { start: string; title: string };
      successor: { event_id: string } | null;
    };
    expect(offer.scope).toBe('future');
    expect(offer.occurrence).toBe(SERIES.start);
    expect(offer.before.start).toBe(SERIES.start);
    expect(offer.after.start).toBe(SERIES.start);
    expect(offer.after.title).toBe('Teamrunde neu');
    expect(offer.successor?.event_id).toBe('ev-series');
  });

  it('names the series by the id its save came back with, as anchor and successor', async () => {
    // Exchange folds its ChangeKey into the id, and the host moves the
    // membership onto the new one. Named by the old id, the successor was
    // not found in the heads' group, and the new group got an id that no
    // longer exists (review of the group fix, 2026-11-28).
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.groups = [
      {
        id: 'g1',
        created_at: '2026-06-01T00:00:00Z',
        updated_at: '2026-06-01T00:00:00Z',
        members: [
          { calendar_id: 'cal-work', event_id: 'ev-series|ck2', title: 'Teamrunde', starts_at: SERIES.start, added_at: '2026-06-01T00:00:00Z' },
          { calendar_id: 'cal-work', event_id: 'ev-copy', title: 'Teamrunde', starts_at: SERIES.start, added_at: '2026-06-01T00:00:01Z' },
        ],
      },
    ];
    onFile.savedId = 'ev-series|ck2';
    try {
      await open(FIRST);
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
        target: { value: 'Teamrunde neu' },
      });
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const offer = openEventGroupCarry.mock.calls[0][0] as {
        anchor: { event_id: string };
        successor: { event_id: string } | null;
        after: { title: string };
      };
      expect(offer.anchor.event_id).toBe('ev-series|ck2');
      expect(offer.successor?.event_id).toBe('ev-series|ck2');
      expect(offer.after.title).toBe('Teamrunde neu');
    } finally {
      onFile.savedId = null;
    }
  });

  it('deletes the whole series, and says why', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(FIRST);
    fireEvent.click(screen.getByRole('button', { name: /^(löschen|delete)$/i }));
    await waitFor(() => expect(calls('delete_event')).toHaveLength(1));

    expect(calls('update_event')).toHaveLength(0);
    expect((calls('delete_event')[0][1] as { id: string }).id).toBe('ev-series');
    await waitFor(() => expect(announced.some((m) => WHOLE.test(m))).toBe(true));
  });
});

describe('EventDialog → "this and all following" at a later occurrence', () => {
  it('gives the new series the rule the user set (121)', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    fireEvent.click(screen.getByRole('button', { name: 'weekly' }));
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));

    const truncated = (calls('update_event')[0][1] as { event: CalendarEvent }).event;
    expect(truncated.recurrence?.rrule).toContain('UNTIL=');
    const tail = (calls('create_event')[0][1] as { request: CalendarEvent }).request;
    expect(tail.recurrence?.rrule).toBe('FREQ=WEEKLY');
    expect(tail.recurrence?.exceptions).toEqual(['2026-07-13T07:00:00.000Z']);
  });

  it('keeps the series pattern when the rule is untouched', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));

    const tail = (calls('create_event')[0][1] as { request: CalendarEvent }).request;
    expect(tail.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
  });

  /** SERIES, ending after ten times; its July occurrence is the fourth. */
  const COUNTED = {
    ...SERIES,
    recurrence: { ...SERIES.recurrence!, rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=10' },
  } as CalendarEvent;
  const COUNTED_JULY = { ...JULY, recurrence: COUNTED.recurrence } as CalendarEvent;

  it('continues with what is left of a COUNT when the rule is untouched', async () => {
    deviceInBerlin();
    onFile.series = COUNTED;
    await open(COUNTED_JULY);
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));

    const tail = (calls('create_event')[0][1] as { request: CalendarEvent }).request;
    expect(tail.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO;COUNT=7');
  });

  it('reads a COUNT the user set as the series total, as the field showed it', async () => {
    // "Ends after 10 times" on the fourth occurrence: seven from here, not ten
    // more.
    deviceInBerlin();
    onFile.series = COUNTED;
    await open(COUNTED_JULY);
    fireEvent.click(screen.getByRole('button', { name: 'fortnightly ten' }));
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));

    const tail = (calls('create_event')[0][1] as { request: CalendarEvent }).request;
    expect(tail.recurrence?.rrule).toBe('FREQ=WEEKLY;INTERVAL=2;COUNT=7');
  });

  it('says a series that no longer repeats cannot be split, and writes nothing', async () => {
    // Changed on another device since the row was drawn: "could not be loaded"
    // would send the user to retry what a retry cannot fix.
    deviceInBerlin();
    onFile.series = { ...SERIES, recurrence: null };
    await open(JULY);
    save();
    await screen.findByText(/wiederholt sich nicht mehr|no longer repeats/i);

    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
  });

  it('says it too where a changed occurrence opened the series that no longer repeats (H16)', async () => {
    // "Diesen und alle folgenden" on a row the provider keeps for one changed
    // occurrence: the scope prompt loads the series, finds no rule, and opens
    // it at the slot all the same (DialogState), as the phone does (H15).
    deviceInBerlin();
    const gone = { ...SERIES, recurrence: null } as unknown as CalendarEvent;
    onFile.series = gone;
    await open(occurrenceOfSeries(gone, JULY.start) as unknown as CalendarEvent);
    save();
    await screen.findByText(/wiederholt sich nicht mehr|no longer repeats/i);

    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
  });

  it('creates the new series before it cuts the old one short (136)', async () => {
    // The other order lost data when the create failed: the head went back
    // with its rule, but not with the occurrences the cut had dropped.
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));

    const order = invokeMock.mock.calls
      .map((call) => call[0])
      .filter((command) => /^(settle|create|update)_event$/.test(command));
    // What waits of the series arrives before either of them.
    expect(order).toEqual(['settle_event', 'create_event', 'update_event']);
    expect(calls('settle_event')[0][1]).toEqual({
      id: 'ev-series',
      calendarId: 'cal-work',
      // Its new part is made from this copy: somebody may have changed it since.
      opened: SERIES,
    });
    // Settled, it has another version: the cut says from which copy it was made.
    expect(calls('update_event')[0][1]).toMatchObject({ before: SERIES });
    expect(calls('delete_event')).toHaveLength(0);
  });

  it('writes neither where something still waits of the series', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.settleFails = coreError(Facts.refused('earlier-change-waits', 'question', 'conflict'));
    await open(JULY);
    save();
    await screen.findByText(/frühere Änderung|earlier change/i);
    expect(calls('create_event')).toHaveLength(0);
    expect(calls('update_event')).toHaveLength(0);
  });

  it('deletes the new series again when cutting the old one was refused', async () => {
    // A conflict: nothing reached the provider, so the undo is exact.
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.truncateFails = { code: 'conflict', message: 'etag mismatch' };
    await open(JULY);
    save();
    await screen.findByText(
      /anderswo geändert, seit du ihn geöffnet hast|changed elsewhere since you opened it/,
    );

    expect(calls('delete_event')).toHaveLength(1);
    expect(calls('delete_event')[0][1]).toEqual({
      id: 'tail-1',
      calendarId: 'cal-work',
      // Told as the create was: nobody was invited, so nobody hears of it.
      sendCancellations: false,
    });
  });

  it('says, not asks, when cutting the old one would drop its occurrences (246, 247)', async () => {
    // Saying yes would create the new series a second time: the cut's
    // refusal is the sentence, and the new series is taken back as for any
    // refusal.
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.truncateFails = coreError(
      Facts.exceptionsWouldBeLost({ rewrite: 'zone', changed: 1, deleted: 0 }),
    );
    await open(JULY);
    save();
    await screen.findByText(/andere Zeitzone .* Es wurde nichts geändert/);
    expect(screen.queryByRole('dialog', { name: /vorkommen gehen verloren/i })).toBeNull();
    expect(calls('delete_event')).toHaveLength(1);
    expect(calls('create_event')).toHaveLength(1);
  });

  it('keeps both, counts the change written and says so on screen when the cut may have landed (144-146)', async () => {
    // The answer was lost: the old series may already end at the cutoff, and
    // deleting the new one would lose everything from there. The new series
    // stands, so the save is done — and the editor stays with the doubt,
    // focused and on screen, not as a failure a second save would repeat.
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.truncateFails = { code: 'network', message: 'connection reset' };
    const onClose = vi.fn();
    await open(JULY, onClose);
    save();
    const said = await screen.findByText(/möglicherweise doppelt|may show twice/);

    expect(said.textContent).toMatch(/Teamrunde/);
    // The cut's day as the views show it, on this machine's clock: 5 July
    // west of UTC-7.
    const cutDay = new Date(JULY.start).getDate();
    expect(said.textContent).toMatch(new RegExp(`(^| )${cutDay}[.] Juli 2026|July ${cutDay}, 2026`));
    // The reason in words, with the provider's text (Toni, 2026-12-16).
    expect(said.textContent).toMatch(/die Verbindung zum Anbieter ist gescheitert \(connection reset\)/);
    await waitFor(() => expect(document.activeElement).toBe(said));
    expect(calls('delete_event')).toHaveLength(0);
    // Written like any new series: its colour follows it (the private list,
    // empty here, would too).
    expect(calls('set_event_color').map((call) => (call[1] as { eventId: string }).eventId)).toContain(
      'tail-1',
    );
    // Nothing to save again, nor the plain "changed", nor an error.
    expect(screen.queryByRole('button', { name: /speichern|save/i })).toBeNull();
    expect(announced.some((line) => /bleiben unverändert|stay unchanged/.test(line))).toBe(false);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(onClose).not.toHaveBeenCalled();

    // Closing it goes on as a save would: no copies to carry, so away.
    fireEvent.click(screen.getByText(/^(Schließen|Close)$/, { selector: 'button.form__action' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('names the deleted occurrences the cut brought back and could not delete again (253)', async () => {
    // Cutting the old series can make Exchange bring deleted occurrences back
    // (a zone it writes again); the ones Aperio could not delete again are
    // said on screen, focused, and the editor goes on once it is closed.
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.truncateBack = ['2026-06-22T07:00:00Z'];
    const onClose = vi.fn();
    await open(JULY, onClose);
    save();
    const said = await screen.findByText(/zurückgebracht|brought back/);
    expect(said.textContent).toMatch(/Teamrunde/);
    // The day as the views show it, on this machine's clock: 21 June west of
    // UTC-7.
    const backDay = new Date('2026-06-22T07:00:00Z').getDate();
    expect(said.textContent).toMatch(new RegExp(`(^| )${backDay}[.] Juni 2026|June ${backDay}, 2026`));
    await waitFor(() => expect(document.activeElement).toBe(said));
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByText(/^(Schließen|Close)$/, { selector: 'button.form__action' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('cuts the old series and says so where the last look at the new one was missed', async () => {
    // The new series stands and its guests are invited: the split goes on, and
    // the user is told to check it (Toni, 2026-12-22).
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.lastLook = coreError(Facts.busy());
    const onClose = vi.fn();
    await open(JULY, onClose);
    save();
    const said = await screen.findByText(LOOK_MISSED);
    expect(said.textContent).toMatch(/Teamrunde/);
    await waitFor(() => expect(document.activeElement).toBe(said));
    expect(calls('update_event')).toHaveLength(1);
    expect(calls('delete_event')).toHaveLength(0);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText(/^(Schließen|Close)$/, { selector: 'button.form__action' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('says a missed last look and an unsure cut in one notice', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.lastLook = coreError(Facts.busy());
    onFile.truncateFails = { code: 'network', message: 'connection reset' };
    await open(JULY);
    save();
    const said = await screen.findByText(LOOK_MISSED);
    expect(said.textContent).toMatch(/möglicherweise doppelt|may show twice/);
  });

  it('says so in place of "created" for a new appointment too', async () => {
    onFile.lastLook = coreError(Facts.busy());
    const onClose = vi.fn();
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={onClose} event={null} defaultCalendarId="cal-work" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i });
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Planung' },
    });
    fireEvent.click(screen.getByRole('button', { name: /^(anlegen|create)$/i }));
    const said = await screen.findByText(LOOK_MISSED);
    expect(said.textContent).toMatch(/Planung/);
    await waitFor(() => expect(document.activeElement).toBe(said));
    expect(announced.some((line) => /angelegt|erstellt|created/.test(line))).toBe(false);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText(/^(Schließen|Close)$/, { selector: 'button.form__action' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('goes on to the other copies once the notice is closed, by Escape too, and once (146)', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.groups = [
      {
        id: 'g1',
        created_at: '2026-06-01T00:00:00Z',
        updated_at: '2026-06-01T00:00:00Z',
        members: [
          { calendar_id: 'cal-work', event_id: 'ev-series', title: 'Teamrunde', starts_at: SERIES.start, added_at: '2026-06-01T00:00:00Z' },
          { calendar_id: 'cal-work', event_id: 'ev-copy', title: 'Teamrunde', starts_at: SERIES.start, added_at: '2026-06-01T00:00:01Z' },
        ],
      },
    ];
    onFile.truncateFails = { code: 'network', message: 'connection reset' };
    const onClose = vi.fn();
    await open(JULY, onClose);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Teamrunde neu' },
    });
    save();
    const said = await screen.findByText(/möglicherweise doppelt|may show twice/);
    // Nothing goes on while the notice is up.
    expect(openEventGroupCarry).not.toHaveBeenCalled();

    fireEvent.keyDown(said, { key: 'Escape' });
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    expect((openEventGroupCarry.mock.calls[0][0] as { scope: string }).scope).toBe('future');
    // The notice stays until the carry replaces it, and goes on no second time.
    fireEvent.keyDown(screen.getByText(/möglicherweise doppelt|may show twice/), { key: 'Escape' });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(openEventGroupCarry).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('button', { name: /speichern|save/i })).toBeNull();
  });

  it('undoes the new series as it was sent, telling the attendees it invited (144)', async () => {
    // Refused on a calendar that informs attendees: the new series' invitation
    // went out, so its deletion has to be told too.
    deviceInBerlin();
    const meeting = { ...SERIES, calendar_id: 'cal-meet', attendees: ['a@example.org'] };
    onFile.series = meeting;
    onFile.truncateFails = { code: 'conflict', message: 'etag mismatch' };
    await open({ ...JULY, calendar_id: 'cal-meet', attendees: ['a@example.org'] } as CalendarEvent);
    save();
    await waitFor(() => expect(calls('delete_event')).toHaveLength(1));

    const created = (calls('create_event')[0][1] as { request: { send_invitations: boolean } })
      .request;
    expect(created.send_invitations).toBe(true);
    expect(calls('delete_event')[0][1]).toEqual({
      id: 'tail-1',
      calendarId: 'cal-meet',
      sendCancellations: true,
    });
  });

  it('tells the old part’s guests it ends early when the new part goes to the file', async () => {
    // Review round 2, finding 12: the head keeps the series' guests and way.
    deviceInBerlin();
    const meeting = { ...SERIES, calendar_id: 'cal-ex', attendees: ['a@example.org'] };
    onFile.series = meeting;
    await open({ ...JULY, calendar_id: 'cal-ex', attendees: ['a@example.org'] } as CalendarEvent);
    fireEvent.click(
      await screen.findByRole('radio', { name: /selbst verschicken|send the invitation myself/i }),
    );
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const head = (
      calls('update_event')[0][1] as {
        event: { send_invitations?: boolean; invites_by_file?: boolean };
      }
    ).event;
    expect(head.send_invitations).toBe(true);
    expect(head.invites_by_file).toBe(false);
    const tail = (
      calls('create_event')[0][1] as {
        request: { send_invitations?: boolean; invites_by_file?: boolean };
      }
    ).request;
    expect(tail.invites_by_file).toBe(true);
    expect(tail.send_invitations).toBe(false);
  });

  it('says the series may show twice when the new one cannot be deleted again', async () => {
    // Refused, so the old series still runs through the cutoff — and the undo
    // failed. A second save would write the new series once more: said.
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.truncateFails = { code: 'conflict', message: 'etag mismatch' };
    onFile.deleteFails = { code: 'network', message: 'connection reset' };
    await open(JULY);
    save();
    const said = await screen.findByText(/möglicherweise doppelt|may now show twice/);

    expect(calls('delete_event')).toHaveLength(1);
    expect(said.textContent).toMatch(/Teamrunde/);
    // The reason, and not the refusal's own "nothing was changed": something
    // was.
    expect(said.textContent).toMatch(/Stand auf dem Server hat sich inzwischen geändert|changed on the server in the meantime/);
    expect(said.textContent).not.toMatch(/nichts geändert|Nothing was changed/);
    // On screen, focused, and only closed: saving again would write the new
    // series once more (210).
    await waitFor(() => expect(document.activeElement).toBe(said));
    expect(screen.queryByRole('button', { name: /^speichern$|^save$/i })).toBeNull();
    // The notice's own Close (the header's × is named in English).
    expect(screen.getByRole('button', { name: /^schließen$/i })).toBeTruthy();
    // Nobody was invited.
    expect(said.textContent).not.toMatch(/Eingeladenen|invitees/);
  });

  it('says that the guests may have an invitation of the new series that stayed', async () => {
    deviceInBerlin();
    onFile.series = { ...SERIES, calendar_id: 'cal-meet', attendees: ['a@example.org'] };
    onFile.truncateFails = { code: 'conflict', message: 'etag mismatch' };
    onFile.deleteFails = { code: 'network', message: 'connection reset' };
    await open({ ...JULY, calendar_id: 'cal-meet', attendees: ['a@example.org'] } as CalendarEvent);
    save();
    const said = await screen.findByText(/möglicherweise doppelt|may now show twice/);
    expect(said.textContent).toMatch(/Eingeladenen eine Einladung|invitees may have received/);
  });

  it('says a new series that may stand beside the old one, on screen and only closed (203, 210)', async () => {
    // Created in steps, its deletions failed, and it could not be deleted
    // again: the old series runs on uncut, nothing here touches either.
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.createFails = coreError(Facts.createdMayStand('no-occurrence', { invited: true }));
    await open(JULY);
    save();
    const said = await screen.findByText(/neue Serie ließ sich weder|new series could neither/);

    expect(said.textContent).toMatch(/Teamrunde/);
    // The invitees may have heard of it (228).
    expect(said.textContent).toMatch(/Eingeladenen eine Einladung|invitees may have received/);
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('delete_event')).toHaveLength(0);
    await waitFor(() => expect(document.activeElement).toBe(said));
    expect(screen.queryByRole('button', { name: /^speichern$|^save$/i })).toBeNull();
  });

  it('says a new series taken back again as nothing changed, with Save live', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.createFails = coreError(Facts.deletionsNotKept('no-occurrence'));
    await open(JULY);
    save();
    await screen.findByText(/gelöschten oder geänderten Termine der neuen Serie nicht übernommen|did not take the new series/);
    expect(calls('update_event')).toHaveLength(0);
    expect(screen.getByRole('button', { name: /^speichern$|^save$/i })).toBeTruthy();
  });

  it('does not close while it saves: Escape waits for the outcome', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    onFile.createGate = new Promise<void>(() => {});
    const onClose = vi.fn();
    await open(JULY, onClose);
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    fireEvent.keyDown(screen.getByRole('combobox', { name: /kalender/i }), { key: 'Escape' });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('waits without a dialog where the calendar takes the deletions with the series (265)', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    let release = () => {};
    onFile.createGate = new Promise<void>((resolve) => {
      release = resolve;
    });
    await open(JULY);
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(screen.queryByRole('dialog', { name: /Vorgang läuft|please wait/i })).toBeNull();
    release();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
  });

  it('waits in a dialog while the new series is created in steps (227, 265)', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    // A calendar that deletes them in steps after creating it (Exchange).
    (CALENDARS[0] as { recurrence_capabilities?: unknown }).recurrence_capabilities = {
      deletions_in_steps: true,
    };
    let release = () => {};
    onFile.createGate = new Promise<void>((resolve) => {
      release = resolve;
    });
    await open(JULY);
    save();
    const waiting = await screen.findByRole('dialog', { name: /Vorgang läuft|please wait/i });
    // Its sentence is its one stop, focused; nothing closes it.
    const note = await screen.findByText(/einzelnen Termine dort nacheinander an|individual occurrences there one by one/);
    await waitFor(() => expect(document.activeElement).toBe(note));
    expect(waiting.querySelectorAll('button')).toHaveLength(0);
    fireEvent.keyDown(note, { key: 'Escape' });
    expect(screen.getByRole('dialog', { name: /Vorgang läuft|please wait/i })).toBeTruthy();
    release();
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: /Vorgang läuft|please wait/i })).toBeNull(),
    );
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
  });

  it("moves the new series' exceptions to its new time", async () => {
    // Left at 09:00, the excluded Monday came back at 10:30.
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    setStartTime('10:30');
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));

    // Read on the series' clock, as the field is (21a): the occurrence's day
    // at 10:30 in Berlin.
    const tail = (calls('create_event')[0][1] as { request: CalendarEvent }).request;
    expect(tail.start).toBe('2026-07-06T08:30:00.000Z');
    const moved = Date.parse(tail.start) - Date.parse(JULY.start);
    expect(moved).not.toBe(0);
    expect(tail.recurrence?.exceptions).toEqual([
      new Date(Date.parse('2026-07-13T07:00:00.000Z') + moved).toISOString(),
    ]);
  });
});

describe('EventDialog → deleted occurrences follow "this and all following" (152, 188)', () => {
  /** Weekly in Berlin with no named weekday, one July Monday deleted. */
  const plainWeekly = (time: { utc: string }) =>
    ({
      ...SERIES,
      start: `2026-06-15T${time.utc}`,
      end: `2026-06-15T${time.utc.replace(/^(\d\d)/, (h) => String(Number(h) + 1).padStart(2, '0'))}`,
      recurrence: {
        rrule: 'FREQ=WEEKLY',
        exceptions: [`2026-07-13T${time.utc}`],
      },
      tzid: 'Europe/Berlin',
    }) as unknown as CalendarEvent;
  const occurrenceOf = (series: CalendarEvent, iso: string) =>
    ({
      ...series,
      id: `ev-series@${iso}`,
      series_id: 'ev-series',
      occurrence_start: iso,
      start: iso,
      end: new Date(Date.parse(iso) + 60 * 60 * 1000).toISOString(),
    }) as unknown as CalendarEvent;
  const tailRequest = () => (calls('create_event')[0][1] as { request: CalendarEvent }).request;

  it('moves a deleted Monday to the Tuesday in its place when the date moves (152)', async () => {
    // Left on its Monday, the exception cancelled nothing: the new series
    // repeats on Tuesdays, and the deleted week came back.
    deviceInBerlin();
    const series = plainWeekly({ utc: '07:00:00.000Z' });
    onFile.series = series;
    await open(occurrenceOf(series, '2026-07-06T07:00:00.000Z'));
    fireEvent.change(screen.getByLabelText(/^beginnt am$|^start date$|^startdatum$/i), {
      target: { value: dayOn('2026-07-06T07:00:00.000Z', 1) },
    });
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tailRequest().recurrence?.exceptions).toEqual(['2026-07-14T07:00:00.000Z']);
  });

  it('keeps an evening deletion on its day when the series becomes all-day', async () => {
    // 19:00 on the device's clock sat closer to the next day's midnight than
    // to its own, so the switch deleted the Tuesday instead of the Monday.
    // Read on this machine's clock, as the field and the expansion are.
    const evening = new Date(2026, 6, 6, 19).toISOString();
    const deleted = new Date(2026, 6, 13, 19).toISOString();
    const series = {
      ...plainWeekly({ utc: '07:00:00.000Z' }),
      start: new Date(2026, 5, 15, 19).toISOString(),
      end: new Date(2026, 5, 15, 20).toISOString(),
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [deleted] },
      tzid: null,
    } as unknown as CalendarEvent;
    onFile.series = series;
    await open(occurrenceOf(series, evening));
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tailRequest().all_day).toBe(true);
    expect(tailRequest().recurrence?.exceptions).toEqual([new Date(2026, 6, 13).toISOString()]);
  });

  it('drops a deletion on a week a fortnightly rule never meets (188)', async () => {
    // Kept, it named no occurrence of the new series; Exchange refuses to
    // delete an occurrence it cannot find, and the whole save failed.
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    fireEvent.click(screen.getByRole('button', { name: 'fortnightly ten' }));
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tailRequest().recurrence?.rrule).toContain('INTERVAL=2');
    expect(tailRequest().recurrence?.exceptions).toEqual([]);
  });
});

describe('EventDialog → the rule moves with "this and all following" (189, 192-197)', () => {
  const tailRequest = () => (calls('create_event')[0][1] as { request: CalendarEvent }).request;
  const ruleShown = () => screen.getByRole('status', { name: 'rule shown' }).textContent;
  const setStartDate = (value: string) =>
    fireEvent.change(screen.getByLabelText(/^beginnt am$|^start date$|^startdatum$/i), {
      target: { value },
    });

  it('shows and writes "every Tuesday" when the date moves to a Tuesday, its deletion in its place', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=MO');
    setStartDate(dayOn(JULY.start, 1));
    // In the field before anything is saved (197).
    expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=TU');
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tailRequest().recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    // The deleted 13 July is the deleted 14 July.
    expect(tailRequest().recurrence?.exceptions).toEqual(['2026-07-14T07:00:00.000Z']);
  });

  it('says a rule that cannot move with the date, and writes nothing (193)', async () => {
    deviceInBerlin();
    // The first Monday of each month; 6 July is one.
    const firstMonday = {
      ...SERIES,
      start: '2026-06-01T07:00:00.000Z',
      end: '2026-06-01T08:00:00.000Z',
      recurrence: { rrule: 'FREQ=MONTHLY;BYDAY=1MO', exceptions: [] },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent;
    onFile.series = firstMonday;
    await open({
      ...firstMonday,
      id: 'ev-series@2026-07-06T07:00:00.000Z',
      series_id: 'ev-series',
      occurrence_start: '2026-07-06T07:00:00.000Z',
      start: '2026-07-06T07:00:00.000Z',
      end: '2026-07-06T08:00:00.000Z',
    } as unknown as CalendarEvent);
    setStartDate(dayOn('2026-07-06T07:00:00.000Z', 1));
    // The field keeps the rule, and says why on the way to it — focusable, so
    // a screen reader in the dialog's application role stops on it.
    expect(ruleShown()).toBe('FREQ=MONTHLY;BYDAY=1MO');
    const hint = screen.getByText(
      /kann nicht mit dem neuen Datum oder der neuen Uhrzeit wandern|cannot move with the new date or time/,
    );
    expect(hint.getAttribute('tabindex')).toBe('0');
    save();
    expect(
      await screen.findByText(
        /lässt sich ab hier nicht auf das neue Datum oder die neue Uhrzeit verschieben|cannot move to the new date or time from here on/,
      ),
    ).toBeTruthy();
    expect(calls('create_event')).toHaveLength(0);
    expect(calls('update_event')).toHaveLength(0);
  });

  it('writes the rule the user set after moving the date as it is', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    setStartDate(dayOn(JULY.start, 1));
    fireEvent.click(screen.getByRole('button', { name: 'weekly' }));
    expect(ruleShown()).toBe('FREQ=WEEKLY');
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tailRequest().recurrence?.rrule).toBe('FREQ=WEEKLY');
    // Weekly from a Tuesday is the moved series, so the same deletion (196).
    expect(tailRequest().recurrence?.exceptions).toEqual(['2026-07-14T07:00:00.000Z']);
  });

  it('keeps the days when only the title changes (192)', async () => {
    deviceInBerlin();
    onFile.series = SERIES;
    await open(JULY);
    fireEvent.change(screen.getByRole('combobox', { name: /titel|title/i }), {
      target: { value: 'Teamrunde neu' },
    });
    expect(ruleShown()).toBe('FREQ=WEEKLY;BYDAY=MO');
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tailRequest().recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
  });
});

describe('EventDialog → the zones "this and all following" writes are the core\'s (2g-2c)', () => {
  /** Mondays all day from 15 June, on the device's days, without a zone. */
  const DAYS = {
    ...SERIES,
    start: new Date(2026, 5, 15).toISOString(),
    end: new Date(2026, 5, 16).toISOString(),
    all_day: true,
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    tzid: null,
    end_tzid: null,
  } as unknown as CalendarEvent;
  /** Mondays at 09:00 in Berlin, ending on New York's clock (E7). */
  const FLIGHT = { ...SERIES, end_tzid: 'America/New_York' } as unknown as CalendarEvent;
  const occurrenceOf = (series: CalendarEvent, iso: string) =>
    ({
      ...series,
      id: `ev-series@${iso}`,
      series_id: 'ev-series',
      occurrence_start: iso,
      start: iso,
      end: new Date(Date.parse(iso) + Date.parse(series.end) - Date.parse(series.start)).toISOString(),
    }) as unknown as CalendarEvent;
  const tail = () =>
    (calls('create_event')[0][1] as { request: CalendarEvent }).request;
  const head = () => (calls('update_event')[0][1] as { event: CalendarEvent }).event;
  /** All-day off, and the start at 09:00 on the fields' clock. */
  const timesAtNine = () => {
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    setStartTime('09:00');
  };
  const retitle = () =>
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Neu' },
    });

  it("gives a tail without repeat that gets times this device's zone (E1)", async () => {
    deviceInBerlin();
    onFile.series = DAYS;
    await open(occurrenceOf(DAYS, new Date(2026, 6, 6).toISOString()));
    fireEvent.click(screen.getByRole('button', { name: 'never' }));
    timesAtNine();
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tail().recurrence ?? null).toBeNull();
    expect(tail().all_day).toBe(false);
    expect(tail().tzid).toBe('Europe/Berlin');
    expect(tail().end_tzid).toBe('Europe/Berlin');
    // The head stays the series it was.
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(head().tzid ?? null).toBeNull();
    expect(head().recurrence?.rrule).toMatch(/UNTIL=/);
  });

  it('gives a tail with its repeat that gets times the same zone', async () => {
    deviceInBerlin();
    onFile.series = DAYS;
    await open(occurrenceOf(DAYS, new Date(2026, 6, 6).toISOString()));
    timesAtNine();
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tail().recurrence?.rrule).toMatch(/^FREQ=WEEKLY/);
    expect(tail().tzid).toBe('Europe/Berlin');
    expect(tail().end_tzid).toBe('Europe/Berlin');
  });

  it("keeps the series' own end zone in the tail and the head (E7)", async () => {
    deviceInBerlin();
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    retitle();
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tail().tzid).toBe('Europe/Berlin');
    expect(tail().end_tzid).toBe('America/New_York');
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(head().tzid).toBe('Europe/Berlin');
    expect(head().end_tzid).toBe('America/New_York');
  });

  it('writes the tail without a zone where its calendar keeps none, as the core says', async () => {
    deviceInBerlin();
    // A plugin's calendar that declares it stores no zones.
    (CALENDARS[0] as { time_zones?: unknown }).time_zones = 'none';
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    retitle();
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tail().tzid ?? null).toBeNull();
    expect(tail().end_tzid ?? null).toBeNull();
  });

  it('writes no zone for a tail made all-day', async () => {
    deviceInBerlin();
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig|all day/i }));
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tail().all_day).toBe(true);
    expect(tail().tzid ?? null).toBeNull();
    expect(tail().end_tzid ?? null).toBeNull();
  });

  it('keeps both zones for a tail whose repeat is cleared while it stays timed (F2)', async () => {
    deviceInBerlin();
    onFile.series = FLIGHT;
    await open(occurrenceOf(FLIGHT, '2026-07-06T07:00:00.000Z'));
    fireEvent.click(screen.getByRole('button', { name: 'never' }));
    save();
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(tail().recurrence ?? null).toBeNull();
    expect(tail().tzid).toBe('Europe/Berlin');
    expect(tail().end_tzid).toBe('America/New_York');
  });

  it("gives the series itself this device's zone at its first occurrence, without repeat and given times (E1)", async () => {
    deviceInBerlin();
    onFile.series = DAYS;
    await open(occurrenceOf(DAYS, DAYS.start));
    fireEvent.click(screen.getByRole('button', { name: 'never' }));
    timesAtNine();
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(calls('create_event')).toHaveLength(0);
    expect(head().id).toBe('ev-series');
    expect(head().recurrence ?? null).toBeNull();
    expect(head().all_day).toBe(false);
    expect(head().tzid).toBe('Europe/Berlin');
    expect(head().end_tzid).toBe('Europe/Berlin');
  });
});
