import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import { stored } from '@aperio/shared/testing/settingsHost';
import { CalendarReplyToField } from './CalendarReplyToField';

/**
 * "Reply to" in a calendar's settings (DESIGN-invitation-file.md, E9): a
 * synced setting, empty for the account's own address, saved when the field
 * is left.
 */

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

afterEach(() => {
  document.body.innerHTML = '';
});

async function open() {
  stored.own = 'me@example.com';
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
    await waitFor(() => expect(stored.calendars['cal-1']?.reply_to).toBe('team@example.com'));
    fireEvent.change(field, { target: { value: '' } });
    fireEvent.blur(field);
    await waitFor(() => expect(stored.calendars['cal-1'].reply_to).toBeNull());
  });

  it('keeps nothing that is not an address, and says so', async () => {
    const field = await open();
    fireEvent.change(field, { target: { value: 'team at example' } });
    fireEvent.blur(field);
    expect((await screen.findByRole('alert')).textContent).toMatch(/mail-adresse/i);
    expect(stored.calendars).toEqual({});
  });

  it('shows what was typed and why it is not stored', async () => {
    const field = await open();
    stored.refusal = { code: 'internal', message: 'the disk is full' };
    fireEvent.change(field, { target: { value: 'team@example.com' } });
    fireEvent.blur(field);
    expect((await screen.findByRole('alert')).textContent).toBe('the disk is full');
    expect(field.value).toBe('team@example.com');
  });
});
