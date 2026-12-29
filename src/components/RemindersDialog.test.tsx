import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { installHost } from '@aperio/shared';

import { hostThat } from '../testing/host';
import { RemindersDialog } from './RemindersDialog';

/**
 * Enter on a row of the reminders overview (Ctrl+Shift+R) opens what a click
 * on its notification opens (TODO A5), and never the create editor in place of
 * an item that cannot be found.
 */

const TAP = {
  kind: 'event',
  event_id: 'series-1',
  calendar_id: 'dav-cal',
  start: '2026-11-16T09:00:00Z',
};
const ROW = {
  item_id: 'series-1',
  item_kind: 'event',
  title: 'Standup',
  trigger_at: '2026-11-16T08:45:00+00:00',
  tap: TAP,
};
const OPENING = {
  kind: 'event',
  event: { id: 'series-1' },
  occurrence: '2026-11-16T09:00:00Z',
  shown_occurrence: null,
  scope: null,
};

const h = vi.hoisted(() => ({
  opens: vi.fn(),
  more: false,
  dialog: { openTappedEvent: vi.fn(), openTaskDialog: vi.fn(), openEventDialog: vi.fn() },
  announce: vi.fn(),
}));

vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => h.dialog }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));

async function enterOnFirstRow() {
  render(<RemindersDialog isOpen onClose={() => {}} />);
  await settle();
  fireEvent.keyDown(screen.getByRole('listbox'), { key: 'Enter' });
  await settle();
}

// Braces: a function returned from beforeEach runs as its teardown.
beforeEach(() => {
  vi.clearAllMocks();
  h.more = false;
  const overview = () => ({ reminders: [ROW], more: h.more });
  installHost(hostThat({ tap_opens: h.opens, reminder_overview: overview }));
});

describe('the reminders overview counts', () => {
  it.each([
    [false, '1 Erinnerung.'],
    [true, '1 Erinnerungen. Danach folgen weitere.'],
  ])('and says whether more follow: %s', async (more, said) => {
    h.more = more;
    render(<RemindersDialog isOpen onClose={() => {}} />);
    const line = await screen.findByText(said);
    // Whoever sees the list sees that it goes on.
    expect(line.classList.contains('sr-only')).toBe(!more);
  });
});

describe('the reminders overview opens a row', () => {
  it('as the host says, the instants spelled as the calendar spells them', async () => {
    h.opens.mockReturnValue(OPENING);
    await enterOnFirstRow();
    expect(h.opens.mock.calls[0][0]).toMatchObject({ tap: TAP });
    expect(h.dialog.openTappedEvent.mock.calls).toEqual([
      [{ ...OPENING, occurrence: '2026-11-16T09:00:00.000Z' }],
    ]);
  });

  it('and a task in its editor', async () => {
    const task = { id: 't-1' };
    h.opens.mockReturnValue({ kind: 'task', task });
    await enterOnFirstRow();
    expect(h.dialog.openTaskDialog.mock.calls).toEqual([[task]]);
  });

  it('or says it was not found, and opens no create editor', async () => {
    h.opens.mockReturnValue({ kind: 'gone' });
    await enterOnFirstRow();
    expect(h.dialog.openTappedEvent).not.toHaveBeenCalled();
    expect(h.dialog.openEventDialog).not.toHaveBeenCalled();
    expect(h.announce).toHaveBeenCalledTimes(1);
  });
});
