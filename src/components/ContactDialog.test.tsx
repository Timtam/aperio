import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Contact, ContactDone, ContactToSave, Step } from '@aperio/shared';

import type { ContactListRow } from '../api/types';
import { contactDone } from '@aperio/shared/testing/contactActions';
import { aContact } from '@aperio/shared/testing/items';
import { refused } from '@aperio/shared/testing/removals';
import { asksFirst, question, wentOut } from '@aperio/shared/testing/taskActions';
import { ContactDialog } from './ContactDialog';

/** What the contact editor hands over, and what it makes of the core's answer: what it
 *  asks, writes and says is tested in `host_core::contact_actions`. */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  answers: {} as Record<string, (taken: unknown) => unknown>,
  announce: vi.fn(),
  invalidateData: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const BOOK = { id: 'book-1', name: 'Freunde', read_only: false } as unknown as ContactListRow;
// One object for every render: a fresh list each time re-runs the editor's
// effects without end.
const STORE = { contactLists: [BOOK], selectedContactListIds: new Set([BOOK.id]) };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: h.invalidateData }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));

const saves = (answer: Step<ContactDone>) => {
  h.answers = { save_contact: () => answer };
};

beforeEach(() => {
  h.announce.mockClear();
  h.invalidateData.mockClear();
  saves(contactDone('Gespeichert.'));
  h.invoke
    .mockReset()
    .mockImplementation(async (command: string, taken: unknown) => h.answers[command]?.(taken));
});
afterEach(() => {
  document.body.innerHTML = '';
});

function open(contact: Contact | null) {
  const onClose = vi.fn();
  render(<ContactDialog isOpen onClose={onClose} contact={contact} defaultListId="book-1" />);
  return onClose;
}

const press = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
const type = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });

function choose(kind = 'image/jpeg') {
  const input = document.querySelector('input[type="file"]') as HTMLInputElement;
  const file = new File([new Uint8Array([0xff, 0xd8, 0xff])], 'anna', { type: kind });
  fireEvent.change(input, { target: { files: [file] } });
}
async function choosePhoto() {
  choose();
  await screen.findByRole('button', { name: 'Foto ersetzen' });
}

/** What was handed over to be saved. */
const handedOver = () =>
  h.invoke.mock.calls
    .filter(([command]) => command === 'save_contact')
    .map(([, taken]) => (taken as { save: ContactToSave }).save);

describe('saving a contact', () => {
  it('hands over a new one, whose name follows its parts, and closes with what is said', async () => {
    const onClose = open(null);
    type('Vorname', 'Anna');
    type('Nachname', 'Weber');
    press('Anlegen');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    const form = { list_id: 'book-1', display_name: 'Anna Weber', given_name: 'Anna' };
    expect(handedOver()).toMatchObject([{ form, contact: null, photo: null }]);
    expect(h.announce.mock.calls).toEqual([['Gespeichert.']]);
    expect(h.invalidateData).toHaveBeenCalledTimes(1);
  });

  it('hands over an edited one with the contact it opened', async () => {
    const contact = aContact();
    const onClose = open(contact);
    type('Notizen', 'Turin');
    press('Speichern');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(handedOver()).toMatchObject([{ form: { notes: 'Turin' }, contact, photo: null }]);
  });

  it('shows with only Close what stands in part', async () => {
    saves(contactDone('Ohne Foto.', { stands: 'partly' }));
    const onClose = open(null);
    type('Vorname', 'Anna');
    press('Anlegen');
    const note = await screen.findByText('Ohne Foto.');
    await waitFor(() => expect(document.activeElement).toBe(note));
    expect(screen.queryByRole('button', { name: 'Anlegen' })).toBeNull();
    expect(h.invalidateData).toHaveBeenCalled();
    press('Schließen');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('stays open with why nothing was written', async () => {
    saves(refused('Das Kontaktbuch gibt es nicht mehr.'));
    const onClose = open(null);
    type('Vorname', 'Anna');
    press('Anlegen');
    const why = await screen.findByRole('alert');
    expect(why).toHaveTextContent('Das Kontaktbuch gibt es nicht mehr.');
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: 'Anlegen' })).toBeInTheDocument();
  });

  it('asks before something is lost, and saves nothing without an answer', async () => {
    const loss = question('loss', 'Trotzdem verschieben?', 'yes', 'Die Notizen gehen verloren.');
    h.answers = { save_contact: asksFirst(loss, contactDone('Verschoben.')) };
    const onClose = open(aContact());
    press('Speichern');
    let asked = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
    fireEvent.click(within(asked).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(asked).not.toBeInTheDocument());
    expect(wentOut(h.invoke.mock.calls, 'save_contact')).toHaveLength(0);
    press('Speichern');
    asked = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
    fireEvent.click(within(asked).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(wentOut(h.invoke.mock.calls, 'save_contact')).toHaveLength(1);
  });
});

