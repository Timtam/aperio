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

import { DEFAULT_TASK_CAPABILITIES, markShownInNotice } from '@aperio/shared';

import type { AccountRow, Calendar, CalendarEvent, Task, TaskList } from '../api/types';
import { familyMoved, moveAsked } from '../testing/taskFamily';

/**
 * Someone else's meeting dropped on another calendar in the sidebar asks
 * first (Toni, 2026-11-30: "Einladung verschieben"). The question is opened
 * from a row inside the sidebar's tree; its keys belong to the question, not
 * to the tree (review round 1: Enter on "Verschieben" toggled the focused
 * row and never pressed the button).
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
  { id: 'acc-ews', adapter_kind: 'ews', display_name: 'Exchange', config_json: '{}' },
  { id: 'acc-icloud', adapter_kind: 'icloud', display_name: 'iCloud', config_json: '{}' },
] as unknown as AccountRow[];
const CALENDARS = [
  {
    id: 'cal-work',
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-ews',
    invitations_reply_only: true,
    color: null,
    color_label: null,
    reminder_capabilities: { after_start: false, before_end: false },
  },
  {
    id: 'cal-home',
    name: 'Privat',
    read_only: false,
    account_id: 'acc-icloud',
    color: null,
    color_label: null,
  },
  // A calendar whose list of zones lacks New York, as an Exchange one can.
  {
    id: 'cal-berlin',
    name: 'Büro Berlin',
    read_only: false,
    account_id: 'acc-ews',
    color: null,
    color_label: null,
    time_zones: ['Europe/Berlin'],
    end_zone: true,
  },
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

/** Someone else's meeting, in the Exchange calendar. */
const INVITATION = {
  id: 'ev-inv',
  calendar_id: 'cal-work',
  title: 'Quartalsrunde',
  description: null,
  location: null,
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  all_day: false,
  recurrence: null,
  color_label: null,
  reminders: [],
  attendees: ['me@example.com', 'boss@example.com'],
  organized_elsewhere: true,
} as unknown as CalendarEvent;

const hooks = vi.hoisted(() => ({
  store: {} as Record<string, unknown>,
  dialogs: {} as Record<string, unknown>,
  expansion: { isExpanded: () => true, setExpanded: () => {} },
  showCompleted: { shouldShow: () => false, toggle: () => {} },
  view: { focusedCalendarId: null, enterFocus: () => {}, exitFocus: () => {} },
  errors: { errorsByAccount: new Map() },
  /** The read fails before its "please wait" is up. */
  atOnce: false,
}));
/** The "please wait" around the read before a question. */
const waits: string[] = [];
const toggles = {
  toggleCalendar: vi.fn(),
  toggleTaskList: vi.fn(),
  toggleContactList: vi.fn(),
};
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
  ...toggles,
};
hooks.dialogs = {
  openSettings: () => {},
  openTaskMembers: () => {},
  openSectionDialog: () => {},
  invalidateData: () => {},
  stepWriteWait: () => (_inSteps: boolean, write: () => Promise<unknown>) => write(),
  // The dialog stack's own wait is tested with it (StepWriteDialog.test).
  readWait: (failure: (err: unknown) => string) => async (read: () => Promise<unknown>) => {
    waits.push('up');
    try {
      const value = await read();
      waits.push('gone');
      return value;
    } catch (err) {
      waits.push(hooks.atOnce ? 'gone' : failure(err));
      throw hooks.atOnce ? err : markShownInNotice(err);
    }
  },
};
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => hooks.store }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => hooks.dialogs }));
vi.mock('../state/useSidebarExpansion', () => ({ useSidebarExpansion: () => hooks.expansion }));
vi.mock('../state/useTaskListShowCompleted', () => ({
  useTaskListShowCompleted: () => hooks.showCompleted,
}));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => hooks.view }));
vi.mock('../state/useRefreshErrors', () => ({ useRefreshErrors: () => hooks.errors }));
vi.mock('./accountsNeedingConnect', () => ({
  fetchAccountsNeedingConnect: () => Promise.resolve([]),
}));

afterEach(() => {
  document.body.innerHTML = '';
  announced.length = 0;
  invokeMock.mockReset();
  Object.values(toggles).forEach((fn) => fn.mockClear());
  waits.length = 0;
});

async function dropOn(
  event: CalendarEvent,
  calendarName: string,
  answer: (command: string) => Promise<unknown> = () => new Promise(() => {}),
) {
  // Which kinds hold data stays unanswered: the tree keeps every account.
  invokeMock.mockImplementation(answer);
  const { Sidebar } = await import('./Sidebar');
  render(<Sidebar collapsed={false} />);
  const row = (await screen.findAllByRole('treeitem')).find((el) =>
    (el.textContent ?? '').includes(calendarName),
  );
  expect(row).toBeTruthy();
  const payload = JSON.stringify(event);
  const dataTransfer = {
    types: ['application/aperio-event'],
    getData: (type: string) => (type === 'application/aperio-event' ? payload : ''),
  };
  await act(async () => {
    fireEvent.drop(row!, { dataTransfer });
  });
}

