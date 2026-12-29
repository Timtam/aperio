import { afterEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { anEvent } from '../testing/items';

/** The event editor of an event whose change waits. */

const { invoke } = vi.hoisted(() => ({
  invoke: vi.fn(async (command: string) =>
    command === 'calendar_current_user_email' || command === 'get_user_pref' ? null : [],
  ),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const STORE = {
  calendars: [
    { id: 'cal-1', name: 'Privat', read_only: false, account_id: 'google' },
  ] as unknown as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-1']),
};
const DIALOG_STATE = {};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => () => {},
}));
vi.mock('../state/useTitleSuggestions', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../state/useTitleSuggestions')>()),
  useTitleSuggestions: () => [],
}));

afterEach(() => {
  document.body.innerHTML = '';
});

async function open(event: CalendarEvent) {
  const onClose = vi.fn();
  const { EventDialog } = await import('./EventDialog');
  render(<EventDialog isOpen onClose={onClose} event={event} />);
  await screen.findByRole('combobox', { name: /^kalender$/i }, { timeout: 8000 });
  return onClose;
}

describe('an event with a pending change in its editor', () => {
  it('says it in a sentence', async () => {
    await open(anEvent({ pending: 'deleting' }));
    const note = screen.getByLabelText(/^Du hast diesen Termin gelöscht\. .* bleibt er bestehen\.$/);
    expect(note).toHaveAttribute('tabindex', '0');
  });
});
