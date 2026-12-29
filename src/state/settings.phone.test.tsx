import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  coreRule,
  installHost,
  readSettings,
  type SettingChange,
} from '@aperio/shared';

import { hostThat } from '../testing/host';
import { storedSettings } from '../testing/settings';

/**
 * What the phone says of a setting (`mobile/src/state/useSettings.ts`), and which
 * language it speaks (`mobile/src/settings/language.ts`). The phone has no test runner of
 * its own, so its modules run here.
 */

/** Through a path the type checker does not follow (see `moveActions.parity.test.ts`). */
const PHONE_HOOKS = '../../mobile/src/state/useSettings';
const PHONE_LANGUAGE = '../../mobile/src/settings/language';

const h = vi.hoisted(() => ({
  said: [] as string[],
  focused: true,
  spoken: 'de',
}));
const phone = vi.hoisted(() => ({
  reactNative: () => ({
    AccessibilityInfo: {
      announceForAccessibility: (text: string) => h.said.push(text),
      announceForAccessibilityWithOptions: (text: string) => h.said.push(text),
    },
    Platform: { OS: 'ios' },
  }),
  navigation: () => ({ useIsFocused: () => h.focused }),
  i18next: () => {
    const german = {
      t: (key: string, values?: Record<string, unknown>) =>
        [key, ...Object.values(values ?? {})].join(' '),
      i18n: { language: 'de' },
    };
    return { useTranslation: () => german, initReactI18next: { type: '3rdParty', init() {} } };
  },
}));
vi.mock('react-native', phone.reactNative);
vi.mock('../../mobile/node_modules/react-native', phone.reactNative);
vi.mock('@react-navigation/native', phone.navigation);
vi.mock('../../mobile/node_modules/@react-navigation/native', phone.navigation);
vi.mock('react-i18next', phone.i18next);
vi.mock('../../mobile/node_modules/react-i18next', phone.i18next);
vi.mock('../../mobile/i18n', () => ({
  default: {
    get language() {
      return h.spoken;
    },
    changeLanguage: async (to: string) => void (h.spoken = to),
  },
  detectSystemLanguage: () => 'en',
}));

interface PhoneHooks {
  useSetSetting: () => (change: SettingChange, done?: string) => void;
  useSayWhatWasBrought: () => void;
}
const hooks = async () => (await import(/* @vite-ignore */ PHONE_HOOKS)) as PhoneHooks;

const stored = { now: coreRule('unset_settings'), refuses: false };

beforeEach(async () => {
  Object.assign(h, { said: [], focused: true, spoken: 'de' });
  Object.assign(stored, { now: coreRule('unset_settings'), refuses: false });
  await storedSettings();
  installHost(
    hostThat({
      settings: () => stored.now,
      set_setting: ({ change }) => {
        if (stored.refuses) throw new Error('the disk is full');
        stored.now = coreRule('settings_with', stored.now, change);
        const end = { key: 'theEnd', slots: {} };
        return { settings: stored.now, besides: change.set === 'dayStartMin' ? [end] : [] };
      },
    }),
  );
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});
/** Long enough for a sentence that waits for the focus. */
const pass = () => act(async () => void (await vi.advanceTimersByTimeAsync(1_000)));

describe('a setting on the phone', () => {
  it('is said where its control does not show it', async () => {
    const { useSetSetting } = await hooks();
    const { result } = renderHook(() => useSetSetting());
    act(() => result.current({ set: 'weekNumbers', to: false }));
    await pass();
    expect(h.said).toEqual([]);
    act(() => result.current({ set: 'refreshMinutes', to: 30 }, 'every 30 minutes'));
    await pass();
    act(() => result.current({ set: 'dayStartMin', to: 600 }));
    await pass();
    expect(h.said).toEqual(['every 30 minutes', 'theEnd']);
  });

  it('says only the latest of what you set, and nothing once you left', async () => {
    const { useSetSetting } = await hooks();
    const { result, unmount } = renderHook(() => useSetSetting());
    act(() => result.current({ set: 'refreshMinutes', to: 30 }, 'every 30 minutes'));
    act(() => result.current({ set: 'refreshMinutes', to: 60 }, 'every hour'));
    await pass();
    expect(h.said).toEqual(['every hour']);
    act(() => result.current({ set: 'refreshMinutes', to: 5 }, 'every 5 minutes'));
    unmount();
    await pass();
    expect(h.said).toEqual(['every hour']);
  });

  it('says that it could not be stored, also once you left', async () => {
    stored.refuses = true;
    const { useSetSetting } = await hooks();
    const { result, unmount } = renderHook(() => useSetSetting());
    act(() => result.current({ set: 'weekNumbers', to: false }));
    unmount();
    await pass();
    expect(h.said).toEqual(['dialogs.settings.notSaved the disk is full']);
  });

  it('says what another device changed, on the page you are on', async () => {
    const { useSayWhatWasBrought } = await hooks();
    const { rerender } = renderHook(() => useSayWhatWasBrought());
    const elsewhere = async (weekNumbers: boolean) => {
      stored.now = { ...stored.now, weekNumbers };
      await act(readSettings);
    };
    await elsewhere(false);
    expect(h.said).toEqual(['dialogs.tasks.changedElsewhere']);
    h.focused = false;
    rerender();
    await elsewhere(true);
    h.focused = true;
    rerender();
    expect(h.said).toEqual(['dialogs.tasks.changedElsewhere']);
  });
});

describe('the language of the phone', () => {
  it('is the one you chose, the one of the device where you chose none', async () => {
    const { useChosenLanguage } = (await import(/* @vite-ignore */ PHONE_LANGUAGE)) as {
      useChosenLanguage: () => void;
    };
    const { unmount } = renderHook(() => useChosenLanguage());
    await pass();
    expect(h.spoken).toBe('en');
    stored.now = { ...stored.now, language: 'de' };
    await act(readSettings);
    await pass();
    expect(h.spoken).toBe('de');
    unmount();
    stored.now = { ...stored.now, language: 'en' };
    await act(readSettings);
    await pass();
    expect(h.spoken).toBe('de');
  });
});
