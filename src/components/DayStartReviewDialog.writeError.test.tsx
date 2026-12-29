import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Task } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';
import { storedSettings } from '../testing/settings';
import { SURE, asksFirst, isDone } from '../testing/taskActions';

/**
 * The day-start review's buttons say a write that failed (decision 273): it
 * used to go to the console alone, and the row simply stayed. A batch where
 * part landed says so, never "nothing was changed" (277).
 */

const { invokeMock, announce, invalidateData } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  announce: vi.fn(),
  invalidateData: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

/** Yesterday on the device's calendar, as the review counts days. */
function yesterday(): string {
  const day = new Date();
  day.setDate(day.getDate() - 1);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}

const slipped = (id: string, title: string, list = 'L1') =>
  ({
    id,
    list_id: list,
    title,
    description: null,
    status: 'open',
    priority: 'medium',
    effort: 'medium',
    scheduled_date: yesterday(),
    scheduled_time: null,
    scheduled_end_time: null,
    deadline_date: null,
    deadline_time: null,
    deadline_reminder_days: null,
    recurrence: null,
    resurface_date: null,
    series_id: null,
    parent_id: null,
    section_id: null,
    color_label: null,
    reminders: [],
    sound: null,
    assignees: [],
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    completed_at: null,
    etag: null,
  }) as unknown as Task;

/** The rows the review reads, and the data version whose read they are:
 *  below `version`, they predate the last write. */
const TASKS = { rows: [] as Task[], fetched: 0, version: 0 };
const LISTS = new Map([
  ['L1', { id: 'L1', name: 'Haushalt', account_id: 'a', task_capabilities: {} }],
  ['L2', { id: 'L2', name: 'Arbeit', account_id: 'b', task_capabilities: {} }],
  // A second list on L1's account: a busy provider holds back nothing of its
  // account, every task is still sent.
  ['L3', { id: 'L3', name: 'Garten', account_id: 'a', task_capabilities: {} }],
]);
vi.mock('../state/useTasks', () => ({
  useTasks: () => ({
    tasks: TASKS.rows,
    taskListById: LISTS,
    loading: false,
    fetchedVersion: TASKS.fetched,
  }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    invalidateData,
    openTaskDialog: () => {},
    dataVersion: TASKS.version,
  }),
}));
interface Say {
  done: (sentence: string) => void;
  failed: (sentence: string) => void;
}
const STATUS = {
  set: async (_task: Task, _status: string, _say?: Say) => true,
};
vi.mock('../state/useTaskStatusToggle', () => ({ useTaskStatusActions: () => STATUS }));
const NOBODY = {};
vi.mock('../state/currentUser', () => ({ useCurrentUserByList: () => NOBODY }));

const BUSY = coreError(Facts.busy());

/** Each task by itself, and no reminders. */
const ALONE = {
  cascadeEnabled: false,
  autoDate: false,
  remindUntimedToday: false,
  remindDeadlineArrived: false,
  remindDeadlineCountdown: false,
};
beforeEach(() => storedSettings(ALONE));

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockReset();
  announce.mockClear();
  invalidateData.mockClear();
  TASKS.fetched = 0;
  TASKS.version = 0;
});

async function open(rows: Task[], onClose: () => void = () => {}, lead?: string) {
  TASKS.rows = rows;
  const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
  render(<DayStartReviewDialog isOpen onClose={onClose} lead={lead} />);
}

const PARTLY =
  'Die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist. ' +
  'Prüfe sie und versuche den Rest später noch einmal.';

