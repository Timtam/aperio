import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import {
  type Grouping,
  type GroupingRow,
  installHost,
  onSavedEventIdChange,
  type SavedEventIdChange,
} from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import { hostThat } from '../testing/host';

const h = vi.hoisted(() => ({ announce: vi.fn(), openEventDialog: vi.fn(), dataVersion: 0 }));
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({
    calendars: [{ id: 'work' }, { id: 'home' }],
    selectedCalendarIds: new Set(['work']),
  }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openEventDialog: h.openEventDialog, dataVersion: h.dataVersion }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));

import { EventGroupDialog } from './EventGroupDialog';

const anEvent = (id: string, calendar_id: string, title = 'Teamrunde'): CalendarEvent =>
  ({
    id,
    calendar_id,
    title,
    start: '2026-12-04T09:00:00Z',
    end: '2026-12-04T10:00:00Z',
    all_day: false,
    recurrence: null,
    reminders: [],
    attendees: [],
  }) as unknown as CalendarEvent;

const opened = anEvent('ev-1', 'work');

const row = (event_id: string, words: string, event: CalendarEvent | null): GroupingRow => ({
  calendar_id: event?.calendar_id ?? 'home',
  event_id,
  said: [{ words }],
  event,
  occurrence: null,
});
const copy = row('copy', 'Teamrunde, privat', anEvent('copy', 'home'));
const other = row('other', 'Einkauf, privat', anEvent('other', 'home', 'Einkauf'));

const alone: Grouping = {
  event_id: 'ev-1',
  said: [{ words: 'In keiner Gruppe.' }],
  group_id: null,
  members: [],
  candidates: [other, copy],
  suggested: 1,
  hint: [{ words: 'Sieht gleich aus.' }],
};
const grouped: Grouping = {
  ...alone,
  said: [{ words: 'Mit einem gruppiert.' }],
  group_id: 'g1',
  members: [row('ev-1', 'Teamrunde in Arbeit', opened), row('gone', 'Alt in Privat', null)],
  candidates: [other],
  suggested: null,
};

/** The dialog over a host that answers `answers`, one after the other and then the last. */
async function open(
  answers: Grouping[],
  writes: Parameters<typeof hostThat>[0] = {},
  event = opened,
) {
  const read = vi.fn();
  installHost(
    hostThat({
      grouping: (taken) => {
        read(taken);
        return answers[Math.min(read.mock.calls.length, answers.length) - 1];
      },
      ...writes,
    }),
  );
  const dialog = () => <EventGroupDialog isOpen onClose={() => {}} event={event} />;
  const { rerender } = render(dialog());
  await screen.findByText((answers[0].said[0] as { words: string }).words);
  /** What a save elsewhere does. */
  const readAgain = () => {
    h.dataVersion += 1;
    rerender(dialog());
  };
  return { read, readAgain };
}

const picker = () => screen.getByRole('combobox') as HTMLSelectElement;
const press = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
const picked = () => picker().selectedOptions[0].textContent;

beforeEach(() => {
  h.announce.mockReset();
  h.openEventDialog.mockReset();
});
afterEach(() => {
  document.body.innerHTML = '';
});

