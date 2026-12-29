import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { readHiddenCalendars } from '@aperio/shared';

import { stored } from '../testing/settingsHost';

/** What both apps show of the calendars, task lists and address books, and what becomes of
 *  a choice. */

const h = vi.hoisted(() => ({ said: [] as string[], replanned: 0 }));
const say = vi.hoisted(() => (text: string) => void h.said.push(text));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => say }));
vi.mock('../../mobile/src/a11y/said', () => ({ sayAfterFocusMoveEverywhere: say }));
vi.mock('../../mobile/src/reminders/scheduler', () => ({
  refreshRemindersSoon: () => void (h.replanned += 1),
}));
const translated = vi.hoisted(() => {
  const t = (key: string, slots?: object) => [key, ...Object.values(slots ?? {})].join(' ');
  return { useTranslation: () => ({ t }) };
});
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));
vi.mock('../../mobile/node_modules/react-i18next', () => translated);

const PHONE = '../../mobile/src/state/visibility';
const CALENDARS = [{ id: 'work' }, { id: 'home' }, { id: 'holidays', read_only: true }];
const BOOKS = [{ id: 'friends' }, { id: 'everybody', read_only: true }];

beforeEach(() => {
  h.said = [];
  h.replanned = 0;
});

describe.each([
  ['the desktop', './visibility', 0],
  // What was planned there stands with the system.
  ['the phone', PHONE, 1],
])('what is shown on %s', (_, path, replans) => {
  const hooks = async () =>
    (await import(/* @vite-ignore */ path)) as typeof import('./visibility');

  it('is all but what you hid, and a directory once you show it', async () => {
    const { useShown, useShow } = await hooks();
    stored.visibility.calendars = { home: false };
    const { result } = renderHook(() => ({
      calendars: useShown('calendars', CALENDARS),
      books: useShown('contacts', BOOKS),
      show: useShow(),
    }));
    expect(result.current.calendars).toEqual({ ids: new Set(), known: false });
    await waitFor(() => expect(result.current.calendars.known).toBe(true));
    expect([...result.current.calendars.ids]).toEqual(['work', 'holidays']);
    expect([...result.current.books.ids]).toEqual(['friends']);

    const calendars = result.current.calendars.ids;
    act(() => result.current.show('contacts', ['everybody'], true));
    expect([...result.current.books.ids]).toEqual(['friends', 'everybody']);
    expect(result.current.calendars.ids).toBe(calendars);
    await waitFor(() => expect(stored.visibility.contacts).toEqual({ everybody: true }));
    expect(h.replanned).toBe(0);
  });

  it('changes at once, and back where that is not stored', async () => {
    const { useShown, useShow } = await hooks();
    const { result } = renderHook(() => ({
      calendars: useShown('calendars', CALENDARS),
      show: useShow(),
    }));
    await waitFor(() => expect(result.current.calendars.known).toBe(true));
    act(() => result.current.show('calendars', ['work', 'home'], false));
    expect([...result.current.calendars.ids]).toEqual(['holidays']);
    await expect(readHiddenCalendars()).resolves.toEqual(new Set(['work', 'home']));
    await waitFor(() => expect(h.replanned).toBe(replans));

    stored.refusal = { code: 'internal', message: 'the disk is full' };
    act(() => result.current.show('calendars', ['work'], true));
    expect([...result.current.calendars.ids]).toEqual(['work', 'holidays']);
    await waitFor(() =>
      expect(h.said).toEqual(['dialogs.settings.notSaved the disk is full']),
    );
    expect([...result.current.calendars.ids]).toEqual(['holidays']);
    expect(h.replanned).toBe(replans);
  });
});

it('keeps the hidden calendars of the phone in one set until they are others', async () => {
  const { useHiddenCalendars, useShow } = (await import(/* @vite-ignore */ PHONE)) as {
    useHiddenCalendars: () => ReadonlySet<string>;
    useShow: () => (kind: string, ids: string[], shown: boolean) => void;
  };
  stored.visibility.calendars = { home: false };
  const { result } = renderHook(() => ({ hidden: useHiddenCalendars(), show: useShow() }));
  await waitFor(() => expect([...result.current.hidden]).toEqual(['home']));
  const { hidden } = result.current;
  act(() => result.current.show('tasks', ['chores'], false));
  await waitFor(() => expect(stored.visibility.tasks).toEqual({ chores: false }));
  expect(result.current.hidden).toBe(hidden);
  act(() => result.current.show('calendars', ['work'], false));
  expect([...result.current.hidden]).toEqual(['home', 'work']);
});