async function dropOnPrivat() {
  await dropOn(INVITATION, 'Privat');
  return screen.findByRole('dialog', { name: 'Einladung verschieben?' });
}

describe('Sidebar → dropping an event on another calendar', () => {
  const OWN = { ...INVITATION, attendees: [], organized_elsewhere: false } as CalendarEvent;
  const dropped = (pending?: string) =>
    dropOn(OWN, 'Privat', (command) =>
      command === 'update_event'
        ? Promise.resolve({ ...OWN, id: 'ev-new', calendar_id: 'cal-home', pending })
        : Promise.reject(new Error('not asked here')),
    );

  it('says that it is moved', async () => {
    await dropped();
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(announced[0]).not.toContain('Aperio schickt es weiter');
    expect(announced[0]).not.toContain('Serie');
  });

  it('says it where the move waits for its provider', async () => {
    await dropped('not_sent');
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(announced[0]).toContain('verschoben. ');
    expect(announced[0]).toContain('Aperio schickt es weiter');
  });
});

describe('Sidebar → dropping an event on a calendar that cannot store its zone', () => {
  it('says the zone and the way out, asks nothing and moves nothing (K2)', async () => {
    // Someone else's meeting, so a move would ask first: the zone is said
    // before that.
    await dropOn(
      { ...INVITATION, tzid: 'America/New_York', end_tzid: 'America/New_York' } as CalendarEvent,
      'Büro Berlin',
    );
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(announced).toEqual([
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle einen anderen Kalender oder ändere die Zeitzone im Termin.',
    ]);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(
      invokeMock.mock.calls.some(([command]) => command === 'update_event' || command === 'create_event'),
    ).toBe(false);
  });

  it('says it of the series as its provider has it now', async () => {
    // The row Aperio holds stands in Berlin; read whole for the move, the
    // series stands in New York.
    const head = {
      ...INVITATION,
      id: 'ev-series',
      calendar_id: 'cal-home',
      attendees: [],
      organized_elsewhere: false,
      recurrence: { rrule: 'FREQ=WEEKLY' },
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    };
    await dropOn(
      { ...head, id: 'ev-series@2026-12-21T09:00:00.000Z', series_id: 'ev-series' } as unknown as CalendarEvent,
      'Büro Berlin',
      (command) => {
        if (command === 'get_event_by_id') {
          return Promise.resolve({ ...head, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
        }
        if (command === 'get_whole_series') return Promise.resolve({ series: head, rows: [] });
        return new Promise(() => {});
      },
    );
    await waitFor(() => expect(announced.length).toBeGreaterThan(0));
    expect(announced).toEqual([
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle einen anderen Kalender oder ändere die Zeitzone im Termin.',
    ]);
    expect(
      invokeMock.mock.calls.some(([command]) => command === 'update_event' || command === 'create_event'),
    ).toBe(false);
  });
});

describe('Sidebar → dropping someone else’s meeting on another calendar', () => {
  it('asks before moving it, and writes nothing yet', async () => {
    const question = await dropOnPrivat();
    expect(question.textContent).toMatch(/Quartalsrunde/);
    expect(invokeMock.mock.calls.some(([command]) => command === 'create_event')).toBe(false);
  });

  it('leaves Enter and Space on the question’s buttons to the buttons, not the tree', async () => {
    const question = await dropOnPrivat();
    for (const name of ['Abbrechen', 'Verschieben']) {
      const button = within(question).getByRole('button', { name });
      for (const key of ['Enter', ' ']) {
        // Not cancelled: the button's own activation still happens.
        expect(fireEvent.keyDown(button, { key })).toBe(true);
      }
    }
    // And no row of the tree was switched on or off while answering.
    for (const fn of Object.values(toggles)) expect(fn).not.toHaveBeenCalled();
  });

  it('moves once the answer is yes', async () => {
    const question = await dropOnPrivat();
    fireEvent.click(within(question).getByRole('button', { name: 'Verschieben' }));
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.some(([command]) =>
          ['create_event', 'move_event', 'update_event'].includes(command as string),
        ),
      ).toBe(true),
    );
  });

  it('writes nothing on Abbrechen', async () => {
    const question = await dropOnPrivat();
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Einladung verschieben?' })).toBeNull(),
    );
    expect(invokeMock.mock.calls.some(([command]) => command === 'create_event')).toBe(false);
  });
});

