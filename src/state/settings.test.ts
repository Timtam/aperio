import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  changeSetting,
  coreRule,
  followSettings,
  hostTold,
  installHost,
  onSettings,
  readSettings,
  settingChoices,
  settingsBrought,
  settingsKnown,
  settingsNow,
  settingsOfList,
  settingsStored,
  type Settings,
} from '@aperio/shared';

import { hostThat } from '../testing/host';

/** What you set, in the one place both apps keep it (`shared/settings.ts`). */

const unset = coreRule('unset_settings');
const host = {
  stored: unset,
  refuses: false,
  /** Answers held back, to be let go by the test. */
  held: null as Promise<void> | null,
};

beforeEach(async () => {
  host.stored = unset;
  host.refuses = false;
  host.held = null;
  installHost(
    hostThat({
      settings: () => {
        if (host.refuses) throw new Error('the database is locked');
        return host.stored;
      },
      set_setting: async ({ change }) => {
        await host.held;
        if (host.refuses) throw new Error('the disk is full');
        host.stored = coreRule('settings_with', host.stored, change);
        return { settings: host.stored, besides: [] };
      },
    }),
  );
  await readSettings();
});
const stops: (() => void)[] = [];
afterEach(() => stops.splice(0).forEach((stop) => stop()));

const off = { set: 'weekNumbers', to: false } as const;

describe('what is set', () => {
  it('shows a change at once, and reckons with it once it is stored', async () => {
    const before = settingsNow();
    expect(before.weekNumbers).toBe(true);
    let letGo = () => {};
    host.held = new Promise((resolve) => (letGo = resolve));
    const stored = changeSetting(off);
    expect([settingsNow(), settingsStored()].map((it) => it.weekNumbers)).toEqual([false, true]);
    letGo();
    await stored;
    expect(settingsStored()).toBe(settingsNow());
    expect(settingsNow().weekNumbers).toBe(false);
  });

  it('keeps two changes made one right after the other', async () => {
    await Promise.all([changeSetting(off), changeSetting({ set: 'weekStartsOn', to: 0 })]);
    expect(host.stored).toMatchObject({ weekNumbers: false, weekStartsOn: 0 });
    expect(settingsNow()).toEqual(host.stored);
  });

  it('shows what is stored where a change is not', async () => {
    host.refuses = true;
    await expect(changeSetting(off)).rejects.toThrow('the disk is full');
    expect(settingsNow().weekNumbers).toBe(true);
  });

  it('is read again when another device changed something', async () => {
    const heard = vi.fn();
    stops.push(followSettings(), onSettings(heard));
    await readSettings();
    const [same, brought] = [settingsNow(), settingsBrought()];
    hostTold({ kind: 'settings', of: ['view.weekNumbers'] });
    await readSettings();
    // Nothing is another: nothing is drawn anew.
    expect(settingsNow()).toBe(same);
    expect(settingsBrought()).toBe(brought);

    host.stored = { ...unset, weekNumbers: false } as Settings;
    hostTold({ kind: 'settings', of: ['view.weekNumbers'] });
    await vi.waitFor(() => expect(settingsNow().weekNumbers).toBe(false));
    expect(settingsBrought()).toBe(brought + 1);
    expect(heard).toHaveBeenCalled();
  });

  it('stays as it was where it cannot be read', async () => {
    await changeSetting(off);
    host.refuses = true;
    await expect(readSettings()).rejects.toThrow('the database is locked');
    expect(settingsNow().weekNumbers).toBe(false);
    expect(settingsKnown()).toBe(true);
  });
});

describe('what the core says of it', () => {
  it('names a value that is not among those offered', () => {
    expect(settingChoices({ ...unset, refreshMinutes: 7 }).refreshMinutes).toContain(7);
  });

  it('knows what a list has of its own', () => {
    const own = { L1: { cascade: false } };
    const settings = { ...unset, listOverrides: own } as unknown as Settings;
    expect(settingsOfList(settings, 'L1').cascade).toBe(false);
    expect(settingsOfList(settings, 'L2').cascade).toBe(true);
  });
});
