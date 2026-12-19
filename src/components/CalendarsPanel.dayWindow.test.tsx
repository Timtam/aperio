import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { dayWindowEdit } from '@aperio/shared';

import { CalendarsPanel } from './CalendarsPanel';

/**
 * The visible hours: a start set past the end, or an end before the start,
 * keeps the time just chosen, moves the other edge half an hour beyond it and
 * says so. Which edge moves is the core's (`dayWindowEdit`, the phone asks the
 * same through `editDayWindow`); this pins that the panel asks it, follows its
 * answer and says the move.
 */

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));
// The real door, watched: the panel must ask it and follow its answer.
vi.mock('@aperio/shared', async (importOriginal) => {
  const real = await importOriginal<typeof import('@aperio/shared')>();
  return { ...real, dayWindowEdit: vi.fn(real.dayWindowEdit) };
});
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const SPY = vi.hoisted(() => ({
  windows: [] as [number, number][],
  said: [] as string[],
}));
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
vi.mock('../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({
    dayViewMode: 'grid',
    setDayViewMode: () => {},
    dayStartMin: 420,
    dayEndMin: 1080,
    setDayWindow: (start: number, end: number) => {
      SPY.windows.push([start, end]);
    },
  }),
}));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => {
    SPY.said.push(text);
  },
}));
vi.mock('./SoundPrefField', () => ({ SoundPrefField: () => null }));
vi.mock('./CalendarSignatureField', () => ({ CalendarSignatureField: () => null }));
vi.mock('./CalendarReplyToField', () => ({ CalendarReplyToField: () => null }));

afterEach(() => {
  vi.mocked(dayWindowEdit).mockClear();
  document.body.innerHTML = '';
  SPY.windows = [];
  SPY.said = [];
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

  it('keeps a start before the end and says nothing', () => {
    const { start } = panel();
    fireEvent.change(start, { target: { value: '480' } });
    expect(SPY.windows).toEqual([[480, 1080]]);
    expect(SPY.said).toEqual([]);
  });

  it('moves the end after a start set past it, and says where', () => {
    const { start } = panel();
    fireEvent.change(start, { target: { value: '1200' } });
    expect(SPY.windows).toEqual([[1200, 1230]]);
    expect(SPY.said).toHaveLength(1);
    expect(SPY.said[0]).toContain('20:30');
  });

  it("asks the core with the window and the edge, and follows its answer", () => {
    vi.mocked(dayWindowEdit).mockReturnValueOnce({ startMin: 600, endMin: 660, moved: 'end' });
    const { start } = panel();
    fireEvent.change(start, { target: { value: '480' } });
    expect(dayWindowEdit).toHaveBeenCalledWith(420, 1080, 'start', 480);
    expect(SPY.windows).toEqual([[600, 660]]);
    expect(SPY.said).toHaveLength(1);
    expect(SPY.said[0]).toContain('11:00');
  });

  it('moves the start before an end set onto it, and says where', () => {
    const { end } = panel();
    fireEvent.change(end, { target: { value: '420' } });
    expect(SPY.windows).toEqual([[390, 420]]);
    expect(SPY.said).toHaveLength(1);
    expect(SPY.said[0]).toContain('06:30');
  });
});
