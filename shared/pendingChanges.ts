// The changes that wait for their provider, need you or are over
// (DESIGN-write-operations.md §9.4.7). The host says them in words
// (`host_core::pending_words`): here is how a frontend asks for them, and how it marks an
// item that has one.

import type { PendingMark } from './generated/PendingMark';
import type { RequestedItem } from './generated/RequestedItem';
import { hostCall } from './hostCall';
import { localTimeZone } from './recurrence';
import { say } from './say';

export type { OpensItem } from './generated/OpensItem';
export type { PendingActions } from './generated/PendingActions';
export type { PendingEntry } from './generated/PendingEntry';
export type { PendingList } from './generated/PendingList';
export type { PendingLeft } from './generated/PendingLeft';
export type { PendingAccountRow } from './generated/PendingAccountRow';
export type { RetriedChange } from './generated/RetriedChange';
export type { ToldNews } from './generated/ToldNews';
export type { RequestedItem };

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What has not reached its provider yet, what needs you, and the last changes that are
 *  over. That it changed the host tells (`pending_changes`). */
export const pendingChanges = (language: string) =>
  hostCall('pending_changes', { device: localTimeZone(), lang: language });

/** What is over, or needs you, since this was last asked: each change once. What was
 *  `requested` elsewhere and turned away is told apart. */
export const pendingNews = (requested: readonly RequestedItem[] = []) =>
  hostCall('pending_news', { device: localTimeZone(), requested });

/** What is left of the changes, and what of it needs you and was not said yet. */
export const pendingLeft = () => hostCall('pending_left', {});

/** Send a change now, whatever holds it, and say where it stands then. */
export const retryPendingChange = (id: string) =>
  hostCall('retry_pending_change', { id, device: localTimeZone() });

/** Drop a change, or take one that is over out of the list, and say what became of it. */
export const discardPendingChange = (id: string) =>
  hostCall('discard_pending_change', { id, device: localTimeZone() });

/** Decide about a change that needs you, for yours or for what the provider has, and say
 *  what becomes of it. */
export const decidePendingChange = (id: string, keepMine: boolean) =>
  hostCall('decide_pending_change', { id, keep_mine: keepMine, device: localTimeZone() });

/** Stop sending the changes of an account, or go on. */
export const pausePendingChanges = (accountId: string, paused: boolean) =>
  hostCall('pause_pending_changes', { account_id: accountId, paused });

/** The question before `account` is removed: also what has not arrived there yet. */
export async function accountRemovalQuestion(
  account: { id: string; display_name: string },
  t: Translate,
): Promise<string> {
  try {
    return say(await hostCall('account_removal_question', { account_id: account.id }), t);
  } catch (err) {
    console.warn('account_removal_question failed', err);
    return t('dialogs.accounts.deleteMessage', { name: account.display_name });
  }
}

/** A task, contact or event as a surface shows it. */
interface Marked {
  pending?: PendingMark | null;
}

/** What a change of `item` that has not arrived is in words ("noch nicht
 *  gesendet"), or `null` where it has none. */
export function pendingWords(t: Translate, item: Marked): string | null {
  return item.pending ? t(`pendingChanges.mark.${item.pending}`) : null;
}

/** {@link pendingWords} for the end of an item's name, comma-prefixed like its
 *  other suffixes; '' for one without a change. */
export function pendingSuffix(t: Translate, item: Marked): string {
  const words = pendingWords(t, item);
  return words == null ? '' : `, ${words}`;
}

/** What the editor of `item` says of its change that has not arrived, in a
 *  sentence; `null` for one without. */
export function pendingEditorNote(
  t: Translate,
  item: Marked,
  subject: 'task' | 'contact' | 'event',
): string | null {
  return item.pending ? t(`pendingChanges.editor.${subject}.${item.pending}`) : null;
}

const GLYPHS: Record<PendingMark, string> = {
  not_sent: '⇡',
  unconfirmed: '⇡',
  deleting: '✕',
  question: '?',
  deletion_question: '?',
  not_saved: '!',
};

/** The visible mark beside an item's title, or `null` for one without a change.
 *  It says nothing to a screen reader: {@link pendingSuffix} does. */
export function pendingGlyph(item: Marked): string | null {
  return item.pending ? GLYPHS[item.pending] : null;
}

/** `state`, followed by what is `pending` (`PendingList.status`). */
export function withPending(state: string, pending: string): string {
  if (pending === '') return state;
  return `${state}${/[.…]$/.test(state) ? '' : '.'} ${pending}`;
}

/** The badge of the way into the settings: what needs you there, the device
 *  sync's own mark first where that is no number. */
export function settingsBadge(
  sync: number | string | undefined,
  pending: number,
): string | undefined {
  if (typeof sync === 'string') return sync;
  const count = (sync ?? 0) + pending;
  return count > 0 ? String(count) : undefined;
}
