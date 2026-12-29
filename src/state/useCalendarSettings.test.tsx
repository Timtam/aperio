import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';

import { settingsHost, stored } from '../testing/settingsHost';

/** What both apps show of a calendar's settings, the signatures and the sounds, and what
 *  they say where a change is not stored. */

const h = vi.hoisted(() => ({ said: [] as string[], pushed: 0 }));
const say = vi.hoisted(() => (text: string) => void h.said.push(text));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => say }));
vi.mock('../../mobile/src/a11y/said', () => ({ sayAfterFocusMoveEverywhere: say }));
vi.mock('../../mobile/src/api/syncTriggers', () => ({
  scheduleBackgroundPush: () => void (h.pushed += 1),
}));
const translated = vi.hoisted(() => {
  const t = (key: string, slots?: object) => [key, ...Object.values(slots ?? {})].join(' ');
  return { useTranslation: () => ({ t }) };
});
vi.mock('react-i18next', async (original) => ({ ...(await original<object>()), ...translated }));
vi.mock('../../mobile/node_modules/react-i18next', () => translated);

const PHONE = '../../mobile/src/state/useCalendarSettings';

beforeEach(() => {
  h.said = [];
  h.pushed = 0;
});

describe.each([
  ['the desktop', './useCalendarSettings', 0],
  ['the phone', PHONE, 1],
])('the settings of a calendar on %s', (_, path, pushes) => {
  const hooks = async () =>
    (await import(/* @vite-ignore */ path)) as typeof import('./useCalendarSettings');

  it('show a change at once, everywhere, and one that is not stored no longer', async () => {
    const { useCalendarSettings, useSettingsOfCalendars, useSetForCalendar } = await hooks();
    stored.calendars.a = { reply_to: 'a@example.org' };
    const { result } = renderHook(() => ({
      one: useCalendarSettings('a'),
      none: useCalendarSettings(null),
      of: useSettingsOfCalendars(['a', 'b']),
      set: useSetForCalendar(),
    }));
    expect(result.current.one.loading).toBe(true);
    expect(result.current.none).toEqual({ value: undefined, loading: false });
    await waitFor(() => expect(result.current.of('b').loading).toBe(false));
    expect(result.current.one.value?.reply_to).toBe('a@example.org');

    act(() => result.current.set('a', { set: 'signature', to: 's1' }));
    expect(result.current.one.value?.signature).toBe('s1');
    expect(result.current.of('a').value?.signature).toBe('s1');
    await waitFor(() => expect(stored.calendars.a.signature).toBe('s1'));
    await waitFor(() => expect(h.pushed).toBe(pushes));
    expect(h.said).toEqual([]);

    stored.refusal = { code: 'internal', message: 'the disk is full' };
    act(() => result.current.set('a', { set: 'signature', to: null }));
    expect(result.current.one.value?.signature).toBeNull();
    await waitFor(() =>
      expect(h.said).toEqual(['dialogs.settings.notSaved the disk is full']),
    );
    expect(result.current.one.value?.signature).toBe('s1');
    expect(h.pushed).toBe(pushes);
  });

  it('stay on screen while another calendar joins them', async () => {
    const { useSettingsOfCalendars } = await hooks();
    const read = vi.spyOn(settingsHost, 'calendar_settings');
    const { result, rerender } = renderHook(({ ids }) => useSettingsOfCalendars(ids), {
      initialProps: { ids: ['a'] },
    });
    await waitFor(() => expect(result.current('a').loading).toBe(false));
    rerender({ ids: ['a', 'b'] });
    expect(result.current('a').loading).toBe(false);
    await waitFor(() => expect(result.current('b').loading).toBe(false));
    read.mockRestore();
  });

  it('name the signature of a calendar once both are known', async () => {
    const { useBoundSignature } = await hooks();
    stored.signatures = [{ id: 's1', name: 'Büro', body: 'Raum 12' }];
    stored.calendars = { a: { signature: 's1' }, b: { signature: 'deleted' } };
    const { result, rerender } = renderHook(({ id }) => useBoundSignature(id), {
      initialProps: { id: 'a' },
    });
    expect(result.current).toBeUndefined();
    await waitFor(() => expect(result.current?.name).toBe('Büro'));
    rerender({ id: 'b' });
    await waitFor(() => expect(result.current).toBeNull());
    rerender({ id: '' });
    expect(result.current).toBeNull();
  });

  it('keep a sound for what it belongs to', async () => {
    const { useSound } = await hooks();
    const silent = { source: { type: 'silent' as const }, volume: 50 };
    const { result } = renderHook(() => ({
      item: useSound({ of: 'item', id: 'x' }),
      all: useSound({ of: 'everything' }),
      unknown: useSound(null),
    }));
    await waitFor(() => expect(result.current.item.loading).toBe(false));
    expect(result.current.item.value).toBeNull();
    act(() => result.current.item.save(silent));
    expect(result.current.item.value).toEqual(silent);
    expect(result.current.all.value).toBeNull();
    await waitFor(() => expect(Object.values(stored.sounds)).toEqual([silent]));
    expect(result.current.unknown).toMatchObject({ value: null, loading: false });
    act(() => result.current.unknown.save(silent));
    expect(Object.values(stored.sounds)).toEqual([silent]);
  });
});
