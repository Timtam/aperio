import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import '../api/host';
import type { DayStartReview } from '@aperio/shared';
import i18n from '../i18n';
import { REMINDERS, reviewOf, row, slipped } from '../testing/dayStart';
import { storedSettings } from '../testing/settings';
import { SURE, asksFirst, isDone } from '../testing/taskActions';

/** The review at the desk: where its focus is, and what it shows. What it says as you go
 *  through it is tested in `state/dayStart.test.ts`. */

const { announce, dialogs, held, invokeMock } = vi.hoisted(() => ({
  announce: vi.fn(),
  dialogs: {
    mode: { kind: 'none' } as Record<string, unknown>,
    dataVersion: 0,
    invalidateData: vi.fn(),
    openTaskDialog: vi.fn(),
    close: vi.fn(),
    chooseEventEditScope: () => {},
    openSendInvitation: () => {},
  },
  held: { review: null as unknown },
  invokeMock: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => dialogs }));

// Up front: to load the whole host may take longer than a test has.
import { DialogHost } from './DialogHost';

/** What the host has still open, and what it answers to a decision about „Müll“. */
let decided: (() => Promise<unknown>) | null;
beforeEach(async () => {
  decided = null;
  invokeMock.mockImplementation(async (command: string, taken: unknown) => {
    if (command === 'day_start_review') return held.review;
    if (command === 'decide_in_review' && decided) return decided();
    if (command === 'delete_task') return asksFirst(SURE, isDone('Gelöscht.'))(taken);
    if (command === 'put_off_review') return [{ words: 'Bis später.' }];
    return null;
  });
  await storedSettings();
});

afterEach(() => {
  document.body.innerHTML = '';
  dialogs.mode = { kind: 'none' };
  dialogs.dataVersion = 0;
  for (const mock of [announce, invokeMock, dialogs.close, dialogs.openTaskDialog]) {
    mock.mockReset();
  }
  dialogs.invalidateData.mockReset();
});

async function open(review: DayStartReview, lead?: string) {
  held.review = review;
  dialogs.mode = { kind: 'dayStartReview', lead };
  const view = render(<DialogHost />);
  const dialog = await screen.findByRole('dialog');
  return {
    dialog,
    /** Tasks have changed: the host has `left` now. */
    async changes(left: DayStartReview) {
      held.review = left;
      dialogs.dataVersion += 1;
      view.rerender(<DialogHost />);
      await act(async () => {});
    },
    shows(mode: Record<string, unknown>) {
      dialogs.mode = mode;
      view.rerender(<DialogHost />);
    },
  };
}

const GONE = { said: [{ words: 'Verschoben.' }], stands: 'whole', gone: ['Müll'], person_found: false };
const buttons = (name: string) => screen.getAllByRole('button', { name });

