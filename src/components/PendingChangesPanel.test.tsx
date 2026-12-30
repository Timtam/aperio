import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import {
  hostTold,
  installHost,
  type PendingActions,
  type PendingEntry,
  type PendingList,
} from '@aperio/shared';
import { hostThat } from '@aperio/shared/testing/host';
import { aContact, anEvent, aTask } from '@aperio/shared/testing/items';
import { anEntry, google, landed, listOf, offers } from '@aperio/shared/testing/pendingChanges';
import { words } from '@aperio/shared/testing/removals';

/** The page of the pending changes: what its list says, what its buttons do,
 *  and where the focus goes when the list changes under it. The words are the
 *  host's. */

const host = vi.hoisted(() => ({
  task: null as unknown,
  contacts: [] as unknown[],
  event: null as unknown,
}));
vi.mock('../api/client', () => ({
  getTaskById: (id: string, list: string) =>
    Promise.resolve(`${list}/${id}` === 'list-1/task-1' ? host.task : null),
  getContacts: () => Promise.resolve(host.contacts),
  getEventById: (id: string, calendar: string) =>
    Promise.resolve(`${calendar}/${id}` === 'cal-1/event-1' ? host.event : null),
}));
const announce = vi.fn();
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
const openTaskDialog = vi.fn();
const openContactDialog = vi.fn();
const openEventDialog = vi.fn();
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openContactDialog, openEventDialog, openTaskDialog }),
}));

import { PendingChangesPanel } from './PendingChangesPanel';

let list: PendingList;
/** What a button does to the list before the host answers. */
let then: () => void;
let fails: Error | null;
/** What the answer waits for. */
let slow: Promise<unknown>;
/** What the next reads of the list wait for; the others are there at once. */
let reads: Promise<unknown>[];
let calls: unknown[][];

beforeEach(() => {
  list = listOf();
  then = () => {};
  fails = null;
  slow = Promise.resolve();
  reads = [];
  calls = [];
  Object.assign(host, { task: null, contacts: [], event: null });
  for (const said of [announce, openContactDialog, openEventDialog, openTaskDialog]) {
    said.mockClear();
  }
  const pressed = async <T,>(call: unknown[], answer: T): Promise<T> => {
    calls.push(call);
    if (fails) throw fails;
    then();
    await slow;
    return answer;
  };
  installHost(
    hostThat({
      pending_changes: async () => {
        const now = list;
        await reads.shift();
        return now;
      },
      retry_pending_change: ({ id }) =>
        pressed(['retry', id], { state: 'waiting', said: words('Wartet weiter.') }),
      discard_pending_change: ({ id }) => pressed(['discard', id], words('Verworfen.')),
      decide_pending_change: ({ id, keep_mine }) =>
        pressed(['decide', id, keep_mine], words('Entschieden.')),
      pause_pending_changes: ({ account_id, paused }) =>
        pressed(['pause', account_id, paused], null),
    }),
  );
});
afterEach(() => {
  document.body.innerHTML = '';
});

/** A promise the test ends itself. */
const pending = () => {
  let end = () => {};
  const over = new Promise<void>((resolve) => {
    end = resolve;
  });
  return { over, end };
};
const listbox = () => screen.findByRole('listbox', { name: 'Änderungen' });
const press = async (name: string) => {
  // The list is there a moment before the entry it opens at.
  const button = await screen.findByRole('button', { name });
  button.focus();
  await act(async () => {
    fireEvent.click(button);
  });
};
const changed = () => act(async () => hostTold({ kind: 'pending_changes' }));
const shown = async (...entries: PendingEntry[]) => {
  list = listOf(...entries);
  const view = render(<PendingChangesPanel />);
  await listbox();
  return view;
};
const question = () => screen.getByRole('dialog', { name: 'Änderung verwerfen' });

