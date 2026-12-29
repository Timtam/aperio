import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { coreRule, installHost, readSettings, type SettingChange, type Settings } from '@aperio/shared';

import { hostThat } from '../testing/host';
import { CalendarsPanel } from './CalendarsPanel';

/**
 * The visible hours: a start set past the end, or an end before the start, takes the
 * other edge along. Which one goes where is the core's to say; the panel shows it and
 * says it, as the select that was changed does not.
 */

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const said = vi.hoisted(() => [] as string[]);
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => ({
    getDefaultsFor: () => [],
    setDefaultsFor: () => {},
    hydrating: false,
  }),
}));
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({ calendars: [], accounts: [] }),
}));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => void said.push(text),
}));
vi.mock('./SoundPrefField', () => ({ SoundPrefField: () => null }));
vi.mock('./CalendarSignatureField', () => ({ CalendarSignatureField: () => null }));
vi.mock('./CalendarReplyToField', () => ({ CalendarReplyToField: () => null }));

const asked: SettingChange[] = [];
/** What the host answers beside the change, and whether it can keep it. */
const host = { besides: [] as { words: string }[], refuses: false };

beforeEach(async () => {
  let stored: Settings = { ...coreRule('unset_settings'), dayStartMin: 420, dayEndMin: 1080 };
  asked.length = 0;
  said.length = 0;
  host.besides = [];
  host.refuses = false;
  installHost(
    hostThat({
      settings: () => stored,
      set_setting: ({ change }) => {
        if (host.refuses) throw new Error('the disk is full');
        asked.push(change);
        stored = coreRule('settings_with', stored, change);
        return { settings: stored, besides: host.besides };
      },
    }),
  );
  await act(readSettings);
});

function panel() {
  render(
    <div id="app-root">
      <CalendarsPanel />
    </div>,
  );
  const [start, end] = screen
    .getAllByRole('combobox')
    .filter((el) => el.querySelector('option[value="1410"], option[value="1440"]'));
  return { start, end };
}

const choose = (select: HTMLElement, value: string) =>
  act(async () => void fireEvent.change(select, { target: { value } }));

describe('CalendarsPanel visible hours', () => {
  it('offers every half hour, 00:00 to 23:30 to start and 00:30 to 24:00 to end', () => {
    const { start, end } = panel();
    const values = (el: HTMLElement) =>
      [...el.querySelectorAll('option')].map((o) => o.textContent);
    expect(values(start)).toHaveLength(48);
    expect(values(start)[0]).toBe('00:00');
    expect(values(start).at(-1)).toBe('23:30');
    expect(values(end)).toHaveLength(48);
    expect(values(end)[0]).toBe('00:30');
    expect(values(end).at(-1)).toBe('24:00');
  });

  it('keeps a start before the end and says nothing', async () => {
    const { start, end } = panel();
    await choose(start, '480');
    expect(asked).toEqual([{ set: 'dayStartMin', to: 480 }]);
    expect(start).toHaveValue('480');
    expect(end).toHaveValue('1080');
    expect(said).toEqual([]);
  });

  it('shows the end that went along, and says what the host says of it', async () => {
    const { start, end } = panel();
    host.besides = [{ words: 'Das Ende ist jetzt 20:30 Uhr.' }];
    await choose(start, '1200');
    expect(end).toHaveValue('1230');
    expect(said).toEqual(['Das Ende ist jetzt 20:30 Uhr.']);
  });

  it('shows the hours as they were where they cannot be kept, and says why', async () => {
    const { start, end } = panel();
    host.refuses = true;
    await choose(end, '420');
    expect([start, end].map((select) => (select as HTMLSelectElement).value)).toEqual([
      '420',
      '1080',
    ]);
    expect(said).toHaveLength(1);
    expect(said[0]).toMatch(/^Die Einstellung konnte nicht gespeichert werden/);
  });
});