describe('the review of the day at the desk', () => {
  it('begins at its hint, which says what the dialog is for', async () => {
    const { dialog } = await open(slipped('Müll'));
    const hint = within(dialog).getByLabelText(i18n.t('dialogs.dayStartReview.hint'));
    await waitFor(() => expect(document.activeElement).toBe(hint));
    expect(announce).not.toHaveBeenCalled();
  });

  it('is no dialog before there is something to say in it', async () => {
    held.review = new Promise(() => {});
    dialogs.mode = { kind: 'dayStartReview' };
    render(<DialogHost />);
    await act(async () => {});
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('says what the start of the day did once, also where it comes back from a task', async () => {
    const { shows } = await open(slipped('Müll'), 'Zwei verschoben.');
    await waitFor(() => expect(announce).toHaveBeenCalledWith('Zwei verschoben.'));
    const { mode } = dialogs;
    shows({ kind: 'none' });
    shows(mode);
    await screen.findByRole('dialog');
    await act(async () => {});
    expect(announce).toHaveBeenCalledOnce();
  });

  it('shows each task with why it is there, and one stop on its words', async () => {
    const { dialog } = await open(
      reviewOf({
        overdue: [row('Steuer', 'Deadline war am 24. Dezember')],
        slipped: [row('Müll', 'Eingeplant für gestern', { priority: 'high', pending: 'not_sent' })],
      }),
    );
    const names = [...dialog.querySelectorAll('.missed-tasks__title')].map((title) => [
      title.getAttribute('aria-label'),
      title.getAttribute('tabindex'),
    ]);
    expect(names).toEqual([
      ['Steuer, Deadline war am 24. Dezember', '0'],
      ['Müll, hohe Priorität, Eingeplant für gestern, noch nicht gesendet', '0'],
    ]);
  });

  it('opens a task you are reminded of', async () => {
    await open(reviewOf({ reminders: REMINDERS }));
    fireEvent.click(screen.getByRole('button', { name: 'Brot, heute' }));
    expect(dialogs.openTaskDialog).toHaveBeenCalledWith(REMINDERS[0].rows[0].task);
  });
});

describe('the focus in the review', () => {
  it('goes to the next task as one goes', async () => {
    decided = async () => GONE;
    const { changes } = await open(slipped('Müll', 'Post'));
    const [first] = buttons('Heute');
    first.focus();
    fireEvent.click(first);
    await waitFor(() => expect(dialogs.invalidateData).toHaveBeenCalled());
    await changes(slipped('Post'));
    expect(announce).toHaveBeenCalledWith('Verschoben.');
    expect(document.activeElement).toBe(buttons('Heute')[0]);
  });

  it('goes to the hint where only reminders are left', async () => {
    decided = async () => GONE;
    const { dialog, changes } = await open(
      reviewOf({ slipped: [row('Müll')], reminders: REMINDERS }),
    );
    const [first] = buttons('Heute');
    first.focus();
    fireEvent.click(first);
    await waitFor(() => expect(dialogs.invalidateData).toHaveBeenCalled());
    await changes(reviewOf({ reminders: REMINDERS }));
    const hint = within(dialog).getByLabelText(i18n.t('dialogs.dayStartReview.hintRemindersOnly'));
    expect(document.activeElement).toBe(hint);
  });

  it('stays where it is while nobody acts', async () => {
    const { dialog, changes } = await open(slipped('Müll', 'Post'));
    const title = within(dialog).getByLabelText('Post, gestern');
    title.focus();
    await changes(slipped('Post'));
    expect(document.activeElement).toBe(title);
  });

  it('goes to the next task where another device took the one it was at', async () => {
    const { changes } = await open(slipped('Müll', 'Post'));
    buttons('Heute')[0].focus();
    await changes(slipped('Post'));
    expect(document.activeElement).toBe(buttons('Heute')[0]);
  });

  it('leaves the focus in another dialog over it', async () => {
    const { changes } = await open(slipped('Müll', 'Post'));
    const quits = document.createElement('div');
    quits.setAttribute('role', 'dialog');
    quits.setAttribute('aria-modal', 'true');
    const cancel = quits.appendChild(document.createElement('button'));
    document.body.append(quits);
    cancel.focus();
    await changes(slipped('Post'));
    expect(document.activeElement).toBe(cancel);
    quits.remove();
  });

  it('stays at the way out, also once something was decided', async () => {
    decided = async () => GONE;
    const { dialog, changes } = await open(slipped('Müll', 'Post', 'Bad'));
    fireEvent.click(buttons('Heute')[0]);
    await waitFor(() => expect(dialogs.invalidateData).toHaveBeenCalled());
    await changes(slipped('Post', 'Bad'));
    const close = within(dialog).getByRole('button', { name: 'Dialog schließen' });
    close.focus();
    await changes(slipped('Post'));
    expect(document.activeElement).toBe(close);
  });

  it('stays at a task you are reminded of as there come to be more', async () => {
    const { changes } = await open(reviewOf({ reminders: REMINDERS }));
    const bread = screen.getByRole('button', { name: 'Brot, heute' });
    bread.focus();
    const rows = [...REMINDERS[0].rows, row('Milch', 'heute')];
    const more = { ...REMINDERS[0], summary: [{ words: 'Zwei für heute' }], rows };
    await changes(reviewOf({ reminders: [more] }));
    expect(screen.getByText('Zwei für heute')).toBeTruthy();
    expect(document.activeElement).toBe(bread);
  });

  it('is left to a question, and comes back where its row has gone meanwhile', async () => {
    const { changes } = await open(slipped('Müll', 'Post', 'Bad'));
    const [remove] = buttons('Löschen');
    remove.focus();
    fireEvent.click(remove);
    const question = await screen.findByRole('dialog', { name: 'Aufgabe löschen' });
    // Another device has done the others.
    await changes(slipped('Müll', 'Post'));
    expect(question.contains(document.activeElement)).toBe(true);
    await changes(slipped('Post'));
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(question.isConnected).toBe(false));
    const review = screen.getByRole('dialog');
    await waitFor(() => expect(review.contains(document.activeElement)).toBe(true));
  });
});

describe('to leave the review', () => {
  it('is to put it off while something is to be decided', async () => {
    const { dialog } = await open(slipped('Müll'));
    fireEvent.keyDown(dialog, { key: 'Escape' });
    await waitFor(() => expect(dialogs.close).toHaveBeenCalledOnce());
    expect(announce).toHaveBeenCalledWith('Bis später.');
  });

  it('puts nothing off where you have only read reminders', async () => {
    await open(reviewOf({ reminders: REMINDERS }));
    fireEvent.click(screen.getByRole('button', { name: 'OK' }));
    expect(dialogs.close).toHaveBeenCalledOnce();
    expect(invokeMock).not.toHaveBeenCalledWith('put_off_review');
  });

  it('takes a click beside it for no decision', async () => {
    const { dialog } = await open(slipped('Müll'));
    fireEvent.mouseDown(dialog.parentElement as Element);
    fireEvent.click(dialog.parentElement as Element);
    expect(dialogs.close).not.toHaveBeenCalled();
  });

  it('is up to you where it closes over a failure', async () => {
    decided = () => Promise.reject(new Error('kaputt'));
    const { changes } = await open(slipped('Müll'));
    fireEvent.click(buttons('Heute')[0]);
    await waitFor(() => expect(dialogs.invalidateData).toHaveBeenCalled());
    await changes(reviewOf());
    expect(dialogs.close).not.toHaveBeenCalled();
    const notice = screen.getByRole('dialog');
    expect(notice.textContent).toMatch(/Das hat nicht geklappt: .*kaputt/);
    expect(notice.textContent).toContain('Alle Einträge bearbeitet.');
    fireEvent.click(within(notice).getByRole('button', { name: 'Schließen' }));
    expect(dialogs.close).toHaveBeenCalledOnce();
    expect(invokeMock).not.toHaveBeenCalledWith('put_off_review');
  });
});
