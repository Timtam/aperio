import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import '../api/host';
import type { Calendar, CalendarEvent } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';
import { anEvent } from '../testing/items';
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
 * What the editor makes of the core's answer to a save: the question before one that loses
 * something, over the form and with the focus back in it after a No; the sentence that stays
 * to be read; why nothing was written; and what is asked once it stands.
 */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  /** What `save_event` answers. */
  answer: null as ((payload: unknown) => unknown) | null,
  /** What `carry_change` answers. */
  carried: null as ((payload: unknown) => unknown) | null,
  announced: [] as string[],
  sends: [] as unknown[],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const EVENT = anEvent({ title: 'Teamrunde', calendar_id: 'cal-work' });
function answers(command: string, payload?: unknown): unknown {
  switch (command) {
    case 'save_event':
      return h.answer!(payload);
    case 'carry_change':
      return h.carried!(payload);
    case 'calendar_current_user_email':
    case 'get_user_pref':
      return null;
    default:
      return [];
  }
}
h.invoke.mockImplementation(async (command: string, payload?: unknown) =>
  answers(command, payload),
);

const STORE = {
  calendars: [
    { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'acc-ews' },
    { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'local' },
  ] as unknown as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work']),
};
const DIALOGS = {
  openSendInvitation: (send: unknown) => void h.sends.push(send),
  invalidateData: () => {},
};
const announce = (text: string) => void h.announced.push(text);
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOGS }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

afterEach(() => {
  document.body.innerHTML = '';
  h.invoke.mockClear();
  h.answer = null;
  h.announced.length = 0;
  h.sends.length = 0;
  h.carried = null;
});

const save = () => screen.getByRole('button', { name: /^speichern$/i });
const sent = () => savedBy(h.invoke.mock.calls);

async function openAndSave(event: CalendarEvent = EVENT) {
  const { EventDialog } = await import('./EventDialog');
  const onClose = vi.fn();
  render(
    <StrictMode>
      <EventDialog isOpen onClose={onClose} event={event} />
    </StrictMode>,
  );
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
  await act(async () => save().focus());
  fireEvent.click(save());
  return onClose;
}

describe('EventDialog → what became of a save', () => {
  it('says that it stands, and closes', async () => {
    h.answer = saved;
    const onClose = await openAndSave();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(h.announced).toEqual(['„Teamrunde“ gespeichert.']);
    expect(sent()).toHaveLength(1);
    expect(sent()[0]).toMatchObject({
      opened: { shown: { id: EVENT.id }, scope: 'series', occurrence: null },
      edited: { title: 'Teamrunde', calendar_id: 'cal-work', repeat: { rrule: null } },
      use_calendar_defaults: false,
      on_utc: null,
      from_file: null,
    });
  });

  it('asks before a save that loses something, and saves once the answer is yes', async () => {
    h.answer = (payload) => asksFirst(SAVE_LOSES, saved(payload))(payload);
    const onClose = await openAndSave();
    const dialog = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(dialog.textContent).toContain('Etwas ginge verloren.');
    expect(sent()).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(sent()).toHaveLength(1);
  });

  it('writes nothing after a No, and the form stays with the focus on its button', async () => {
    h.answer = (payload) => asksFirst(SAVE_LOSES, saved(payload))(payload);
    const onClose = await openAndSave();
    const dialog = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    fireEvent.click(within(dialog).getByRole('button', { name: /^abbrechen$/i }));
    await waitFor(() => expect(document.activeElement).toBe(save()));
    expect(sent()).toHaveLength(0);
    expect(onClose).not.toHaveBeenCalled();
    expect(h.announced).toEqual([]);
    // It can be saved again.
    fireEvent.click(save());
    await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
  });

  it('keeps a sentence that names more than the save, until it is closed', async () => {
    const said = words('„Teamrunde“ gespeichert. Ein gelöschter Termin ist wieder da.');
    h.answer = (payload) => saved(payload, { said, notice: true });
    const onClose = await openAndSave();
    const notice = await screen.findByText(/ist wieder da/);
    await waitFor(() => expect(document.activeElement).toBe(notice));
    expect(onClose).not.toHaveBeenCalled();
    const closes = screen.getAllByRole('button', { name: /^schließen$|^close$/i });
    fireEvent.click(closes[closes.length - 1]);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it('says why nothing was written, each time, and stays open', async () => {
    h.answer = () => notSaved('Das hat nicht geklappt: Der Server ist weg.');
    const onClose = await openAndSave();
    expect((await screen.findByRole('alert')).textContent).toContain('Der Server ist weg.');
    fireEvent.click(save());
    await waitFor(() => expect(sent()).toHaveLength(2));
    expect((await screen.findByRole('alert')).textContent).toContain('Der Server ist weg.');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says a call that failed as a whole', async () => {
    h.answer = () => {
      throw coreError(Facts.busy());
    };
    const onClose = await openAndSave();
    await screen.findByRole('alert');
    expect(onClose).not.toHaveBeenCalled();
    expect(save()).toBeTruthy();
  });

  it('hands the change on to the other copies, and then asks what goes to the guests', async () => {
    const event = { ...EVENT, attendees: ['ana@example.org'], invites_by_file: true };
    const change = { title: 'Teamrunde kurz' };
    h.answer = (payload) =>
      saved(payload, { carry: CARRY, written: written(payload, 'whole', change) });
    const said = words('In einem anderen Kalender geändert.');
    h.carried = asksFirst(COPIES_FOLLOW, { step: 'done', said, next: null, rest: null });
    const onClose = await openAndSave(event);
    const dialog = await screen.findByRole('dialog', { name: 'Auch in den anderen Kalendern?' });
    // The editor is still there, and nobody is asked two things at once.
    expect(onClose).not.toHaveBeenCalled();
    expect(h.sends).toEqual([]);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(wentOut(h.invoke.mock.calls, 'carry_change')).toMatchObject([
      { change: CARRY, said: { answers: { carry: 'yes' }, go: true } },
    ]);
    expect(h.announced).toEqual([
      '„Teamrunde“ gespeichert.',
      'Die Änderung wird auf die Kopien übertragen …',
      'In einem anderen Kalender geändert.',
    ]);
    expect(h.sends).toEqual([{ event: expect.objectContaining(change), offer: 'update' }]);
  });

  it('leaves the other copies as they are after a No, and closes all the same', async () => {
    h.answer = (payload) => saved(payload, { carry: CARRY });
    h.carried = asksFirst(COPIES_FOLLOW, { step: 'done', said: [], next: null, rest: null });
    const onClose = await openAndSave();
    const dialog = await screen.findByRole('dialog', { name: 'Auch in den anderen Kalendern?' });
    fireEvent.click(within(dialog).getByRole('button', { name: /^abbrechen$/i }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(wentOut(h.invoke.mock.calls, 'carry_change')).toEqual([]);
    expect(h.announced).toEqual(['„Teamrunde“ gespeichert.']);
  });
});