describe('the photo of a contact', () => {
  it('goes with the save, and is said when it is chosen', async () => {
    const onClose = open(null);
    await choosePhoto();
    expect(h.announce.mock.calls).toEqual([['Foto ausgewählt.']]);
    type('Vorname', 'Anna');
    press('Anlegen');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(handedOver()).toMatchObject([{ photo: { to: { content_type: 'image/jpeg' } } }]);
  });

  it('is taken back until then, and the focus stays beside it', async () => {
    const onClose = open(aContact());
    await choosePhoto();
    press('Foto entfernen');
    const again = await screen.findByRole('button', { name: 'Foto auswählen' });
    await waitFor(() => expect(again).toHaveFocus());
    press('Speichern');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(handedOver()).toMatchObject([{ photo: null }]);
  });

  it('goes from the contact that has one', async () => {
    const stored = { content_type: 'image/png', data: 'AAAA' };
    h.answers.get_contact_photo = () => stored;
    const onClose = open(aContact({ has_photo: true }));
    await screen.findByRole('button', { name: 'Foto ersetzen' });
    press('Foto entfernen');
    press('Speichern');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(handedOver()).toMatchObject([{ photo: { to: null } }]);
  });

  it('is refused at once where it is no picture a contact can have', async () => {
    open(null);
    choose('image/webp');
    expect((await screen.findByRole('alert')).textContent).not.toBe('');
    expect(screen.queryByRole('button', { name: 'Foto ersetzen' })).toBeNull();
    // Gone before the next is chosen, or the same words again would go unheard.
    press('Foto auswählen');
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('is not offered for a group', () => {
    open(null);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Verteilerliste (Gruppe)' }));
    expect(document.querySelector('input[type="file"]')).toBeNull();
  });
});

it('asks for the parts of a name of a person alone', () => {
  open(null);
  expect(screen.getByLabelText('Vorname')).toBeTruthy();
  fireEvent.click(screen.getByRole('checkbox', { name: 'Verteilerliste (Gruppe)' }));
  expect(screen.queryByLabelText('Vorname')).toBeNull();
  expect(screen.queryByLabelText('Nachname')).toBeNull();
});

describe('deleting a contact in its editor', () => {
  const SURE = question('sure', 'Kontakt löschen', 'yes', 'Wirklich löschen?');
  const remove = async () => {
    press('Löschen');
    const asked = await screen.findByRole('dialog', { name: 'Kontakt löschen' });
    fireEvent.click(within(asked).getByRole('button', { name: 'Bestätigen' }));
  };

  it('closes once it is gone', async () => {
    h.answers = { delete_contact: asksFirst(SURE, contactDone('Gelöscht.')) };
    const onClose = open(aContact());
    await remove();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(h.announce.mock.calls).toEqual([['Gelöscht.']]);
  });

  it('stays to say that it failed, and the views read again', async () => {
    const failed = contactDone('Das hat nicht geklappt.', { stands: 'nothing' });
    h.answers = { delete_contact: asksFirst(SURE, failed) };
    const onClose = open(aContact());
    await remove();
    expect(await screen.findByRole('alert')).toHaveTextContent('Das hat nicht geklappt.');
    expect(h.invalidateData).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe('closing a contact without saving', () => {
  const asked = () => screen.findByRole('dialog', { name: 'Änderungen verwerfen?' });
  const keep = { name: 'Weiter bearbeiten' };

  it('goes at once where nothing was typed', () => {
    const onClose = open(aContact());
    press('Telefonnummer hinzufügen');
    press('Abbrechen');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('asks where something was, and starts where nothing is lost', async () => {
    const onClose = open(aContact());
    // The form takes the focus first.
    await waitFor(() => expect(document.body).not.toHaveFocus());
    type('Vorname', 'Anna');
    fireEvent.keyDown(screen.getByLabelText('Vorname'), { key: 'Escape' });
    expect(within(await asked()).getByRole('button', keep)).toHaveFocus();
    press(keep.name);
    await waitFor(() => expect(screen.queryByRole('button', keep)).toBeNull());
    expect(screen.getByLabelText('Vorname')).toHaveValue('Anna');
    expect(onClose).not.toHaveBeenCalled();
    press('Abbrechen');
    await asked();
    press('Verwerfen');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it('asks for a birthday whose year was typed with two digits', async () => {
    const onClose = open(aContact());
    const day = screen.getByLabelText('Geburtstag');
    fireEvent.change(day, { target: { value: '0084-12-31' } });
    fireEvent.keyDown(day, { key: 'Escape' });
    await asked();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('asks for a photo that was chosen', async () => {
    const onClose = open(aContact());
    await choosePhoto();
    press('Abbrechen');
    await asked();
    expect(onClose).not.toHaveBeenCalled();
  });
});