describe('Sidebar → dropping a task with a time on a list that keeps whole days', () => {
  async function dropOnExchangeList() {
    invokeMock.mockImplementation((command: string, payload?: unknown) =>
      command === 'move_family'
        ? Promise.resolve(familyMoved(payload))
        : command === 'task_family'
          ? Promise.resolve([])
          : new Promise(() => {}),
    );
    const { Sidebar } = await import('./Sidebar');
    render(<Sidebar collapsed={false} />);
    const row = (await screen.findAllByRole('treeitem')).find((el) =>
      (el.textContent ?? '').includes('Exchange-Aufgaben'),
    );
    expect(row).toBeTruthy();
    const payload = JSON.stringify(TIMED_TASK);
    const dataTransfer = {
      types: ['application/aperio-task'],
      getData: (type: string) => (type === 'application/aperio-task' ? payload : ''),
    };
    await act(async () => {
      fireEvent.drop(row!, { dataTransfer });
    });
    return screen.findByRole('dialog', { name: 'Ohne Uhrzeit verschieben?' });
  }
  const moves = () => invokeMock.mock.calls.filter(([command]) => command === 'move_family');

  it('asks before moving it, and moves nothing on Abbrechen', async () => {
    const question = await dropOnExchangeList();
    expect(question.textContent).toMatch(/„Exchange-Aufgaben“ speichert nur ganze Tage/);
    expect(moves()).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Ohne Uhrzeit verschieben?' })).toBeNull(),
    );
    expect(moves()).toHaveLength(0);
  });

  it('moves it without its time once the answer is yes', async () => {
    const question = await dropOnExchangeList();
    fireEvent.click(within(question).getByRole('button', { name: 'Ohne Uhrzeit verschieben' }));
    await waitFor(() => expect(moves()).toHaveLength(1));
    const { task, target } = moveAsked(moves()[0][1]);
    expect(task.id).toBe(TIMED_TASK.id);
    expect(target).toEqual({ list_id: 'L2', section_id: null, without_times: true });
  });
});

describe('Sidebar → dropping an appointment whose reminder the calendar does not keep', () => {
  it('asks before moving it, and moves it once the answer is yes', async () => {
    invokeMock.mockImplementation(() => new Promise(() => {}));
    const { Sidebar } = await import('./Sidebar');
    render(<Sidebar collapsed={false} />);
    const row = (await screen.findAllByRole('treeitem')).find((el) =>
      (el.textContent ?? '').includes('Arbeit'),
    );
    expect(row).toBeTruthy();
    // One's own appointment in iCloud, 10 minutes after the start.
    const own = {
      ...INVITATION,
      id: 'ev-own',
      calendar_id: 'cal-home',
      title: 'Zahnarzt',
      attendees: [],
      organized_elsewhere: false,
      reminders: [{ kind: { type: 'relative', minutes_before: -10 }, sound: null }],
    };
    const payload = JSON.stringify(own);
    const dataTransfer = {
      types: ['application/aperio-event'],
      getData: (type: string) => (type === 'application/aperio-event' ? payload : ''),
    };
    await act(async () => {
      fireEvent.drop(row!, { dataTransfer });
    });
    const question = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
    expect(question.textContent).toMatch(/Eine Erinnerung nach Beginn käme in „Arbeit“ nicht an/);
    expect(invokeMock.mock.calls.some(([command]) => command === 'create_event')).toBe(false);
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem verschieben' }));
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.some(([command]) =>
          ['create_event', 'move_event', 'update_event'].includes(command as string),
        ),
      ).toBe(true),
    );
  });
});

