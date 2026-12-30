import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared/testing/capabilities';

import type { AccountRow, Calendar, TaskList } from '../api/types';
import { asks, words } from '@aperio/shared/testing/removals';

/** Renaming and deleting a calendar or a list from its row in the sidebar: what stays open,
 *  and where the keyboard is afterwards. */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  announced: [] as string[],
  store: {} as Record<string, unknown>,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => void h.announced.push(message),
}));
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => ({ dataVersion: 0 }) }));
vi.mock('../state/useSidebarExpansion', () => {
  const expansion = { isExpanded: () => true, setExpanded: () => {} };
  return { useSidebarExpansion: () => expansion };
});
vi.mock('../state/viewStateContext', () => {
  const view = { focusedCalendarId: null, enterFocus: () => {}, exitFocus: () => {} };
  return { useViewState: () => view };
});
vi.mock('../state/useRefreshFailures', () => {
  const failures = new Map();
  return { useRefreshFailures: () => failures };
});
vi.mock('./accountsNeedingConnect', () => ({
  fetchAccountsNeedingConnect: () => Promise.resolve([]),
}));

import { Sidebar } from './Sidebar';

const row = (id: string, name: string, account_id: string) => ({
  id,
  name,
  account_id,
  read_only: false,
  color: null,
  color_label: null,
});
const account = (id: string, display_name: string) => ({
  id,
  display_name,
  adapter_kind: id,
  holds_data: true,
});
const refreshCalendars = vi.fn(() => Promise.resolve());

beforeEach(() => {
  h.announced.length = 0;
  h.invoke.mockReset();
  refreshCalendars.mockClear();
  const calendars = [row('own', 'Haus', 'local'), row('theirs', 'Arbeit', 'caldav')];
  const list = { ...row('list', 'Einkauf', 'caldav'), parent_id: null };
  const task_capabilities = { ...DEFAULT_TASK_CAPABILITIES, delete_lists: true };
  const nothing = () => Promise.resolve();
  h.store = {
    accounts: [account('local', 'Lokal'), account('caldav', 'Nextcloud')] as AccountRow[],
    calendars: calendars as unknown as Calendar[],
    taskLists: [{ ...list, task_capabilities }] as unknown as TaskList[],
    contactLists: [],
    colorLabels: [],
    selectedCalendarIds: new Set(['own', 'theirs']),
    selectedTaskListIds: new Set(['list']),
    selectedContactListIds: new Set(),
    refreshAccounts: nothing,
    refreshCalendars,
    refreshTaskLists: nothing,
    refreshContactLists: nothing,
    refreshColorLabels: nothing,
  };
});

/** The sidebar beside a button elsewhere, with the keyboard on the row `name`. */
async function on(name: string, answers: Record<string, (taken: never) => unknown>) {
  h.invoke.mockImplementation(async (call: string, taken: never) => answers[call]?.(taken));
  render(
    <>
      <Sidebar collapsed={false} />
      <button type="button">Kalender</button>
    </>,
  );
  const tree = await screen.findByRole('tree');
  const label = (await screen.findAllByText(name))[0];
  act(() => tree.focus());
  fireEvent.click(label);
  return tree;
}

const openMenu = (tree: HTMLElement) =>
  act(async () => void fireEvent.keyDown(tree, { key: 'ContextMenu' }));

async function rename(name: string, stands: 'whole' | 'nothing') {
  const said = stands === 'whole' ? words('Umbenannt.') : words('Bitte gib einen Namen ein.');
  const tree = await on(name, {
    show_context_menu: () => 'rename',
    rename_container: () => ({ said, stands }),
  });
  await openMenu(tree);
  return { tree, field: screen.getByRole('textbox') };
}

describe('renaming', () => {
  it('keeps the field open where the name is not taken, to try again', async () => {
    const { field } = await rename('Haus', 'nothing');
    expect(document.activeElement).toBe(field);
    fireEvent.change(field, { target: { value: '' } });
    await act(async () => void fireEvent.keyDown(field, { key: 'Enter' }));
    expect(h.announced).toEqual(['Bitte gib einen Namen ein.']);
    expect(document.activeElement).toBe(screen.getByRole('textbox'));
    // Whoever leaves it gives up.
    await act(async () => void fireEvent.blur(field));
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('goes back to the tree once it has another name', async () => {
    const { tree, field } = await rename('Haus', 'whole');
    await act(async () => void fireEvent.keyDown(field, { key: 'Enter' }));
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(document.activeElement).toBe(tree);
  });

  it('leaves the field of another row open while the provider takes a name', async () => {
    const asked: string[] = [];
    let taken = () => {};
    const done = { said: words('Umbenannt.'), stands: 'whole' };
    const tree = await on('Haus', {
      show_context_menu: () => 'rename',
      rename_container: ({ name }: { name: string }) => {
        asked.push(name);
        if (asked.length > 1) return done;
        return new Promise((resolve) => void (taken = () => resolve(done)));
      },
    });
    const press = (key: string) =>
      act(async () => void fireEvent.keyDown(screen.getByRole('textbox'), { key }));
    const type = (value: string) =>
      fireEvent.change(screen.getByRole('textbox'), { target: { value } });
    await openMenu(tree);
    type('Heim');
    await press('Enter');
    await press('Escape');
    fireEvent.click(screen.getByText('Einkauf'));
    await openMenu(tree);
    type('Besorgen');
    await act(async () => taken());
    expect(screen.getByRole<HTMLInputElement>('textbox').value).toBe('Besorgen');
    await press('Enter');
    expect(asked).toEqual(['Heim', 'Besorgen']);
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('says what an empty name does only where it does it', async () => {
    const own = await rename('Haus', 'nothing');
    expect(own.field.getAttribute('aria-label')).not.toMatch(/leer/);
    await act(async () => void fireEvent.keyDown(own.field, { key: 'Escape' }));
    fireEvent.click(screen.getByText('Arbeit'));
    await openMenu(own.tree);
    expect(screen.getByRole('textbox').getAttribute('aria-label')).toMatch(/leer/);
  });
});

describe('deleting', () => {
  it('leaves the keyboard where you went while the provider deletes', async () => {
    let deleted = () => {};
    const sure = asks('sure', 'Wirklich?', { yes: '!Bestätigen' });
    const tree = await on('Einkauf', {
      show_context_menu: () => 'delete',
      delete_container: ({ said }: { said: { go: boolean; answers: object } }) => {
        if (Object.keys(said.answers).length === 0) return sure;
        if (!said.go) return { step: 'ready' };
        const done = { step: 'done', said: words('Gelöscht.'), stands: 'whole' };
        return new Promise((resolve) => void (deleted = () => resolve(done)));
      },
    });
    await openMenu(tree);
    const yes = await screen.findByRole('button', { name: 'Bestätigen' });
    await act(async () => void fireEvent.click(yes));
    await waitFor(() => expect(document.activeElement).toBe(tree));
    const elsewhere = screen.getByRole('button', { name: 'Kalender' });
    act(() => elsewhere.focus());
    await act(async () => deleted());
    await waitFor(() => expect(h.announced).toEqual(['Gelöscht.']));
    expect(document.activeElement).toBe(elsewhere);
  });
});
