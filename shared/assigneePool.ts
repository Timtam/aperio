// The people a task can be assigned to, as an editor holds them.
//
// The pool is read from the provider whenever an editor opens a list. It used
// to become an empty list when that read failed, and an empty list hid the
// "Assigned to" field: a Vikunja token made before 2.4, which lacks the
// permission the read needs, made every picker vanish without a word
// (decision 130). Now the field is there whenever the list can hold assignees
// at all, and it says what it knows: still loading, could not be read and why,
// nobody to assign, or the picker. Both editors ask the same two functions.
//
// "Nobody to assign" is a claim, so an adapter may only answer an empty list
// when the provider said there is nobody; a read that failed has to be an
// error, or this field states something the code does not know.

import { readFailureSentence } from './errors';
import { codedError, errorMessageText, isProviderBusy } from './eventWriteError';
import type { ReadRefusal } from './generated/ReadRefusal';
import type { TaskAssignment } from './generated/TaskAssignment';
import type { TaskUser } from './generated/TaskUser';

/** Where the read of a list's people stands. */
export type AssigneePool =
  | { status: 'loading' }
  | { status: 'failed'; error: unknown }
  | { status: 'ready'; members: TaskUser[] };

/** What the "Assigned to" field shows. */
export type AssigneeField = 'hidden' | 'loading' | 'failed' | 'empty' | 'picker';

/**
 * What the field shows for a list that holds `mode` assignees, with `pool` as
 * it stands. Hidden only where the source has no notion of assigning; never
 * because a read failed or came back empty.
 */
export function assigneeField(mode: TaskAssignment, pool: AssigneePool): AssigneeField {
  if (mode === 'none') return 'hidden';
  if (pool.status === 'loading') return 'loading';
  if (pool.status === 'failed') return 'failed';
  return pool.members.length === 0 ? 'empty' : 'picker';
}

/**
 * Whom `row` names once it is written into `targetListId`. The people an
 * editor offers are the members of the list it points at, so the ones a task
 * names in the list it leaves are not the next list's: a task that moves
 * starts there unassigned, and the editor that moves it offers the target's
 * members to pick from (Toni, 2026-12-16). A row that stays keeps its own.
 */
export function assigneesAfterMove(
  row: { list_id: string; assignees: TaskUser[] },
  targetListId: string,
): TaskUser[] {
  return row.list_id === targetListId ? row.assignees : [];
}

/** The sentence each read refusal reads as. Typed by the generated union, so a
 *  new refusal in the core is a compile error here. */
const READ_REFUSAL_KEYS: Record<ReadRefusal, string> = {
  'token-refused': 'dialogs.task.assignees.tokenRefused',
};

const READ_TOKENS = Object.keys(READ_REFUSAL_KEYS) as ReadRefusal[];

/**
 * The read refusal a message names (`cal_core::ReadRefusal`), whatever error
 * carried it: the token at the start, the provider's detail after the colon.
 */
export function readRefusal(
  err: unknown,
): { refusal: ReadRefusal; key: string; detail: string } | null {
  const message = errorMessageText(err).trim();
  for (const refusal of READ_TOKENS) {
    if (!message.startsWith(refusal)) continue;
    const rest = message.slice(refusal.length);
    if (rest === '') return { refusal, key: READ_REFUSAL_KEYS[refusal], detail: '' };
    if (rest.startsWith(':')) {
      return { refusal, key: READ_REFUSAL_KEYS[refusal], detail: rest.slice(1).trim() };
    }
  }
  return null;
}

type Translate = (key: string, values?: Record<string, unknown>) => string;

/**
 * Why a list's people could not be read, in the reader's language: a refused
 * token names the permission the read needs; anything else says it failed,
 * with what the host said, so nothing is swallowed.
 */
export function assigneePoolErrorMessage(err: unknown, t: Translate): string {
  const refusal = readRefusal(err);
  if (refusal) return t(refusal.key, { permission: refusal.detail });
  // A busy provider is said in words, and that trying later may work
  // (decision 273), never as "forbidden: provider-busy: …".
  if (isProviderBusy(err)) {
    return readFailureSentence('dialogs.task.assignees.loadFailed', err, t, 'detail');
  }
  const known = codedError(err);
  const text = errorMessageText(err);
  return t('dialogs.task.assignees.loadFailed', {
    detail: known ? `${known.code}: ${text}` : text,
  });
}
