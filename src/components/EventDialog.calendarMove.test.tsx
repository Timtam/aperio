import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_RECURRENCE_CAPABILITIES } from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';
import { splitAsked, splitDone } from '../testing/seriesSplit';

/**
 * A whole series saved into another calendar is written there as a NEW
 * series (decisions 224, 259): with its real deletions only. An occurrence
 * changed elsewhere — Exchange lists its slot among the exceptions and keeps
 * its row — comes back at its usual time instead of travelling as a deletion,
 * and that is asked before anything is written (Toni, 2026-12-22). The same
 * save in its own calendar leaves the exceptions as they are.
 */

const { invokeMock, rowsFail, asKept, KEPT, rowsOnFile, wholeNow, wholeGate, onUpdate } = vi.hoisted(() => {
  /** What the host brings along with a series that comes as Aperio last read it. */
  const KEPT = { series: { id: 'kept' }, rows: [] };
  const rowsFail = { current: false };
  /** Whether the whole series comes as Aperio last read it. */
  const asKept = { current: false };
  /** How the update answers: held until a gate opens, or refused. */
  const onUpdate: { gate: Promise<void> | null; fails: unknown } = { gate: null, fails: null };
  /** The series' rows besides its master; the changed 16 November unless a test says otherwise. */
  const rowsOnFile: { current: unknown[] | null } = { current: null };
  /** What the series has changed to at its provider since it was opened. */
  const wholeNow: { current: object | null } = { current: null };
  /** Holds the whole read until it opens. */
  const wholeGate: { current: Promise<void> | null } = { current: null };
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_event') {
      const event = (payload as { event: unknown }).event;
      if (onUpdate.fails != null) return Promise.reject(onUpdate.fails);
      if (onUpdate.gate) return onUpdate.gate.then(() => event);
      return Promise.resolve(event);
    }
    if (command === 'get_series_rows') {
      if (rowsFail.current) return Promise.reject({ code: 'network', message: 'offline' });
      return Promise.resolve({ rows: rowsOnFile.current ?? [CHANGED], reach: { kind: 'complete' } });
    }
    if (command === 'get_whole_series') {
      if (rowsFail.current) return Promise.reject({ code: 'network', message: 'offline' });
      const event = (payload as { event: object }).event;
      const whole = {
        series: { ...event, ...wholeNow.current },
        rows: rowsOnFile.current ?? [CHANGED],
        ...(asKept.current ? { kept: KEPT } : {}),
      };
      return (wholeGate.current ?? Promise.resolve()).then(() => whole);
    }
    if (command === 'get_event_by_id') return Promise.resolve(SERIES);
    if (command === 'create_event') {
      return Promise.resolve({ ...(payload as { request: object }).request, id: 'M:new|CK' });
    }
    if (command === 'split_series') {
      return Promise.resolve(splitDone(payload, 'M:new|CK'));
    }
    if (command === 'calendar_current_user_email' || command === 'get_user_pref') {
      return Promise.resolve(null);
    }
    return Promise.resolve([]);
  });
  return { invokeMock, rowsFail, asKept, KEPT, rowsOnFile, wholeNow, wholeGate, onUpdate };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS: Calendar[] = [
  { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'acc-ews' } as unknown as Calendar,
  { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'acc-icloud' } as unknown as Calendar,
];

/** Mondays at 09:00 UTC from 2 November, four times: the 9 November deleted,
 *  the 16 November changed in Outlook. */
