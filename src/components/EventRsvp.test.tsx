import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { PendingChange } from '@aperio/shared';
import type { CalendarEvent } from '../api/types';
import { Facts, androidError, coreError, iosError } from '../testing/coreErrors';
import { aChange } from '../testing/pendingChanges';
import { EventRsvp } from './EventRsvp';

/**
 * The answer to a meeting goes where the editor was opened: one occurrence of
 * a series alone, or the series (Toni, 2026-11-30: "only this occurrence"
 * declined from Aperio declined the whole Exchange series).
 */

const { invokeMock, refusal, kept, announced } = vi.hoisted(() => {
  const refusal: { next: unknown } = { next: null };
  // What is shown of the answer from here on; `null`: the store has nothing of it.
  const kept: { shown: unknown; outcome: string; list: unknown } = {
    shown: null,
    outcome: 'sent',
    list: null,
  };
  const invokeMock = vi.fn((command: string, _payload?: unknown) => {
    void _payload;
    if (command === 'respond_to_event' && refusal.next != null) {
      const err = refusal.next;
      refusal.next = null;
      return Promise.reject(err);
    }
    if (command === 'respond_to_event') {
      return Promise.resolve({ event: kept.shown, outcome: kept.outcome });
    }
    if (command === 'pending_changes') return Promise.resolve(kept.list);
    if (command === 'list_accounts') {
      return Promise.resolve([{ id: 'ews', display_name: 'Arbeit' }]);
    }
    return Promise.resolve(null);
  });
  return { invokeMock, refusal, kept, announced: vi.fn() };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../state/currentUserEmail', () => ({
  resolveCalendarUserEmail: () => Promise.resolve('me@example.org'),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announced }));

const SERIES = {
  id: 'M:series',
  calendar_id: 'cal-ews',
  title: 'PUM Runde',
  start: '2026-12-07T09:00:00Z',
  end: '2026-12-07T10:00:00Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  organizer: 'boss@example.org',
  attendees: ['me@example.org'],
  attendee_responses: [{ email: 'me@example.org', status: 'accepted' }],
} as unknown as CalendarEvent;

/** The occurrence on 14 December, as the views expand it. */
const OCCURRENCE = {
  ...SERIES,
  id: 'M:series@2026-12-14T09:00:00.000Z',
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  series_id: 'M:series',
  occurrence_start: '2026-12-14T09:00:00.000Z',
} as unknown as CalendarEvent;

const requests = () =>
  invokeMock.mock.calls
    .filter((call) => call[0] === 'respond_to_event')
    .map((call) => call[1] as { eventId: string; seen: unknown });
const answered = () => requests().map((request) => request.eventId);

afterEach(() => {
  invokeMock.mockClear();
  announced.mockClear();
  refusal.next = null;
  kept.shown = null;
  kept.outcome = 'sent';
});

describe('EventRsvp → the scope the editor was opened on', () => {
  it('answers one occurrence alone, never the series', async () => {
    render(<EventRsvp event={OCCURRENCE} scope="occurrence" onResponded={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Absagen' }));
    await waitFor(() => expect(answered()).toEqual(['M:series::rid::2026-12-14T09:00:00Z']));
    // What was seen: the host compares when it takes place with what it has by now.
    expect(requests()[0].seen).toMatchObject({
      id: 'M:series::rid::2026-12-14T09:00:00Z',
      start: '2026-12-14T09:00:00.000Z',
      end: '2026-12-14T10:00:00.000Z',
    });
  });

  it('hands in the occurrence that was opened where the whole series is answered', async () => {
    render(<EventRsvp event={OCCURRENCE} scope="series" onResponded={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Zusagen' }));
    await waitFor(() => expect(answered()).toEqual(['M:series']));
    expect(requests()[0].seen).toMatchObject({
      id: 'M:series::rid::2026-12-14T09:00:00Z',
      start: '2026-12-14T09:00:00.000Z',
    });
  });

  it('answers the series where the series was opened', async () => {
    render(<EventRsvp event={SERIES} scope="series" onResponded={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Zusagen' }));
    await waitFor(() => expect(answered()).toEqual(['M:series']));
    expect(requests()[0].seen).toEqual(SERIES);
  });

  it('says that an answer was sent, and of one that waits that Aperio asks first', async () => {
    render(<EventRsvp event={SERIES} scope="series" onResponded={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Zusagen' }));
    await waitFor(() => expect(announced).toHaveBeenCalledWith('Antwort gesendet: Zugesagt.'));

    kept.shown = { ...SERIES, pending: 'not_sent' };
    kept.outcome = 'waits';
    const change = {
      kind: 'answer_event',
      account_id: 'ews',
      list_id: 'cal-ews',
      item_id: 'M:series',
      mails: 'organizer',
    };
    kept.list = { accounts: [], changes: [aChange(change as Partial<PendingChange>)] };
    fireEvent.click(screen.getByRole('button', { name: 'Absagen' }));
    await waitFor(() =>
      expect(announced).toHaveBeenLastCalledWith(
        'Deine Antwort: Abgesagt. Auf diesem Gerät gespeichert. Aperio schickt es an Arbeit, ' +
          'sobald Arbeit antwortet. Bevor Aperio deine Antwort sendet, fragt es dich, denn sie ' +
          'geht an den Organisator.',
      ),
    );

    // Taken back before it went out: nothing was sent, though another change waits.
    kept.outcome = 'as_before';
    fireEvent.click(screen.getByRole('button', { name: 'Zusagen' }));
    await waitFor(() =>
      expect(announced).toHaveBeenLastCalledWith('Deine Antwort: Zugesagt.'),
    );
  });

  it('offers no answer for "this and all following", and says why', async () => {
    render(<EventRsvp event={OCCURRENCE} scope="this_and_future" onResponded={() => {}} />);
    await screen.findByText(/nicht an alle folgenden/);
    expect(screen.queryByRole('button', { name: 'Absagen' })).toBeNull();
  });

  // Read by its code (`codeOf`), which the core error's object names on
  // every carrier, on iOS too, where Expo drops the code.
  const unsupported = Facts.plain('unsupported', 'answering a single occurrence is not supported');
  it.each([
    ["the desktop's error", coreError(unsupported)],
    ["an error shaped as Android hands it over", androidError(unsupported, 'respondToEvent')],
    ["an error shaped as iOS hands it over", iosError(unsupported, 'respondToEvent')],
  ])('says in words that a calendar cannot answer one occurrence, and answers nothing else (%s)', async (_host, err) => {
    refusal.next = err;
    render(<EventRsvp event={OCCURRENCE} scope="occurrence" onResponded={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Absagen' }));
    await screen.findByText(/Diesem einzelnen Termin kann Aperio in diesem Kalender nicht antworten/);
    expect(answered()).toEqual(['M:series::rid::2026-12-14T09:00:00Z']);
  });

  it("reads the refusal on the phone the same way, never the error's raw code", () => {
    // The phone's screens have no renderer here: its source is read. Expo
    // drops the code on iOS; `codeOf` reads it from the object.
    const source = readFileSync(resolve(process.cwd(), 'mobile/src/components/EventRsvp.tsx'), 'utf8');
    expect(source.match(/codeOf\(err\) === 'unsupported'/g)?.length ?? 0).toBe(1);
    expect(source).not.toMatch(/\.code\b/);
  });
});
