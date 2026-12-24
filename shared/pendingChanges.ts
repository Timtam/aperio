/**
 * The pending changes in words: what a task's row says of its change, and what
 * the list of the pending changes says of each
 * (`DESIGN-write-operations.md` §9.4.7). The rules, what may be done with a
 * change and when it goes, are the host's; both surfaces read its answer with
 * the sentences here.
 */

import { eventWriteFailureReason } from './eventWriteError';
import { weekdayName } from './intlNames';
import { joinNames } from './listWords';
import { reminderPhrase } from './reminderPhrase';
import { isImportantPriority, statusI18nKey, type PriorityScale } from './taskStatus';
import type {
  PendingAccount,
  PendingChange,
  PendingChanges,
  PendingEdit,
  PendingMark,
  PendingNews,
  Task,
  TaskField,
  TaskRecurrence,
  WriteError,
} from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What the words of the list need of the surface. */
export interface PendingWords {
  t: Translate;
  language: string;
  /** A moment: its time, and its day where that is not today. */
  moment(ms: number): string;
  /** A day (`YYYY-MM-DD`) in words. */
  day(key: string): string;
  /** How many levels of priority the user chose between. */
  scale: PriorityScale;
  /** The names of what a task belongs to, where the surface knows them. */
  names?: {
    section?(id: string): string | undefined;
    colour?(id: string): string | undefined;
  };
}

/** What a task's change that has not arrived is in words ("noch nicht
 *  gesendet"), or `null` for a task without one. */
export function pendingWords(t: Translate, task: Pick<Task, 'pending'>): string | null {
  return task.pending ? t(`pendingChanges.mark.${task.pending}`) : null;
}

/** {@link pendingWords} for the end of a task's name, comma-prefixed like its
 *  other suffixes; '' for a task without a change. */
export function pendingSuffix(t: Translate, task: Pick<Task, 'pending'>): string {
  const words = pendingWords(t, task);
  return words == null ? '' : `, ${words}`;
}

/** What the editor of a task says of its change that has not arrived, in a
 *  sentence; `null` for a task without one. */
export function pendingEditorNote(t: Translate, task: Pick<Task, 'pending'>): string | null {
  return task.pending ? t(`pendingChanges.editor.${task.pending}`) : null;
}

const GLYPHS: Record<PendingMark, string> = {
  not_sent: '⇡',
  unconfirmed: '⇡',
  deleting: '✕',
  question: '?',
  deletion_question: '?',
  not_saved: '!',
};

/** The visible mark beside a task's title, or `null` for a task without a
 *  change. It says nothing to a screen reader: {@link pendingSuffix} does. */
export function pendingGlyph(task: Pick<Task, 'pending'>): string | null {
  return task.pending ? GLYPHS[task.pending] : null;
}

const FAILED: readonly PendingChange['state'][] = ['refused', 'given_up'];

function countOf(list: PendingChanges | null, states: readonly PendingChange['state'][]): number {
  return list?.changes.filter(({ state }) => states.includes(state)).length ?? 0;
}

/** How many changes go no further without you, those that wait for your decision
 *  and those that failed: what the badge counts. */
export function pendingNeedsYou(list: PendingChanges | null): number {
  return countOf(list, ['question', ...FAILED]);
}

/** The changes that go out by themselves, one on its way among them. */
function underWay(list: PendingChanges): PendingChange[] {
  return list.changes.filter(({ state }) => state === 'waiting' || state === 'sending');
}

/** What the way into the list is called: how many there are, and how many of them
 *  wait for you or failed. */
export function pendingButtonName(list: PendingChanges | null, t: Translate): string {
  const [questions, failed] = [countOf(list, ['question']), countOf(list, FAILED)];
  const count = questions + failed + (list ? underWay(list).length : 0);
  if (count === 0) return t('pendingChanges.title');
  let name = t('pendingChanges.button', { count });
  if (questions > 0) name += t('pendingChanges.buttonQuestions', { count: questions });
  if (failed > 0) name += t('pendingChanges.buttonFailed', { count: failed });
  return name;
}

/** What is pending in a sentence or two, for a control that stands for all of
 *  it: what waits and when it goes next, what waits for you, and what failed. ''
 *  where nothing is. */