const SERIES: CalendarEvent = {
  id: 'M:series|CK',
  calendar_id: 'cal-work',
  title: 'Teamrunde',
  description: null,
  location: null,
  start: '2026-11-02T09:00:00.000Z',
  end: '2026-11-02T10:00:00.000Z',
  all_day: false,
  recurrence: {
    rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=4',
    exceptions: ['2026-11-09T09:00:00.000Z', '2026-11-16T09:00:00.000Z'],
  },
  tzid: 'Europe/Berlin',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
/** The row Exchange keeps for the changed 16 November, moved to 11:00. */
const CHANGED = {
  ...SERIES,
  id: 'M:series|CK::rid::2026-11-16T09:00:00.000Z',
  start: '2026-11-16T11:00:00.000Z',
  end: '2026-11-16T12:00:00.000Z',
  recurrence: null,
} as unknown as CalendarEvent;

const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work', 'cal-home']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {} };
const REMINDERS = { getDefaultsFor: () => [] };
const announce = () => {};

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

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  rowsFail.current = false;
  asKept.current = false;
  rowsOnFile.current = null;
  wholeNow.current = null;
  wholeGate.current = null;
  onUpdate.gate = null;
  onUpdate.fails = null;
  for (const calendar of CALENDARS) {
    delete (calendar as { recurrence_capabilities?: unknown }).recurrence_capabilities;
    delete (calendar as { time_zones?: unknown }).time_zones;
  }
  vi.restoreAllMocks();
});

interface UpdateSent {
  event: CalendarEvent;
  previousCalendarId: string | null;
  changedOccurrences?: CalendarEvent[];
  mayWait?: boolean;
  kept?: unknown;
}
function updatesSent(): UpdateSent[] {
  return invokeMock.mock.calls
    .filter((call) => call[0] === 'update_event')
    .map((call) => call[1] as UpdateSent);
}
/** „Privat“ takes the changed occurrences of a series with it, as iCloud. */
function privateTakesChanged(): void {
  const home = CALENDARS[1] as unknown as Record<string, unknown>;
  home.recurrence_capabilities = {
    ...DEFAULT_RECURRENCE_CAPABILITIES,
    takes_changed_occurrences: true,
  };
}

async function open(event: CalendarEvent = SERIES) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} />
    </StrictMode>,
  );
  return screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
}

const wholeReads = () => invokeMock.mock.calls.filter((call) => call[0] === 'get_whole_series');
const save = () =>
  fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
/** Save, and answer the question about what is lost there with yes. */
async function saveAnyway() {
  save();
  fireEvent.click(await screen.findByRole('button', { name: 'Trotzdem speichern' }));
}

