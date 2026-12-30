import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';

import { DEFAULT_TASK_CAPABILITIES } from '@aperio/shared/testing/capabilities';

import type { AccountRow, Calendar, CalendarEvent, Task, TaskList } from '../api/types';
import '../api/host';
import { LOSES, brought, broughtBy } from '@aperio/shared/testing/bringing';
import { anEvent } from '@aperio/shared/testing/items';
import { stored } from '@aperio/shared/testing/settingsHost';
import { WITHOUT_TIME, asksFirst, isDone, wentOut } from '@aperio/shared/testing/taskActions';

/**
 * What is dropped on a row of the sidebar: the host asks, moves and words it. The question
 * is opened from a row inside the sidebar's tree; its keys belong to the question, not to
 * the tree (Enter on its button toggled the focused row and never pressed it).
 */

const invokeMock = vi.hoisted(() => vi.fn());
/** What the sidebar announced, in order. */
const announced = vi.hoisted(() => [] as string[]);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const ACCOUNTS = [
  { id: 'acc-ews', adapter_kind: 'ews', display_name: 'Exchange', holds_data: true },
  { id: 'acc-icloud', adapter_kind: 'icloud', display_name: 'iCloud', holds_data: true },
] as unknown as AccountRow[];
const CALENDARS = [
  { id: 'cal-work', name: 'Arbeit', read_only: false, account_id: 'acc-ews' },
  { id: 'cal-home', name: 'Privat', read_only: false, account_id: 'acc-icloud' },
  { id: 'cal-berlin', name: 'Büro Berlin', read_only: false, account_id: 'acc-ews' },
] as unknown as Calendar[];

/** A list that keeps times, and one that keeps whole days only. */
const TASK_LISTS = [
  {
    id: 'L1',
    name: 'Erledigen',
    read_only: false,
    account_id: 'acc-icloud',
    color: null,
    color_label: null,
    parent_id: null,
    task_capabilities: DEFAULT_TASK_CAPABILITIES,
  },
  {
    id: 'L2',
    name: 'Exchange-Aufgaben',
    read_only: false,
    account_id: 'acc-ews',
    color: null,
    color_label: null,
    parent_id: null,
    task_capabilities: { ...DEFAULT_TASK_CAPABILITIES, task_time_of_day: false },
  },
] as unknown as TaskList[];

/** A task at 10:00, in the list that keeps times. */
const TIMED_TASK = {
  id: 'task-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Arzt anrufen',
  status: 'open',
  section_id: null,
  scheduled_date: '2026-12-14',
  scheduled_time: '10:00:00',
  scheduled_end_time: null,
  deadline_date: null,
  deadline_time: null,
} as unknown as Task;

const EVENT = anEvent({ id: 'ev-1', calendar_id: 'cal-work', title: 'Quartalsrunde' });

const hooks = vi.hoisted(() => ({
  store: {} as Record<string, unknown>,
  dialogs: {} as Record<string, unknown>,
  expansion: { isExpanded: () => true, setExpanded: () => {} },
  view: { focusedCalendarId: null, enterFocus: () => {}, exitFocus: () => {} },
  failures: new Map(),
}));
hooks.store = {
  accounts: ACCOUNTS,
  refreshAccounts: () => Promise.resolve(),
  calendars: CALENDARS,
  selectedCalendarIds: new Set(['cal-work', 'cal-home']),
  refreshCalendars: () => Promise.resolve(),
  taskLists: TASK_LISTS,
  selectedTaskListIds: new Set(['L1', 'L2']),
  refreshTaskLists: () => Promise.resolve(),
  contactLists: [],
  selectedContactListIds: new Set(),
  refreshContactLists: () => Promise.resolve(),
  colorLabels: [],
};
hooks.dialogs = {
  openSettings: () => {},
  openTaskMembers: () => {},
  openSectionDialog: () => {},
  invalidateData: () => {},
  readWait: () => (read: () => Promise<unknown>) => read(),
  stepWriteWait: () => (_inSteps: boolean, write: () => Promise<unknown>) => write(),
};
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => hooks.store }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => hooks.dialogs }));
vi.mock('../state/useSidebarExpansion', () => ({ useSidebarExpansion: () => hooks.expansion }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => hooks.view }));
vi.mock('../state/useRefreshFailures', () => ({ useRefreshFailures: () => hooks.failures }));
vi.mock('./accountsNeedingConnect', () => ({
  fetchAccountsNeedingConnect: () => Promise.resolve([]),
}));

afterEach(() => {
  document.body.innerHTML = '';
  announced.length = 0;
  invokeMock.mockReset();
});

const kindOf = { event: 'application/aperio-event', task: 'application/aperio-task' };

/** Drops `item` on the row named so; what the host answers is up to the test. */
async function drop(kind: 'event' | 'task', item: CalendarEvent | Task, name: string) {
  if (screen.queryByRole('tree') === null) {
    const { Sidebar } = await import('./Sidebar');
    render(<Sidebar collapsed={false} />);
  }
  const rows = await screen.findAllByRole('treeitem');
  const row = rows.find((el) => (el.textContent ?? '').includes(name));
  expect(row).toBeTruthy();
  const payload = JSON.stringify(item);
  const dataTransfer = {
    types: [kindOf[kind]],
    getData: (type: string) => (type === kindOf[kind] ? payload : ''),
  };
  await act(async () => {
    fireEvent.drop(row!, { dataTransfer });
  });
}

