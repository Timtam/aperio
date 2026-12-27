/** A task's save as a surface hands it on, and what it says of a save or a
 *  deletion that waits (`DESIGN-write-operations.md` §9.4.7). */

import type {
  CalendarEvent,
  Contact,
  PendingChange,
  PendingChanges,
  SavedBy,
  Task,
} from './types';

import { withDeletionsBack } from './exceptionsLoss';
import { lastingKey } from './ownNames';
import { pendingMailNote } from './pendingChanges';
import { isProviderOverride } from './recurrence';
import { type FollowingDeleted, thisAndFutureDeletedKey } from './seriesSplit';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What a surface says beside the task it saves. */
export interface TaskSave {
  /** The task as the surface showed it. What differs from it is what you
   *  changed; the rest goes out as Aperio has it by then, so a save never
   *  undoes what another one did meanwhile. */
  before: Task;
  /** The surface can show a save that waits: where the provider cannot take it
   *  now, it is kept on this device and the task comes back with `pending`.
   *  Without it such a save fails, as it must where a later step needs it. */
  mayWait?: boolean;
  /** Who makes it; you, where nothing else is said. Turned away, one that Aperio
   *  makes by itself or that you made on the widget stays in the list of the
   *  pending changes, which says so. The save fails all the same; something new
   *  comes back as the list has it (`not_saved`). */
  by?: SavedBy;
}

/** What the sentences about waiting changes need to know of them. */
export interface WaitingFacts {
  list: PendingChanges;
  accounts: readonly { id: string; display_name: string }[];
}

/** What can wait. */
type Item = Task | Contact | CalendarEvent;
type Saved = Item | null | undefined;

/** Whether `item` is on its way out, its deletion still to arrive or to be
 *  decided on: written again it would stay, and a task counts for its family no
 *  more (the core's `is_leaving`). */
export const isLeaving = (item: Pick<Item, 'pending'>): boolean =>
  item.pending === 'deleting' || item.pending === 'deletion_question';

/** Whether something of `item` is still to be sent. A change that failed is not,
 *  and says nothing of the save that just came through. */
const waits = (item: Saved): item is Item =>
  item?.pending != null && item.pending !== 'not_saved';

const titleOf = (item: Item): string => ('title' in item ? item.title : item.display_name);
const containerOf = (item: Item): string => ('list_id' in item ? item.list_id : item.calendar_id);

/** The open changes of `item`. */
function openOf(item: Item, facts: WaitingFacts | null): PendingChange[] {
  const open: PendingChange['state'][] = ['waiting', 'sending', 'question'];
  const container = containerOf(item);
  const changes = facts?.list.changes.filter(
    (change) =>
      change.item_id === item.id && change.list_id === container && open.includes(change.state),
  );
  return changes ?? [];
}

type Reason = 'question' | 'paused' | 'signIn' | 'oldCalendar' | 'series' | 'answers';

/** Those of `changes` that wait for something themselves: one behind another
 *  change of its item waits for that one alone. */
function first(changes: PendingChange[]): PendingChange[] {
  const own = changes.filter((change) => !change.behind_another);
  return own.length > 0 ? own : changes;
}

/** What a change waits for; what needs you comes before what does not. */
function reasonOf(change: PendingChange, facts: WaitingFacts): Reason {
  const lane = facts.list.accounts.find((known) => known.account_id === change.account_id);
  if (lane?.paused) return 'paused';
  if (change.since === 'unread') return change.of_split ? 'series' : 'oldCalendar';
  return lane?.hold === 'sign_in' || change.hold === 'sign_in' ? 'signIn' : 'answers';
}

/** What `items` wait for, as the end of a sentence ("sobald Google antwortet"),
 *  and the account's name where it is one that is known. */
function until(
  t: Translate,
  items: readonly Item[],
  facts: WaitingFacts | null,
): { account: string | null; until: string } {
  const accounts = new Set<string>();
  const reasons = new Set<Reason>();
  for (const item of items) {
    const asks = item.pending === 'question' || item.pending === 'deletion_question';
    if (asks) reasons.add('question');
    for (const change of first(openOf(item, facts))) {
      accounts.add(change.account_id);
      if (facts && !asks) reasons.add(reasonOf(change, facts));
    }
  }
  const say = (why: string, account?: string) => ({
    account: account ?? null,
    until: t(`pendingChanges.until.${why}`, { account }),
  });
  // Several reasons, or one that several accounts have each by itself: no
  // sentence names one that holds for all.
  const [reason, another] = reasons;
  if (another != null) return say('mixed');
  if (reason === 'question') return say('question');
  if (accounts.size > 1) return say(reason === 'answers' ? 'several' : 'mixed');
  const [id] = accounts;
  const account = facts?.accounts.find((known) => known.id === id)?.display_name;
  return account == null ? say('unknown') : say(reason ?? 'answers', account);
}

