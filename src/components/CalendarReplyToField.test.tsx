import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar } from '../api/types';

/**
 * "Reply to" in a calendar's settings (DESIGN-invitation-file.md, E9): a
 * synced setting, empty for the account's own address, saved when the field
 * is left.
 */

const { invokeMock, prefs } = vi.hoisted(() => {
  const prefs: Record<string, string> = {};
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    // The dialog's calendar is asked, each account's suggestion is what it
    // noted or asked (stage 1b-1b-5a); both are this one address here.
    if (command === 'calendar_current_user_email' || command === 'own_address_suggestion') {
      return Promise.resolve('me@example.com');
    }
    if (command === 'get_user_pref') {
      return Promise.resolve(prefs[(payload as { key: string }).key] ?? null);
    }
    if (command === 'set_user_pref') {
      const { key, value } = payload as { key: string; value: string };
      prefs[key] = value;
      return Promise.resolve();
    }
    if (command === 'delete_user_pref') {
      delete prefs[(payload as { key: string }).key];
      return Promise.resolve();
    }
    return Promise.resolve([]);
  });
  return { invokeMock, prefs };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const STORE = {
  calendars: [{ id: 'cal-1', name: 'Arbeit', account_id: 'acc-1' }] as unknown as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-1']),
};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  for (const key of Object.keys(prefs)) delete prefs[key];
});

async function open() {
  const { CalendarReplyToField } = await import('./CalendarReplyToField');
  render(<CalendarReplyToField calendarId="cal-1" />);
  await screen.findByText(/an me@example\.com|to me@example\.com/i);
  return screen.getByRole('combobox', { name: /antworten an|reply to/i }) as HTMLInputElement;
}

describe('CalendarReplyToField', () => {
  it('stores an address when the field is left, and forgets an emptied one', async () => {
    const field = await open();
    expect(field.value).toBe('');
    fireEvent.change(field, { target: { value: 'team@example.com' } });
    fireEvent.blur(field);
    await waitFor(() => expect(prefs['calendar.cal-1.replyTo']).toBe('team@example.com'));
    fireEvent.change(field, { target: { value: '' } });
    fireEvent.blur(field);
    await waitFor(() => expect(prefs['calendar.cal-1.replyTo']).toBeUndefined());
  });

  it('keeps nothing that is not an address, and says so', async () => {
    const field = await open();
    fireEvent.change(field, { target: { value: 'team at example' } });
    fireEvent.blur(field);
    expect((await screen.findByRole('alert')).textContent).toMatch(/mail-adresse/i);
    expect(prefs['calendar.cal-1.replyTo']).toBeUndefined();
  });
});
