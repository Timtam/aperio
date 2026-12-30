import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { focusReturned } from '../a11y/focusReturned';
import type { CalendarEvent } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';
import { button, field, settled, showEditor } from '../testing/eventDialog';
import { aCalendar, aMonday, anEditor, aNew, WEEKLY } from '../testing/eventForm';
import { words } from '../testing/removals';
import {
  CARRY,
  COPIES_FOLLOW,
  SAVE_LOSES,
  asksFirst,
  notSaved,
  saved,
  savedBy,
  written,
} from '../testing/saving';
import { wentOut } from '../testing/taskActions';

/**
 * What the editor makes of the answer to a save: the question before one that loses
 * something, over the form and with the focus back in it after a No; the sentence that stays
 * to be read; why nothing was written; and what is asked once it stands.
 */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  /** What `save_event` answers. */
  answer: null as ((payload: unknown) => unknown) | null,
  /** What `carry_change` answers. */
  carried: null as ((payload: unknown) => unknown) | null,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));

const EVENT = aMonday();
h.invoke.mockImplementation(async (command: string, payload?: unknown) => {
  if (command === 'save_event') return h.answer!(payload);
  if (command === 'carry_change') return h.carried!(payload);
  return ['list_accounts', 'guest_offers'].includes(command) ? [] : null;
});

afterEach(() => {
  document.body.innerHTML = '';
  h.invoke.mockClear();
  h.answer = null;
  h.carried = null;
});

const save = () => button('Speichern');
const sent = () => savedBy(h.invoke.mock.calls);

async function openAndSave(event: CalendarEvent = EVENT) {
  const told = await showEditor(anEditor(event));
  await act(async () => save().focus());
  fireEvent.click(save());
  return told;
}