describe('DayStartReviewDialog → a write that failed', () => {
  it('says a busy "carry to today" in words', async () => {
    invokeMock.mockRejectedValue(BUSY);
    await open([slipped('t1', 'Einkaufen')]);
    fireEvent.click(await screen.findByRole('button', { name: 'Heute' }));
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(
        'Der Anbieter ist gerade ausgelastet. Es wurde nichts geändert. Versuche es später noch einmal.',
      ),
    );
    expect(invalidateData).toHaveBeenCalled();
    // The row stays: nothing of it moved.
    expect(screen.getByRole('button', { name: 'Heute' })).toBeTruthy();
  });

  it('keeps a row whose completion was turned away', async () => {
    // The shared action said the failure; the row stays to be tried again,
    // and the review does not close as handled.
    STATUS.set = async () => false;
    await open([slipped('t1', 'Einkaufen')]);
    fireEvent.click(await screen.findByRole('button', { name: 'Erledigt' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Erledigt' })).toBeTruthy());
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(screen.getByRole('button', { name: 'Erledigt' })).toBeTruthy();
    expect(announce).not.toHaveBeenCalledWith('Alle Einträge bearbeitet.');
    STATUS.set = async () => true;
  });

  it("keeps focus in the dialog when a failed Done's re-read takes the row away", async () => {
    // The completion landed, a later step did not: set() says the failure
    // and reports no success, and the re-read no longer lists the task.
    STATUS.set = async () => {
      TASKS.rows = TASKS.rows.filter((row) => row.id !== 't1');
      return false;
    };
    await open([slipped('t1', 'Einkaufen'), slipped('t2', 'Putzen')]);
    const [first] = await screen.findAllByRole('button', { name: 'Erledigt' });
    first.focus();
    fireEvent.click(first);
    await waitFor(() => expect(screen.getAllByRole('button', { name: 'Erledigt' })).toHaveLength(1));
    const dialog = screen.getByRole('dialog');
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
    STATUS.set = async () => true;
  });

  it('leaves the focus in an open question, and takes it back where its row has gone', async () => {
    invokeMock.mockImplementation(async (command: string, taken: unknown) =>
      command === 'delete_task' ? asksFirst(SURE, isDone('Gelöscht.'))(taken) : [],
    );
    TASKS.rows = ['t1', 't2', 't3'].map((id) => slipped(id, id));
    const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
    const view = render(<DayStartReviewDialog isOpen onClose={() => {}} />);
    const rereadWithout = (id: string) => {
      TASKS.rows = TASKS.rows.filter((row) => row.id !== id);
      view.rerender(<DayStartReviewDialog isOpen onClose={() => {}} />);
    };
    const [remove] = await screen.findAllByRole('button', { name: 'Löschen' });
    remove.focus();
    fireEvent.click(remove);
    const question = await screen.findByRole('dialog', { name: 'Aufgabe löschen' });
    // Other devices have done the others.
    rereadWithout('t3');
    expect(question.contains(document.activeElement)).toBe(true);
    rereadWithout('t1');
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(question.isConnected).toBe(false));
    const review = screen.getByRole('dialog');
    await waitFor(() => expect(review.contains(document.activeElement)).toBe(true));
  });

  it('says a batch that landed in part as partly saved', async () => {
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      args.task.id === 't1' ? Promise.resolve(args.task) : Promise.reject(BUSY),
    );
    await open([slipped('t1', 'Einkaufen'), slipped('t2', 'Putzen')]);
    fireEvent.click(await screen.findByRole('button', { name: 'Alle auf heute' }));
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(
        'Die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist. ' +
          'Prüfe sie und versuche den Rest später noch einmal.',
      ),
    );
    expect(invokeMock).toHaveBeenCalledTimes(2);
  });

  /** The tasks the review sent, in order. */
  const sent = () =>
    invokeMock.mock.calls
      .filter(([cmd]) => cmd === 'update_task')
      .map(([, args]) => (args as { task: Task }).task.id);

  it('goes on after a busy provider: what cannot go now is kept on this device', async () => {
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      args.task.id === 't1' ? Promise.reject(BUSY) : Promise.resolve(args.task),
    );
    await open([
      slipped('t1', 'Einkaufen'),
      slipped('t2', 'Putzen', 'L3'),
      slipped('t3', 'Bericht', 'L2'),
    ]);
    fireEvent.click(await screen.findByRole('button', { name: 'Alle auf heute' }));
    await waitFor(() => expect(announce).toHaveBeenCalledWith(PARTLY));
    expect(sent()).toEqual(['t1', 't2', 't3']);
  });

  it("goes on with a repeating task's check-off at a busy provider: it waits too", async () => {
    const overdue = (id: string, title: string, list?: string, recurrence: unknown = null) =>
      ({
        ...slipped(id, title, list),
        scheduled_date: null,
        deadline_date: yesterday(),
        recurrence,
      }) as Task;
    const daily = { frequency: 'daily', interval: 1 };
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      args.task.id === 't1' ? Promise.reject(BUSY) : Promise.resolve(args.task),
    );
    await open([
      overdue('t1', 'Einkaufen'),
      overdue('t2', 'Gießen', 'L3', daily),
      overdue('t3', 'Putzen', 'L3'),
      overdue('t4', 'Bericht', 'L2', daily),
    ]);
    fireEvent.click(await screen.findByRole('button', { name: 'Alle erledigt' }));
    await waitFor(() => expect(announce).toHaveBeenCalledWith(PARTLY));
    expect(sent()).toEqual(['t1', 't2', 't3', 't4']);
  });

  it('says how many of a batch are only on this device yet', async () => {
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      Promise.resolve(
        args.task.list_id === 'L1' ? { ...args.task, pending: 'not_sent' } : args.task,
      ),
    );
    await open([
      slipped('t1', 'Einkaufen'),
      slipped('t2', 'Putzen'),
      slipped('t3', 'Bericht', 'L2'),
    ]);
    fireEvent.click(await screen.findByRole('button', { name: 'Alle auf heute' }));
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith('3 Aufgaben auf heute übernommen. 2 warten.'),
    );
  });

  it('names a refused row beside one whose answer was lost (TODO B14)', async () => {
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      Promise.reject(
        args.task.id === 't1'
          ? { code: 'forbidden', message: 'no access' }
          : { code: 'network', message: 'connection reset' },
      ),
    );
    await open([slipped('t1', 'Einkaufen'), slipped('t2', 'Putzen')]);
    fireEvent.click(await screen.findByRole('button', { name: 'Alle auf heute' }));
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(
        'Bei einer der Aufgaben ist die Änderung nicht angekommen, denn der Anbieter erlaubt es ' +
          'nicht (no access). Ob die Änderung bei einer anderen angekommen ist, ist unklar, denn ' +
          'die Verbindung zum Anbieter ist gescheitert (connection reset). Prüfe, was angekommen ist.',
      ),
    );
    expect(invokeMock).toHaveBeenCalledTimes(2);
  });

  it('keeps a failure on screen when the action that cleared the last row stood in part', async () => {
    // Done on the last row: the status landed, a later step of the save did
    // not. "All handled" would speak over the sentence and close with it
    // unseen; the dialog shows both with Close only (Toni, 2026-10-24).
    STATUS.set = async (_task, _status, say) => {
      say?.failed(PARTLY);
      return true;
    };
    const onClose = vi.fn();
    await open([slipped('t1', 'Einkaufen')], onClose);
    fireEvent.click(await screen.findByRole('button', { name: 'Erledigt' }));
    expect(await screen.findByText(`${PARTLY} Alle Einträge bearbeitet.`)).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
    expect(announce).not.toHaveBeenCalledWith('Alle Einträge bearbeitet.');
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    expect(onClose).toHaveBeenCalledTimes(1);
    STATUS.set = async () => true;
  });

  it("shows the pass's sentence first where that action came before the opening said it", async () => {
    // The review's read since its opening is still on the way.
    TASKS.version = 5;
    TASKS.fetched = 4;
    STATUS.set = async (_task, _status, say) => {
      say?.failed(PARTLY);
      return true;
    };
    const lead = 'Zwei Aufgaben auf heute gelegt.';
    await open([slipped('t1', 'Einkaufen')], () => {}, lead);
    fireEvent.click(await screen.findByRole('button', { name: 'Erledigt' }));
    expect(
      await screen.findByText(`${lead} ${PARTLY} Alle Einträge bearbeitet.`),
    ).toBeTruthy();
    STATUS.set = async () => true;
  });

  it('keeps a batch failure on screen when every row it showed landed', async () => {
    // "All to today" with cascade: the row moved, its hidden subtask was
    // turned away busy.
    await storedSettings({ ...ALONE, cascadeEnabled: true });
    invokeMock.mockImplementation((_cmd: string, args: { task: Task }) =>
      args.task.id === 'p1' ? Promise.resolve(args.task) : Promise.reject(BUSY),
    );
    const parent = slipped('p1', 'Umzug');
    const child = { ...slipped('c1', 'Kartons'), parent_id: 'p1' } as Task;
    const onClose = vi.fn();
    await open([parent, child], onClose);
    fireEvent.click(await screen.findByRole('button', { name: 'Alle auf heute' }));
    expect(await screen.findByText(`${PARTLY} Alle Einträge bearbeitet.`)).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('keeps a failure on screen when only its re-read took the last row away', async () => {
    // The completion landed, a later step did not, and set() reports no
    // success: no row is resolved, the re-read no longer lists the task.
    // The phone shows the same notice.
    STATUS.set = async (_task, _status, say) => {
      say?.failed(PARTLY);
      TASKS.rows = [];
      return false;
    };
    const onClose = vi.fn();
    await open([slipped('t1', 'Einkaufen')], onClose);
    fireEvent.click(await screen.findByRole('button', { name: 'Erledigt' }));
    expect(await screen.findByText(`${PARTLY} Alle Einträge bearbeitet.`)).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
    STATUS.set = async () => true;
  });

  it('closes quietly where the rows go long after a failure that changed nothing', async () => {
    // "Heute" was turned away busy and the row stayed. A minute later another
    // device checked it off, and a refresh drops it: the old sentence is not
    // what cleared the review.
    invokeMock.mockRejectedValue(BUSY);
    const onClose = vi.fn();
    TASKS.rows = [slipped('t1', 'Einkaufen')];
    const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
    const view = render(<DayStartReviewDialog isOpen onClose={onClose} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Heute' }));
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(
        'Der Anbieter ist gerade ausgelastet. Es wurde nichts geändert. Versuche es später noch einmal.',
      ),
    );
    const later = vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 60_000);
    TASKS.rows = [];
    view.rerender(<DayStartReviewDialog isOpen onClose={onClose} />);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(screen.queryByText(/Alle Einträge bearbeitet/)).toBeNull();
    later.mockRestore();
  });

  it('closes once where a refresh empties an opening nobody acted in', async () => {
    // Another device handled the only row. The host unmounts the dialog on
    // close, as DialogHost does; each close pops the dialog stack and
    // restores focus, so a second one would move it away again.
    const closes = vi.fn();
    TASKS.rows = [slipped('t1', 'Einkaufen')];
    const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
    const { useState } = await import('react');
    let refresh: () => void = () => {};
    function Host() {
      const [open, setOpen] = useState(true);
      const [, setTick] = useState(0);
      refresh = () => setTick((n) => n + 1);
      return open ? (
        <DayStartReviewDialog
          isOpen
          onClose={() => {
            closes();
            setOpen(false);
          }}
        />
      ) : null;
    }
    render(<Host />);
    await screen.findByRole('button', { name: 'Heute' });
    TASKS.rows = [];
    act(() => refresh());
    await waitFor(() => expect(closes).toHaveBeenCalled());
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(closes).toHaveBeenCalledTimes(1);
  });

  it('says an action once where a later read takes the other rows away', async () => {
    // "Done" on a parent completes its subtask too, whose own row goes with the
    // next read only: the sentence has been heard by then.
    const said = '„Umzug“ erledigt. Eine weitere Aufgabe wurde mit aktualisiert.';
    STATUS.set = async (_task, _status, say) => {
      say?.done(said);
      return true;
    };
    const onClose = vi.fn();
    TASKS.rows = [slipped('p1', 'Umzug'), slipped('c1', 'Kartons')];
    const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
    const view = render(<DayStartReviewDialog isOpen onClose={onClose} />);
    const [first] = await screen.findAllByRole('button', { name: 'Erledigt' });
    fireEvent.click(first);
    await waitFor(() => expect(screen.getAllByRole('button', { name: 'Erledigt' })).toHaveLength(1));
    // The announcer has written it two frames later, and the read follows closely.
    for (let frame = 0; frame < 3; frame += 1) await new Promise(requestAnimationFrame);
    TASKS.rows = [];
    view.rerender(<DayStartReviewDialog isOpen onClose={onClose} />);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(announce.mock.calls.map(([text]) => text as string).filter((text) => text)).toEqual([
      said,
      'Alle Einträge bearbeitet.',
    ]);
    STATUS.set = async () => true;
  });

  it('closes as handled where the action that cleared the last row worked, its own words first', async () => {
    // "All handled" alone would cut off what the last action said, also that it
    // is only on this device yet.
    const said = '„Einkaufen“ erledigt. Wartet.';
    STATUS.set = async (_task, _status, say) => {
      say?.done(said);
      return true;
    };
    const onClose = vi.fn();
    await open([slipped('t1', 'Einkaufen')], onClose);
    fireEvent.click(await screen.findByRole('button', { name: 'Erledigt' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(announce).toHaveBeenLastCalledWith(`${said} Alle Einträge bearbeitet.`);
    STATUS.set = async () => true;
  });
});