describe('EventDialog → a whole series saved into another calendar (224, 259)', () => {
  it('carries the real deletions only: the changed occurrence comes back', async () => {
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    await saveAnyway();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    const [{ event, previousCalendarId }] = updatesSent();
    expect(event.calendar_id).toBe('cal-home');
    expect(previousCalendarId).toBe('cal-work');
    expect(event.recurrence?.exceptions).toEqual(['2026-11-09T09:00:00.000Z']);
    expect(event.tzid).toBe('Europe/Berlin');
  });

  it('asks first how many changed occurrences come back, and writes nothing on No', async () => {
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    save();
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(question.textContent).toMatch(
      /Ein einzeln geänderter Termin steht in „Privat“ wieder zu seiner üblichen Zeit/,
    );
    expect(updatesSent()).toHaveLength(0);
    // From the provider: the original is deleted after the move.
    expect(wholeReads().map((call) => (call[1] as { live: boolean }).live)).toEqual([true]);
    fireEvent.click(within(question).getByRole('button', { name: /^(nein|abbrechen)$/i }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull(),
    );
    expect(updatesSent()).toHaveLength(0);
    // The form stays, and a second save asks from a fresh read.
    save();
    await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(wholeReads()).toHaveLength(2);
  });

  it('writes on Yes what was asked about, read once', async () => {
    // Deleted elsewhere since the editor opened: it stays deleted.
    wholeNow.current = {
      recurrence: {
        ...SERIES.recurrence,
        exceptions: [...(SERIES.recurrence?.exceptions ?? []), '2026-11-23T09:00:00.000Z'],
      },
    };
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    await saveAnyway();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    expect(updatesSent()[0].event.recurrence?.exceptions).toEqual([
      '2026-11-09T09:00:00.000Z',
      '2026-11-23T09:00:00.000Z',
    ]);
    expect(wholeReads()).toHaveLength(1);
    expect(invokeMock.mock.calls.some((call) => call[0] === 'get_series_rows')).toBe(false);
  });

  it('moves the series as Aperio last read it where its provider cannot be asked', async () => {
    for (const kept of [true, false]) {
      asKept.current = kept;
      const picker = await open();
      fireEvent.change(picker, { target: { value: 'cal-home' } });
      await saveAnyway();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(wholeReads()[0][1]).toMatchObject({ live: true, movesTo: 'cal-home' });
      const [update] = updatesSent();
      expect(update.mayWait).toBe(true);
      expect(update.kept).toEqual(kept ? KEPT : undefined);
      cleanup();
      invokeMock.mockClear();
    }
  });

  it('asks about a series that is cancelled, and nothing where nothing is lost', async () => {
    wholeNow.current = { cancelled: true };
    rowsOnFile.current = [];
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    save();
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(question.textContent).toMatch(/Diese Serie ist abgesagt/);
    fireEvent.click(within(question).getByRole('button', { name: /^(nein|abbrechen)$/i }));
    wholeNow.current = null;
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull(),
    );
    save();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
  });

  it('asks again where the form was changed while the series was read', async () => {
    const third = { ...CALENDARS[1], id: 'cal-club', name: 'Verein' } as Calendar;
    CALENDARS.push(third);
    STORE.selectedCalendarIds.add(third.id);
    let release = () => {};
    wholeGate.current = new Promise<void>((resolve) => (release = resolve));
    try {
      const picker = await open();
      fireEvent.change(picker, { target: { value: 'cal-home' } });
      save();
      await waitFor(() => expect(wholeReads()).toHaveLength(1));
      fireEvent.change(picker, { target: { value: 'cal-club' } });
      release();
      const first = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
      expect(first.textContent).toMatch(/steht in „Privat“ wieder/);
      fireEvent.click(within(first).getByRole('button', { name: 'Trotzdem speichern' }));
      // The yes was for "Privat": the save into "Verein" asks for itself.
      const second = await screen.findByText(/steht in „Verein“ wieder/);
      expect(updatesSent()).toHaveLength(0);
      expect(wholeReads()).toHaveLength(2);
      fireEvent.click(
        within(second.closest('[role="dialog"]') as HTMLElement).getByRole('button', {
          name: 'Trotzdem speichern',
        }),
      );
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].event.calendar_id).toBe('cal-club');
    } finally {
      CALENDARS.splice(CALENDARS.indexOf(third), 1);
      STORE.selectedCalendarIds.delete(third.id);
    }
  });

  it('counts by the repeat as the form has it: switched off, no occurrence is missed', async () => {
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    const repeat = screen.getByRole('combobox', { name: /^wiederholung$/i });
    fireEvent.change(repeat, { target: { value: 'NONE' } });
    save();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull();
    expect(updatesSent()[0].event.recurrence).toBeNull();
  });

  /** One occurrence as the views expand it, opened for it and all after it. */
  async function openTail(slot: string) {
    const picker = await open({
      ...SERIES,
      id: `${SERIES.id}@${slot}`,
      series_id: SERIES.id,
      occurrence_start: slot,
      start: slot,
      end: new Date(Date.parse(slot) + 3_600_000).toISOString(),
    } as unknown as CalendarEvent);
    fireEvent.click(screen.getByRole('radio', { name: /^diesen und alle folgenden$/i }));
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    save();
  }
  const splits = () => invokeMock.mock.calls.filter((call) => call[0] === 'split_series');

  it('asks nothing about "this and all following" from the middle of the series', async () => {
    await openTail('2026-11-23T09:00:00.000Z');
    await waitFor(() => expect(splits()).toHaveLength(1));
    expect(splitAsked(splits()[0][1]).tail.calendar_id).toBe('cal-home');
    expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull();
  });

  it('asks about "this and all following" from the first occurrence, which is the whole series', async () => {
    await openTail('2026-11-02T09:00:00.000Z');
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(question.textContent).toMatch(/Ein einzeln geänderter Termin steht in „Privat“ wieder/);
    expect(splits()).toHaveLength(0);
    expect(updatesSent()).toHaveLength(0);
  });

  it('asks before the calendar cancels a meeting for its guests', async () => {
    const work = CALENDARS[0] as unknown as Record<string, unknown>;
    const before = { ...work };
    Object.assign(work, {
      supports_scheduling: true,
      always_notifies_attendees: true,
      notifier_name: 'iCloud',
    });
    try {
      const meeting = {
        ...SERIES,
        id: 'M:single|CK',
        recurrence: null,
        attendees: ['ana@example.org'],
      } as unknown as CalendarEvent;
      const picker = await open(meeting);
      fireEvent.change(picker, { target: { value: 'cal-home' } });
      save();
      const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
      expect(question.textContent).toMatch(
        /iCloud sagt den Teilnehmern ab, und in „Privat“ wird niemand neu eingeladen/,
      );
      expect(updatesSent()).toHaveLength(0);
    } finally {
      for (const key of Object.keys(work)) delete work[key];
      Object.assign(work, before);
    }
  });

  it('asks nothing where the account moves the series itself', async () => {
    const byFile = {
      ...SERIES,
      attendees: ['ana@example.org'],
      invites_by_file: true,
    } as unknown as CalendarEvent;
    const [work, home] = CALENDARS as unknown as Record<string, unknown>[];
    const before = [{ ...work }, { ...home }];
    Object.assign(work, { moves_events: true, invites_by_file: true });
    Object.assign(home, { account_id: 'acc-ews', invites_by_file: true });
    try {
      const { EventDialog } = await import('./EventDialog');
      render(
        <StrictMode>
          <EventDialog isOpen onClose={() => {}} event={byFile} />
        </StrictMode>,
      );
      const picker = await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
      fireEvent.change(picker, { target: { value: 'cal-home' } });
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull();
      expect(wholeReads()).toHaveLength(0);
    } finally {
      for (const [n, row] of [work, home].entries()) {
        for (const key of Object.keys(row)) delete row[key];
        Object.assign(row, before[n]);
      }
    }
  });

  /** The start time an hour off what the form shows, on this machine's clock,
   *  within the same day: an hour later, or an hour earlier from 23:00 on, so
   *  no zone wraps it past midnight. Answers the move in milliseconds. */
  function anHourOff(): number {
    const input = screen.getByLabelText(/startzeit|start time/i) as HTMLInputElement;
    const [h, m] = input.value.split(':').map(Number);
    const by = h >= 23 ? -1 : 1;
    fireEvent.change(input, {
      target: { value: `${String(h + by).padStart(2, '0')}:${String(m).padStart(2, '0')}` },
    });
    return by * 3_600_000;
  }
  const instants = (xs: readonly string[] | undefined) => (xs ?? []).map((x) => Date.parse(x));

  it('with a new time as well, carries the real deletion along, and not the changed one', async () => {
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    const moved = anHourOff();
    await saveAnyway();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    const [{ event }] = updatesSent();
    expect(event.calendar_id).toBe('cal-home');
    expect(instants(event.recurrence?.exceptions)).toEqual([
      Date.parse('2026-11-09T09:00:00Z') + moved,
    ]);
  });

  it('with a new time and a plan that cannot read the series as a whole, still only the real deletion', async () => {
    // A row of the series before its start (another client moved the start
    // later) makes the plan a cut: the editor falls back to moving the
    // exceptions to the new time — the real deletions only.
    const before = {
      ...CHANGED,
      id: 'M:series|CK::rid::2026-10-26T09:00:00.000Z',
      start: '2026-10-26T09:00:00.000Z',
      end: '2026-10-26T10:00:00.000Z',
    };
    rowsOnFile.current = [CHANGED, before];
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    const moved = anHourOff();
    await saveAnyway();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    const [{ event }] = updatesSent();
    expect(instants(event.recurrence?.exceptions)).toEqual([
      Date.parse('2026-11-09T09:00:00Z') + moved,
    ]);
  });

  it('takes the changed occurrence along where the calendar keeps it, and asks nothing', async () => {
    privateTakesChanged();
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    fireEvent.change(screen.getByRole('combobox', { name: /titel|title/i }), {
      target: { value: 'Teamrunde neu' },
    });
    save();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull();
    const [{ event, changedOccurrences }] = updatesSent();
    // Sent as a changed one, so it is no deletion of the new series.
    expect(event.recurrence?.exceptions).toEqual(['2026-11-09T09:00:00.000Z']);
    expect(changedOccurrences).toHaveLength(1);
    expect(changedOccurrences?.[0]).toMatchObject({
      id: 'M:series|CK::rid::2026-11-16T09:00:00Z',
      title: 'Teamrunde',
      start: CHANGED.start,
      end: CHANGED.end,
      recurrence: null,
    });
  });

  it('asks about a reminder only the changed occurrence it brings would lose', async () => {
    privateTakesChanged();
    const afterStart = [{ kind: { type: 'relative', minutes_before: -10 }, sound: null }];
    rowsOnFile.current = [{ ...CHANGED, reminders: afterStart }];
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    save();
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(question.textContent).toMatch(/Erinnerung/);
    // The form has no row for it: nothing to set to "Nur in Aperio".
    expect(question.textContent).not.toMatch(/Nur in Aperio/);
    expect(updatesSent()).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem speichern' }));
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    expect(updatesSent()[0].changedOccurrences).toHaveLength(1);
  });

  it('asks there too where the save moves the series, and brings none', async () => {
    privateTakesChanged();
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    anHourOff();
    await saveAnyway();
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    expect(updatesSent()[0].changedOccurrences).toBeUndefined();
  });

  it('writes nothing and says so when the series cannot be read whole', async () => {
    rowsFail.current = true;
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    save();
    expect((await screen.findByRole('alert')).textContent).toMatch(
      /Die Serie „Teamrunde" konnte nicht geladen werden; es wurde nichts geändert/,
    );
    expect(updatesSent()).toHaveLength(0);
    expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull();
  });

  it('leaves the exceptions as they are when the series stays in its calendar', async () => {
    await open();
    fireEvent.change(screen.getByRole('combobox', { name: /titel|title/i }), {
      target: { value: 'Teamrunde neu' },
    });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    expect(updatesSent()[0].event.recurrence?.exceptions).toEqual([
      '2026-11-09T09:00:00.000Z',
      '2026-11-16T09:00:00.000Z',
    ]);
  });
});

