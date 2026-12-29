import { useState } from 'react';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { PlacedReminder, ReminderKind, RemindersOf } from '@aperio/shared';

import { RemindersEditor } from './RemindersEditor';

// What a row offers and what a change makes of it is tested in the core
// (`cal_core::reminder_rows`): here is how the rows are shown and used.

vi.mock('./SoundPicker', () => ({ SoundPicker: () => <button type="button">Ton</button> }));
const announced = vi.hoisted(() => [] as string[]);
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => announced.push(message),
}));

beforeEach(() => {
  announced.length = 0;
});

const before = (minutes_before: number, attach = true): PlacedReminder => ({
  kind: { type: 'relative', minutes_before },
  sound: null,
  attach,
});

/** One that keeps what is before the start alone. */
const PLAIN = { account_id: 'acc-g', read_only: false };
const KEEPS_ALL = { ...PLAIN, reminder_capabilities: { after_start: true, before_end: true } };

const ofEvent = (
  all_day = false,
  calendar: Extract<RemindersOf, { of: 'event' }>['calendar'] = PLAIN,
): RemindersOf => ({ of: 'event', all_day, calendar, is_to_read: false });

let kept: PlacedReminder[] = [];

/** Fed its own changes back, as every form does. */
function Form({ start, of }: { start: PlacedReminder[]; of: RemindersOf }) {
  const [reminders, setReminders] = useState(start);
  kept = reminders;
  return <RemindersEditor value={reminders} onChange={setReminders} of={of} />;
}

const show = (start: PlacedReminder[], of: RemindersOf = ofEvent()) =>
  render(<Form start={start} of={of} />);

const field = (name: string) => screen.getByLabelText(name) as HTMLInputElement & HTMLSelectElement;
const type = (name: string, value: string) =>
  fireEvent.change(field(name), { target: { value } });
const chosen = (name: string) => field(name).selectedOptions[0].textContent;
const minutes = () => {
  const kind: ReminderKind = kept[0].kind;
  return 'minutes_before' in kind ? kind.minutes_before : null;
};

