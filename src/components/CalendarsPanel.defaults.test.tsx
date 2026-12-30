import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { PlacedReminder } from '@aperio/shared';

import type { Calendar } from '../api/types';
import { asks } from '@aperio/shared/testing/removals';
import { stored } from '@aperio/shared/testing/settingsHost';
import { CalendarsPanel } from './CalendarsPanel';

// What a calendar reminds you of by itself is stored as it changes. What of it would not
// arrive is asked about by the host (`set_default_reminders`).

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const EXCHANGE = {
  id: 'cal-ex',
  name: 'Exchange',
  read_only: false,
  account_id: 'acc-ews',
  reminder_capabilities: { after_start: false, before_end: false, one_before_start: true },
} as unknown as Calendar;

const defaults = () => stored.calendars['cal-ex'].default_reminders ?? [];
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({ calendars: [EXCHANGE], accounts: [] }),
}));

const announced = vi.hoisted(() => [] as string[]);
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => announced.push(message),
}));
vi.mock('./SoundPrefField', () => ({ SoundPrefField: () => null }));
vi.mock('./CalendarSignatureField', () => ({ CalendarSignatureField: () => null }));
vi.mock('./CalendarReplyToField', () => ({ CalendarReplyToField: () => null }));

const ATTACHED: PlacedReminder = {
  kind: { type: 'relative', minutes_before: 15 },
  sound: null,
  attach: true,
};
const IN_APERIO: PlacedReminder = {
  kind: { type: 'relative', minutes_before: 60 },
  sound: null,
  attach: false,
};

beforeEach(() => {
  announced.length = 0;
  stored.calendars['cal-ex'] = { default_reminders: [ATTACHED, IN_APERIO] };
});

const places = () => screen.findAllByRole<HTMLSelectElement>('combobox', { name: 'Gilt' });

async function attachSecond() {
  render(
    <div id="app-root">
      <CalendarsPanel />
    </div>,
  );
  fireEvent.click(await screen.findByRole('option', { name: /Exchange/ }));
  fireEvent.change((await places())[1], { target: { value: 'attach' } });
}

const QUESTION = asks('defaults', 'Trotzdem anhängen?', { yes: 'Trotzdem anhängen' });

async function answer(button: string) {
  const question = await screen.findByRole('dialog', { name: 'Trotzdem anhängen? (Titel)' });
  expect(defaults()).toEqual([ATTACHED, IN_APERIO]);
  fireEvent.click(within(question).getByRole('button', { name: button }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
}

describe('CalendarsPanel: what a calendar reminds you of', () => {
  it('stores a change at once', async () => {
    await attachSecond();
    await waitFor(() => expect(defaults()[1].attach).toBe(true));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByText(/^„Gilt“ wählt/)).toBeInTheDocument();
  });

  it('shows a row as it was where the question is answered with no', async () => {
    stored.asksBeforeDefaults = QUESTION;
    await attachSecond();
    expect((await places())[1].value).toBe('attach');
    await answer('Abbrechen');
    await waitFor(async () => expect((await places())[1].value).toBe('local'));
    expect(defaults()).toEqual([ATTACHED, IN_APERIO]);
    expect(announced).toEqual([]);
  });

  it('stores it once the answer is yes', async () => {
    stored.asksBeforeDefaults = QUESTION;
    await attachSecond();
    await answer('Trotzdem anhängen');
    await waitFor(() => expect(defaults()[1].attach).toBe(true));
    expect((await places())[1].value).toBe('attach');
  });

  it('says that it could not be stored, and shows it as it was', async () => {
    stored.refusal = new Error('disk full');
    await attachSecond();
    await waitFor(() => expect(announced).toHaveLength(1));
    expect((await places())[1].value).toBe('local');
  });
});
