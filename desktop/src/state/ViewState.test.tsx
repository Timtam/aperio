import { describe, expect, it, beforeEach } from 'vitest';
import { act, render, screen } from '@testing-library/react';

import { ViewStateProvider } from './ViewState';
import { useViewShortcuts, useViewState } from './viewStateContext';
import { storedSettings } from '../testing/settings';

function Probe() {
  useViewShortcuts();
  const v = useViewState();
  return (
    <div>
      <span data-testid="view">{v.view}</span>
      <span data-testid="anchor">{v.anchor.toISOString()}</span>
      <span data-testid="page-turn">{v.pageTurn}</span>
      <button type="button" onClick={() => v.setView('month')}>
        set-month
      </button>
      <button type="button" onClick={() => v.setAnchor(new Date(2026, 10, 5))}>
        set-anchor
      </button>
    </div>
  );
}

beforeEach(() => {
  localStorage.clear();
});

describe('ViewStateProvider', () => {
  it('defaults to the week view on first run', () => {
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    expect(screen.getByTestId('view').textContent).toBe('week');
  });

  it('reads a persisted view from localStorage', () => {
    localStorage.setItem(
      'aperio.view.v1',
      JSON.stringify({ view: 'agenda', anchor: '2026-01-15T00:00:00Z' }),
    );
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    expect(screen.getByTestId('view').textContent).toBe('agenda');
    expect(screen.getByTestId('anchor').textContent).toContain('2026-01-15');
  });

  it('ignores an invalid persisted view', () => {
    localStorage.setItem('aperio.view.v1', JSON.stringify({ view: 'galaxy' }));
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    expect(screen.getByTestId('view').textContent).toBe('week');
  });

  it('restores the last-opened day when start-on-today is off (default)', () => {
    localStorage.setItem(
      'aperio.view.v1',
      JSON.stringify({ anchor: '2020-03-10T00:00:00Z', startOnToday: false }),
    );
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    expect(screen.getByTestId('anchor').textContent).toContain('2020-03-10');
  });

  it('seeds today at launch when start-on-today is on, ignoring the saved day', () => {
    localStorage.setItem(
      'aperio.view.v1',
      JSON.stringify({ anchor: '2020-03-10T00:00:00Z', startOnToday: true }),
    );
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    // The stale saved day is discarded — the anchor is today, not 2020.
    // Compare LOCAL dates (the anchor is local midnight; a UTC-string compare
    // would drift a day in positive-offset zones).
    const iso = screen.getByTestId('anchor').textContent ?? '';
    expect(new Date(iso).toDateString()).toBe(new Date().toDateString());
  });

  it('hands start-on-today to the next launch, which cannot wait for the settings', async () => {
    await storedSettings({ startOnToday: true });
    const { unmount } = render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    act(() => screen.getByText('set-anchor').click());
    unmount();
    expect(JSON.parse(localStorage.getItem('aperio.view.v1') ?? '{}').startOnToday).toBe(true);
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    const shown = new Date(screen.getByTestId('anchor').textContent ?? '');
    expect(shown.toDateString()).toBe(new Date().toDateString());
  });
});

describe('useViewShortcuts', () => {
  function dispatch(key: string, opts: KeyboardEventInit = {}) {
    act(() => {
      window.dispatchEvent(
        new KeyboardEvent('keydown', {
          key,
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
          ...opts,
        }),
      );
    });
  }

  it('Ctrl+3 switches to month view', () => {
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    dispatch('3');
    expect(screen.getByTestId('view').textContent).toBe('month');
  });

  it('Ctrl+T jumps to today', () => {
    localStorage.setItem(
      'aperio.view.v1',
      JSON.stringify({ view: 'week', anchor: '2000-01-01T00:00:00Z' }),
    );
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    expect(screen.getByTestId('anchor').textContent).toContain('2000-01-01');
    dispatch('t');
    expect(screen.getByTestId('anchor').textContent).not.toContain('2000-01-01');
  });

  it('counts a page turn for Back, Today and Forward, and none for a step', () => {
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    const turns = () => screen.getByTestId('page-turn').textContent;
    expect(turns()).toBe('0');
    dispatch('ArrowRight');
    dispatch('ArrowLeft');
    dispatch('t');
    expect(turns()).toBe('3');
    // A day step in a grid sets the anchor directly: no page turn.
    act(() => screen.getByRole('button', { name: 'set-anchor' }).click());
    expect(turns()).toBe('3');
  });

  it('does not fire shortcuts inside form controls', () => {
    render(
      <ViewStateProvider>
        <Probe />
      </ViewStateProvider>,
    );
    const input = document.createElement('input');
    document.body.appendChild(input);
    input.focus();
    act(() => {
      input.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: '3',
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
    });
    expect(screen.getByTestId('view').textContent).toBe('week');
    input.remove();
  });

  it('starts with no calendar focus', () => {
    render(
      <ViewStateProvider>
        <FocusProbe />
      </ViewStateProvider>,
    );
    expect(screen.getByTestId('focused').textContent).toBe('none');
  });

  it('enterFocus / exitFocus toggle the focused calendar', () => {
    render(
      <ViewStateProvider>
        <FocusProbe />
      </ViewStateProvider>,
    );
    act(() => {
      screen.getByTestId('enter').click();
    });
    expect(screen.getByTestId('focused').textContent).toBe('cal-42');
    act(() => {
      screen.getByTestId('exit').click();
    });
    expect(screen.getByTestId('focused').textContent).toBe('none');
  });

  it('persists the focused calendar across remounts', () => {
    const { unmount } = render(
      <ViewStateProvider>
        <FocusProbe />
      </ViewStateProvider>,
    );
    act(() => {
      screen.getByTestId('enter').click();
    });
    unmount();
    render(
      <ViewStateProvider>
        <FocusProbe />
      </ViewStateProvider>,
    );
    expect(screen.getByTestId('focused').textContent).toBe('cal-42');
  });
});

function FocusProbe() {
  const v = useViewState();
  return (
    <div>
      <span data-testid="focused">{v.focusedCalendarId ?? 'none'}</span>
      <button
        type="button"
        data-testid="enter"
        onClick={() => v.enterFocus('cal-42')}
      >
        enter
      </button>
      <button type="button" data-testid="exit" onClick={() => v.exitFocus()}>
        exit
      </button>
    </div>
  );
}