describe('Sidebar → dropping an event on another calendar', () => {
  const written = () => broughtBy(invokeMock.mock.calls);
  const question = () => screen.findByRole('dialog', { name: 'Trotzdem?' });
  async function dropOnPrivat() {
    const answer = asksFirst(LOSES, brought('Verschoben.'));
    invokeMock.mockImplementation((command: string, payload?: unknown) =>
      command === 'bring_event' ? Promise.resolve(answer(payload)) : new Promise(() => {}),
    );
    await drop('event', EVENT, 'Privat');
    return question();
  }

  it('leaves Enter and Space on the question’s buttons to the buttons, not the tree', async () => {
    const asked = await dropOnPrivat();
    for (const name of ['Abbrechen', 'Bestätigen']) {
      const button = within(asked).getByRole('button', { name });
      for (const key of ['Enter', ' ']) {
        // Not cancelled: the button's own activation still happens.
        expect(fireEvent.keyDown(button, { key })).toBe(true);
      }
    }
    // And no row of the tree was switched on or off while answering.
    expect(stored.visibility).toEqual({ calendars: {}, tasks: {}, contacts: {} });
  });

  it('moves it once the answer is yes, and says what became of it', async () => {
    const asked = await dropOnPrivat();
    fireEvent.click(within(asked).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(announced).toEqual(['Verschoben.']));
    expect(written()).toMatchObject([
      { event_id: 'ev-1', calendar_id: 'cal-work', way: 'move', into: 'cal-home' },
    ]);
  });

  it('moves nothing on Abbrechen', async () => {
    const asked = await dropOnPrivat();
    fireEvent.click(within(asked).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Trotzdem?' })).toBeNull());
    expect(written()).toEqual([]);
    expect(announced).toEqual([]);
  });

  it('says that nothing was moved where the sidebar is gone before the question', async () => {
    let ask: () => void = () => {};
    invokeMock.mockImplementation((command: string, payload?: unknown) =>
      command === 'bring_event'
        ? new Promise((resolve) => {
            ask = () => resolve(asksFirst(LOSES, brought('Verschoben.'))(payload));
          })
        : new Promise(() => {}),
    );
    await drop('event', EVENT, 'Privat');
    cleanup();
    await act(async () => ask());
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(/^„Quartalsrunde“ wurde nicht verschoben: Aperio wollte vorher/);
    expect(written()).toEqual([]);
  });

  it('takes it on from where it is by then, whichever of its dates was dragged', async () => {
    const answers: ((to: string) => void)[] = [];
    invokeMock.mockImplementation((command: string) =>
      command === 'bring_event'
        ? new Promise((resolve) => {
            answers.push((to) => {
              const event = { ...EVENT, id: `ev-in-${to}`, calendar_id: to };
              resolve(brought(`In ${to}.`, { event }));
            });
          })
        : new Promise(() => {}),
    );
    const day = '2026-12-21T09:00:00.000Z';
    const date = { ...EVENT, id: `ev-1@${day}`, series_id: 'ev-1', occurrence_start: day };
    await drop('event', EVENT, 'Privat');
    await drop('event', date, 'Büro Berlin');
    expect(answers).toHaveLength(1);
    await act(async () => answers[0]('cal-home'));
    await waitFor(() => expect(answers).toHaveLength(2));
    await act(async () => answers[1]('cal-berlin'));
    expect(announced).toEqual(['In cal-home.', 'In cal-berlin.']);
    expect(written()).toMatchObject([
      { event_id: 'ev-1', calendar_id: 'cal-work', into: 'cal-home' },
      { event_id: 'ev-in-cal-home', calendar_id: 'cal-home', into: 'cal-berlin' },
    ]);
  });
});

describe('Sidebar → dropping a task on another list', () => {
  async function dropOnExchangeList() {
    const answer = asksFirst(WITHOUT_TIME, isDone('Verschoben.'));
    invokeMock.mockImplementation((command: string, payload?: unknown) =>
      command === 'move_family' ? Promise.resolve(answer(payload)) : new Promise(() => {}),
    );
    await drop('task', TIMED_TASK, 'Exchange-Aufgaben');
    return screen.findByRole('dialog', { name: 'Ohne Uhrzeit?' });
  }
  const moves = () => wentOut(invokeMock.mock.calls, 'move_family');

  it('asks what the core asks first, and moves nothing on Abbrechen', async () => {
    const question = await dropOnExchangeList();
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Ohne Uhrzeit?' })).toBeNull());
    expect(moves()).toEqual([]);
  });

  it('moves it once the answer is yes, and says what became of it', async () => {
    const question = await dropOnExchangeList();
    fireEvent.click(within(question).getByRole('button', { name: 'Bestätigen' }));
    await waitFor(() => expect(announced).toContain('Verschoben.'));
    const [{ family }] = moves();
    const target = { list_id: 'L2', section_id: null };
    expect([family.task.id, family.target]).toEqual([TIMED_TASK.id, target]);
  });
});

describe('Sidebar → the menu of a list under another', () => {
  const NESTED = { ...TASK_LISTS[0], id: 'L3', name: 'Einkauf', parent_id: 'L1' } as TaskList;

  it('opens by mouse and by key', async () => {
    const before = hooks.store;
    hooks.store = { ...before, taskLists: [...TASK_LISTS, NESTED] };
    try {
      invokeMock.mockImplementation(() => new Promise(() => {}));
      const { Sidebar } = await import('./Sidebar');
      render(<Sidebar collapsed={false} />);
      const row = (await screen.findAllByRole('treeitem')).find(
        (el) => el.getAttribute('aria-level') === '4' && el.textContent?.includes('Einkauf'),
      )!;
      const menus = () =>
        invokeMock.mock.calls.filter((call) => String(call[0]).includes('context_menu'));
      await act(async () => {
        fireEvent.contextMenu(row);
      });
      expect(menus()).toHaveLength(1);
      await act(async () => {
        fireEvent.keyDown(screen.getByRole('tree'), { key: 'ContextMenu' });
      });
      expect(menus()).toHaveLength(2);
    } finally {
      hooks.store = before;
    }
  });
});
