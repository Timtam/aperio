import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import { DEFAULT_RECURRENCE_CAPABILITIES } from '@aperio/shared';

import type { RecurrenceCapabilities } from '../api/types';
import { RecurrenceSelector } from './RecurrenceSelector';
// Side-effect import initialises the shared i18next instance so the labels
// resolve the dialogs.event.recurrence.* keys.
import '../i18n';

afterEach(() => {
  document.body.innerHTML = '';
});

// The interval field must let the user CLEAR it mid-edit. Binding straight to
// the number snapped an emptied field back to 1 — so changing "1" to "3" meant
// typing "3" onto the front ("13") and only then deleting the "1", which
// silently produced "every 13 weeks". The draft-text state fixes that.
describe('RecurrenceSelector interval field', () => {
  const renderSel = (onChange = vi.fn()) => {
    render(
      <RecurrenceSelector
        value="FREQ=WEEKLY;INTERVAL=1"
        onChange={onChange}
        startDay="2026-01-07"
      />,
    );
    return onChange;
  };

  const intervalInput = () => screen.getByRole('spinbutton') as HTMLInputElement;

  it('can be cleared to empty without snapping back to 1', () => {
    renderSel();
    const input = intervalInput();
    expect(input.value).toBe('1');
    fireEvent.change(input, { target: { value: '' } });
    // The field stays empty for the user to type the new number — it does NOT
    // reset to "1".
    expect(input.value).toBe('');
  });

  it('emits the new interval once a valid number is typed', () => {
    const onChange = renderSel();
    const input = intervalInput();
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.change(input, { target: { value: '3' } });
    expect(input.value).toBe('3');
    // The last emitted rule carries INTERVAL=3 (not 13, not 1).
    const last = onChange.mock.calls.at(-1)?.[0] as string;
    expect(last).toContain('INTERVAL=3');
  });

  it('restores the last valid value on blur when left empty', () => {
    renderSel();
    const input = intervalInput();
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.blur(input);
    expect(input.value).toBe('1');
  });
});