export function pendingStatus(
  list: PendingChanges | null,
  { t, moment }: Pick<PendingWords, 't' | 'moment'>,
): string {
  const waiting = list ? underWay(list) : [];
  const said: string[] = [];
  if (waiting.length > 0) {
    said.push(t('pendingChanges.status.waiting', { count: waiting.length }));
    const times = waiting.flatMap(({ next_at_ms: at }) => (at == null ? [] : [at]));
    if (times.length > 0) {
      said.push(t('pendingChanges.next', { time: moment(Math.min(...times)) }));
    }
  }
  const questions = countOf(list, ['question']);
  if (questions > 0) said.push(t('pendingChanges.status.question', { count: questions }));
  const failed = countOf(list, FAILED);
  if (failed > 0) said.push(t('pendingChanges.status.failed', { count: failed }));
  return said.join(' ');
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

/** The kinds of failure whose words name the provider's own text, which a
 *  waiting change does not keep. */
const BARE_REASONS: Record<string, string> = {
  'server-refused': 'pendingChanges.reason.serverRefused',
  forbidden: 'pendingChanges.reason.forbidden',
  unsupported: 'pendingChanges.reason.unsupported',
};

/** Why the change did not arrive the last time, as a clause; for one that
 *  arrived in part, why the rest did not. */
export function pendingReason(reason: WriteError, t: Translate): string {
  if (arrivedInPart(reason) && reason.cause) return pendingReason(reason.cause, t);
  const bare = BARE_REASONS[reason.refusal ?? reason.class];
  if (bare && !reason.leftover) return t(bare);
  return eventWriteFailureReason({ code: reason.class, message: JSON.stringify(reason) }, t);
}

function arrivedInPart(reason: WriteError | null): boolean {
  return reason?.leftover === 'partly-saved';
}

/** What holds an account, in words; `null` where nothing does. */
export function pendingAccountState(account: PendingAccount, words: PendingWords): string | null {
  const { t } = words;
  if (account.paused) return t('pendingChanges.account.paused');
  if (account.hold == null && account.next_at_ms == null) return null;
  const why = t(`pendingChanges.hold.${account.hold ?? 'none'}`);
  return withNext(why, account.next_at_ms, words);
}

function withNext(sentence: string, at: number | null, { t, moment }: PendingWords): string {
  if (at == null) return sentence;
  return `${sentence} ${t('pendingChanges.next', { time: moment(at) })}`;
}

/** The account of `change` in `list`: there as long as something of it is open,
 *  or you stopped it. */
export function accountOfChange(
  list: PendingChanges | null,
  change: PendingChange,
): PendingAccount | undefined {
  return list?.accounts.find((account) => account.account_id === change.account_id);
}

/**
 * Where a change stands and what comes next, in whole sentences.
 *
 * `account` is its account in the list, where that is there.
 */
export function pendingStateText(
  change: PendingChange,
  account: PendingAccount | undefined,
  words: PendingWords,
): string {
  const { t, moment } = words;
  switch (change.state) {
    case 'sending':
      return t('pendingChanges.state.sending');
    case 'landed':
      return t('pendingChanges.state.landed', { time: moment(change.changed_at_ms) });
    case 'given_up':
      return t('pendingChanges.state.givenUp');
    case 'refused': {
      if (change.reason == null) return t('pendingChanges.state.refused');
      const key = arrivedInPart(change.reason) ? 'partlyBecause' : 'refusedBecause';
      return t(`pendingChanges.state.${key}`, { reason: pendingReason(change.reason, t) });
    }
    case 'question':
      return t(`pendingChanges.question.${questionOf(change)}`);
    case 'waiting':
      return withNext(waitingText(change, account?.paused === true, t), change.next_at_ms, words);
  }
}

/** Why a change that waits does. */
function waitingText(change: PendingChange, paused: boolean, t: Translate): string {
  if (change.behind_another) return t('pendingChanges.state.behindAnother');
  if (change.taken_back || change.unsure) {
    // Something went out: "not sent yet" would not be true.
    const known = arrivedInPart(change.reason) ? 'partly' : 'unsure';
    const said = [t(`pendingChanges.waiting.${change.taken_back ? 'takenBack' : known}`)];
    if (paused) said.push(t('pendingChanges.account.paused'));
    else if (change.hold) said.push(t(`pendingChanges.hold.${change.hold}`));
    return said.join(' ');
  }
  if (paused) return t('pendingChanges.state.paused');
  if (change.hold) return t(`pendingChanges.waiting.${change.hold}`);
  if (change.reason == null) return t('pendingChanges.waiting.none');
  return t('pendingChanges.waiting.because', { reason: pendingReason(change.reason, t) });
}

/** Whether it creates a task beside the one that was completed, whose title it
 *  has. */
function createsTask({ kind }: Pick<PendingChange, 'kind'>): boolean {
  return kind === 'next_turn' || kind === 'turn_record';
}

/** What the change asks you. */
function questionOf(change: PendingChange): string {
  if (change.what == null) return 'unreadable';
  // Nobody else has a hand in what is to be created.
  if (change.account_changed || createsTask(change)) return 'accountChanged';
  if (change.what.theirs == null) return 'missing';
  return change.kind === 'delete_task' ? 'delete' : 'edit';
}

/** Why yours cannot be kept, for a change that asks; `null` where it can, or
 *  where the question says it already. */
export function pendingCannotKeep(change: PendingChange, t: Translate): string | null {
  const { what } = change;
  if (change.state !== 'question' || what == null || what.can_keep_mine) return null;
  return change.account_changed ? t('pendingChanges.question.missing') : null;
}

/** What an entry of the list is called after the task's title: what it does
 *  there, where it stands, and when it goes. */
export function pendingSummary(
  change: PendingChange,
  account: PendingAccount | undefined,
  { t, moment }: PendingWords,
): string {
  const parts = [t(`pendingChanges.kind.${change.kind}`)];
  const paused = change.state === 'waiting' && account?.paused === true;
  const stands = standing(change);
  if (!paused || stands !== 'waiting') parts.push(t(`pendingChanges.short.${stands}`));
  if (paused) parts.push(t('pendingChanges.short.paused'));
  if (change.next_at_ms != null) {
    parts.push(t('pendingChanges.short.next', { time: moment(change.next_at_ms) }));
  }
  return parts.join(', ');
}

/** Where a change stands, in the summary's terms: of one that went out without a
 *  clear answer, "not sent yet" would not be true. */
function standing({ state, unsure, reason }: PendingChange): string {
  const wentOut = state === 'waiting' && unsure;
  if ((wentOut || state === 'refused') && arrivedInPart(reason)) return 'partly';
  return wentOut ? 'unsure' : state;
}

/** What the list shows as one: a day and its time are one, a time alone says
 *  nothing. */
type Part =
  | Exclude<
      TaskField,
      'scheduled-time' | 'scheduled-end' | 'deadline-time' | 'scheduled-date' | 'deadline-date'
    >
  | 'planned'
  | 'deadline';

function partOf(field: TaskField): Part {
  switch (field) {
    case 'scheduled-date':
    case 'scheduled-time':
    case 'scheduled-end':
      return 'planned';
    case 'deadline-date':
    case 'deadline-time':
      return 'deadline';
    default:
      return field;
  }
}

/** The task's `part` in words; `null` where the surface has none for it. */
function partText(part: Part, task: Task, words: PendingWords): string | null {
  const { t, language, names } = words;
  const none = t('pendingChanges.value.none');
  // In quotes: a comma or a full stop of the user's is none of the sentence's.
  const quoted = (text: string) => t('pendingChanges.value.quoted', { text: text.trim() });
  const named = (id: string | null, name?: (id: string) => string | undefined) =>
    id == null ? none : (name?.(id) ?? null);
  const dayAndTime = (day: string | null, time: string | null, end: string | null) => {
    if (day == null) return none;
    if (time == null) return words.day(day);
    const values = { day: words.day(day), time: clockOf(time, language) };
    return end == null
      ? t('pendingChanges.value.dayTime', values)
      : t('pendingChanges.value.dayTimes', { ...values, end: clockOf(end, language) });
  };
  switch (part) {
    case 'title':
      return quoted(task.title);
    case 'description':
      return task.description?.trim() ? quoted(task.description) : none;
    case 'status':
      return t(statusI18nKey(task.status));
    case 'priority':
      return words.scale === 'two'
        ? t(`pendingChanges.value.${isImportantPriority(task.priority) ? 'yes' : 'no'}`)
        : t(`dialogs.task.priority.${task.priority}`);
    case 'effort':
      return t(`dialogs.task.effort.${task.effort}`);
    case 'planned':
      return dayAndTime(task.scheduled_date, task.scheduled_time, task.scheduled_end_time);
    case 'deadline':
      return dayAndTime(task.deadline_date, task.deadline_time, null);
    case 'resurface':
      return dayAndTime(task.resurface_date, null, null);
    case 'parent':
      return named(task.parent_id);
    case 'section':
      return named(task.section_id, names?.section);
    case 'color':
      return named(task.color_label, names?.colour);
    case 'reminders':
      return task.reminders.length === 0
        ? none
        : joinNames(
            task.reminders.map(({ kind }) =>
              reminderPhrase(kind, { mode: 'task', allDay: false, t, language }),
            ),
            t,
          );
    case 'assignees':
      return task.assignees.length === 0
        ? none
        : joinNames(
            task.assignees.map((user) => user.name),
            t,
          );
    case 'deadline-reminder':
      return task.deadline_reminder_days == null
        ? t('dialogs.task.fields.deadlineReminder.default')
        : t('dialogs.task.fields.deadlineReminder.option', { count: task.deadline_reminder_days });
    case 'recurrence':
      return task.recurrence == null ? none : repeatText(task.recurrence, words);
    case 'sound':
      return null;
  }
}

const REPEAT_UNITS = { daily: 'day', weekly: 'week', monthly: 'month', yearly: 'year' } as const;

/** How often a task repeats, and on which weekdays; `null` for a repeat with no
 *  such words. */
function repeatText(repeat: TaskRecurrence, { t, language }: PendingWords): string | null {
  const { frequency, interval, day_of_week: days, fixed_dates: fixed } = repeat;
  if (fixed?.length || interval < 1) return null;
  const unit = REPEAT_UNITS[frequency];
  const every =
    interval === 1
      ? t(`recurrenceSummary.unitAdverb.${unit}`)
      : t(`recurrenceSummary.interval.${unit}`, { count: interval });
  if (!days?.length) return every;
  const weekdays = joinNames(
    days.map((day) => weekdayName(language, day)),
    t,
  );
  return `${every} ${t('recurrenceSummary.on.weekdays', { weekdays })}`;
}

/** `HH:MM[:SS]` as the language says it. */
function clockOf(time: string, language: string): string {
  const [hours, minutes] = time.split(':').map(Number);
  const at = new Date(2000, 0, 1, hours, minutes);
  return at.toLocaleTimeString(language, { hour: '2-digit', minute: '2-digit' });
}

/**
 * What a change changes, a sentence for each part of the task: from what to
 * what, and for one you decide about also what the provider has now. Of a
 * deletion you decide about: what somebody else changed there. Where the
 * account changed, all that is different there comes first: it says whether that
 * is your task at all. Of a task to be created: its days.
 */
export function pendingParts(change: PendingChange, words: PendingWords): string[] {
  const { what } = change;
  if (what == null) return [];
  if (createsTask(change)) return daysOf(what, words);
  const yours = new Set(what.fields.map(partOf));
  const theirs = new Set(what.their_fields.map(partOf));
  const only = [...theirs].filter((part) => !yours.has(part));
  const parts = what.after == null || change.account_changed ? [...only, ...yours] : [...yours];
  return parts.map((part) => partSentence(part, what, theirs.has(part), words));
}

/** The days a task to be created has. */
function daysOf({ after }: PendingEdit, words: PendingWords): string[] {
  if (after == null) return [];
  const days = [
    ['planned', after.scheduled_date],
    ['deadline', after.deadline_date],
    ['resurface', after.resurface_date],
  ] as const;
  return days.flatMap(([part, day]) => {
    const value = day == null ? null : partText(part, after, words);
    const label = words.t(`pendingChanges.part.${part}`);
    return value == null ? [] : [words.t('pendingChanges.changed.created', { label, value })];
  });
}

/** `there`: somebody else changed the part too. */
function partSentence(
  part: Part,
  { before, after, fields, theirs }: PendingEdit,
  there: boolean,
  words: PendingWords,
): string {
  const { t } = words;
  const name = t(`pendingChanges.part.${part}`);
  // With two levels of priority the values are whether it is important.
  const important = part === 'priority' && words.scale === 'two';
  const label = important ? t('dialogs.task.fields.important') : name;
  const from = partText(part, before, words);
  const now = there && theirs ? partText(part, theirs, words) : from;
  if (after == null || !fields.some((field) => partOf(field) === part)) {
    return from == null || now == null || now === from
      ? t('pendingChanges.changed.there', { label: name })
      : t('pendingChanges.changed.thereFrom', { label, from, now });
  }
  const to = partText(part, after, words);
  // Two values may read the same here and still not be.
  if (from == null || to == null || now == null || from === to || (there && now === from)) {
    return t(`pendingChanges.changed.${there ? 'hereAndThere' : 'here'}`, { label: name });
  }
  return there
    ? t('pendingChanges.changed.both', { label, from, to, now })
    : t('pendingChanges.changed.hereFrom', { label, from, to });
}

/** An account's entries in the list. */
export interface PendingGroup {
  id: string;
  label: string;
  items: PendingChange[];
}

/**
 * The entries of the list by account, in the order of `accounts`, those that are
 * gone last. Within each what needs you comes first, then what is not there yet,
 * then what is over, the newest first. An account you stopped that has none is
 * no group: the list names it among its accounts.
 */
export function pendingGroups(
  list: PendingChanges,
  accounts: readonly { id: string; display_name: string }[],
): PendingGroup[] {
  const byAccount = new Map<string, PendingChange[]>();
  for (const change of list.changes) {
    const items = byAccount.get(change.account_id) ?? [];
    items.unshift(change);
    byAccount.set(change.account_id, items);
  }
  const known = accounts.filter(({ id }) => byAccount.has(id));
  const gone = [...byAccount.keys()].filter((id) => !known.some((account) => account.id === id));
  const group = (id: string, label: string): PendingGroup => ({
    id,
    label,
    items: (byAccount.get(id) ?? []).sort((a, b) => rank(a) - rank(b)),
  });
  return [
    ...known.map(({ id, display_name }) => group(id, display_name)),
    ...gone.map((id) => group(id, byAccount.get(id)?.[0].account_name ?? id)),
  ];
}

/** What needs you first, then what is not there yet, then what is over. */
function rank(change: PendingChange): number {
  switch (change.state) {
    case 'question':
      return 0;
    case 'refused':
      return 1;
    case 'waiting':
    case 'sending':
      return 2;
    case 'given_up':
      return 3;
    case 'landed':
      return 4;
  }
}

/** The states that are news, what needs you first; the last is only told. */
const NEWS = ['question', 'refused', 'given_up', 'landed'] as const;

/**
 * What is said of the changes that are over or need you since the last time, as
 * one announcement: a second would cut the first off. `urgent` where one of them
 * needs you or is not saved. `null` where there is nothing to say.
 */
export function pendingNewsSentence(
  news: readonly PendingNews[],
  t: Translate,
): { text: string; urgent: boolean } | null {
  const said = NEWS.flatMap((state) => {
    const [first, ...more] = news.filter((change) => change.state === state);
    if (first == null) return [];
    const key = `pendingChanges.news.${state}`;
    const refused = state === 'refused' ? [first, ...more].map(({ reason }) => reason) : [];
    const partly = refused.some(arrivedInPart);
    if (more.length > 0) {
      return [t(`${key}.${partly ? 'manyPartly' : 'many'}`, { count: more.length + 1 })];
    }
    const gone = refused[0]?.class === 'not_found';
    const word = partly ? 'partly' : gone ? `gone.${first.kind}` : first.kind;
    return [t(`${key}.${word}`, { title: first.title })];
  });
  if (said.length === 0) return null;
  const urgent = news.some((change) => change.state !== 'landed');
  if (urgent) said.push(t('pendingChanges.news.where'));
  return { text: said.join(' '), urgent };
}

/** What you can do with an entry now. */
export interface PendingActions {
  /** Send it now, or try it anew. */
  retry: boolean;
  /** Give it up: what you changed is lost. */
  discard: boolean;
  /** Take it out of the list: it is over anyway. */
  remove: boolean;
  /** Open its task. */
  open: boolean;
  /** It asks: yours or theirs. */
  decide: boolean;
  /** Yours can be kept. */
  keepMine: boolean;
}

export function pendingActions(change: PendingChange): PendingActions {
  const decide = change.state === 'question' && change.what != null;
  return {
    retry: change.state === 'waiting' || (change.state === 'refused' && change.what != null),
    discard:
      change.state === 'waiting' ||
      change.state === 'refused' ||
      (change.state === 'question' && !decide),
    remove: change.state === 'given_up',
    open:
      change.task_id != null &&
      // The task it knows is the one that was completed.
      !createsTask(change) &&
      change.state !== 'given_up' &&
      !(change.state === 'landed' && change.kind === 'delete_task'),
    decide,
    keepMine: decide && change.what?.can_keep_mine === true,
  };
}

/** The question before an account is removed: also what has not arrived there
 *  yet and is given up with it. `list` is `null` where it could not be read. */
export function accountRemovalMessage(
  account: { id: string; display_name: string },
  list: PendingChanges | null,
  t: Translate,
): string {
  const question = t('dialogs.accounts.deleteMessage', { name: account.display_name });
  const open = list?.changes.filter(
    ({ account_id, state }) =>
      account_id === account.id &&
      (state === 'waiting' || state === 'sending' || state === 'question'),
  );
  if (!open?.length) return question;
  return `${question} ${t('pendingChanges.removeAccount', { count: open.length })}`;
}

/** The two answers to a change that asks: yours or theirs. */
export function pendingChoices(change: PendingChange, t: Translate): { mine: string; theirs: string } {
  const choice = (whose: string) => t(`pendingChanges.keep.${whose}.${change.kind}`);
  return { mine: choice('mine'), theirs: choice('theirs') };
}

/** What giving a change up costs, for the question before it. */
export function pendingDiscardMessage(change: PendingChange, t: Translate): string {
  const { title } = change;
  if (change.state === 'refused' && !createsTask(change)) {
    const part = arrivedInPart(change.reason) ? 'discardPartlyMessage' : 'discardRefusedMessage';
    return t(`pendingChanges.${part}`, { title });
  }
  const costs = t(`pendingChanges.discardMessage.${change.kind}`, { title });
  return change.unsure ? `${costs} ${t('pendingChanges.discardUnsure')}` : costs;
}

/** What a "try now" says, by where the change stands after it; `null`: it is
 *  not in the list any more. An account you stopped is no reason: this one was
 *  tried all the same. */
export function retriedSentence(after: PendingChange | null, words: PendingWords): string {
  if (after == null) return words.t('pendingChanges.gone');
  return pendingStateText(after, undefined, words);
}

/** Where the entry `id` stands in `list`, or that it is gone: what is said where
 *  Aperio could not do with it what you asked, such as discarding one that is on
 *  its way by then. `list` is as read afterwards. */
export function standsNowSentence(
  id: string,
  list: PendingChanges | null,
  words: PendingWords,
): string {
  const change = list?.changes.find((one) => one.id === id);
  if (change == null) return words.t('pendingChanges.gone');
  return pendingStateText(change, accountOfChange(list, change), words);
}

/** What deciding for yours says: that it goes out, unless something holds it in
 *  `list`, as read afterwards. */
export function decidedMineSentence(
  id: string,
  list: PendingChanges | null,
  words: PendingWords,
): string {
  const change = list?.changes.find((one) => one.id === id);
  const held =
    change?.state === 'waiting' &&
    (change.hold != null || change.behind_another || accountOfChange(list, change)?.paused);
  const turnedBack = change?.state === 'refused' || change?.state === 'question';
  return held || turnedBack
    ? standsNowSentence(id, list, words)
    : words.t('pendingChanges.decidedMine');
}