/** Which sentence says that `items` wait. Of one that went out without a clear
 *  answer, "saved on this device" alone would not be true. */
function waitingKey(
  items: readonly Item[],
  facts: WaitingFacts | null,
  many: boolean,
  account: string | null,
): string {
  const unconfirmed = items.filter((item) => item.pending === 'unconfirmed');
  if (unconfirmed.length === 0) return many ? 'many' : account == null ? 'one' : 'oneTo';
  if (many) return 'manyUnsure';
  const partly = (change: PendingChange) => change.reason?.leftover === 'partly-saved';
  return unconfirmed.some((item) => openOf(item, facts).some(partly)) ? 'partly' : 'unsure';
}

/** That Aperio asks before `items` go out, as somebody gets mail with one of them; empty
 *  where it does not, asks already, or they are on their way. */
function mailNote(items: readonly Item[], facts: WaitingFacts | null, t: Translate): string {
  const open = items.flatMap((item) => openOf(item, facts));
  const mails = open.filter((change) => change.mails && change.state === 'waiting');
  const last = mails.at(-1);
  if (last == null) return '';
  const said = items.length > 1 ? t('pendingChanges.mail.before.many') : pendingMailNote(last, t);
  return ` ${said}`;
}

async function factsOf(read: () => Promise<WaitingFacts>): Promise<WaitingFacts | null> {
  try {
    return await read();
  } catch {
    // The save is kept either way; the sentence only names less.
    return null;
  }
}

/** The sentences of a surface that reads the {@link WaitingFacts} with `read`:
 *  only where something waits. */
export function waitingWords(read: () => Promise<WaitingFacts>) {
  const words = {
    /**
     * `sentence`, what an action says once its saves are through, with what
     * waits of them: nothing more where every one arrived. `saved` are the
     * items as the saves gave them back. An action on several (`many`) says how
     * many of them wait.
     */
    async withWaiting(
      sentence: string,
      saved: readonly Saved[],
      t: Translate,
      { many = saved.length > 1 }: { many?: boolean } = {},
    ): Promise<string> {
      // One saved twice, moved and then given another status, is one that waits.
      const last = new Map<string, Item>();
      for (const item of saved) if (item != null) last.set(lastingKey(item), item);
      const kept = [...last.values()].filter(waits);
      if (kept.length === 0) return sentence;
      const facts = await factsOf(read);
      const { account, until: when } = until(t, kept, facts);
      const key = waitingKey(kept, facts, many, account);
      const values = { count: kept.length, account, until: when };
      const waiting = t(`pendingChanges.saved.${key}`, values);
      return `${sentence} ${waiting}${mailNote(kept, facts, t)}`;
    },

    /**
     * What a deletion says: `sentence` where the item is gone. Where the
     * deletion waits, `shown` is the item as it stays until then (F1); where you
     * saved it again meanwhile, it is not tried once more.
     */
    async deletedOrWaiting(sentence: string, shown: Saved, t: Translate): Promise<string> {
      if (shown == null) return sentence;
      const title = titleOf(shown);
      if (!isLeaving(shown)) return t('pendingChanges.saved.keptAfterAll', { title });
      const facts = await factsOf(read);
      const { until: when } = until(t, [shown], facts);
      const one = 'all_day' in shown && isProviderOverride(shown);
      const key = one ? 'occurrenceDeletion' : 'deletion';
      const waiting = t(`pendingChanges.saved.${key}`, { title, until: when });
      return waiting + mailNote([shown], facts, t);
    },

    /**
     * What "delete this and all following" says of the series `title`: whether it
     * ends or is gone (118), that this waits, and which deleted occurrences came
     * back (253). `notified`: its guests are told, which they are not yet by what
     * waits.
     */
    async followingDeletedOrWaiting(
      done: FollowingDeleted<Item>,
      title: string,
      notified: boolean,
      t: Translate,
      language: string,
    ): Promise<string> {
      const told = notified && !waits(done.shown);
      const sentence = t(thisAndFutureDeletedKey(done.outcome, told), { title });
      const said =
        done.outcome === 'truncated'
          ? await words.withWaiting(sentence, [done.shown], t)
          : await words.deletedOrWaiting(sentence, done.shown, t);
      const cut = done.shown && 'calendar_id' in done.shown ? done.shown : null;
      return withDeletionsBack(said, cut, language, t);
    },
  };
  return words;
}
