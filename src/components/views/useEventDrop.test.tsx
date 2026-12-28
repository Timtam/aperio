import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import i18n from '../../i18n';
import type { Calendar, CalendarEvent } from '../../api/types';

const h = vi.hoisted(() => ({
  announce: vi.fn(),
  move: vi.fn(),
  dialogs: { invalidateData: () => undefined },
  store: { calendars: [] },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: () => Promise.resolve([]) }));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => h.dialogs }));
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../../state/moveActions', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../state/moveActions')>()),
  moveEventToSlot: h.move,
}));

import { useEventDrop } from './useEventDrop';

const CALENDARS = new Map([
  ['work', { id: 'work' } as Calendar],
  ['feed', { id: 'feed', read_only: true } as Calendar],
]);
const call = {
  id: 'p1',
  calendar_id: 'work',
  title: 'Call',
  start: new Date(2026, 4, 12, 9, 15).toISOString(),
  end: new Date(2026, 4, 12, 10, 0).toISOString(),
  all_day: false,
  recurrence: null,
} as unknown as CalendarEvent;

let drop: ReturnType<typeof useEventDrop>['dropEvent'];
function View() {
  const { dropEvent, eventDropDialogs } = useEventDrop(CALENDARS);
  drop = dropEvent;
  return <>{eventDropDialogs}</>;
}

/** What is said once `event` was let go on 14 May. */
async function dropped(event: Partial<CalendarEvent>, minute: number | null) {
  h.move.mockResolvedValue(true);
  render(<View />);
  await act(async () => drop({ ...call, ...event }, '2026-05-14', minute));
  return h.announce.mock.calls.at(-1)?.[0] as string | undefined;
}

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('an event dropped in the planners', () => {
  it('names the time of the grid it was dropped at', async () => {
    const said = await dropped({}, 10 * 60 + 30);
    expect(said).toContain('14. Mai 2026');
    expect(said).toContain('10:30');
    expect(h.move.mock.calls[0].slice(1, 4)).toEqual(['2026-05-14', 630, 'series']);
  });

  it('names no time for an all-day event, which has none', async () => {
    const said = await dropped({ all_day: true }, 10 * 60 + 30);
    expect(said).toContain('14. Mai 2026');
    expect(said).not.toContain('10:30');
  });

  it('asks for a series first, and moves it to where it was dropped', async () => {
    const series = { recurrence: { rrule: 'FREQ=DAILY', exceptions: [] } };
    expect(await dropped(series, 630)).toBeUndefined();
    expect(h.move).not.toHaveBeenCalled();
    const whole = i18n.t('dialogs.moveScope.series');
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: whole }));
    });
    expect(h.move.mock.calls[0].slice(1, 4)).toEqual(['2026-05-14', 630, 'series']);
  });

  it('says that one of a calendar Aperio cannot write to stays', async () => {
    const refused = i18n.t('views.readOnlyCalendar.moveRefused', { title: 'Call' });
    expect(await dropped({ calendar_id: 'feed' }, 630)).toBe(refused);
    expect(h.move).not.toHaveBeenCalled();
  });
});
