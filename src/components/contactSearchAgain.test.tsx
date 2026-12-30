import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { GuestOffer } from '@aperio/shared';

import type { Contact, ContactListRow } from '../api/types';
import '../i18n';
import { aBook } from '@aperio/shared/testing/contactBooks';
import { AttendeePicker } from './AttendeePicker';
import { ContactsView } from './views/ContactsView';

/**
 * A search answers from the stored address books and has an old one read in
 * the background. When that book comes in (`dataVersion`), a search still
 * open asks again: "nobody found" is not the last word.
 */

const h = vi.hoisted(() => ({
  hits: [] as unknown[],
  /** Where set, an answer comes only when it is called for. */
  slow: null as null | Array<() => void>,
  dataVersion: 1,
  searches: 0,
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (command: string) => {
    if (command === 'contact_books') return Promise.resolve([]);
    if (command !== 'guest_offers' && command !== 'found_contacts') return Promise.resolve(null);
    h.searches += 1;
    const people = h.hits as Contact[];
    const hits =
      command === 'found_contacts' ? [aBook(people, { id: 'book' })] : people.slice(0, 8).map(offer);
    const { slow } = h;
    return slow ? new Promise((come) => slow.push(() => come(hits))) : Promise.resolve(hits);
  },
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openContactDialog: () => {},
    invalidateData: () => {},
    dataVersion: h.dataVersion,
  }),
}));

const BOOK = { id: 'book', name: 'Freunde', read_only: false } as unknown as ContactListRow;
const STORE = { contactLists: [BOOK], selectedContactListIds: new Set(['book']) };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/useContactSync', () => ({
  useContactSync: () => ({ status: null, triggering: false, triggerSync: () => {} }),
}));

const person = (name: string): Contact =>
  ({
    id: name,
    list_id: 'book',
    display_name: name,
    given_name: name,
    family_name: null,
    organization: null,
    emails: [],
    phone_numbers: [],
    urls: [],
    members: null,
    has_photo: false,
    addresses: [],
  }) as unknown as Contact;
/** That person, as somebody to invite. */
const offer = ({ id, list_id, display_name }: Contact, at: number): GuestOffer => ({
  id,
  list_id,
  was: null,
  entry: `${display_name} <${display_name}@example.com>`,
  name: display_name,
  address: `${display_name}@example.com`,
  is_first_choice: at === 0,
});
const NO_ONE: string[] = [];
const picker = () => <AttendeePicker value={NO_ONE} onChange={() => {}} organizer={null} />;

/** The next `dataVersion`, and what the search finds by then. */
async function booksRead(hits: Contact[], again: () => void): Promise<void> {
  const before = h.searches;
  h.hits = hits;
  h.dataVersion += 1;
  again();
  await waitFor(() => expect(h.searches).toBe(before + 1));
  await act(async () => {});
}

afterEach(() => {
  h.hits = [];
  h.slow = null;
  h.searches = 0;
});

describe('a contact search that is still open when a book comes in', () => {
  it('shows who the contacts view had not found', async () => {
    const { rerender } = render(<ContactsView />);
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'an' } });
    await waitFor(() => expect(h.searches).toBe(1));
    expect(screen.queryByText('Anna')).toBeNull();
    await booksRead([person('Anna')], () => rerender(<ContactsView />));
    expect(screen.getByText('Anna')).toBeTruthy();
  });

  it('offers who the attendee picker had not found', async () => {
    const { rerender } = render(picker());
    const input = screen.getByRole('combobox');
    act(() => input.focus());
    fireEvent.change(input, { target: { value: 'an' } });
    await waitFor(() => expect(h.searches).toBe(1));
    expect(input.getAttribute('aria-expanded')).toBe('false');
    await booksRead([person('Anna')], () => rerender(picker()));
    expect(input.getAttribute('aria-expanded')).toBe('true');
    expect(screen.getByRole('option', { selected: true }).textContent).toContain('Anna');
  });

  it('keeps the highlighted person, and a closed popup closed', async () => {
    h.hits = [person('Anna'), person('Anton')];
    const { rerender } = render(picker());
    const input = screen.getByRole('combobox');
    act(() => input.focus());
    fireEvent.change(input, { target: { value: 'an' } });
    await screen.findAllByRole('option');
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    const three = [person('Andrea'), person('Anna'), person('Anton')];
    await booksRead(three, () => rerender(picker()));
    expect(screen.getAllByRole('option')).toHaveLength(3);
    expect(screen.getByRole('option', { selected: true }).textContent).toContain('Anton');

    fireEvent.keyDown(input, { key: 'Escape' });
    await booksRead([person('Anna')], () => rerender(picker()));
    expect(input.getAttribute('aria-expanded')).toBe('false');
  });

  it('keeps the highlighted person whom the new hits push out', async () => {
    h.hits = [person('Anna'), { ...person('Anton'), id: 'x|1' }];
    const added = vi.fn();
    const own = () => <AttendeePicker value={NO_ONE} onChange={added} organizer={null} />;
    const { rerender } = render(own());
    const input = screen.getByRole('combobox');
    act(() => input.focus());
    fireEvent.change(input, { target: { value: 'an' } });
    await screen.findAllByRole('option');
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    // Changed in between, and behind more people than are shown.
    const many = Array.from({ length: 9 }, (_, i) => person(`An${i}`));
    await booksRead([...many, { ...person('Anton'), id: 'x|2' }], () => rerender(own()));
    expect(screen.getByRole('option', { selected: true }).textContent).toContain('Anton');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(added.mock.calls[0][0]).toEqual(['Anton <Anton@example.com>']);
  });

  it('keeps the highlight where two answers come at once', async () => {
    h.slow = [];
    h.hits = [person('Anna')];
    const { rerender } = render(picker());
    const input = screen.getByRole('combobox');
    act(() => input.focus());
    fireEvent.change(input, { target: { value: 'an' } });
    await waitFor(() => expect(h.searches).toBe(1));
    await booksRead([person('Alma'), person('Anna')], () => rerender(picker()));
    await act(async () => h.slow?.forEach((come) => come()));
    expect(screen.getByRole('option', { selected: true }).textContent).toContain('Anna');
  });

  it('shows an answer although the search was asked again since', async () => {
    h.slow = [];
    h.hits = [person('Anna')];
    const { rerender } = render(<ContactsView />);
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'an' } });
    await waitFor(() => expect(h.searches).toBe(1));
    await booksRead([person('Anna'), person('Anton')], () => rerender(<ContactsView />));
    await act(async () => h.slow?.[0]());
    expect(screen.getByText('Anna')).toBeTruthy();
    expect(screen.queryByText('Anton')).toBeNull();
    await act(async () => h.slow?.[1]());
    expect(screen.getByText('Anton')).toBeTruthy();
  });

  it('keeps the cursor of the contacts view on its contact', async () => {
    h.hits = [person('Bea'), person('Carl')];
    const { rerender } = render(<ContactsView />);
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'a' } });
    await screen.findByText('Bea');
    const list = screen.getByRole('listbox');
    act(() => list.focus());
    fireEvent.keyDown(list, { key: 'ArrowDown' });
    const at = () =>
      document.getElementById(list.getAttribute('aria-activedescendant') ?? '')?.textContent;
    expect(at()).toContain('Carl');
    const three = [person('Anna'), person('Bea'), person('Carl')];
    await booksRead(three, () => rerender(<ContactsView />));
    expect(at()).toContain('Carl');
    await booksRead([person('Anna')], () => rerender(<ContactsView />));
    expect(at()).toContain('Anna');
  });
});
