import { useState } from 'react';
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import {
  newTaskForm,
  taskFormOf,
  taskFormRepeating,
  taskFormShown,
  taskFormWith,
} from '@aperio/shared';

import type { TaskCapabilities, TaskForm, TaskList } from '../api/types';
import { aTask, repeating } from '@aperio/shared/testing/items';
import { TaskRecurrenceSelector } from './TaskRecurrenceSelector';
import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared/testing/capabilities';

/**
 * How the desktop shows a repeat. What goes with what, and what a list keeps, is tested in
 * the core (`cal_core::task_repeat`).
 */

const listThat = (keeps: Partial<TaskCapabilities['recurrence']> = {}): TaskList =>
  ({
    id: 'L1',
    task_capabilities: {
      ...DEFAULT_TASK_CAPABILITIES,
      recurrence: { ...DEFAULT_TASK_CAPABILITIES.recurrence, ...keeps },
    },
  }) as unknown as TaskList;

/** The picker on `from`; answers the form as it is by now. */
function show(from: TaskForm, list = listThat()): () => TaskForm {
  let now = from;
  function Editor() {
    const [form, setForm] = useState(from);
    now = form;
    const { repeat } = taskFormShown(form, null, [list]);
    return (
      repeat && (
        <TaskRecurrenceSelector
          value={form.repeat}
          shown={repeat}
          onChange={(next) => setForm({ ...form, repeat: next })}
          onFrequency={(to) => setForm(taskFormRepeating(form, to, [list]))}
          onStep={(change) => setForm(taskFormWith(form, change))}
        />
      )
    );
  }
  render(<Editor />);
  return () => now;
}

const every = (frequency: 'daily' | 'weekly' | 'monthly') =>
  taskFormOf(
    aTask({ list_id: 'L1', scheduled_date: '2026-12-01', recurrence: repeating(frequency) }),
  );
const type = (field: HTMLElement, value: string) =>
  fireEvent.change(field, { target: { value } });

describe('the repeat of a task', () => {
  it('lets a number be emptied on the way to another one', () => {
    const form = show(every('daily'));
    const interval = screen.getByLabelText(/^Alle/) as HTMLInputElement;
    type(interval, '');
    expect(interval.value).toBe('');
    expect(form().repeat.interval).toBe(1);
    type(interval, '13');
    expect(form().repeat.interval).toBe(13);
    type(interval, '');
    fireEvent.blur(interval);
    expect(interval.value).toBe('13');
  });

  it('gives the biggest number for one that is too big', () => {
    const form = show(every('monthly'));
    const day = screen.getByLabelText(/^Tag im Monat/) as HTMLInputElement;
    type(day, '99');
    expect([day.value, form().repeat.day_of_month]).toEqual(['31', 31]);
    type(day, '');
    expect(form().repeat.day_of_month).toBeNull();
  });

  it('has an end from the start, and keeps it while another year is typed', () => {
    const form = show(every('daily'));
    type(screen.getByLabelText('Ende'), 'on_date');
    const until = screen.getByLabelText('Ende-Datum') as HTMLInputElement;
    expect(until.value).toBe('2026-12-10');
    type(until, '0002-12-10');
    expect([until.value, form().repeat.until]).toEqual(['0002-12-10', '2026-12-10']);
    type(until, '2027-12-10');
    expect(form().repeat.until).toBe('2027-12-10');
    type(until, '');
    expect(form().repeat.until).toBeNull();
  });

  it('takes the weekdays in their order', () => {
    const form = show(every('weekly'));
    fireEvent.click(screen.getByRole('checkbox', { name: 'Fr' }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'Mo' }));
    expect(form().repeat.weekdays).toEqual(['monday', 'friday']);
  });

  it('greys out what the list does not keep, and says so', () => {
    show(every('daily'), listThat({ frequencies: ['daily', 'weekly'], interval_frequencies: [] }));
    const offered = screen.getByLabelText('Wiederholung');
    const greyed = [...offered.querySelectorAll('option')].filter((option) => option.disabled);
    expect(greyed.map(({ value }) => value)).toEqual(['monthly', 'yearly']);
    expect(screen.getByLabelText(/^Alle/)).toBeDisabled();
  });

  it('leaves the focus in the list of days when its last one goes', () => {
    const form = show(taskFormRepeating(newTaskForm('L1'), 'yearly', [listThat()]));
    const add = screen.getByRole('button', { name: 'Termin hinzufügen' });
    fireEvent.click(add);
    expect(form().repeat.fixed_dates).toEqual([{ month: 1, day: 1 }]);
    const remove = screen.getByRole('button', { name: 'Termin entfernen' });
    remove.focus();
    fireEvent.click(remove);
    expect(form().repeat.fixed_dates).toEqual([]);
    expect(document.activeElement).toBe(add);
  });
});