describe('PendingChangesPanel', () => {
  it('says of each entry what it does and where it stands, and shows one in full', async () => {
    await shown(
      anEntry({ id: 'b', title: words('Brot'), summary: words('Aufgabe löschen, fragt') }),
      anEntry({
        id: 'a',
        parts: [words('Titel: neu Milch.'), words('Priorität: neu Hoch.')],
        cannot_keep: words('Das geht nicht mehr.'),
      }),
    );
    const options = within(await listbox()).getAllByRole('option');
    expect(options.map((option) => option.getAttribute('aria-label'))).toEqual([
      'Google › Brot, Aufgabe löschen, fragt',
      'Google › Milch, Aufgabe ändern, wartet',
    ]);
    fireEvent.keyDown(await listbox(), { key: 'End' });
    const detail = screen.getByRole('region', { name: 'Milch' });
    const note = (text: string) => within(detail).getByLabelText(text);
    expect(note('Der Anbieter ist ausgelastet.')).toHaveAttribute('tabindex', '0');
    expect(note('Titel: neu Milch. Priorität: neu Hoch.')).toBeTruthy();
    expect(note('Das geht nicht mehr.')).toBeTruthy();
    expect(within(detail).getAllByRole('button').map((b) => b.textContent)).toEqual([
      'Jetzt versuchen',
      'Aufgabe öffnen',
      'Verwerfen',
    ]);
  });

  it('offers what the host says can be done, and nothing else', async () => {
    const all: PendingActions = {
      retry: true,
      keep_mine: words('Meine senden'),
      keep_theirs: words('Ihre behalten'),
      open: { of: 'event', id: 'event-1', calendar_id: 'cal-1' },
      discard: words('Weg damit?'),
      remove: true,
    };
    await shown(anEntry({ id: 'a', can: all }), anEntry({ id: 'b', can: offers() }));
    const buttons = () =>
      within(screen.getByRole('region', { name: 'Milch' })).queryAllByRole('button');
    fireEvent.keyDown(await listbox(), { key: 'Home' });
    expect(buttons().map((b) => b.textContent)).toEqual([
      'Jetzt versuchen',
      'Meine senden',
      'Ihre behalten',
      'Termin öffnen',
      'Verwerfen',
      'Aus der Liste entfernen',
    ]);
    fireEvent.keyDown(await listbox(), { key: 'End' });
    expect(buttons()).toEqual([]);
  });

  it('says so when nothing is pending, and nothing before it knows', async () => {
    render(<PendingChangesPanel />);
    expect(screen.queryByText('Nichts steht aus.')).toBeNull();
    expect(await screen.findByText('Nichts steht aus.')).toBeTruthy();
  });

  it('sends a change now and says where it stands then', async () => {
    await shown(anEntry());
    await press('Jetzt versuchen');
    expect(calls).toEqual([['retry', 'change-1']]);
    expect(announce).toHaveBeenLastCalledWith('Wartet weiter.');
    // The button is still there, and so is the focus.
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Jetzt versuchen' }));
  });

  it('keeps the pressed button while its change is on its way', async () => {
    const { over, end } = pending();
    slow = over;
    await shown(anEntry());
    await press('Jetzt versuchen');
    const button = screen.getByRole('button', { name: 'Jetzt versuchen' });
    expect(button).toHaveAttribute('aria-disabled', 'true');
    // Seeing people learn that something happens, too.
    expect(screen.getByLabelText('Wird gesendet …')).toBeTruthy();
    list = listOf(anEntry({ state: 'sending', can: offers() }));
    await changed();
    expect(document.activeElement).toBe(button);
    list = listOf(anEntry());
    await act(async () => end());
    expect(screen.getByRole('button', { name: 'Jetzt versuchen' })).toBe(button);
    expect(button).toHaveAttribute('aria-disabled', 'false');
    expect(document.activeElement).toBe(button);
  });

  it('goes to the list once a button is over that the change no longer offers', async () => {
    then = () => {
      list = listOf(landed());
    };
    await shown(anEntry());
    await press('Jetzt versuchen');
    expect(screen.queryByRole('button', { name: 'Jetzt versuchen' })).toBeNull();
    expect(document.activeElement).toBe(await listbox());
  });

  it('says how it went once the newest list is there, not one that was overtaken', async () => {
    await shown(anEntry({ can: offers({ keep_mine: words('Meine senden') }) }));
    const [first, second] = [pending(), pending()];
    reads = [first.over, second.over];
    await press('Meine senden');
    await changed();
    await act(async () => first.end());
    expect(announce).not.toHaveBeenCalled();
    await act(async () => second.end());
    expect(announce).toHaveBeenLastCalledWith('Entschieden.');
  });

  it('asks before it gives a change up, then stands on the entry beside it', async () => {
    const [a, b, c] = ['a', 'b', 'c'].map((id) => anEntry({ id, title: words(id) }));
    then = () => {
      list = listOf(c, a);
    };
    await shown(c, b, a);
    fireEvent.keyDown(await listbox(), { key: 'Home' });
    fireEvent.keyDown(await listbox(), { key: 'ArrowDown' });
    await press('Verwerfen');
    expect(calls).toEqual([]);
    expect(within(question()).getByText('Milch geht verloren.')).toBeTruthy();
    await act(async () => {
      fireEvent.click(within(question()).getByRole('button', { name: 'Verwerfen' }));
    });
    expect(calls).toEqual([['discard', 'b']]);
    await waitFor(() => expect(screen.getByRole('region', { name: 'a' })).toBeTruthy());
    expect(announce).toHaveBeenLastCalledWith('Verworfen.');
    await waitFor(async () => expect(document.activeElement).toBe(await listbox()));
  });

  it('takes one that is over out of the list without asking', async () => {
    await shown(anEntry({ state: 'given_up', can: offers({ remove: true }) }));
    await press('Aus der Liste entfernen');
    expect(calls).toEqual([['discard', 'change-1']]);
    expect(announce).toHaveBeenLastCalledWith('Verworfen.');
  });

  it('keeps the focus in the page when the entry moved on behind the question', async () => {
    await shown(anEntry());
    await press('Verwerfen');
    list = listOf(landed());
    await changed();
    const no = within(question()).getByRole('button', { name: 'Abbrechen' });
    no.focus();
    await act(async () => {
      fireEvent.click(no);
    });
    expect(document.activeElement).toBe(await listbox());
  });

  it('decides for you or for the provider', async () => {
    const can = offers({ keep_mine: words('Meine senden'), keep_theirs: words('Ihre behalten') });
    await shown(anEntry({ can }));
    await press('Meine senden');
    await press('Ihre behalten');
    expect(calls).toEqual([
      ['decide', 'change-1', true],
      ['decide', 'change-1', false],
    ]);
  });

  it('opens the task as it stands now', async () => {
    await shown(anEntry());
    await press('Aufgabe öffnen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Aperio findet „Milch“ nicht\./),
    );
    const now = aTask({ title: 'Milch und Brot kaufen' });
    host.task = now;
    await press('Aufgabe öffnen');
    expect(openTaskDialog).toHaveBeenCalledWith(now);
  });

  it('opens the contact as it stands now', async () => {
    const item = { of: 'contact', id: 'contact-1', list_id: 'book-1' } as const;
    await shown(anEntry({ title: words('Ada'), can: offers({ open: item }) }));
    await press('Kontakt öffnen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Aperio findet „Ada“ nicht\./),
    );
    host.contacts = [aContact({ id: 'other' }), aContact({ notes: 'Turin' })];
    await press('Kontakt öffnen');
    expect(openContactDialog).toHaveBeenCalledWith(host.contacts[1]);
    expect(openTaskDialog).not.toHaveBeenCalled();
  });

  it('opens the event as it stands now', async () => {
    const item = { of: 'event', id: 'event-1', calendar_id: 'cal-1' } as const;
    await shown(anEntry({ title: words('Zahnarzt'), can: offers({ open: item }) }));
    await press('Termin öffnen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Aperio findet „Zahnarzt“ nicht\./),
    );
    host.event = anEvent({ location: 'Praxis' });
    await press('Termin öffnen');
    expect(openEventDialog).toHaveBeenCalledWith(host.event);
    expect(openTaskDialog).not.toHaveBeenCalled();
  });

  it('keeps the focus in the page when the entry in use goes by itself', async () => {
    await shown(anEntry());
    (await screen.findByRole('button', { name: 'Jetzt versuchen' })).focus();
    list = listOf();
    await changed();
    await screen.findByText('Nichts steht aus.');
    expect((document.activeElement as HTMLElement).textContent).toMatch(/^Änderungen, die noch/);
  });

  it('leaves the focus alone where it was never in the page', async () => {
    await shown(anEntry());
    list = listOf();
    await changed();
    await screen.findByText('Nichts steht aus.');
    expect(document.activeElement).toBe(document.body);
  });

  it('stops an account and lets it go on, by its name', async () => {
    then = () => {
      list = { ...listOf(anEntry()), accounts: [google({ paused: true })] };
    };
    await shown(anEntry());
    expect(screen.getByLabelText('Google: Ausgelastet.')).toBeTruthy();
    await press('Google pausieren');
    expect(calls).toEqual([['pause', 'google', true]]);
    expect(announce).toHaveBeenLastCalledWith('Google ist pausiert.');
    // The same button lets it go on, and the focus stays on it.
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Google fortsetzen' }));
  });

  it('says a failure in words and keeps the list', async () => {
    fails = Object.assign(new Error('kaputt'), { code: 'internal' });
    await shown(anEntry());
    await press('Jetzt versuchen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Das hat nicht geklappt: (?!.*\[object)/),
      'assertive',
    );
    expect(await listbox()).toBeTruthy();
  });
});
