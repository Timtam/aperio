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

function inCalendar(time_zones: 'all' | 'none' | string[]) {
  store.calendars = [
    {
      id: 'cal-work',
      name: 'Arbeit',
      read_only: false,
      time_zones,
      end_zone: true,
      occurrence_zone: true,
      clears_zone: true,
    } as unknown as Calendar,
  ];
}

async function quickAdd(): Promise<{ tzid: string | null; end_tzid: string | null }> {
  const { QuickAddDialog } = await import('./QuickAddDialog');
  render(<QuickAddDialog isOpen onClose={() => {}} />);
  fireEvent.change(screen.getByRole('combobox', { name: /titel/i }), {
    target: { value: 'Zahnarzt' },
  });
  fireEvent.click(screen.getByRole('button', { name: /^anlegen$|^create$/i }));
  await waitFor(() =>
    expect(invokeMock.mock.calls.some((c) => c[0] === 'create_event')).toBe(true),
  );
  const create = invokeMock.mock.calls.find((c) => c[0] === 'create_event');
  return (create?.[1] as { request: { tzid: string | null; end_tzid: string | null } }).request;
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  vi.restoreAllMocks();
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

  it('gives none on a device on UTC (26a)', async () => {
    onDevice('UTC');
    inCalendar('all');
    expect(await quickAdd()).toMatchObject({ tzid: null, end_tzid: null });
  });
});