describe('EventDialog → a whole series into a calendar that creates it in steps (227, 265)', () => {
  const inSteps = (id: string) => {
    (CALENDARS.find((c) => c.id === id) as { recurrence_capabilities?: unknown }).recurrence_capabilities = {
      ...DEFAULT_RECURRENCE_CAPABILITIES,
      deletions_in_steps: true,
    };
  };
  const waiting = () => screen.queryByRole('dialog', { name: /Vorgang läuft|please wait/i });

  it('waits in its dialog while the series is created in the other calendar', async () => {
    inSteps('cal-home');
    let release = () => {};
    onUpdate.gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    await saveAnyway();
    await screen.findByRole('dialog', { name: /Vorgang läuft|please wait/i });
    release();
    await waitFor(() => expect(waiting()).toBeNull());
  });

  // Stored as invited by file, the account moves it, even where the save
  // hands the invitations back to the provider.
  it('does not wait where the account moves the series itself', async () => {
    const [work, home] = CALENDARS as unknown as Record<string, unknown>[];
    const before = [{ ...work }, { ...home }];
    Object.assign(work, { moves_events: true, invites_by_file: true, supports_scheduling: true });
    Object.assign(home, { ...work, id: 'cal-home', name: 'Privat' });
    inSteps('cal-home');
    onUpdate.gate = new Promise<void>(() => {});
    const byFile = { ...SERIES, attendees: ['ana@example.org'], invites_by_file: true };
    try {
      const picker = await open(byFile as unknown as CalendarEvent);
      fireEvent.click(screen.getByRole('radio', { name: /^einladung durch|^invitation by/i }));
      fireEvent.change(picker, { target: { value: 'cal-home' } });
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].event.invites_by_file).toBe(false);
      expect(waiting()).toBeNull();
    } finally {
      for (const [n, row] of [work, home].entries()) {
        for (const key of Object.keys(row)) delete row[key];
        Object.assign(row, before[n]);
      }
    }
  });

  it('does not wait for a save in its own calendar, even one that creates in steps', async () => {
    inSteps('cal-work');
    onUpdate.gate = new Promise<void>(() => {});
    await open();
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$|^title$/i }), {
      target: { value: 'Teamrunde neu' },
    });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    expect(waiting()).toBeNull();
  });

  it('says a series that may stand in the other calendar, focused and only closed (210)', async () => {
    inSteps('cal-home');
    onUpdate.fails = coreError(Facts.createdMayStand('no-occurrence'));
    const picker = await open();
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    await saveAnyway();
    const said = await screen.findByText(/möglicherweise zusätzlich|may now stand there as well/);
    await waitFor(() => expect(document.activeElement).toBe(said));
    expect(screen.queryByRole('button', { name: /^speichern$|^save$/i })).toBeNull();
  });
});