describe('Sidebar → dropping a changed occurrence of a series', () => {
  // The series keeps "10 minutes after the start"; this occurrence was
  // changed and has none of its own (review round 6).
  const series = {
    ...INVITATION,
    id: 'ev-series',
    calendar_id: 'cal-home',
    title: 'Teamrunde',
    attendees: [],
    organized_elsewhere: false,
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
    reminders: [{ kind: { type: 'relative', minutes_before: -10 }, sound: null }],
  } as unknown as CalendarEvent;
  const changed = {
    ...series,
    id: 'ev-series::rid::2026-12-14T09:00:00Z',
    recurrence: null,
    reminders: [],
  } as unknown as CalendarEvent;
  const answering =
    (whole: () => Promise<unknown>) =>
    (command: string): Promise<unknown> => {
      if (command === 'get_event_by_id') return Promise.resolve(series);
      if (command === 'get_whole_series') return whole();
      return new Promise(() => {});
    };
  const callsTo = (name: string) => invokeMock.mock.calls.filter(([command]) => command === name);

  it('asks about the series, which the drop moves, and writes what it asked about', async () => {
    await dropOn(changed, 'Arbeit', answering(() => Promise.resolve({ series, rows: [changed] })));
    const question = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
    expect(question.textContent).toMatch(
      /Ein einzeln geänderter Termin steht in „Arbeit“ wieder zu seiner üblichen Zeit.*Eine Erinnerung nach Beginn käme in „Arbeit“ nicht an/,
    );
    expect(callsTo('update_event')).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem verschieben' }));
    await waitFor(() => expect(callsTo('update_event')).toHaveLength(1));
    expect(callsTo('update_event')[0][1]).toMatchObject({ event: { id: 'ev-series' } });
    expect(callsTo('get_whole_series').map(([, args]) => (args as { live: boolean }).live)).toEqual([
      true,
    ]);
  });

  it('says that the whole series moved, whichever of its dates was dragged', async () => {
    const plain = { ...series, reminders: [] };
    const start = '2026-12-21T09:00:00.000Z';
    const renamed = { ...changed, title: 'Teamrunde mit Kunde' };
    const dates = [plain, { ...plain, series_id: 'ev-series', occurrence_start: start }, renamed];
    for (const date of dates) {
      announced.length = 0;
      const answers: Record<string, unknown> = {
        get_event_by_id: plain,
        get_whole_series: { series: plain, rows: [] },
        update_event: { ...plain, id: 'ev-new', calendar_id: 'cal-work' },
      };
      await dropOn(date as CalendarEvent, 'Arbeit', (command) =>
        command in answers
          ? Promise.resolve(answers[command])
          : Promise.reject(new Error('not asked here')),
      );
      await waitFor(() => expect(announced.length).toBeGreaterThan(0));
      expect(announced[0]).toContain('Die ganze Serie „Teamrunde" ist in den Kalender');
      cleanup();
    }
  });

  it('waits in a dialog while it reads, and moves nothing where the read fails', async () => {
    let fail: (err: unknown) => void = () => {};
    await dropOn(
      changed,
      'Arbeit',
      answering(() => new Promise((_resolve, reject) => (fail = reject))),
    );
    await waitFor(() => expect(callsTo('get_whole_series')).toHaveLength(1));
    expect(waits).toEqual(['up']);
    await act(async () => fail({ code: 'network', message: 'offline' }));
    await waitFor(() => expect(waits).toHaveLength(2));
    // Said in the dialog that waited, and not a second time.
    expect(waits[1]).toMatch(/Die Serie „Teamrunde" konnte nicht geladen werden/);
    expect(announced).toEqual([]);
    expect(callsTo('update_event')).toHaveLength(0);
  });

  it('announces a read that failed before the dialog was up', async () => {
    hooks.atOnce = true;
    try {
      await dropOn(
        changed,
        'Arbeit',
        answering(() => Promise.reject({ code: 'network', message: 'offline' })),
      );
      await waitFor(() => expect(announced).toHaveLength(1));
    } finally {
      hooks.atOnce = false;
    }
    expect(announced[0]).toMatch(/Die Serie „Teamrunde" konnte nicht geladen werden/);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(callsTo('update_event')).toHaveLength(0);
  });

  it('says that nothing was moved where the row is gone before the question', async () => {
    let done: (whole: unknown) => void = () => {};
    await dropOn(changed, 'Arbeit', answering(() => new Promise((resolve) => (done = resolve))));
    await waitFor(() => expect(callsTo('get_whole_series')).toHaveLength(1));
    cleanup();
    await act(async () => done({ series, rows: [changed] }));
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).toMatch(/^„Teamrunde“ wurde nicht verschoben: Aperio wollte vorher/);
    expect(callsTo('update_event')).toHaveLength(0);
  });

  it('asks before the calendar cancels a meeting for its guests', async () => {
    const home = CALENDARS[1] as unknown as Record<string, unknown>;
    Object.assign(home, {
      supports_scheduling: true,
      always_notifies_attendees: true,
      notifier_name: 'iCloud',
    });
    try {
      const meeting = {
        ...INVITATION,
        calendar_id: 'cal-home',
        organized_elsewhere: false,
      } as unknown as CalendarEvent;
      await dropOn(meeting, 'Arbeit');
      const question = await screen.findByRole('dialog', { name: 'Trotzdem verschieben?' });
      expect(question.textContent).toMatch(
        /iCloud sagt den Teilnehmern ab, und in „Arbeit“ wird niemand neu eingeladen/,
      );
      fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      expect(callsTo('update_event')).toHaveLength(0);
    } finally {
      for (const key of ['supports_scheduling', 'always_notifies_attendees', 'notifier_name']) {
        delete home[key];
      }
    }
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
