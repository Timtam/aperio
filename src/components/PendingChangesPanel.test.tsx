import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { PendingAccount, PendingChange, PendingChanges, Task } from '@aperio/shared';
import { aChange, aContact, anEdit, anEvent, anEventEdit, aTask } from '../testing/pendingChanges';

/** The page of the pending changes: what its list says, what its buttons do,
 *  and where the focus goes when the list changes under it. */

const host = vi.hoisted(() => ({
  list: { accounts: [], changes: [] } as unknown,
  fails: null as unknown,
  /** What the answer waits for. */
  slow: Promise.resolve() as Promise<unknown>,
  /** What a button does to the list before the host answers. */
  then: (() => {}) as () => void,
  answer: true as unknown,
  /** What the next reads of the list wait for; the others are there at once. */
  reads: [] as Promise<unknown>[],
  tasks: [] as unknown[],
  contacts: [] as unknown[],
  event: null as unknown,
  calls: [] as unknown[][],
  changed: (() => {}) as () => void,
}));
vi.mock('../api/client', () => {
  const press =
    (name: string) =>
    (...args: unknown[]) => {
      host.calls.push([name, ...args]);
      if (host.fails) return Promise.reject(host.fails as Error);
      host.then();
      return host.slow.then(() => host.answer);
    };
  return {
    pendingChanges: () => {
      const list = host.list;
      return host.reads.shift()?.then(() => list) ?? Promise.resolve(list);
    },
    listAccounts: () =>
      Promise.resolve([
        { id: 'google', display_name: 'Google' },
        { id: 'nextcloud', display_name: 'Nextcloud' },
      ]),
    retryPendingChange: press('retry'),
    discardPendingChange: press('discard'),
    decidePendingChange: press('decide'),
    pausePendingChanges: press('pause'),
    getTaskById: () => Promise.resolve(null),
    getTasks: () => Promise.resolve(host.tasks),
    getContacts: () => Promise.resolve(host.contacts),
    getEventById: (id: string, calendar: string) =>
      Promise.resolve(`${calendar}/${id}` === 'cal-1/event-1' ? host.event : null),
  };
});
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, tell: () => void) => {
    if (name === 'pending-changes') host.changed = tell;
    return Promise.resolve(() => {});
  },
}));
const announce = vi.fn();
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/calendarStoreContext', () => {
  const store = {
    calendars: [
      { id: 'cal-1', name: 'Arbeit' },
      { id: 'cal-2', name: 'Privat' },
    ],
    colorLabels: [],
    sectionsByList: {},
    taskLists: [],
  };
  return { useCalendarStore: () => store };
});
vi.mock('../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({ priorityScale: 'three' }),
}));
const openTaskDialog = vi.fn();
const openContactDialog = vi.fn();
const openEventDialog = vi.fn();
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ openContactDialog, openEventDialog, openTaskDialog }),
}));

import { PendingChangesPanel } from './PendingChangesPanel';

const google = (over: Partial<PendingAccount> = {}): PendingAccount => ({
  account_id: 'google',
  paused: false,
  hold: 'busy',
  next_at_ms: null,
  ...over,
});
const listOf = (...changes: PendingChange[]): PendingChanges => ({
  accounts: [google()],
  changes,
});

