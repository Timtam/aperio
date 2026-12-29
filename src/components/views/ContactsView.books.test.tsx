import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { ContactListRow } from '../../api/types';
import { aBook } from '../../testing/contactBooks';
import { aContact } from '../../testing/pendingChanges';
import { ContactsView } from './ContactsView';

/** Which books the contacts view asks for, and what it shows of them. */

const { invoke, menus } = vi.hoisted(() => ({
  invoke: vi.fn<[string, unknown?], Promise<unknown>>(),
  menus: [] as string[][],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
const list = (id: string) => ({ id, name: id, read_only: false }) as ContactListRow;
const STORE = {
  contactLists: [list('friends'), list('directory')],
  selectedContactListIds: new Set(['friends']),
};
vi.mock('../../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
const DIALOGS = { openContactDialog: () => {}, invalidateData: () => {}, dataVersion: 1 };
vi.mock('../../state/dialogStateContext', () => ({ useDialogState: () => DIALOGS }));

/** The host answers `answers`, and with an error where one of them is one. */
function answering(answers: Record<string, unknown>) {
  invoke.mockImplementation((name, taken) => {
    if (name === 'show_context_menu') {
      const { items } = (taken as { request: { items: { id?: string }[] } }).request;
      menus.push(items.flatMap((item) => item.id ?? []));
    }
    const answer = answers[name] ?? null;
    return answer instanceof Error ? Promise.reject(answer) : Promise.resolve(answer);
  });
}
const asked = (name: string) =>
  invoke.mock.calls.filter((call) => call[0] === name).map((call) => call[1]);

afterEach(() => {
  DIALOGS.dataVersion += 1;
  menus.length = 0;
  invoke.mockReset();
});

describe('the address books of the contacts view', () => {
  it('are those that are ticked, in the order of the host, each under its heading', async () => {
    const books = [
      aBook([aContact({ display_name: 'Zoe' })], { id: 'b', heading: [{ words: 'B (1)' }] }),
      aBook([], { id: 'leer', heading: [{ words: 'Leer (0)' }] }),
      aBook([aContact({ display_name: 'Ada' })], { id: 'a', heading: [{ words: 'A (1)' }] }),
    ];
    answering({ contact_books: books });
    render(<ContactsView />);
    await screen.findByText('Zoe');
    const rows = Array.from(screen.getByRole('listbox').children, (row) => row.textContent);
    expect(rows).toEqual(['B (1)', 'Zoe', 'A (1)', 'Ada']);
    expect(asked('contact_books')).toEqual([{ hidden: ['directory'], language: 'de' }]);
  });

  it('that nobody can write to offer no delete', async () => {
    const found = [
      aBook([aContact({ display_name: 'Ada', list_id: 'd' })], { id: 'd', read_only: true }),
      aBook([aContact({ display_name: 'Bob', list_id: 'f' })], { id: 'f' }),
    ];
    answering({ contact_books: [], found_contacts: found });
    render(<ContactsView />);
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: ' a ' } });
    for (const name of ['Ada', 'Bob']) fireEvent.contextMenu(await screen.findByText(name));
    await waitFor(() => expect(menus).toEqual([['edit'], ['edit', 'delete']]));
    const question = { query: 'a', hidden: ['directory'], language: 'de' };
    expect(asked('found_contacts')).toEqual([question]);
  });

  it('that could not be read or searched say so, not that nobody is there', async () => {
    const failure = Object.assign(new Error('disk'), { code: 'internal' });
    answering({ contact_books: failure, found_contacts: failure });
    render(<ContactsView />);
    expect(await screen.findByRole('alert')).toHaveTextContent('disk');
    expect(screen.queryByText(/^Noch keine Kontakte/)).toBeNull();

    answering({ contact_books: failure, found_contacts: [] });
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'Ada' } });
    await screen.findByText(/^Keine Kontakte für „Ada/);
    expect(screen.queryByRole('alert')).toBeNull();

    answering({ found_contacts: failure });
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'Bob' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('disk');
    expect(screen.queryByText(/^Keine Kontakte/)).toBeNull();
  });
});
