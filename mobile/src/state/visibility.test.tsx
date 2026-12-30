import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { readHiddenCalendars } from '@aperio/shared';

import { stored } from '@aperio/shared/testing/settingsHost';

import { useHiddenCalendars, useShow, useShown } from './visibility';

/** What the app shows of the calendars, task lists and address books, and what becomes of
 *  a choice. */

const h = vi.hoisted(() => ({ said: [] as string[] }));
const say = vi.hoisted(() => (text: string) => void h.said.push(text));
vi.mock('../a11y/said', () => ({ sayAfterFocusMoveEverywhere: say }));
const translated = vi.hoisted(() => {
  const t = (key: string, slots?: object) => [key, ...Object.values(slots ?? {})].join(' ');
  return { useTranslation: () => ({ t }) };
});
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));

const CALENDARS = [{ id: 'work' }, { id: 'home' }, { id: 'holidays', read_only: true }];
const BOOKS = [{ id: 'friends' }, { id: 'everybody', read_only: true }];

beforeEach(() => {
  h.said = [];
});

describe('what is shown', () => {
  it('is all but what you hid, and a directory once you show it', async () => {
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
  });

  it('changes at once, and back where that is not stored', async () => {
    const { result } = renderHook(() => ({
      calendars: useShown('calendars', CALENDARS),
      show: useShow(),
    }));
    await waitFor(() => expect(result.current.calendars.known).toBe(true));
    act(() => result.current.show('calendars', ['work', 'home'], false));
    expect([...result.current.calendars.ids]).toEqual(['holidays']);
    await expect(readHiddenCalendars()).resolves.toEqual(new Set(['work', 'home']));

    stored.refusal = { code: 'internal', message: 'the disk is full' };
    act(() => result.current.show('calendars', ['work'], true));
    expect([...result.current.calendars.ids]).toEqual(['work', 'holidays']);
    await waitFor(() =>
      expect(h.said).toEqual(['dialogs.settings.notSaved the disk is full']),
    );
    expect([...result.current.calendars.ids]).toEqual(['holidays']);
  });
});

it('keeps the hidden calendars in one set until they are others', async () => {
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