// Stage 12, part 3 (DESIGN-series-time-zone.md, 140a, D1): a legacy end
// `…T235959Z` at New York's blind spot (19:00 in winter) is settled on the
// calendar the series comes FROM before it is written into another one.
describe('EventDialog → a legacy end at the blind spot carried into another calendar (140a)', () => {
  const legacyIn = (calendarId: string) =>
    ({
      ...SERIES,
      id: 'ny-legacy',
      calendar_id: calendarId,
      start: '2026-11-03T00:00:00.000Z',
      end: '2026-11-03T01:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;UNTIL=20261110T235959Z', exceptions: [] },
      tzid: 'America/New_York',
    }) as unknown as CalendarEvent;
  const endsByDate = (id: string) => {
    (CALENDARS.find((c) => c.id === id) as { recurrence_capabilities?: unknown }).recurrence_capabilities = {
      ...DEFAULT_RECURRENCE_CAPABILITIES,
      ends_by_date: true,
    };
  };
  async function moveTo(event: CalendarEvent, target: string) {
    rowsOnFile.current = [];
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={event} />
      </StrictMode>,
    );
    const picker = await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    fireEvent.change(picker, { target: { value: target } });
    fireEvent.click(screen.getByRole('button', { name: /^speichern$|^save$/i }));
    await waitFor(() => expect(updatesSent()).toHaveLength(1));
    return updatesSent()[0].event.recurrence?.rrule;
  }

  it('ends it through its own date when it leaves a calendar that stores the end as a date', async () => {
    endsByDate('cal-work');
    expect(await moveTo(legacyIn('cal-work'), 'cal-home')).toBe('FREQ=DAILY;UNTIL=20261111T045959Z');
  });

  it('keeps the cut 105a reads when it comes from any other calendar', async () => {
    endsByDate('cal-work');
    expect(await moveTo(legacyIn('cal-home'), 'cal-work')).toBe('FREQ=DAILY;UNTIL=20261110T235958Z');
  });
});

describe('EventDialog → a single moved into a calendar that cannot store its zone (E4, 139a)', () => {
  it('says so after the end time and refuses the save, untouched as it is', async () => {
    (CALENDARS[1] as { time_zones?: unknown }).time_zones = ['Europe/Berlin'];
    const single = {
      ...SERIES,
      id: 'ev-ny',
      recurrence: null,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={single} />
      </StrictMode>,
    );
    const picker = await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    fireEvent.change(picker, { target: { value: 'cal-home' } });
    const refusal =
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle eine andere Zeitzone oder einen anderen Kalender.';
    expect(screen.getByDisplayValue(refusal)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /^speichern$/i }));
    expect((await screen.findByRole('alert')).textContent).toBe(refusal);
    expect(updatesSent()).toHaveLength(0);
    // The advice taken: "this calendar" no longer means the one picked now.
    fireEvent.change(picker, { target: { value: 'cal-work' } });
    expect(screen.queryByRole('alert')).toBeNull();
  });
});
