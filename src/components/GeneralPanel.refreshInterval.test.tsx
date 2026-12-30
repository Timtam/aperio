import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { coreRule, installHost, readSettings, type Settings } from '@aperio/shared';

import { hostThat } from '@aperio/shared/testing/host';
import { GeneralPanel } from './GeneralPanel';

/**
 * The one refresh interval under Allgemein (Toni, 2026-11-09): settable with
 * or without a sync target, its hint read with the field, and a change said
 * in words with the right plural.
 */

const h = vi.hoisted(() => ({ announce: vi.fn(), asked: [] as unknown[] }));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string) =>
    Promise.resolve(cmd === 'tray_available' || cmd === 'autostart_is_enabled' ? false : null),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('./NotificationShortcutSection', () => ({ NotificationShortcutSection: () => null }));

/** A host that fetches every so many minutes. */
async function every(refreshMinutes: number) {
  let stored: Settings = { ...coreRule('unset_settings'), refreshMinutes };
  installHost(
    hostThat({
      settings: () => stored,
      set_setting: ({ change }) => {
        h.asked.push(change);
        stored = coreRule('settings_with', stored, change);
        return { settings: stored, besides: [] };
      },
    }),
  );
  await act(readSettings);
}

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));

// Braces: a function returned from beforeEach runs as its teardown.
beforeEach(async () => {
  h.asked.length = 0;
  h.announce.mockClear();
  await every(5);
});

const field = () =>
  screen.getByRole('combobox', { name: /aktualisierungs-intervall|refresh interval/i }) as HTMLSelectElement;

describe('the refresh interval under Allgemein', () => {
  it('can be set without a sync target, and its hint is read with it', async () => {
    render(<GeneralPanel />);
    await settle();
    const select = field();
    expect(select.disabled).toBe(false);
    expect(select.value).toBe('5');
    const hint = document.getElementById(select.getAttribute('aria-describedby') ?? '');
    expect(hint?.textContent).toMatch(/Kalender, Aufgabenlisten und Kontakte|calendars, task lists and contacts/);
  });

  it('saves a change and says it, one minute in the singular', async () => {
    render(<GeneralPanel />);
    await settle();
    fireEvent.change(field(), { target: { value: '1' } });
    await settle();
    expect(h.asked).toEqual([{ set: 'refreshMinutes', to: 1 }]);
    expect(h.announce).toHaveBeenCalledWith(expect.stringMatching(/1 Minute gesetzt|1 minute\./));
  });

  it('shows a stored value that is no preset as it is', async () => {
    await every(7);
    render(<GeneralPanel />);
    await settle();
    expect(field().value).toBe('7');
  });
});
