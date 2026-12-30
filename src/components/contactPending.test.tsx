import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Contact, ContactListRow } from '../api/types';
import { aBook } from '@aperio/shared/testing/contactBooks';
import { contactDone } from '@aperio/shared/testing/contactActions';
import { aContact } from '@aperio/shared/testing/items';
import { asksFirst, question } from '@aperio/shared/testing/taskActions';

/** A contact whose change has not reached its provider: what its row and its
 *  editor say, and what a save or a deletion that waits says. */

const h = vi.hoisted(() => ({
  contacts: [] as unknown[],
  /** What a save or a deletion answers. */
  answer: (_taken: unknown): unknown => null,
  invoke: vi.fn(),
  announced: [] as string[],
  dataVersion: 1,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => void h.announced.push(message),
}));
const BOOK = { id: 'book-1', name: 'Freunde', read_only: false } as ContactListRow;
const STORE = { contactLists: [BOOK], selectedContactListIds: new Set([BOOK.id]) };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/useContactSync', () => ({
  useContactSync: () => ({ status: null, triggering: false, triggerSync: () => {} }),
}));
const invalidateData = vi.fn();
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openContactDialog: () => {},
    invalidateData,
    dataVersion: h.dataVersion,
  }),
}));

import { ContactDialog } from './ContactDialog';
import { ContactsView } from './views/ContactsView';

beforeEach(() => {
  h.dataVersion += 1;
  h.announced = [];
  invalidateData.mockClear();
  h.invoke
    .mockReset()
    .mockImplementation(async (command: string, taken: unknown) => {
      if (command === 'contact_books') return [aBook(h.contacts as Contact[])];
      return command.endsWith('_contact') ? h.answer(taken) : null;
    });
});
afterEach(() => {
  document.body.innerHTML = '';
});

const showDialog = (contact: Contact, onClose = vi.fn()) => {
  render(<ContactDialog isOpen onClose={onClose} contact={contact} />);
  return onClose;
};

describe('a contact with a pending change', () => {
  it('says so at the end of its row, and shows a mark', async () => {
    h.contacts = [aContact({ pending: 'not_sent', organization: 'Engines' }), aContact({ id: 'b' })];
    render(<ContactsView />);
    const rows = await within(await screen.findByRole('listbox')).findAllByRole('option');
    expect(rows.map((row) => row.getAttribute('aria-label'))).toEqual([
      'Ada Lovelace, Engines, Liste Freunde, noch nicht gesendet',
      'Ada Lovelace, Liste Freunde',
    ]);
    const marks = rows.map((row) => row.querySelector('.pending-glyph'));
    expect(marks[0]).toHaveTextContent('⇡');
    expect(marks[0]).toHaveAttribute('aria-hidden', 'true');
    expect(marks[1]).toBeNull();
  });

  it('says it in a sentence in its editor', () => {
    showDialog(aContact({ pending: 'deleting' }));
    const note = screen.getByLabelText(/^Du hast diesen Kontakt gelöscht\. .* bleibt er bestehen\.$/);
    expect(note).toHaveAttribute('tabindex', '0');
  });

  it('is saved on this device where the provider cannot take it now', async () => {
    const contact = aContact();
    const said = 'Ada Lovelace gespeichert. Auf diesem Gerät gespeichert.';
    h.answer = () => contactDone(said, { contact: { ...contact, pending: 'not_sent' } });
    const onClose = showDialog(contact);
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(h.announced).toEqual([said]);
  });

  it('says of a deletion that waits when it goes, from the list and from its editor', async () => {
    const said = '„Ada Lovelace“ geht später.';
    const contact = aContact();
    h.contacts = [contact];
    const sure = question('sure', 'Kontakt löschen', 'yes', 'Wirklich löschen?');
    const later = contactDone(said, { contact: { ...contact, pending: 'deleting' } });
    h.answer = asksFirst(sure, later);
    const confirm = async () =>
      fireEvent.click(await screen.findByRole('button', { name: 'Bestätigen' }));
    const view = render(<ContactsView />);
    await screen.findByRole('option');
    fireEvent.keyDown(screen.getByRole('listbox'), { key: 'Delete' });
    await confirm();
    await waitFor(() => expect(h.announced).toEqual([said]));
    expect(invalidateData).toHaveBeenCalledTimes(1);
    view.unmount();

    const onClose = showDialog(contact);
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    await confirm();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(h.announced).toEqual([said, said]);
  });
});
