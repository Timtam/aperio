import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { DefaultReminder } from '@aperio/shared';

import type { Calendar } from '../api/types';
import { stored } from '../testing/settingsHost';
import { CalendarsPanel } from './CalendarsPanel';

/**
 * A calendar's default reminders save as they change. A change that attaches
 * a default the calendar does not keep — after the start on Exchange, or a
 * second "minutes before" one where only one is kept — asks first, and saves
 * only on yes (Toni, 2026-11-30: "Erinnerung kommt nicht an", "Zweite
 * Exchange-Erinnerung").
 */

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

vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('./SoundPrefField', () => ({ SoundPrefField: () => null }));
vi.mock('./CalendarSignatureField', () => ({ CalendarSignatureField: () => null }));
vi.mock('./CalendarReplyToField', () => ({ CalendarReplyToField: () => null }));

afterEach(() => {
  document.body.innerHTML = '';
});

/** Two "minutes before" defaults, the second in Aperio only. */
function twoBefore() {
  const default_reminders: DefaultReminder[] = [
    { kind: { type: 'relative', minutes_before: 15 }, sound: null, attach: true },
    { kind: { type: 'relative', minutes_before: 60 }, sound: null, attach: false },
  ];
  stored.calendars['cal-ex'] = { default_reminders };
}

async function attachSecond() {
  render(
    <div id="app-root">
      <CalendarsPanel />
    </div>,
  );
  const option = await screen.findByRole('option', { name: /Exchange/ });
  fireEvent.click(option);
  const applies = await screen.findAllByRole('combobox', { name: /Gilt|Applies/ });
  fireEvent.change(applies[1], { target: { value: 'attach' } });
  return screen.findByRole('dialog', { name: 'Erinnerung so anhängen?' });
}

describe('CalendarsPanel → defaults the calendar does not keep', () => {
  it('asks before attaching a second "minutes before" default, and saves nothing on Abbrechen', async () => {
    twoBefore();
    const question = await attachSecond();
    expect(question.textContent).toMatch(/speichert nur eine Erinnerung vor oder zu Beginn je Termin/);
    expect(defaults()[1].attach).toBe(false);
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(defaults()[1].attach).toBe(false);
  });

  it('saves the change once the answer is yes', async () => {
    twoBefore();
    const question = await attachSecond();
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem anhängen' }));
    await waitFor(() => expect(defaults()[1].attach).toBe(true));
  });

  it('no longer warns about Exchange in the placement hint', async () => {
    twoBefore();
    render(
      <div id="app-root">
        <CalendarsPanel />
      </div>,
    );
    fireEvent.click(await screen.findByRole('option', { name: /Exchange/ }));
    await screen.findAllByRole('combobox', { name: /Gilt|Applies/ });
    expect(document.body.textContent).not.toMatch(/Exchange und Outlook speichern eine einzige/);
  });
});
