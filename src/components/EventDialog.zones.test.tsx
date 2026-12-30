import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { CalendarEvent } from '../api/types';
import { button, field, showEditor } from '../testing/eventDialog';
import { aForm, aMonday, anEditor, stored } from '@aperio/shared/testing/eventForm';

/**
 * Choosing a time zone on the page (DESIGN-event-time-zone.md, stage 2): the picker over the
 * form, what the choice asks once the picker is gone, what is said of it with the focus back
 * on the button, and why there is no picker while a choice has to wait. What a zone does to
 * an event is tested in `cal_core::event_form`.
 */

const h = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
beforeEach(() => {
  h.invoke.mockImplementation(async (command: string) =>
    ['list_accounts', 'guest_offers'].includes(command) ? [] : null,
  );
});
afterEach(() => {
  document.body.innerHTML = '';
});

/** Half past eleven in the evening on UTC, which is the next day in Berlin. */
const LATE: CalendarEvent = aMonday({
  start: '2026-11-22T23:30:00Z',
  end: '2026-11-23T00:30:00Z',
  tzid: null,
  end_tzid: null,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE', exceptions: [] } as CalendarEvent['recurrence'],
});

function openLate() {
  const utc = { kind: 'zone', tzid: null } as const;
  const { times, repeat } = aForm(LATE);
  const form = {
    times: {
      start: { ...times.start, date: '2026-11-22', time: '23:30' },
      end: { ...times.end, date: '2026-11-23', time: '00:30' },
      start_clock: utc,
      end_clock: utc,
    },
    repeat: {
      ...repeat,
      rrule: 'FREQ=WEEKLY;BYDAY=SU,WE',
      frequency: 'weekly' as const,
      weekdays: ['wednesday' as const, 'sunday' as const],
    },
  };
  return showEditor(anEditor(LATE, { on: stored(LATE), form }));
}

/** Choose the zone the search finds in the picker of `edge`. */
async function pick(edge: 'Beginn' | 'Ende', zone: string) {
  const opener = button(new RegExp(`^Zeitzone ${edge}: `));
  opener.focus();
  fireEvent.click(opener);
  const picker = await screen.findByRole('dialog', { name: `Zeitzone ${edge}` });
  const search = within(picker).getByRole('combobox');
  expect(document.activeElement).toBe(search);
  fireEvent.change(search, { target: { value: zone } });
  fireEvent.keyDown(search, { key: 'ArrowDown' });
  fireEvent.keyDown(search, { key: 'Enter' });
}

describe('choosing a time zone', () => {
  it('is said once the focus is back on its button, with where the other one went', async () => {
    const told = await showEditor(anEditor());
    await pick('Beginn', 'New York');
    await waitFor(() => expect(told.announced).toHaveLength(1));
    expect(told.announced[0]).toMatch(
      /^Zeitzone Beginn: New York\. Zeitzone Ende ebenfalls New York\. /,
    );
    const zone = button(/^Zeitzone Beginn: New York/);
    expect(document.activeElement).toBe(zone);
    // Its moment stays.
    expect(field('Startzeit (New York)').value).toBe('03:00');
  });

  it('changes nothing where the picker is only closed', async () => {
    const told = await showEditor(anEditor());
    const zone = button(/^Zeitzone Ende: /);
    zone.focus();
    fireEvent.click(zone);
    const picker = await screen.findByRole('dialog', { name: 'Zeitzone Ende' });
    fireEvent.keyDown(within(picker).getByRole('combobox'), { key: 'Escape' });
    await waitFor(() => expect(document.activeElement).toBe(zone));
    expect(screen.queryByRole('dialog', { name: 'Zeitzone Ende' })).toBeNull();
    expect(told).toMatchObject({ closed: 0, announced: [] });
  });

  it('asks which days count, once the picker is gone, and stays as it was after a No', async () => {
    const told = await openLate();
    await pick('Beginn', 'Berlin');
    const question = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
    expect(screen.queryByRole('dialog', { name: 'Zeitzone Beginn' })).toBeNull();
    const [safe] = within(question)
      .getAllByRole('button')
      .filter((one) => one.textContent === 'Zeitzone nicht ändern');
    await waitFor(() => expect(document.activeElement).toBe(safe));
    fireEvent.click(safe);
    const zone = button(/^Zeitzone Beginn: UTC/);
    await waitFor(() => expect(document.activeElement).toBe(zone));
    await waitFor(() => expect(told.announced).toHaveLength(1));
    expect(told.announced[0]).toMatch(/^Zeitzone Beginn nicht geändert: UTC/);
    expect(field('Startzeit (UTC)').value).toBe('23:30');
  });

  it('takes the days answered, and says all of it in one announcement', async () => {
    const told = await openLate();
    await pick('Beginn', 'Berlin');
    const question = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
    const days = within(question)
      .getAllByRole('button')
      .find((one) => /Montag/.test(one.textContent ?? ''));
    fireEvent.click(days!);
    await waitFor(() => expect(told.announced).toHaveLength(1));
    expect(told.announced[0]).toMatch(/^Zeitzone Beginn: Berlin\. .*Montag/);
    expect(field('Startzeit').value).toBe('00:30');
    expect(document.activeElement).toBe(button(/^Zeitzone Beginn: Berlin/));
  });

  it('says why it has to wait, and opens no picker', async () => {
    const told = await openLate();
    fireEvent.change(field('Startzeit (UTC)'), { target: { value: '22:00' } });
    fireEvent.click(button(/^Zeitzone Beginn: /));
    expect(told.announced).toEqual([
      'Zeitzone Beginn nicht geändert: Speichere zuerst den geänderten Beginn, dann wähle die Zeitzone.',
    ]);
    expect(screen.queryByRole('dialog', { name: 'Zeitzone Beginn' })).toBeNull();
  });
});
