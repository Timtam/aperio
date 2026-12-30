import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import { calendarView, installHost, type LookAlike } from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import { windowOf } from '@aperio/shared/testing/calendarWindow';
import { hostThat } from '@aperio/shared/testing/host';

const h = vi.hoisted(() => ({ announce: vi.fn(), invalidateData: vi.fn() }));
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({
    calendars: [
      { id: 'work', name: 'Arbeit' },
      { id: 'home', name: 'Privat' },
    ],
  }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: h.invalidateData }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));

import { GroupSuggestionNotice } from './GroupSuggestionNotice';

const standup = (id: string, calendar_id: string): CalendarEvent =>
  ({
    id,
    calendar_id,
    title: 'Teamrunde',
    start: '2026-12-04T09:00:00.000Z',
    end: '2026-12-04T10:00:00.000Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  }) as unknown as CalendarEvent;

/** The pair as a view hands it on: of a series, the occurrence of the day. */
function offered(): LookAlike {
  const answer = windowOf([standup('ev-1', 'work'), standup('ev-2', 'home')]);
  for (const one of answer.shown) {
    one.occurrence = { start: '2026-12-11T09:00:00Z', end: '2026-12-11T10:00:00Z' };
  }
  answer.days = [
    { day: '2026-12-11', rows: [], tasks: [], in_order: [], look_alike: [0, 1] },
  ];
  return calendarView(answer).lookAlikes.get('2026-12-11') as LookAlike;
}

const asked = (event_id: string, calendar_id: string) => ({
  calendar_id,
  event_id,
  title: 'Teamrunde',
  start: '2026-12-11T09:00:00.000Z',
});

const press = (name: RegExp) =>
  act(async () => {
    fireEvent.click(screen.getByRole('button', { name }));
    await new Promise((resolve) => setTimeout(resolve));
  });

beforeEach(() => {
  h.announce.mockReset();
  h.invalidateData.mockReset();
});

describe('the offer to group two that look alike', () => {
  it('is not there when the day names none', () => {
    const { container } = render(<GroupSuggestionNotice pair={undefined} />);
    expect(container.innerHTML).toBe('');
  });

  it('names both calendars and groups the two series', async () => {
    const group_with = vi.fn(() => ({ step: 'done', said: [{ words: 'Eine Verabredung.' }] }));
    installHost(hostThat({ group_with }));
    render(<GroupSuggestionNotice pair={offered()} />);
    expect(screen.getByText(/„Teamrunde“.*Arbeit.*Privat/)).toBeTruthy();
    await press(/^ja/i);
    expect(group_with).toHaveBeenCalledWith({
      event: asked('ev-1', 'work'),
      other: asked('ev-2', 'home'),
    });
    expect(h.announce).toHaveBeenCalledWith('Eine Verabredung.');
    expect(h.invalidateData).toHaveBeenCalledTimes(1);
  });

  it('remembers that they are two', async () => {
    const decline_group_suggestion = vi.fn(() => ({ said: [{ words: 'Notiert.' }] }));
    installHost(hostThat({ decline_group_suggestion }));
    render(<GroupSuggestionNotice pair={offered()} />);
    await press(/^nein/i);
    expect(decline_group_suggestion).toHaveBeenCalledWith({
      first: asked('ev-1', 'work'),
      second: asked('ev-2', 'home'),
    });
    expect(h.announce).toHaveBeenCalledWith('Notiert.');
  });

  it('says why where the two became part of two groups meanwhile', async () => {
    installHost(
      hostThat({ group_with: () => ({ step: 'refused', why: [{ words: 'Zwei Gruppen.' }] }) }),
    );
    render(<GroupSuggestionNotice pair={offered()} />);
    await press(/^ja/i);
    expect(h.announce).toHaveBeenCalledWith('Zwei Gruppen.');
  });

  it('says so when nothing came of it, and can be asked again', async () => {
    const group_with = vi.fn(() => {
      throw new Error('locked');
    });
    installHost(hostThat({ group_with }));
    render(<GroupSuggestionNotice pair={offered()} />);
    await press(/^ja/i);
    await press(/^ja/i);
    expect(group_with).toHaveBeenCalledTimes(2);
    expect(h.announce).toHaveBeenCalledWith('Das hat nicht geklappt. Es wurde nichts geändert.');
    expect(h.invalidateData).not.toHaveBeenCalled();
  });
});