describe('RecurrenceSelector interval in a calendar that stores less', () => {
  const renderIn = (value: string, caps: Partial<RecurrenceCapabilities>) => {
    const onChange = vi.fn();
    render(
      <RecurrenceSelector
        value={value}
        onChange={onChange}
        startDay="2026-01-07"
        capabilities={{ ...DEFAULT_RECURRENCE_CAPABILITIES, ...caps }}
      />,
    );
    return onChange;
  };
  const interval = () => screen.getByRole('spinbutton') as HTMLInputElement;
  const friday = () => screen.getAllByRole('checkbox')[4]!;

  const EXCHANGE: Partial<RecurrenceCapabilities> = {
    interval_frequencies: ['daily', 'weekly', 'monthly'],
    fifth_weekday: false,
  };

  it('is locked at 1 where the frequency goes without an interval (Exchange, yearly)', () => {
    renderIn('FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=7', EXCHANGE);
    expect(interval().value).toBe('1');
    expect(interval().disabled).toBe(true);
  });

  // Brought along from a calendar that takes it. Shown as a locked 1, the save
  // refused "every two years" under a field that read "every year".
  it('shows an interval the calendar cannot store, and lets it be set to 1', () => {
    const onChange = vi.fn();
    const Held = () => {
      const [value, setValue] = useState<string | null>(
        'FREQ=YEARLY;INTERVAL=2;BYMONTH=1;BYMONTHDAY=7',
      );
      return (
        <RecurrenceSelector
          value={value}
          onChange={(next) => {
            onChange(next);
            setValue(next);
          }}
          startDay="2026-01-07"
          capabilities={{ ...DEFAULT_RECURRENCE_CAPABILITIES, ...EXCHANGE }}
        />
      );
    };
    render(<Held />);
    expect(interval().value).toBe('2');
    expect(interval().disabled).toBe(false);
    expect(screen.getByText('Dieses Konto kann hier nur 1 speichern.')).toBeTruthy();
    act(() => interval().focus());
    fireEvent.change(interval(), { target: { value: '1' } });
    expect(onChange).toHaveBeenLastCalledWith('FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=7');
    // Locked only once it is left: the focus stays where it is.
    expect(interval().disabled).toBe(false);
    expect(document.activeElement).toBe(interval());
    // Switching to another window and back: the field is blurred, but gets
    // the focus back, which it could not take while disabled.
    fireEvent.blur(interval());
    expect(interval().disabled).toBe(false);
    act(() => interval().blur());
    expect(interval().disabled).toBe(true);
  });

  // In a closed list each arrow key chooses: passing over "yearly" must not
  // make "every two months" monthly.
  it('drops the interval yearly goes without, and gives it back to monthly', () => {
    const written: (string | null)[] = [];
    const Held = () => {
      const [value, setValue] = useState<string | null>('FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=7');
      return (
        <RecurrenceSelector
          value={value}
          onChange={(next) => {
            written.push(next);
            setValue(next);
          }}
          startDay="2026-01-07"
          capabilities={{ ...DEFAULT_RECURRENCE_CAPABILITIES, ...EXCHANGE }}
        />
      );
    };
    render(<Held />);
    const choose = (freq: string) =>
      fireEvent.change(screen.getAllByRole('combobox')[0]!, { target: { value: freq } });
    choose('YEARLY');
    expect(interval().value).toBe('1');
    expect(written.at(-1)).not.toContain('INTERVAL');
    choose('MONTHLY');
    expect(interval().value).toBe('2');
    expect(written.at(-1)).toContain('FREQ=MONTHLY;INTERVAL=2');

    // An interval set to 1 stays 1.
    fireEvent.change(interval(), { target: { value: '1' } });
    choose('YEARLY');
    choose('WEEKLY');
    expect(interval().value).toBe('1');

    // Another change in between: yearly was meant.
    fireEvent.change(interval(), { target: { value: '3' } });
    choose('YEARLY');
    fireEvent.change(screen.getAllByRole('combobox').at(-1)!, { target: { value: 'COUNT' } });
    choose('MONTHLY');
    expect(written.at(-1)).toContain('FREQ=MONTHLY');
    expect(written.at(-1)).not.toContain('INTERVAL');
  });

  it('offers the last Sunday, not the fifth, and says so where the rule holds the fifth', () => {
    const repeatOn = () =>
      screen
        .getAllByRole('combobox')
        .find((el) => el.querySelector('option[value="nth"]') !== null) as HTMLSelectElement;
    const option = (key: string) =>
      repeatOn().querySelector(`option[value="${key}"]`) as HTMLOptionElement;
    const renderOn = (
      value: string,
      caps: Partial<RecurrenceCapabilities>,
      // The fifth Sunday of the month.
      startDay = '2026-11-29',
    ) =>
      render(
        <RecurrenceSelector
          value={value}
          onChange={vi.fn()}
          startDay={startDay}
          capabilities={{ ...DEFAULT_RECURRENCE_CAPABILITIES, ...caps }}
        />,
      );
    const hint = () => screen.queryByText('Vom Konto dieses Kalenders nicht unterstützt.');

    const last = renderOn('FREQ=MONTHLY;BYDAY=-1SU', EXCHANGE);
    expect(option('nth').disabled).toBe(true);
    expect(option('last').disabled).toBe(false);
    expect(hint()).toBeNull();
    last.unmount();

    const fifth = renderOn('FREQ=MONTHLY;BYDAY=5SU', EXCHANGE);
    expect(repeatOn().value).toBe('nth');
    expect(hint()).not.toBeNull();
    fifth.unmount();

    // The start moved to the third Sunday; the rule still names the fifth.
    const moved = renderOn('FREQ=MONTHLY;BYDAY=5SU', EXCHANGE, '2026-11-15');
    expect(hint()).not.toBeNull();
    moved.unmount();

    // And the other way round: the third Sunday, from the fifth's date.
    const third = renderOn('FREQ=MONTHLY;BYDAY=3SU', EXCHANGE);
    expect(hint()).toBeNull();
    third.unmount();

    renderOn('FREQ=MONTHLY;BYDAY=5SU', {});
    expect(option('nth').disabled).toBe(false);
    expect(hint()).toBeNull();
  });

  it('keeps the interval of a rule that cannot go there at all, on screen and in the next edit', () => {
    // Chosen for another calendar, then switched to one that takes no series
    // (the phone's own): the interval read "1", and the next edit wrote it.
    const onChange = renderIn('FREQ=WEEKLY;INTERVAL=2;BYDAY=WE', {
      frequencies: [],
      interval_frequencies: [],
    });
    expect(interval().value).toBe('2');
    expect(interval().disabled).toBe(true);
    fireEvent.click(friday());
    expect(onChange).toHaveBeenLastCalledWith('FREQ=WEEKLY;INTERVAL=2;BYDAY=WE,FR');
  });
});

// Choosing "until a date" wrote no end while the field had no date, so the
// rule read back as "never" and the control jumped back at once.
describe('RecurrenceSelector end', () => {
  it('stays on "until a date" when chosen, starting on the tenth occurrence', () => {
    const onChange = vi.fn();
    render(<RecurrenceSelector value="FREQ=DAILY" onChange={onChange} startDay="2026-11-02" />);
    const endSelect = screen
      .getAllByRole('combobox')
      .find((el) => el.querySelector('option[value="UNTIL"]') !== null) as HTMLSelectElement;
    fireEvent.change(endSelect, { target: { value: 'UNTIL' } });
    expect(onChange).toHaveBeenLastCalledWith('FREQ=DAILY;UNTIL=20261111T235959Z');
  });
});

