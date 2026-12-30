import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Contact, ContactListRow } from '../../api/types';
import { contactDone } from '@aperio/shared/testing/contactActions';
import { aBook } from '@aperio/shared/testing/contactBooks';
import { asksFirst, question, wentOut } from '@aperio/shared/testing/taskActions';

/**
 * The Contacts view's Delete key, after a delete that failed, reads the list
 * and any search again (decision 277), as an event's or a task's delete does:
 * a delete whose answer was lost may have landed, and the row would stay on
 * screen until the next contacts sync.
 */

const { invokeMock, invalidateData, announced } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  invalidateData: vi.fn(),
  announced: [] as string[],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));

const BOOK = { id: 'book-1', name: 'Freunde', read_only: false } as unknown as ContactListRow;
const ANNA = {
  id: 'c-1',
  list_id: 'book-1',
  display_name: 'Anna',
  given_name: 'Anna',
  family_name: null,
  organization: null,
  emails: [],
  phone_numbers: [],
  urls: [],
  members: null,
  has_photo: false,
  addresses: [],
} as unknown as Contact;
const STORE = { contactLists: [BOOK], selectedContactListIds: new Set([BOOK.id]) };
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../../state/useContactSync', () => ({
  useContactSync: () => ({ status: null, triggering: false, triggerSync: () => {} }),
}));
vi.mock('../../state/dialogStateContext', () => ({
  useDialogState: () => ({ openContactDialog: () => {}, invalidateData }),
}));

const FAILED = 'Das hat nicht geklappt: die Verbindung ist abgebrochen.';
const deletes = asksFirst(
  question('sure', 'Kontakt löschen', 'yes', 'Wirklich löschen?'),
  contactDone(FAILED, { stands: 'nothing' }),
);

beforeEach(() => {
  invokeMock.mockReset().mockImplementation(async (command: string, taken: unknown) => {
    if (command === 'contact_books') return [aBook([ANNA])];
    return command === 'delete_contact' ? deletes(taken) : null;
  });
});
afterEach(() => {
  document.body.innerHTML = '';
  invalidateData.mockClear();
  announced.length = 0;
});

describe('ContactsView → the Delete key after a delete that failed (277)', () => {
  it('says the failure and reads the list again', async () => {
    const { ContactsView } = await import('./ContactsView');
    render(<ContactsView />);
    const list = await screen.findByRole('listbox');
    await screen.findByText(/Anna/);
    fireEvent.keyDown(list, { key: 'Delete' });
    fireEvent.click(await screen.findByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(invalidateData).toHaveBeenCalledTimes(1));
    expect(wentOut(invokeMock.mock.calls, 'delete_contact')).toHaveLength(1);
    expect(announced).toEqual([FAILED]);
  });
});