beforeEach(() => {
  host.list = listOf();
  host.fails = null;
  host.then = () => {};
  host.slow = Promise.resolve();
  host.reads = [];
  host.answer = true;
  host.tasks = [];
  host.contacts = [];
  host.event = null;
  host.calls = [];
  announce.mockClear();
  openContactDialog.mockClear();
  openEventDialog.mockClear();
  openTaskDialog.mockClear();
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

describe('PendingChangesPanel', () => {
  it('says of each entry what it does and where it stands, and shows one in full', async () => {
    host.list = listOf(
      aChange({ id: 'a', title: 'Milch', hold: 'busy' }),
      aChange({ id: 'b', title: 'Brot', kind: 'delete_task', state: 'question' }),
    );
    render(<PendingChangesPanel />);
    const options = within(await listbox()).getAllByRole('option');
    expect(options.map((option) => option.getAttribute('aria-label'))).toEqual([
      'Google › Brot, Aufgabe löschen, wartet auf deine Entscheidung',
      'Google › Milch, Aufgabe ändern, noch nicht gesendet',
    ]);
    fireEvent.keyDown(await listbox(), { key: 'End' });
    const detail = screen.getByRole('region', { name: 'Milch' });
    expect(
      within(detail).getByLabelText('Noch nicht gesendet, weil der Anbieter ausgelastet ist.'),
    ).toHaveAttribute('tabindex', '0');
    expect(within(detail).getByLabelText('Priorität: vorher Mittel, neu Hoch.')).toBeTruthy();
    expect(within(detail).getAllByRole('button').map((b) => b.textContent)).toEqual([
      'Jetzt versuchen',
      'Aufgabe öffnen',
      'Verwerfen',
    ]);
  });

  it('says so when nothing is pending, and nothing before it knows', async () => {
    render(<PendingChangesPanel />);
    expect(screen.queryByText('Nichts steht aus.')).toBeNull();
    expect(await screen.findByText('Nichts steht aus.')).toBeTruthy();
  });

  it('sends a change now and says where it stands then', async () => {
    // What held it before the press is no answer to it, nor is that you stopped
    // the account.
    host.list = { ...listOf(aChange({ hold: 'busy' })), accounts: [google({ paused: true })] };
    host.answer = aChange({ hold: 'sign_in' });
    render(<PendingChangesPanel />);
    await listbox();
    await press('Jetzt versuchen');
    expect(host.calls).toEqual([['retry', 'change-1']]);
    expect(announce).toHaveBeenLastCalledWith(
      'Noch nicht gesendet, weil der Anbieter eine neue Anmeldung verlangt.',
    );
    // The button is still there, and so is the focus.
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Jetzt versuchen' }));
  });

  it('keeps the pressed button while its change is on its way', async () => {
    host.list = listOf(aChange({ hold: 'busy' }));
    const { over, end } = pending();
    host.slow = over;
    host.answer = aChange({ hold: 'busy' });
    render(<PendingChangesPanel />);
    await listbox();
    await press('Jetzt versuchen');
    const button = screen.getByRole('button', { name: 'Jetzt versuchen' });
    expect(button).toHaveAttribute('aria-disabled', 'true');
    // Seeing people learn that something happens, too.
    expect(screen.getByLabelText('Wird gesendet …')).toBeTruthy();
    host.list = listOf(aChange({ state: 'sending' }));
    await act(async () => host.changed());
    expect(document.activeElement).toBe(button);
    host.list = listOf(aChange({ hold: 'busy' }));
    await act(async () => end());
    expect(screen.getByRole('button', { name: 'Jetzt versuchen' })).toBe(button);
    expect(button).toHaveAttribute('aria-disabled', 'false');
    expect(document.activeElement).toBe(button);
  });

  it('goes to the list once a button is over that the change no longer offers', async () => {
    host.list = listOf(aChange());
    host.answer = aChange({ state: 'landed' });
    host.then = () => {
      host.list = listOf(aChange({ state: 'landed' }));
    };
    render(<PendingChangesPanel />);
    await listbox();
    await press('Jetzt versuchen');
    expect(screen.queryByRole('button', { name: 'Jetzt versuchen' })).toBeNull();
    expect(document.activeElement).toBe(await listbox());
  });

  it('says what the newest list says, not one that was overtaken', async () => {
    const what = anEdit({ theirs: aTask(), can_keep_mine: true });
    host.list = listOf(aChange({ state: 'question', what }));
    render(<PendingChangesPanel />);
    await listbox();
    const [first, second] = [pending(), pending()];
    host.reads = [first.over, second.over];
    host.then = () => {
      host.list = listOf(aChange({ what }));
    };
    await press('Meine Änderung senden');
    await act(async () => host.changed());
    await act(async () => first.end());
    expect(announce).not.toHaveBeenCalled();
    await act(async () => second.end());
    expect(announce).toHaveBeenLastCalledWith('Deine Änderung wird gesendet.');
  });

  it('asks before it gives a change up, then stands on the entry beside it', async () => {
    const [a, b, c] = ['a', 'b', 'c'].map((id) => aChange({ id, title: id }));
    host.list = listOf(c, b, a);
    host.then = () => {
      host.list = listOf(c, a);
    };
    render(<PendingChangesPanel />);
    fireEvent.keyDown(await listbox(), { key: 'Home' });
    fireEvent.keyDown(await listbox(), { key: 'ArrowDown' });
    await press('Verwerfen');
    expect(host.calls).toEqual([]);
    const dialog = screen.getByRole('dialog', { name: 'Änderung verwerfen' });
    expect(within(dialog).getByText(/^Deine Änderung an „b“/)).toBeTruthy();
    await act(async () => {
      fireEvent.click(within(dialog).getByRole('button', { name: 'Verwerfen' }));
    });
    expect(host.calls).toEqual([['discard', 'b']]);
    await waitFor(() => expect(screen.getByRole('region', { name: 'c' })).toBeTruthy());
    expect(announce).toHaveBeenLastCalledWith('Änderung verworfen.');
    await waitFor(async () => expect(document.activeElement).toBe(await listbox()));
  });

  it('says where a change stands that could not be given up', async () => {
    host.list = listOf(aChange());
    host.answer = false;
    host.then = () => {
      host.list = listOf(aChange({ state: 'sending' }));
    };
    render(<PendingChangesPanel />);
    await listbox();
    await press('Verwerfen');
    const dialog = screen.getByRole('dialog', { name: 'Änderung verwerfen' });
    await act(async () => {
      fireEvent.click(within(dialog).getByRole('button', { name: 'Verwerfen' }));
    });
    expect(announce).toHaveBeenLastCalledWith('Wird gerade gesendet.');
  });

  it('keeps the focus in the page when the entry moved on behind the question', async () => {
    host.list = listOf(aChange());
    render(<PendingChangesPanel />);
    await listbox();
    await press('Verwerfen');
    const dialog = screen.getByRole('dialog', { name: 'Änderung verwerfen' });
    host.list = listOf(aChange({ state: 'landed' }));
    await act(async () => host.changed());
    const no = within(dialog).getByRole('button', { name: 'Abbrechen' });
    no.focus();
    await act(async () => {
      fireEvent.click(no);
    });
    expect(document.activeElement).toBe(await listbox());
  });

  it('says that yours is held where it is', async () => {
    const what = anEdit({ theirs: aTask(), can_keep_mine: true });
    host.list = listOf(aChange({ state: 'question', what }));
    host.then = () => {
      host.list = { ...listOf(aChange({ what })), accounts: [google({ paused: true })] };
    };
    render(<PendingChangesPanel />);
    await listbox();
    await press('Meine Änderung senden');
    expect(announce).toHaveBeenLastCalledWith(
      'Noch nicht gesendet, weil du dieses Konto pausiert hast.',
    );
  });

  it('decides for you or for the provider, and says when yours cannot go', async () => {
    const what = anEdit({
      theirs: aTask({ priority: 'low' }),
      their_fields: ['priority'],
      can_keep_mine: true,
    });
    host.list = listOf(aChange({ state: 'question', what }));
    const { unmount } = render(<PendingChangesPanel />);
    await listbox();
    await press('Meine Änderung senden');
    await press('Stand des Anbieters behalten');
    expect(host.calls).toEqual([
      ['decide', 'change-1', true],
      ['decide', 'change-1', false],
    ]);
    unmount();

    // Nothing is left there to send it to.
    host.list = listOf(
      aChange({ state: 'question', what: anEdit(), account_changed: true }),
    );
    render(<PendingChangesPanel />);
    expect(
      await screen.findByText(/^Aperio findet „Milch kaufen“ beim Anbieter nicht/),
    ).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Meine Änderung senden' })).toBeNull();
  });

  it('asks whether the guests may get mail, to send it or to give it up', async () => {
    const what = anEventEdit({ can_keep_mine: true });
    const asks = { state: 'question', mails: 'guests', asks_for_mail: true } as const;
    host.list = listOf(aChange({ kind: 'edit_event', what, ...asks }));
    render(<PendingChangesPanel />);
    await listbox();
    expect(screen.getByText(/^Die Teilnehmer von „Zahnarzt“ bekommen Post/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Stand des Anbieters behalten' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Verwerfen' })).toBeTruthy();
    await press('Jetzt senden');
    expect(host.calls).toEqual([['decide', 'change-1', true]]);
  });

  it('opens the task as it stands now', async () => {
    host.list = listOf(aChange());
    render(<PendingChangesPanel />);
    await listbox();
    await press('Aufgabe öffnen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Aperio findet „Milch kaufen“ nicht\./),
    );
    const now: Task = aTask({ title: 'Milch und Brot kaufen' });
    host.tasks = [now];
    await press('Aufgabe öffnen');
    expect(openTaskDialog).toHaveBeenCalledWith(now);
  });

  it('opens the contact as it stands now', async () => {
    host.list = listOf(aChange({ kind: 'edit_contact' }));
    render(<PendingChangesPanel />);
    await listbox();
    await press('Kontakt öffnen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Aperio findet „Ada Lovelace“ nicht\./),
    );
    host.contacts = [aContact({ id: 'other' }), aContact({ notes: 'Turin' })];
    await press('Kontakt öffnen');
    expect(openContactDialog).toHaveBeenCalledWith(host.contacts[1]);
    expect(openTaskDialog).not.toHaveBeenCalled();
  });

  it('names both calendars of an event that moves', async () => {
    host.list = listOf(
      aChange({
        kind: 'create_event',
        list_id: 'cal-1',
        origin: { list_id: 'cal-2', of_series: false },
      }),
    );
    render(<PendingChangesPanel />);
    await listbox();
    expect(
      await screen.findByText(/Aus dem Kalender „Privat“ in den Kalender „Arbeit“\./),
    ).toBeTruthy();
  });

  it('opens the event as it stands now', async () => {
    host.list = listOf(aChange({ kind: 'edit_event' }));
    render(<PendingChangesPanel />);
    await listbox();
    await press('Termin öffnen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Aperio findet „Zahnarzt“ nicht\./),
    );
    host.event = anEvent({ location: 'Praxis' });
    await press('Termin öffnen');
    expect(openEventDialog).toHaveBeenCalledWith(host.event);
    expect(openTaskDialog).not.toHaveBeenCalled();
  });

  it('names one occurrence by its day, beside its siblings of the same name', async () => {
    const on = (day: number) => new Date(2026, 11, day, 9, 30).toISOString();
    host.list = listOf(
      aChange({ kind: 'delete_event', id: 'a', occurrence: on(31) }),
      aChange({ kind: 'delete_event', id: 'b', occurrence: on(24) }),
    );
    render(<PendingChangesPanel />);
    const options = within(await listbox()).getAllByRole('option');
    expect(options.map((option) => option.textContent)).toEqual([
      expect.stringContaining('Zahnarzt am 24. Dezember 2026'),
      expect.stringContaining('Zahnarzt am 31. Dezember 2026'),
    ]);
    await press('Termin öffnen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Aperio findet „Zahnarzt am 24\. Dezember 2026“ nicht\./),
    );
  });

  it('keeps the focus in the page when the entry in use goes by itself', async () => {
    host.list = listOf(aChange());
    render(<PendingChangesPanel />);
    await listbox();
    (await screen.findByRole('button', { name: 'Jetzt versuchen' })).focus();
    host.list = listOf();
    await act(async () => host.changed());
    await screen.findByText('Nichts steht aus.');
    expect((document.activeElement as HTMLElement).textContent).toMatch(/^Änderungen, die noch/);
  });

  it('leaves the focus alone where it was never in the page', async () => {
    host.list = listOf(aChange());
    render(<PendingChangesPanel />);
    await listbox();
    host.list = listOf();
    await act(async () => host.changed());
    await screen.findByText('Nichts steht aus.');
    expect(document.activeElement).toBe(document.body);
  });

  it('stops an account and lets it go on, by its name', async () => {
    host.list = listOf(aChange());
    host.then = () => {
      host.list = {
        accounts: [google({ paused: true })],
        changes: [aChange()],
      };
    };
    render(<PendingChangesPanel />);
    await listbox();
    expect(screen.getByLabelText('Google: Der Anbieter ist ausgelastet.')).toBeTruthy();
    await press('Google pausieren');
    expect(host.calls).toEqual([['pause', 'google', true]]);
    expect(announce).toHaveBeenLastCalledWith('Google ist pausiert.');
    // The same button lets it go on, and the focus stays on it.
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Google fortsetzen' }));
  });

  it('says a failure in words and keeps the list', async () => {
    host.list = listOf(aChange());
    host.fails = { code: 'internal', message: 'kaputt' };
    render(<PendingChangesPanel />);
    await listbox();
    await press('Jetzt versuchen');
    expect(announce).toHaveBeenLastCalledWith(
      expect.stringMatching(/^Das hat nicht geklappt: (?!.*\[object)/),
      'assertive',
    );
    expect(await listbox()).toBeTruthy();
  });
});