// WebView2 reports '' while a date input's segments name no date (a segment
// cleared, an invalid day on the way to another month). Bound to the rule,
// that wrote no end: the control read "never" and the field vanished under
// the keyboard focus.
describe('RecurrenceSelector end date', () => {
  const renderEnd = (onChange = vi.fn()) => {
    render(
      <RecurrenceSelector
        value="FREQ=DAILY;UNTIL=20261104T235958Z"
        onChange={onChange}
        startDay="2026-11-01"
      />,
    );
    return onChange;
  };
  const dateInput = () => document.querySelector('input[type="date"]') as HTMLInputElement;

  it('keeps the end and the field while the date is unfinished', () => {
    const onChange = renderEnd();
    fireEvent.change(dateInput(), { target: { value: '' } });
    expect(onChange).not.toHaveBeenCalled();
    expect(dateInput()).not.toBeNull();
    expect(dateInput().value).toBe('');
  });

  it('writes a whole date once it stands there', () => {
    const onChange = renderEnd();
    fireEvent.change(dateInput(), { target: { value: '' } });
    fireEvent.change(dateInput(), { target: { value: '2026-12-31' } });
    expect(onChange).toHaveBeenLastCalledWith('FREQ=DAILY;UNTIL=20261231T235959Z');
  });

  it('shows the end again when left unfinished', () => {
    renderEnd();
    fireEvent.change(dateInput(), { target: { value: '' } });
    fireEvent.blur(dateInput());
    expect(dateInput().value).toBe('2026-11-04');
  });
});

// Stage 12, part 3: a stored series' end field reads and writes its day on the
// series' clock (DESIGN-series-time-zone.md, 140a-142a), and says which clock.
describe("RecurrenceSelector end on a stored series' clock", () => {
  const NY = {
    start: '2026-11-03T00:00:00Z',
    allDay: false,
    tzid: 'America/New_York',
    deviceZone: 'Europe/Berlin',
  };
  const NO_START = { ...NY, start: '' };
  const VALUE = 'FREQ=DAILY;UNTIL=20261111T045959Z';

  it('names the clock and shows the day the end reaches there', () => {
    render(
      <RecurrenceSelector value={VALUE} onChange={vi.fn()} startDay="2026-11-02" endFacts={NY} clockName="New York" />,
    );
    const input = screen.getByLabelText('Ende-Datum (New York)') as HTMLInputElement;
    expect(input.value).toBe('2026-11-10');
  });

  it('keeps the plain label where the fields stand on the device clock', () => {
    render(<RecurrenceSelector value={VALUE} onChange={vi.fn()} startDay="2026-11-02" endFacts={NY} />);
    expect((screen.getByLabelText('Ende-Datum') as HTMLInputElement).value).toBe('2026-11-10');
  });

  it("spells a typed day on the series' clock", () => {
    const onChange = vi.fn();
    render(
      <RecurrenceSelector value={VALUE} onChange={onChange} startDay="2026-11-02" endFacts={NY} clockName="New York" />,
    );
    fireEvent.change(screen.getByLabelText('Ende-Datum (New York)'), { target: { value: '2026-11-12' } });
    expect(onChange).toHaveBeenLastCalledWith('FREQ=DAILY;UNTIL=20261113T045959Z');
  });

  it('writes nothing and says so where the day cannot be spelled (D6)', () => {
    const onChange = vi.fn();
    render(<RecurrenceSelector value={VALUE} onChange={onChange} startDay="2026-11-02" endFacts={NO_START} />);
    fireEvent.change(screen.getByLabelText('Ende-Datum'), { target: { value: '2026-11-12' } });
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByText(/^Das Ende-Datum lässt sich auf diesem Gerät nicht schreiben\. /)).toBeTruthy();
  });

  it('says a refused day aloud once, where the focus stays in the field', () => {
    const announce = vi.fn();
    render(
      <RecurrenceSelector
        value={VALUE}
        onChange={vi.fn()}
        startDay="2026-11-02"
        endFacts={NO_START}
        announce={announce}
      />,
    );
    fireEvent.change(screen.getByLabelText('Ende-Datum'), { target: { value: '2026-11-12' } });
    expect(announce).toHaveBeenCalledTimes(1);
    expect(announce).toHaveBeenCalledWith(
      expect.stringMatching(/^Das Ende-Datum lässt sich auf diesem Gerät nicht schreiben\. /),
    );
  });

  it('shows and says why "Bis Datum" is refused, with the end select still on "Nie"', () => {
    const onChange = vi.fn();
    const announce = vi.fn();
    render(
      <RecurrenceSelector
        value="FREQ=DAILY"
        onChange={onChange}
        startDay="2026-11-02"
        endFacts={NO_START}
        announce={announce}
      />,
    );
    const end = screen.getByRole('combobox', { name: /^ende$/i }) as HTMLSelectElement;
    fireEvent.change(end, { target: { value: 'UNTIL' } });
    expect(onChange).not.toHaveBeenCalled();
    expect(end.value).toBe('NEVER');
    expect(screen.getByText(/^Das Ende-Datum lässt sich auf diesem Gerät nicht schreiben\. /)).toBeTruthy();
    expect(announce).toHaveBeenCalledTimes(1);
  });
});
