import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, screen } from '@testing-library/react';

import { Facts, coreError } from '@aperio/shared/testing/coreErrors';
import { button, showEditor } from '../testing/eventDialog';
import { aCalendar, aMonday, anEditor } from '@aperio/shared/testing/eventForm';

/**
 * Checking whether the attendees are free (decisions 270, 273): a check the
 * provider turned away because it is busy says so, and the answer of an
 * earlier check goes — "All attendees are free" must never stand beside a
 * check that could not be made.
 */

const { invokeMock, answers } = vi.hoisted(() => {
  const answers: { next: () => Promise<unknown> } = { next: () => Promise.reject(new Error('unasked')) };
  const invokeMock = vi.fn((command: string) => {
    if (command === 'check_availability') return answers.next();
    if (command === 'event_answers') return Promise.resolve(null);
    if (command === 'event_meeting') return Promise.resolve({ shown: null, looks: false });
    if (command === 'get_user_pref') return Promise.resolve(null);
    return Promise.resolve([]);
  });
  return { invokeMock, answers };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const WORK = aCalendar({ supports_scheduling: true });
const MEETING = aMonday({ attendees: ['Kim <kim@example.net>'], organizer: 'me@example.com' });
const ALL_FREE = { key: 'dialogs.event.availability.allFree', slots: {} };

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
});

describe('EventDialog → checking availability', () => {
  it('says a busy provider, and the earlier "all free" goes', async () => {
    await showEditor(anEditor(MEETING, { calendars: [WORK] }));
    const check = button('Verfügbarkeit prüfen');

    answers.next = () =>
      Promise.resolve({ said: [ALL_FREE], guests: [{ email: 'kim@example.net', busy: false }] });
    fireEvent.click(check);
    await screen.findByText(/alle teilnehmer sind zu dieser zeit frei/i);

    answers.next = () =>
      Promise.reject(coreError(Facts.busy()));
    fireEvent.click(check);
    await screen.findByText(
      'Die Verfügbarkeit ließ sich nicht prüfen: der Anbieter ist gerade ausgelastet. ' +
        'Versuche es später noch einmal.',
    );
    expect(screen.queryByText(/alle teilnehmer sind zu dieser zeit frei/i)).toBeNull();
    expect(screen.queryByText(/nichts geändert|provider-busy/i)).toBeNull();
  });
});
