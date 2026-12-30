import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { EventRepeat, EventRepeatChange, EventRepeatShown } from '@aperio/shared';

import '../i18n';
import { aRepeat, WEEKLY } from '@aperio/shared/testing/eventForm';
import { words } from '@aperio/shared/testing/removals';
import { RecurrenceSelector } from './RecurrenceSelector';

/**
 * The fields of a repeat on the page. What they offer and what a change makes of the rule is
 * tested in `cal_core::event_repeat`.
 */

afterEach(() => {
  document.body.innerHTML = '';
});

const SHOWN: EventRepeatShown = {
  frequencies: (['daily', 'weekly', 'monthly', 'yearly'] as const).map((frequency) => ({
    frequency,
    kept: true,
  })),
  interval: { most: 365, is_open: true, note: null },
  weekdays: null,
  days: [],
  days_note: null,
  ends: (['never', 'after', 'on_date'] as const).map((ends) => ({ ends, kept: true })),
};

function show(repeat: EventRepeat, more: Partial<EventRepeatShown> = {}, until = 'Ende-Datum') {
  const onChange = vi.fn<[EventRepeatChange], void>();
  const fields = (of: EventRepeat, shown: Partial<EventRepeatShown>) => (
    <RecurrenceSelector
      repeat={of}
      shown={{ ...SHOWN, ...shown }}
      untilLabel={until}
      onChange={onChange}
    />
  );
  const { rerender } = render(fields(repeat, more));
  return {
    onChange,
    becomes: (of: EventRepeat, shown: Partial<EventRepeatShown> = {}) =>
      rerender(fields(of, shown)),
  };
}
const interval = () => screen.getByRole<HTMLInputElement>('spinbutton');
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

describe('the interval of a repeat', () => {
  // Bound to the number, an emptied field was 1 again: changing 1 to 3 made it 13.
  it('can be emptied while it is typed, and is there again when it is left empty', () => {
    const { onChange } = show(WEEKLY);
    type(interval(), '');
    expect(interval().value).toBe('');
    expect(onChange).not.toHaveBeenCalled();
    type(interval(), '3');
    expect(onChange).toHaveBeenLastCalledWith({ change: 'interval', to: 3 });
    type(interval(), '');
    fireEvent.blur(interval());
    expect(interval().value).toBe('1');
  });

  it('is locked where the calendar keeps none', () => {
    show(aRepeat({ frequency: 'yearly' }), { interval: { most: 1, is_open: false, note: null } });
    expect(interval().disabled).toBe(true);
  });

  it('says why it can only become 1, and is locked then once it is left', () => {
    const [note] = words('Dieses Konto kann hier nur 1 speichern.');
    const yearly = aRepeat({ frequency: 'yearly', interval: 2 });
    const { becomes } = show(yearly, { interval: { most: 1, is_open: true, note } });
    expect(interval().value).toBe('2');
    expect(screen.getByText('Dieses Konto kann hier nur 1 speichern.')).toBeInTheDocument();
    act(() => interval().focus());
    becomes({ ...yearly, interval: 1 }, { interval: { most: 1, is_open: false, note: null } });
    // Disabled under the focus, it would drop the keyboard to the page.
    expect(interval().disabled).toBe(false);
    expect(document.activeElement).toBe(interval());
    // Another window and back: a disabled field could not take the focus again.
    fireEvent.blur(interval());
    expect(interval().disabled).toBe(false);
    act(() => interval().blur());
    expect(interval().disabled).toBe(true);
  });
});

describe('the days of a repeat', () => {
  it('are offered in words, and one the calendar does not keep says so', () => {
    const on = (nth: number) =>
      ({ month: null, falls: { on: 'weekday', nth, weekday: 'sunday' } }) as const;
    const [note] = words('Vom Konto dieses Kalenders nicht unterstützt.');
    const { onChange } = show(aRepeat({ frequency: 'monthly', day: on(5) }), {
      days: [
        { day: on(5), words: words('am fünften Sonntag'), is_chosen: true, kept: false },
        { day: on(-1), words: words('am letzten Sonntag'), is_chosen: false, kept: true },
      ],
      days_note: note,
    });
    const days = screen.getByRole<HTMLSelectElement>('combobox', { name: /^Wiederholen am/ });
    expect(days.selectedOptions[0]).toHaveTextContent('am fünften Sonntag');
    expect(days.selectedOptions[0].disabled).toBe(true);
    expect(screen.getByText('Vom Konto dieses Kalenders nicht unterstützt.')).toBeInTheDocument();
    const last = screen.getByRole<HTMLOptionElement>('option', { name: 'am letzten Sonntag' });
    type(days, last.value);
    expect(onChange).toHaveBeenLastCalledWith({ change: 'day', to: on(-1) });
  });
});

describe('the end of a repeat', () => {
  const UNTIL = aRepeat({ frequency: 'daily', ends: 'on_date', until: '2026-11-04' });
  const day = (name = 'Ende-Datum') => screen.getByLabelText<HTMLInputElement>(name);

  // The field says it is empty while a part of its date is not typed yet.
  it('stays while its date is typed, and is there again when it is left unfinished', () => {
    const { onChange } = show(UNTIL);
    type(day(), '');
    expect(day().value).toBe('');
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.blur(day());
    expect(day().value).toBe('2026-11-04');
    type(day(), '2026-12-31');
    expect(onChange).toHaveBeenLastCalledWith({ change: 'until', to: '2026-12-31' });
  });

  it('is named as the form says, for a clock that is not of this device', () => {
    show(UNTIL, {}, 'Ende-Datum (New York)');
    expect(day('Ende-Datum (New York)').value).toBe('2026-11-04');
  });
});