describe('EventGroupDialog', () => {
  it('asks for the event with the calendars that are switched off', async () => {
    const { read } = await open([alone]);
    expect(read.mock.calls[0][0]).toMatchObject({
      event: { calendar_id: 'work', event_id: 'ev-1', title: 'Teamrunde', start: opened.start },
      hidden_calendars: ['home'],
      language: 'de',
    });
    expect(screen.getByText('Sieht gleich aus.')).toBeTruthy();
  });

  it('offers what looks like a copy once', async () => {
    const { read, readAgain } = await open([alone]);
    expect(picked()).toBe('Teamrunde, privat');
    fireEvent.change(picker(), { target: { value: '' } });
    readAgain();
    await waitFor(() => expect(read).toHaveBeenCalledTimes(2));
    await act(async () => {});
    expect(picker().value).toBe('');
  });

  it('groups the event with the one picked and says so', async () => {
    const group_with = vi.fn(() => ({ step: 'done', said: [{ words: 'Gruppiert.' }] }));
    await open([alone, grouped], { group_with });
    press('Gruppieren');
    expect(await screen.findByText('Mit einem gruppiert.')).toBeTruthy();
    expect(group_with).toHaveBeenCalledWith({
      event: { calendar_id: 'work', event_id: 'ev-1', title: 'Teamrunde', start: opened.start },
      other: { calendar_id: 'home', event_id: 'copy', title: 'Teamrunde', start: opened.start },
    });
    expect(h.announce).toHaveBeenCalledWith('Gruppiert.');
    expect(picker().value).toBe('');
  });

  it('says why the two do not go together, and leaves the choice', async () => {
    const group_with = () => ({ step: 'refused', why: [{ words: 'Zwei Gruppen.' }] });
    const { read } = await open([alone], { group_with });
    press('Gruppieren');
    expect((await screen.findByRole('alert')).textContent).toBe('Zwei Gruppen.');
    expect(h.announce).not.toHaveBeenCalled();
    expect(read).toHaveBeenCalledTimes(1);
    expect(picked()).toBe('Teamrunde, privat');
  });

  it('opens a member the day shows and names one it does not', async () => {
    await open([grouped]);
    expect(screen.queryByRole('button', { name: /Alt in Privat/ })).toBeNull();
    expect(screen.getByText('Alt in Privat')).toBeTruthy();
    press('Teamrunde in Arbeit');
    expect(h.openEventDialog).toHaveBeenCalledWith(opened);
  });

  // Both buttons go with the group; focus on them would fall out of the dialog.
  it.each([
    ['Diesen Termin herauslösen', 'leave_group', { said: [{ words: 'Herausgelöst.' }] }],
    ['Gruppe auflösen', 'dissolve_event_group', null],
  ] as const)('keeps the focus in the dialog after "%s"', async (name, call, answer) => {
    const write = vi.fn(() => answer);
    await open([grouped, alone], { [call]: write });
    screen.getByRole('button', { name }).focus();
    press(name);
    expect(await screen.findByText('In keiner Gruppe.')).toBeTruthy();
    expect(write).toHaveBeenCalledTimes(1);
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Schließen' })),
    );
    expect(h.announce).toHaveBeenCalledWith(
      call === 'leave_group' ? 'Herausgelöst.' : 'Gruppe aufgelöst. Die Termine bleiben unverändert.',
    );
  });

  // Exchange renews an id with every change, also one made elsewhere.
  it('tells whatever holds the event the id it goes by now', async () => {
    const heard: SavedEventIdChange[] = [];
    const stop = onSavedEventIdChange((change) => heard.push(change));
    await open([{ ...alone, event_id: 'ev-2' }]);
    stop();
    expect(heard).toEqual([
      { fromCalendar: 'work', from: 'ev-1', toCalendar: 'work', to: 'ev-2' },
    ]);
  });

  it('stays as it is while it reads again', async () => {
    const { read, readAgain } = await open([grouped]);
    fireEvent.change(picker(), { target: { value: picker().options[1].value } });
    readAgain();
    expect(screen.getByText('Mit einem gruppiert.')).toBeTruthy();
    await waitFor(() => expect(read).toHaveBeenCalledTimes(2));
    await act(async () => {});
    expect(picked()).toBe('Einkauf, privat');
  });

  it('says a read that failed', async () => {
    installHost(
      hostThat({
        grouping: () => {
          throw new Error('disk full');
        },
      }),
    );
    render(<EventGroupDialog isOpen onClose={() => {}} event={opened} />);
    expect((await screen.findByRole('alert')).textContent).toContain('disk full');
  });
});