describe('RemindersEditor', () => {
  it('names the kinds of a row, and makes it another', () => {
    show([before(30)]);
    const names = Array.from(field('Typ').options, (option) => option.textContent);
    expect(names).toEqual(['Vor Beginn', 'Zu Beginn', 'Zu festem Zeitpunkt']);
    expect([field('Anzahl').value, chosen('Einheit')]).toEqual(['30', 'Minuten']);

    type('Typ', 'at_start');
    expect(minutes()).toBe(0);
    expect(screen.queryByLabelText('Anzahl')).toBeNull();
    type('Typ', 'before_start');
    expect(minutes()).toBe(15);
  });

  it('keeps the unit a number is typed in until the field is left', () => {
    show([before(15)]);
    type('Anzahl', '120');
    expect(minutes()).toBe(120);
    expect([field('Anzahl').value, chosen('Einheit')]).toEqual(['120', 'Minuten']);
    fireEvent.blur(field('Anzahl'));
    expect([field('Anzahl').value, chosen('Einheit')]).toEqual(['2', 'Stunden']);
    type('Einheit', 'days');
    expect(minutes()).toBe(2 * 1440);
  });

  it('can be emptied on the way to another number', () => {
    show([before(15)]);
    type('Anzahl', '');
    expect(field('Anzahl').value).toBe('');
    expect(minutes()).toBe(15);
    type('Anzahl', '7');
    expect(minutes()).toBe(7);
  });

  it('keeps the field for an own time while an hour passes through midnight', () => {
    // "0", then "8": midnight is the whole day for a moment, and so stored.
    show([before(900)], ofEvent(true));
    expect([chosen('Typ'), field('Anzahl Tage').value]).toEqual(['Tage vorher', '1']);
    expect(field('Eigene Uhrzeit').value).toBe('09:00');
    act(() => field('Eigene Uhrzeit').focus());
    type('Eigene Uhrzeit', '00:00');
    expect(minutes()).toBe(1440);
    expect(field('Eigene Uhrzeit').value).toBe('00:00');
    type('Eigene Uhrzeit', '08:00');
    expect(minutes()).toBe(1440 - 480);

    type('Eigene Uhrzeit', '00:00');
    act(() => field('Typ').focus());
    expect(screen.queryByLabelText('Eigene Uhrzeit')).toBeNull();
    expect(chosen('Uhrzeit')).toBe('Zur Tagesstart-Uhrzeit');
  });

  it('keeps the choice of a time as long as it has the focus', () => {
    // At 09:00 on the day itself, in a calendar that keeps nothing after the start: it is
    // only offered because the row has a time.
    show([before(-540)], ofEvent(true));
    act(() => field('Uhrzeit').focus());
    type('Uhrzeit', 'day_start');
    expect(minutes()).toBe(0);
    expect(field('Uhrzeit')).toHaveFocus();
    act(() => field('Typ').focus());
    expect(screen.queryByLabelText('Uhrzeit')).toBeNull();
  });

  it('sets a fixed moment on the clock of the device', () => {
    show([before(15)]);
    type('Typ', 'moment');
    expect(field('Datum und Uhrzeit').value).toMatch(/^\d{4}-\d\d-\d\dT\d\d:00$/);
    type('Datum und Uhrzeit', '2026-12-24T18:30');
    expect(field('Datum und Uhrzeit').value).toBe('2026-12-24T18:30');
    const at = new Date(2026, 11, 24, 18, 30).toISOString();
    const { kind } = kept[0];
    expect(kind.type === 'absolute' && new Date(kind.at).toISOString()).toBe(at);
  });

  it('asks where it is kept, and offers more for one that stays in Aperio', () => {
    show([before(15)]);
    expect(chosen('Gilt')).toBe('An diesem Termin');
    type('Gilt', 'local');
    expect(kept[0].attach).toBe(false);
    expect(field('Typ').textContent).toContain('Nach Beginn');
  });

  it('says of one sent by mail when it comes, and offers no sound for it', () => {
    show([{ kind: { type: 'email', minutes_before: 30 }, sound: null, attach: true }]);
    expect(chosen('Typ')).toBe('Per E-Mail: 30 Minuten vor Beginn');
    expect(screen.queryByLabelText('Anzahl')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Ton' })).toBeNull();
    type('Typ', 'before_start');
    expect(minutes()).toBe(15);
    expect(screen.getByRole('button', { name: 'Ton' })).toBeInTheDocument();
  });

  it('adds a row, and leaves the focus on a button that stays when one goes', async () => {
    show([], { of: 'task' });
    expect(screen.getByText('Keine Erinnerungen gesetzt.')).toBeInTheDocument();
    const add = screen.getByRole('button', { name: 'Erinnerung hinzufügen' });
    fireEvent.click(add);
    fireEvent.click(add);
    expect(screen.getAllByRole('group', { name: /^Erinnerung \d$/ })).toHaveLength(2);
    fireEvent.change(screen.getAllByLabelText('Anzahl')[0], { target: { value: '99' } });

    const remove = screen.getByRole('button', { name: 'Erinnerung 1 entfernen' });
    remove.focus();
    fireEvent.click(remove);
    expect(announced).toEqual(['Erinnerung 1 entfernt.']);
    await waitFor(() => expect(add).toHaveFocus());
    // What was typed into it is gone with it.
    expect(field('Anzahl').value).toBe('15');
  });

  it('shows to read what a calendar brought that can only be read', () => {
    const of: RemindersOf = {
      of: 'event',
      all_day: false,
      calendar: { ...KEEPS_ALL, read_only: true },
      is_to_read: true,
    };
    show([before(15), before(5, false)], of);
    const brought = field('Erinnerung 1 vom Kalender');
    expect([brought.value, brought.readOnly]).toEqual(['15 Minuten vor Beginn', true]);
    expect(screen.getAllByLabelText('Typ')).toHaveLength(1);
    type('Anzahl', '10');
    expect(kept).toEqual([before(15), before(10, false)]);
  });

  it('offers nothing where Aperio never reminds you', () => {
    show([], ofEvent(false, { ...PLAIN, is_on_device: true }));
    expect(screen.getByText(/^Aperio erinnert nicht an Termine/)).toBeInTheDocument();
    expect(screen.queryByText('Keine Erinnerungen gesetzt.')).toBeNull();
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('says what the choice of a place means for a calendar', () => {
    show([before(15, false)], { of: 'calendar', calendar: PLAIN });
    expect(screen.getByText(/^„Gilt“ wählt/)).toBeInTheDocument();
    expect(chosen('Gilt')).toBe('Nur in Aperio');
  });
});
