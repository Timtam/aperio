import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Contact, ContactListRow } from '../api/types';
import { aChange, aContact } from '../testing/pendingChanges';

/** A contact whose change has not reached its provider: what its row and its
 *  editor say, and what a save or a deletion that waits does. */

const h = vi.hoisted(() => ({
  contacts: [] as unknown[],
  changes: [] as unknown[],
  /** What a save or a deletion leaves of the contact. */
  left: null as unknown,
  invoke: vi.fn(),
  announced: [] as string[],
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
const BOOKS = new Map([[BOOK.id, BOOK]]);
const STORE = { contactLists: [BOOK], selectedContactListIds: new Set([BOOK.id]) };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/useContacts', () => ({
  useContacts: () => ({ contacts: h.contacts, loading: false, contactListById: BOOKS }),
}));
vi.mock('../state/useContactSync', () => ({
  useContactSync: () => ({ status: null, triggering: false, triggerSync: () => {} }),
}));
const invalidateData = vi.fn();
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openContactDialog: () => {}, invalidateData }),
}));

import { ContactDialog } from './ContactDialog';
import { ContactsView } from './views/ContactsView';

beforeEach(() => {
  h.left = null;
  h.changes = [];
  h.announced = [];
  invalidateData.mockClear();
  h.invoke.mockReset().mockImplementation((command: string) => {
    if (command === 'pending_changes') return Promise.resolve({ accounts: [], changes: h.changes });
    if (command === 'list_accounts') {
      return Promise.resolve([{ id: 'google', display_name: 'Google' }]);
    }
    return Promise.resolve(command.endsWith('_contact') ? h.left : null);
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
    const rows = within(await screen.findByRole('listbox')).getAllByRole('option');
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
    h.left = { ...contact, notes: 'Turin', pending: 'not_sent' };
    h.changes = [aChange({ kind: 'edit_contact' })];
    const onClose = showDialog(contact);
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(h.announced).toEqual([
      'Kontakt Ada Lovelace gespeichert. Auf diesem Gerät gespeichert. ' +
        'Aperio schickt es an Google, sobald Google antwortet.',
    ]);
  });

  it('says of a deletion that waits when it goes, from the list and from its editor', async () => {
    const said = '„Ada Lovelace“ wird gelöscht, sobald Google antwortet.';
    const contact = aContact();
    h.contacts = [contact];
    h.left = { ...contact, pending: 'deleting' };
    h.changes = [aChange({ kind: 'delete_contact' })];
    const confirm = async () => {
      const buttons = await screen.findAllByRole('button', { name: /^Löschen$/ });
      fireEvent.click(buttons[buttons.length - 1]);
    };
    const view = render(<ContactsView />);
    fireEvent.keyDown(await screen.findByRole('listbox'), { key: 'Delete' });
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
