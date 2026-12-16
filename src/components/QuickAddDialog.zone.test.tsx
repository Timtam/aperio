import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar } from '../api/types';

/**
 * A quick-added appointment gets the zone a new event gets in the editor (E1,
 * DESIGN-event-time-zone.md, 3.1): the device's, at both edges, as the core
 * gives it for the chosen calendar, or none where it gives none (T10, 26a),
 * without a question. Until 3.1 it went out without a zone, and every
 * provider showed it in UTC.
 */

const invokeMock = vi.hoisted(() =>
  vi.fn((command: string, payload?: unknown) => {
    void command;
    void payload;
    return Promise.resolve({ id: 'ev-1' });
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const store = vi.hoisted(() => ({
  calendars: [] as Calendar[],
  selectedCalendarIds: new Set(['cal-work']),
}));
const VIEW_STATE = {
  anchor: new Date('2026-06-20T08:00:00'),
  showHiddenCalendarTargets: false,
};

vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => store,
}));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openEventDialog: () => {} }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<
    typeof import('../state/useTitleSuggestions')
  >('../state/useTitleSuggestions');
  return { ...actual, useTitleSuggestions: () => [] };
});

/** The runtime reports `zone` as this device's. */
function onDevice(zone: string) {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: zone,
  });
}

const row = (id: string, name: string, time_zones: 'all' | 'none' | string[]) =>
  ({
    id,
    name,
    read_only: false,
    time_zones,
    end_zone: true,
    occurrence_zone: true,
    clears_zone: true,
  }) as unknown as Calendar;

function inCalendar(time_zones: 'all' | 'none' | string[]) {
  store.calendars = [row('cal-work', 'Arbeit', time_zones)];
}

type Written = { calendar_id: string; tzid: string | null; end_tzid: string | null };

/** Quick-adds "Zahnarzt", in the calendar `pick` names where given (the
 *  first one shown otherwise), and returns what went to the host. */
async function quickAdd(pick?: string): Promise<Written> {
  const { QuickAddDialog } = await import('./QuickAddDialog');
  render(<QuickAddDialog isOpen onClose={() => {}} />);
  fireEvent.change(screen.getByRole('combobox', { name: /titel/i }), {
    target: { value: 'Zahnarzt' },
  });
  if (pick !== undefined) {
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$|^calendar$/i }), {
      target: { value: pick },
    });
  }
  fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
  await waitFor(() =>
    expect(invokeMock.mock.calls.some((c) => c[0] === 'create_event')).toBe(true),
  );
  const create = invokeMock.mock.calls.find((c) => c[0] === 'create_event');
  return (create?.[1] as { request: Written }).request;
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  vi.restoreAllMocks();
  store.selectedCalendarIds = new Set(['cal-work']);
});

describe('QuickAddDialog → the zones of a new appointment (E1)', () => {
  it("gives both edges the device's zone where the calendar stores it", async () => {
    onDevice('Europe/Berlin');
    inCalendar('all');
    expect(await quickAdd()).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it('writes the zone as the core spells it for this device (117a)', async () => {
    onDevice('Asia/Calcutta');
    inCalendar(['Asia/Kolkata']);
    expect(await quickAdd()).toMatchObject({ tzid: 'Asia/Kolkata', end_tzid: 'Asia/Kolkata' });
  });

  it('gives none, without a question, where the calendar cannot store the zone (T10)', async () => {
    onDevice('Europe/Berlin');
    inCalendar(['Asia/Tokyo']);
    expect(await quickAdd()).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('gives none where the calendar stores no zone', async () => {
    onDevice('Europe/Berlin');
    inCalendar('none');
    expect(await quickAdd()).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('takes the zones from the calendar picked, not from the one shown first', async () => {
    onDevice('Europe/Berlin');
    store.selectedCalendarIds = new Set(['cal-work', 'cal-home']);
    // Shown first: a calendar without Berlin; picked: one with every zone.
    store.calendars = [row('cal-work', 'Arbeit', ['Asia/Tokyo']), row('cal-home', 'Privat', 'all')];
    expect(await quickAdd('cal-home')).toMatchObject({
      calendar_id: 'cal-home',
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
  });

  it('gives none where the calendar picked cannot store the zone, though the one shown first can', async () => {
    onDevice('Europe/Berlin');
    store.selectedCalendarIds = new Set(['cal-work', 'cal-home']);
    store.calendars = [row('cal-work', 'Arbeit', 'all'), row('cal-home', 'Privat', ['Asia/Tokyo'])];
    expect(await quickAdd('cal-home')).toMatchObject({
      calendar_id: 'cal-home',
      tzid: null,
      end_tzid: null,
    });
  });

  it('gives none on a device on UTC (26a)', async () => {
    onDevice('UTC');
    inCalendar('all');
    expect(await quickAdd()).toMatchObject({ tzid: null, end_tzid: null });
  });
});

/** Opens quick add with "Zahnarzt" at `date` and `time`, and presses Anlegen. */
async function typeAndCreate(date: string, time: string) {
  const { QuickAddDialog } = await import('./QuickAddDialog');
  render(<QuickAddDialog isOpen onClose={() => {}} />);
  fireEvent.change(screen.getByRole('combobox', { name: /titel/i }), {
    target: { value: 'Zahnarzt' },
  });
  // The dialog renders into the page, beside the test's own container.
  fireEvent.change(document.querySelector('input[type="date"]')!, { target: { value: date } });
  fireEvent.change(document.querySelector('input[type="time"]')!, { target: { value: time } });
  fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
}

describe("QuickAddDialog → the typed time, on the new appointment's clock (H5)", () => {
  it("reads the time on the zone it gives the appointment, as the editor does", async () => {
    onDevice('Europe/Berlin');
    inCalendar('all');
    await typeAndCreate('2026-06-20', '10:00');
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((c) => c[0] === 'create_event')).toBe(true),
    );
    const create = invokeMock.mock.calls.find((c) => c[0] === 'create_event');
    expect((create?.[1] as { request: unknown }).request).toMatchObject({
      start: '2026-06-20T08:00:00.000Z',
      end: '2026-06-20T09:00:00.000Z',
      tzid: 'Europe/Berlin',
    });
  });

  it('refuses a time that zone skips, with the editor\'s words, and writes nothing', async () => {
    onDevice('Europe/Berlin');
    inCalendar('all');
    await typeAndCreate('2026-03-29', '02:30');
    expect((await screen.findByRole('alert')).textContent).toBe(
      '02:30 gibt es am 29. März 2026 in Berlin nicht: Die Uhren werden vorgestellt. Wähle eine andere Uhrzeit.',
    );
    expect(invokeMock.mock.calls.some((c) => c[0] === 'create_event')).toBe(false);
  });

  it("reads it on the device's clock where the calendar stores no zone", async () => {
    onDevice('Europe/Berlin');
    inCalendar('none');
    // Berlin's skipped hour exists on the runner's own clock (UTC, New York,
    // Auckland), the clock a calendar without zones reads on.
    await typeAndCreate('2026-03-29', '02:30');
    await waitFor(() =>
      expect(invokeMock.mock.calls.some((c) => c[0] === 'create_event')).toBe(true),
    );
    const create = invokeMock.mock.calls.find((c) => c[0] === 'create_event');
    expect((create?.[1] as { request: unknown }).request).toMatchObject({
      start: new Date(2026, 2, 29, 2, 30).toISOString(),
      tzid: null,
    });
  });
});
