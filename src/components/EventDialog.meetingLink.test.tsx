import { afterEach, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { splitAsked, splitDone } from '../testing/seriesSplit';
import { EventDialog } from './EventDialog';

/**
 * "Meeting erzeugen" writes the link into the stored event while its editor stands open.
 * The save after it says which texts it was made from, those with the link: measured from
 * the ones before, the link would pass for a change of another device, and taking it out
 * for a field left alone. From an occurrence without a row of its own the link goes into
 * its series.
 */

const LINK = 'https://example.webex.com/meet/m-1';
const EVENT = {
  id: 'ev-1',
  calendar_id: 'local',
  title: 'Planung',
  description: 'Agenda',
  location: null,
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  all_day: false,
  recurrence: null,
  tzid: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
const TEXTS = { location: LINK, description: `Agenda\n\n${LINK}` };
/** The same as a series, and one occurrence of it as the views expand it. */
const SERIES = {
  ...EVENT,
  recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  tzid: 'Europe/Berlin',
} as unknown as CalendarEvent;
const slot = '2026-12-28T09:00:00.000Z';
const LATER = {
  ...SERIES,
  id: `${SERIES.id}@${slot}`,
  series_id: SERIES.id,
  occurrence_start: slot,
  start: slot,
  end: '2026-12-28T10:00:00.000Z',
} as unknown as CalendarEvent;

/** That occurrence once it has a row of its own. */
const ONE_DATE = {
  id: `${SERIES.id}::rid::2026-12-28T09:00:00Z`,
  start: slot,
  end: '2026-12-28T10:00:00.000Z',
  recurrence: null,
};

const { invokeMock, stored } = vi.hoisted(() => {
  const stored: { event: object; linked: object; held: null | Promise<void> } = {
    event: {},
    linked: {},
    held: null,
  };
  const invokeMock = vi.fn((command: string, payload?: unknown): Promise<unknown> => {
    if (command === 'list_accounts') {
      return Promise.resolve([
        { id: 'vc-1', display_name: 'Meetings', is_videoconference: true, kind_short_name: 'Webex' },
      ]);
    }
    if (command === 'inspect_event_meeting') {
      return Promise.resolve({ binding: null, of_series: false, meeting: null, account_id: null });
    }
    if (command === 'attach_meeting') {
      const event = { ...stored.event, ...stored.linked };
      const made = { event, meeting: { id: 'm-1', join_url: 'https://x' } };
      return (stored.held ?? Promise.resolve()).then(() => made);
    }
    if (command === 'update_event') return Promise.resolve((payload as { event: unknown }).event);
    if (command === 'split_series') return Promise.resolve(splitDone(payload, 'ev-2'));
    if (command === 'get_event_by_id') return Promise.resolve(stored.event);
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    if (command === 'get_whole_series') {
      return Promise.resolve({ series: stored.event, rows: [] });
    }
    if (command === 'calendar_current_user_email' || command === 'get_user_pref') {
      return Promise.resolve(null);
    }
    return Promise.resolve([]);
  });
  return { invokeMock, stored };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const STORE = {
  calendars: [
    { id: 'local', name: 'Privat', read_only: false, account_id: 'local' },
    // Keeps a changed occurrence as a row of its own.
    { id: 'cloud', name: 'Arbeit', account_id: 'cloud', stores_occurrence_exceptions: true },
  ] as unknown as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['local', 'cloud']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {} };
const REMINDERS = { getDefaultsFor: () => [] };
const announce = () => {};
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

const calls = (command: string) => invokeMock.mock.calls.filter((call) => call[0] === command);

afterEach(() => {
  stored.held = null;
  invokeMock.mockClear();
});

/** Open `event`, whose stored row is `row`, and make a meeting for it. The place shown. */
async function withMeeting(
  event: CalendarEvent,
  row: CalendarEvent,
  scope?: 'series' | 'this_and_future' | 'occurrence',
) {
  const linked = scope === 'occurrence' ? { ...TEXTS, ...ONE_DATE } : TEXTS;
  Object.assign(stored, { event: row, linked });
  render(<EventDialog isOpen onClose={() => {}} event={event} initialScope={scope} />);
  fireEvent.click(await screen.findByRole('button', { name: 'Meeting erzeugen' }));
  const place = screen.getByLabelText<HTMLInputElement>('Ort');
  await waitFor(() => expect(place.value).toBe(LINK));
  return place;
}

/** Save. What the only update says. */
async function saved() {
  fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
  await waitFor(() => expect(calls('update_event')).toHaveLength(1));
  return calls('update_event')[0][1] as Record<'event' | 'before', CalendarEvent>;
}

it('says that a save after "Meeting erzeugen" was made from the texts with the link', async () => {
  const place = await withMeeting(EVENT, EVENT);
  fireEvent.change(place, { target: { value: '' } });
  const { event, before } = await saved();
  expect(event.location).toBeNull();
  expect(before).toEqual({ ...EVENT, ...TEXTS });
});

it('keeps what was typed while the meeting was being made', async () => {
  let answer = () => {};
  stored.held = new Promise((resolve) => (answer = resolve));
  Object.assign(stored, { event: EVENT, linked: TEXTS });
  render(<EventDialog isOpen onClose={() => {}} event={EVENT} />);
  fireEvent.click(await screen.findByRole('button', { name: 'Meeting erzeugen' }));
  const place = screen.getByLabelText<HTMLInputElement>('Ort');
  const text = screen.getByLabelText<HTMLTextAreaElement>('Beschreibung');
  fireEvent.change(place, { target: { value: 'Raum 4' } });
  text.focus();
  fireEvent.change(text, { target: { value: 'Agenda\nZweiter Punkt' } });
  text.setSelectionRange(10, 14);
  answer();
  await waitFor(() => expect(text.value).toBe(`Agenda\nZweiter Punkt\n\n${LINK}`));
  // The next letter goes where the person was typing, not behind the link.
  expect([text.selectionStart, text.selectionEnd]).toEqual([10, 14]);
  expect(place.value).toBe('Raum 4');
  const { event, before } = await saved();
  expect(event).toMatchObject({ location: 'Raum 4', description: text.value });
  expect(before).toEqual({ ...EVENT, ...TEXTS });
});

it('puts the link of an occurrence into its series, and takes it out of there', async () => {
  const place = await withMeeting(LATER, SERIES, 'series');
  const request = { event_id: SERIES.id, calendar_id: 'local' };
  expect(calls('attach_meeting')[0][1]).toMatchObject({ request });
  fireEvent.change(place, { target: { value: '' } });
  const { event, before } = await saved();
  expect(event).toMatchObject({ id: SERIES.id, location: null, description: TEXTS.description });
  expect(before).toMatchObject({ id: SERIES.id, ...TEXTS });
});

it('puts the link of one date into that date alone', async () => {
  const cloud = { calendar_id: 'cloud' };
  await withMeeting({ ...LATER, ...cloud }, { ...SERIES, ...cloud }, 'occurrence');
  const request = { event_id: ONE_DATE.id, calendar_id: 'cloud' };
  expect(calls('attach_meeting')[0][1]).toMatchObject({ request });
  const { event, before } = await saved();
  expect(event).toMatchObject({ id: ONE_DATE.id, ...TEXTS });
  expect(before).toMatchObject(TEXTS);
});

it('leaves the link in the old part of a series that is split', async () => {
  await withMeeting(LATER, SERIES, 'this_and_future');
  fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
  await waitFor(() => expect(calls('split_series')).toHaveLength(1));
  const { opened, tail } = splitAsked(calls('split_series')[0][1]);
  expect(tail).toMatchObject(TEXTS);
  expect(opened).toEqual({ ...SERIES, ...TEXTS });
});