describe('what became of a save', () => {
  it('says that it stands, and closes', async () => {
    h.answer = saved;
    const told = await openAndSave();
    await waitFor(() => expect(told.closed).toBe(1));
    expect(told.announced).toEqual(['Teamrunde gespeichert.']);
    expect(sent()).toHaveLength(1);
    expect(sent()[0]).toMatchObject({
      form: { title: 'Teamrunde', calendar_id: 'cal-1', repeat: { rrule: null } },
      on: { opens: 'stored', shown: { id: EVENT.id } },
    });
  });

  it('asks before a save that loses something, and saves once the answer is yes', async () => {
    h.answer = (payload) => asksFirst(SAVE_LOSES, saved(payload))(payload);
    const told = await openAndSave();
    const dialog = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(dialog.textContent).toContain('Etwas ginge verloren.');
    expect(sent()).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(told.closed).toBe(1));
    expect(sent()).toHaveLength(1);
  });

  it('writes nothing after a No, and the form stays with the focus on its button', async () => {
    h.answer = (payload) => asksFirst(SAVE_LOSES, saved(payload))(payload);
    const told = await openAndSave();
    const dialog = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(document.activeElement).toBe(save()));
    expect(sent()).toHaveLength(0);
    expect(told.closed).toBe(0);
    expect(told.announced).toEqual([]);
    // It can be saved again.
    fireEvent.click(save());
    await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
  });

  it('keeps a sentence that names more than the save, until it is closed', async () => {
    const said = words('„Teamrunde“ gespeichert. Ein gelöschter Termin ist wieder da.');
    h.answer = (payload) => saved(payload, { said, notice: true });
    const told = await openAndSave();
    const notice = await screen.findByText(/ist wieder da/);
    await waitFor(() => expect(document.activeElement).toBe(notice));
    expect(told.closed).toBe(0);
    const closes = screen.getAllByRole('button', { name: /^schließen$|^close$/i });
    fireEvent.click(closes[closes.length - 1]);
    await waitFor(() => expect(told.closed).toBe(1));
  });

  it('says why nothing was written, each time, and stays open', async () => {
    h.answer = () => notSaved('Das hat nicht geklappt: Der Server ist weg.');
    const told = await openAndSave();
    expect((await screen.findByRole('alert')).textContent).toContain('Der Server ist weg.');
    fireEvent.click(save());
    await waitFor(() => expect(sent()).toHaveLength(2));
    expect((await screen.findByRole('alert')).textContent).toContain('Der Server ist weg.');
    expect(told.closed).toBe(0);
  });

  it('says a call that failed as a whole', async () => {
    h.answer = () => {
      throw coreError(Facts.busy());
    };
    const told = await openAndSave();
    await screen.findByRole('alert');
    expect(told.closed).toBe(0);
    expect(save()).toBeTruthy();
  });

  it('hands the change on to the other copies, and then asks what goes to the guests', async () => {
    const event = { ...EVENT, attendees: ['ana@example.org'], invites_by_file: true };
    const change = { title: 'Teamrunde kurz' };
    h.answer = (payload) =>
      saved(payload, { carry: CARRY, written: written(event, 'whole', change) });
    const said = words('In einem anderen Kalender geändert.');
    h.carried = asksFirst(COPIES_FOLLOW, { step: 'done', said, next: null, rest: null });
    const told = await openAndSave(event);
    const dialog = await screen.findByRole('dialog', { name: 'Auch in den anderen Kalendern?' });
    // The editor is still there, and nobody is asked two things at once.
    expect(told.closed).toBe(0);
    expect(told.sends).toEqual([]);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(told.closed).toBe(1));
    expect(wentOut(h.invoke.mock.calls, 'carry_change')).toMatchObject([
      { change: CARRY, said: { answers: { carry: 'yes' }, go: true } },
    ]);
    expect(told.announced).toEqual([
      'Teamrunde gespeichert.',
      'Die Änderung wird auf die Kopien übertragen …',
      'In einem anderen Kalender geändert.',
    ]);
    expect(told.sends).toEqual([{ event: expect.objectContaining(change), offer: 'update' }]);
  });

  it('leaves the other copies as they are after a No, and closes all the same', async () => {
    h.answer = (payload) => saved(payload, { carry: CARRY });
    h.carried = asksFirst(COPIES_FOLLOW, { step: 'done', said: [], next: null, rest: null });
    const told = await openAndSave();
    const dialog = await screen.findByRole('dialog', { name: 'Auch in den anderen Kalendern?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(told.closed).toBe(1));
    expect(wentOut(h.invoke.mock.calls, 'carry_change')).toEqual([]);
    expect(told.announced).toEqual(['Teamrunde gespeichert.']);
  });

  it('says at once what is missing, and sends nothing', async () => {
    const told = await showEditor(aNew());
    fireEvent.click(button('Anlegen'));
    const why = await screen.findByRole('alert');
    expect(why.textContent).toBe('Bitte gib einen Titel ein.');
    fireEvent.change(field('Titel'), { target: { value: 'Kaffee' } });
    h.answer = saved;
    fireEvent.click(button('Anlegen'));
    await waitFor(() => expect(told.closed).toBe(1));
    expect(sent().map(({ form }) => form.title)).toEqual(['Kaffee']);
  });

  it('is asked for once, however often it is pressed, and does not close meanwhile', async () => {
    let answer = (_: unknown) => {};
    h.answer = () => new Promise((resolve) => (answer = resolve));
    const told = await openAndSave();
    fireEvent.click(save());
    fireEvent.click(button('Abbrechen'));
    fireEvent.keyDown(save(), { key: 'Escape' });
    await settled();
    expect(told.closed).toBe(0);
    expect(sent()).toHaveLength(1);
    answer(saved(h.invoke.mock.calls.find(([name]) => name === 'save_event')![1]));
    await waitFor(() => expect(told.closed).toBe(1));
  });

  it('takes along the guest who is typed and not entered yet', async () => {
    h.answer = saved;
    const told = await showEditor(anEditor(EVENT));
    const guests = screen.getByRole('combobox', { name: 'Teilnehmer' });
    fireEvent.change(guests, { target: { value: 'kim' } });
    fireEvent.click(save());
    // Nobody: the reason is said, and the field has the focus.
    await settled();
    expect(sent()).toEqual([]);
    expect(document.activeElement).toBe(guests);
    expect(told.closed).toBe(0);
    fireEvent.change(guests, { target: { value: 'kim@example.net' } });
    fireEvent.click(save());
    await waitFor(() => expect(told.closed).toBe(1));
    expect(sent()[0].form.attendees).toEqual(['kim@example.net']);
  });

  it('goes the way its calendar invited last as you read it here', async () => {
    h.answer = saved;
    const both = { supports_scheduling: true, invites_by_file: true };
    const calendars = [aCalendar({ ...both, invitation_way: 'file' })];
    const form = { title: 'Yoga', attendees: ['kim@example.net'] };
    const told = await showEditor(aNew(form, { calendars }));
    fireEvent.click(button('Anlegen'));
    await waitFor(() => expect(told.closed).toBe(1));
    expect(sent()[0]).toMatchObject({ invited_last: 'file', form: { way: null } });
  });

  it('leads to the zone after a No, where the calendar cannot store it', async () => {
    h.answer = (payload) => asksFirst(SAVE_LOSES, saved(payload))(payload);
    const calendars = [aCalendar({ time_zones: ['America/New_York'] })];
    const form = { title: 'Yoga', repeat: WEEKLY };
    await showEditor(aNew(form, { calendars }));
    fireEvent.click(button('Anlegen'));
    const dialog = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Abbrechen' }));
    const zone = button(/^Zeitzone Beginn: /);
    await waitFor(() => expect(document.activeElement).toBe(zone));
    await act(focusReturned);
    expect(document.activeElement).toBe(zone);
  });
});
