/**
 * The pending changes in words: what the row of a task, contact or event says of its
 * change, and what the list of the pending changes says of each
 * (`DESIGN-write-operations.md` §9.4.7). The rules, what may be done with a
 * change and when it goes, are the host's; both surfaces read its answer with
 * the sentences here.
 */

import { channelLabelText, toContactValues } from './contactChannels';
import { localDateKey } from './dateKey';
import { eventWriteFailureReason } from './eventWriteError';
import { deletionsBackSentence } from './exceptionsLoss';
import { weekdayName } from './intlNames';
import { joinNames } from './listWords';
import { daysCoveredKeys } from './multiDay';
import {
  lastOccurrenceDayKey,
  seriesDayKey,
  seriesZoneOf,
  type RecurringEventLike,
} from './recurrence';
import { describeRecurrence, recurrenceSummaryText } from './recurrenceSummary';
import { reminderPhrase } from './reminderPhrase';
import { isImportantPriority, statusI18nKey, type PriorityScale } from './taskStatus';
import type {
  BookedMeeting,
  CalendarEvent,
  Contact,
  ContactAddress,
  ContactField,
  EventPart,
  MeetingField,
  OperationKind,
  PendingAccount,
  PendingChange,
  PendingChanges,
  PendingEdit,
  PendingLeft,
  PendingMark,
  PendingNews,
  PendingWhat,
  Reminder,
  Task,
  TaskField,
  TaskRecurrence,
  WireContactValue,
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
  /** The names of what a task or an event belongs to, where the surface knows them. */
  names?: {
    list?(id: string): string | undefined;
    calendar?(id: string): string | undefined;
    book?(id: string): string | undefined;
    section?(id: string): string | undefined;
    colour?(id: string): string | undefined;
  };
}

/** What a change is of. */
export type PendingSubject = PendingWhat['of'];

/** What each kind of change is of, and which words it shares with its like of
 *  another subject. */
const KINDS = {
  create_task: { of: 'task', word: 'create' },
  edit_task: { of: 'task', word: 'edit' },
  delete_task: { of: 'task', word: 'delete' },
  // These two create a task beside the one that was completed, whose title they
  // have.
  next_turn: { of: 'task', word: 'next_turn' },
  turn_record: { of: 'task', word: 'turn_record' },
  create_contact: { of: 'contact', word: 'create' },
  edit_contact: { of: 'contact', word: 'edit' },
  delete_contact: { of: 'contact', word: 'delete' },
  create_event: { of: 'event', word: 'create' },
  edit_event: { of: 'event', word: 'edit' },
  delete_event: { of: 'event', word: 'delete' },
  answer_event: { of: 'event', word: 'answer' },
  edit_meeting: { of: 'meeting', word: 'edit' },
  delete_meeting: { of: 'meeting', word: 'delete' },
} as const satisfies Record<OperationKind, { of: PendingSubject; word: string }>;

/** What the item of `change` is called: of one occurrence of a series with its day,
 *  since its siblings have the same name, as the original of something moved has. A
 *  meeting has the name of its event, so it says that it is the meeting. */
export function pendingTitle(
  change: Pick<PendingChange, 'title' | 'occurrence' | 'of_a_move' | 'kind'>,
  { t, day }: Pick<PendingWords, 't' | 'day'>,
): string {
  const { title, occurrence, of_a_move } = change;
  if (pendingSubject(change) === 'meeting') {
    return title ? t('pendingChanges.meetingOf', { title }) : t('pendingChanges.meeting');
  }
  const named =
    occurrence == null
      ? title
      : t('pendingChanges.occurrence', { title, day: day(localDateKey(new Date(occurrence))) });
  return of_a_move ? t('pendingChanges.original', { title: named }) : named;
}

type OriginalWord = 'originalTask' | 'originalContact' | 'original' | 'detached';

/** Of the original Aperio deletes itself: the item was moved, or one occurrence of a series
 *  became an event of its own. */
function originalWord(change: PendingChange): OriginalWord {
  const of = pendingSubject(change);
  if (of === 'task') return 'originalTask';
  if (of === 'contact') return 'originalContact';
  return change.occurrence == null ? 'original' : 'detached';
}

/** What `change` does. */
export function pendingKind(change: PendingChange, t: Translate): string {
  const kind = madeWord(change) ?? change.kind;
  return t(`pendingChanges.kind.${change.of_a_move ? originalWord(change) : kind}`);
}

type Kinded = Pick<PendingChange, 'kind'>;

/** What `change` is of, also where Aperio cannot read it. */
export const pendingSubject = ({ kind }: Kinded): PendingSubject => KINDS[kind].of;
const wordOf = ({ kind }: Kinded) => KINDS[kind].word;
const deletes = (change: Kinded): boolean => wordOf(change) === 'delete';
const answers = (change: Kinded): boolean => wordOf(change) === 'answer';
const isNew = (change: Kinded): boolean => wordOf(change) === 'create';
type Made = Pick<PendingChange, 'kind' | 'origin' | 'of_split'>;
/** For you, what is created in place of something else is not new: you moved it, or made
 *  one occurrence of a series an event of its own. Nor is the new part of a series that is
 *  split, and the end of its old one is no edit of yours. `null` where it is just what its
 *  kind says. */
const newWord = (change: Made): 'move' | 'detach' | 'split' | 'cut' | null => {
  if (change.of_split) return isNew(change) ? 'split' : 'cut';
  if (!isNew(change) || change.origin == null) return null;
  return change.origin.of_series ? 'detach' : 'move';
};
/** [`newWord`], and of a move what was moved. */
const madeWord = (change: Made) => {
  const word = newWord(change);
  return word === 'move' ? `move_${pendingSubject(change)}` : word;
};
/** It creates a task beside the one that was completed. */
const isOfATurn = (change: Kinded): boolean =>
  wordOf(change) === 'next_turn' || wordOf(change) === 'turn_record';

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
  subject: PendingSubject,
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

/** `state`, followed by what is `pending` ({@link pendingStatus}). */
export function withPending(state: string, pending: string): string {
  if (pending === '') return state;
  return `${state}${/[.…]$/.test(state) ? '' : '.'} ${pending}`;
}

/** What needs you, for a notification: what waits for your decision, failed, or
 *  goes once you signed in again. '' where nothing does. */
export function pendingForYou(
  { questions, failed, signIn }: Pick<PendingLeft, 'questions' | 'failed' | 'signIn'>,
  t: Translate,
): string {
  const say = (key: string, { length: count }: readonly string[]) =>
    count === 0 ? [] : [t(key, { count })];
  return [
    ...say('pendingChanges.status.question', questions),
    ...say('pendingChanges.status.failed', failed),
    ...say('pendingChanges.status.signIn', signIn),
  ].join(' ');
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

/** Whether a new contact arrived without its photo (the core's `PHOTO_STEP`). */
const lacksItsPhoto = ({ reason }: Pick<PendingChange, 'reason'>): boolean =>
  arrivedInPart(reason) && reason?.step === 'photo';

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
    case 'landed': {
      const key = lacksItsPhoto(change) ? 'landedWithoutPhoto' : 'landed';
      return t(`pendingChanges.state.${key}`, { time: moment(change.changed_at_ms) });
    }
    case 'given_up':
      return t('pendingChanges.state.givenUp');
    case 'refused': {
      if (change.reason == null) return t('pendingChanges.state.refused');
      const key = arrivedInPart(change.reason) ? 'partlyBecause' : 'refusedBecause';
      return t(`pendingChanges.state.${key}`, { reason: pendingReason(change.reason, t) });
    }
    case 'question':
      return questionText(change, words);
    case 'waiting': {
      const waits = waitingText(change, account?.paused === true, words);
      const said = withNext(waits, change.next_at_ms, words);
      const mail = pendingMailNote(change, t);
      return mail ? `${said} ${mail}` : said;
    }
  }
}

/** What goes out with `change`, where somebody gets mail with it: to the guests that
 *  something was changed or is cancelled, or to the organizer that you decline, or
 *  what else you answer. */
const mailOf = (change: PendingChange): string | null => {
  if (change.mails == null) return null;
  if (answers(change)) return 'answer';
  if (change.mails === 'organizer') return 'decline';
  return deletes(change) ? 'delete' : 'edit';
};

/** That Aperio asks you before `change` goes out, and why; `null` where it does not. */
export function pendingMailNote(change: PendingChange, t: Translate): string | null {
  const mail = mailOf(change);
  if (mail == null) return null;
  const meeting = pendingSubject(change) === 'meeting';
  return t(`pendingChanges.mail.before.${meeting ? `${mail}_meeting` : mail}`);
}

/** What the change asks you, and who gets mail where yours counts. */
function questionText(change: PendingChange, words: PendingWords): string {
  const { t } = words;
  const title = pendingTitle(change, words);
  const mail = mailOf(change);
  if (change.asks_for_mail && mail) return t(`pendingChanges.mail.question.${mail}`, { title });
  // Whoever would have got mail is not in it any more.
  if (change.asks_for_mail && change.what?.theirs != null) {
    return t(`pendingChanges.mail.nobody.${wordOf(change)}`, { title });
  }
  const guests = guestsSince(change);
  const question = t(`pendingChanges.question.${questionOf(change)}`, {
    title,
    guests: joinNames(guests, t),
    count: datesSince(change),
  });
  // Neither answer sends the change.
  if (asksAboutBothParts(change) || asksAboutAPart(change)) return question;
  // One answer is for the account and for what became of the series meanwhile.
  const series = change.account_changed ? seriesWord(change) : null;
  if (series != null) {
    const became = t(`pendingChanges.question.${series}`, { title, count: datesSince(change) });
    return `${question} ${became}`;
  }
  // Who was invited since is named in the question itself.
  const also = mail && guests.length === 0 && change.what?.can_keep_mine;
  return also ? `${question} ${t(`pendingChanges.mail.also.${mail}`)}` : question;
}

/** Why a change that waits does. */
function waitingText(change: PendingChange, paused: boolean, words: PendingWords): string {
  const { t } = words;
  // Its old calendar is what it waits for then, which may be another account's.
  const unread = change.since === 'unread';
  const old = unread && !change.of_split ? 'old_' : '';
  if (change.behind_another) {
    // The original of a moved task also waits for those of its subtasks.
    const ofTasks = change.of_a_move && change.kind === 'delete_task';
    return t(`pendingChanges.state.${ofTasks ? 'behindSubtask' : 'behindAnother'}`);
  }
  if (change.taken_back || change.unsure) {
    // Something went out: "not sent yet" would not be true. Nobody can look
    // up what a meeting was told: that goes once more.
    const unsure = pendingSubject(change) === 'meeting' ? 'unsure_meeting' : 'unsure';
    const known = arrivedInPart(change.reason) ? 'partly' : unsure;
    const key = change.taken_back ? 'takenBack' : known;
    const said = [t(`pendingChanges.waiting.${key}`, { title: pendingTitle(change, words) })];
    if (paused) said.push(t('pendingChanges.account.paused'));
    else if (change.hold) said.push(t(`pendingChanges.hold.${old}${change.hold}`));
    return said.join(' ');
  }
  if (paused) return t('pendingChanges.state.paused');
  if (change.hold) return t(`pendingChanges.waiting.${old}${change.hold}`);
  const series = unread && change.of_split ? 'split_' : old;
  if (unread && change.old_series?.paused) return t('pendingChanges.waiting.split_paused');
  if (change.reason == null) return t(`pendingChanges.waiting.${series}none`);
  const reason = pendingReason(change.reason, t);
  return t(`pendingChanges.waiting.${series}because`, { reason });
}

/** How many dates of a series that waits to be moved were changed or deleted in its
 *  old calendar since, where the copy cannot take that along. */
function datesSince({ since }: PendingChange): number | undefined {
  return since != null && typeof since === 'object' ? since.dates : undefined;
}

/** What became of the series that something new takes the place of, or goes on, where it
 *  asks about that. */
function seriesWord({ since, of_split }: PendingChange): string | null {
  // Not read yet, it is nothing to ask about.
  if (since == null || since === 'unread') return null;
  if (since === 'in_part' || since === 'in_part_told') return null;
  const became = {
    gone: 'Gone',
    cancelled: 'Cancelled',
    times: 'Times',
    dates: 'Dates',
    uncut: 'Uncut',
    uncut_told: 'UncutTold',
  } as const;
  const word = became[typeof since === 'object' ? 'dates' : since];
  return `${of_split ? 'split' : 'series'}${word}`;
}

/** Whether it asks if both parts of a series stay, of which the old one could not be
 *  ended. */
const asksAboutBothParts = ({ since }: PendingChange): boolean =>
  since === 'uncut' || since === 'uncut_told';

/** Whether it asks if what stands of a new series stays, which you gave up. */
const asksAboutAPart = ({ since }: PendingChange): boolean =>
  since === 'in_part' || since === 'in_part_told';

/** Whether it ends the old part of a series, whose new one stands already. */
const endsOldPart = (change: PendingChange): boolean => newWord(change) === 'cut';

/** What the change asks you. */
function questionOf(change: PendingChange): string {
  if (change.what == null) return 'unreadable';
  if (change.since === 'uncut') return 'splitUncut';
  if (change.since === 'uncut_told') return 'splitUncutTold';
  if (change.since === 'in_part') return 'inPart';
  if (change.since === 'in_part_told') return 'inPartTold';
  // Nobody else has a hand in what is to be created.
  if (change.account_changed || isOfATurn(change)) return 'accountChanged';
  if (isNew(change)) {
    const unclear = change.reason?.class === 'unsupported' ? 'createUnclear' : 'create';
    return seriesWord(change) ?? unclear;
  }
  if (change.what.theirs == null) return 'missing';
  if (endsOldPart(change) && change.since != null) {
    return change.since === 'times' ? 'cutTimes' : 'cutDates';
  }
  if (change.of_a_move) {
    const unseen = change.kind === 'delete_contact' && change.what.their_fields.length === 0;
    return unseen ? 'originalContactUnseen' : originalWord(change);
  }
  if (deletes(change)) return 'delete';
  if (answers(change)) return cancelledSince(change) ? 'answerCancelled' : 'answer';
  return guestsSince(change).length > 0 ? 'invited' : 'edit';
}

/** Whether the event you answered for was called off since. */
function cancelledSince({ what }: PendingChange): boolean {
  return what?.of === 'event' && what.theirs?.cancelled === true && !what.before.cancelled;
}

/** Who was invited to an event since you changed it, where nobody was then: sent
 *  now, your change may be mailed to them. */
function guestsSince({ what }: PendingChange): string[] {
  if (what?.of !== 'event' || what.before.attendees.length > 0) return [];
  return what.theirs?.attendees ?? [];
}

/** Why yours cannot be kept, for a change that asks; `null` where it can, or
 *  where the question says it already. */
export function pendingCannotKeep(change: PendingChange, words: PendingWords): string | null {
  const { what } = change;
  if (change.state !== 'question' || what == null || what.can_keep_mine) return null;
  return change.account_changed
    ? words.t('pendingChanges.question.missing', { title: pendingTitle(change, words) })
    : null;
}

/** What an entry of the list is called after its title: what it does
 *  there, where it stands, and when it goes. */
export function pendingSummary(
  change: PendingChange,
  account: PendingAccount | undefined,
  { t, moment }: PendingWords,
): string {
  const parts = [pendingKind(change, t)];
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

/** How the list tells what changed of one kind of item. */
interface Telling<T, F, P> {
  /** What it shows as one with others of its like. */
  part(field: F): P;
  /** What `part` is called, beside its values or `alone`. */
  label(part: P, words: PendingWords, alone: boolean): string;
  /** It in words; `null` where the surface has none for it. */
  text(part: P, item: T, words: PendingWords): string | null;
}

/** A day and its time are one: a time alone says nothing. */
type TaskPart =
  | Exclude<
      TaskField,
      'scheduled-time' | 'scheduled-end' | 'deadline-time' | 'scheduled-date' | 'deadline-date'
    >
  | 'planned'
  | 'deadline';

function taskPart(field: TaskField): TaskPart {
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

/** The user's own words, in quotes: a comma or a full stop of theirs is none of
 *  the sentence's. */
function quoted(text: string | null, t: Translate): string {
  const said = text?.trim();
  return said ? t('pendingChanges.value.quoted', { text: said }) : t('pendingChanges.value.none');
}

function taskText(part: TaskPart, task: Task, words: PendingWords): string | null {
  const { t, language, names } = words;
  const none = t('pendingChanges.value.none');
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
      return quoted(task.title, t);
    case 'description':
      return quoted(task.description, t);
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
      return remindersText(task.reminders, { mode: 'task', allDay: false }, words);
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

function remindersText(
  reminders: readonly Reminder[],
  whose: { mode: 'task' | 'event'; allDay: boolean },
  { t, language }: PendingWords,
): string {
  if (reminders.length === 0) return t('pendingChanges.value.none');
  return joinNames(
    reminders.map(({ kind }) => reminderPhrase(kind, { ...whose, t, language })),
    t,
  );
}

const TASKS: Telling<Task, TaskField, TaskPart> = {
  part: taskPart,
  // With two levels of priority the values are whether it is important.
  label: (part, { t, scale }, alone) =>
    part === 'priority' && scale === 'two' && !alone
      ? t('dialogs.task.fields.important')
      : t(`pendingChanges.part.${part}`),
  text: taskText,
};

/** The words of the editor for what a contact holds. */
const CONTACT_LABELS: Record<ContactField, string> = {
  name: 'pendingChanges.part.name',
  organization: 'dialogs.contact.organizationLabel',
  'job-title': 'dialogs.contact.jobTitleLabel',
  department: 'dialogs.contact.departmentLabel',
  emails: 'dialogs.contact.emailsLabel',
  'phone-numbers': 'dialogs.contact.phoneNumbersLabel',
  urls: 'dialogs.contact.urlsLabel',
  birthday: 'dialogs.contact.birthdayLabel',
  anniversary: 'dialogs.contact.anniversaryLabel',
  notes: 'dialogs.contact.notesLabel',
  addresses: 'dialogs.contact.addressesLabel',
  members: 'dialogs.contact.membersLabel',
};

/** More names than this are only counted. */
const MEMBERS_NAMED = 10;

function contactText(part: ContactField, contact: Contact, words: PendingWords): string | null {
  const { t } = words;
  const all = (texts: string[]) =>
    texts.length === 0 ? t('pendingChanges.value.none') : joinNames(texts, t);
  const channels = (values: WireContactValue[]) =>
    all(
      toContactValues(values).map(({ value, label }) => {
        const said = channelLabelText(label, t);
        return said ? t('pendingChanges.value.labelled', { value, label: said }) : value;
      }),
    );
  const day = (key: string | null) => (key ? words.day(key) : t('pendingChanges.value.none'));
  switch (part) {
    case 'name':
      return quoted(contact.display_name, t);
    case 'organization':
      return quoted(contact.organization, t);
    case 'job-title':
      return quoted(contact.job_title, t);
    case 'department':
      return quoted(contact.department, t);
    case 'notes':
      return quoted(contact.notes, t);
    case 'emails':
      return channels(contact.emails);
    case 'phone-numbers':
      return channels(contact.phone_numbers);
    case 'urls':
      return channels(contact.urls);
    case 'birthday':
      return day(contact.birthday);
    case 'anniversary':
      return day(contact.anniversary);
    case 'addresses':
      return all(contact.addresses.map((address) => quoted(addressLine(address), t)));
    case 'members': {
      const members = contact.members ?? [];
      return members.length > MEMBERS_NAMED
        ? t('dialogs.contact.memberCount', { count: members.length })
        : all(members.map(({ name, email }) => name?.trim() || email));
    }
  }
}

/** An address in one line. */
function addressLine({ street, postal_code, city, region, country }: ContactAddress): string {
  const place = [postal_code, city].filter(Boolean).join(' ');
  const lines = [...(street ?? '').split('\n'), place, region ?? '', country ?? ''];
  return lines
    .map((line) => line.trim())
    .filter((line) => line !== '')
    .join(', ');
}

const CONTACTS: Telling<Contact, ContactField, ContactField> = {
  part: (field) => field,
  label: (part, { t }) => t(CONTACT_LABELS[part]),
  text: contactText,
};

/** The words of the editor for what an event holds. */
const EVENT_LABELS: Record<EventPart, string> = {
  title: 'dialogs.event.fields.title',
  time: 'pendingChanges.part.time',
  repeat: 'pendingChanges.part.recurrence',
  location: 'dialogs.event.fields.location',
  description: 'dialogs.event.fields.description',
  reminders: 'pendingChanges.part.reminders',
  attendees: 'dialogs.event.fields.attendees',
  color: 'dialogs.event.fields.colorLabel',
  answer: 'dialogs.event.rsvp.yourResponseLabel',
};

function eventText(part: EventPart, event: CalendarEvent, words: PendingWords): string | null {
  const { t } = words;
  switch (part) {
    case 'title':
      return quoted(event.title, t);
    case 'time':
      return eventTime(event, words);
    case 'repeat':
      return eventRepeat(event, words);
    case 'location':
      return quoted(event.location, t);
    case 'description':
      return quoted(event.description, t);
    case 'reminders':
      return remindersText(event.reminders, { mode: 'event', allDay: event.all_day }, words);
    case 'attendees':
      return event.attendees.length === 0
        ? t('pendingChanges.value.none')
        : joinNames(event.attendees, t);
    case 'answer': {
      // A change that answers holds your answer alone.
      const yours = event.attendee_responses?.[0]?.status;
      return yours == null ? null : t(`dialogs.event.rsvp.status.${yours}`);
    }
    case 'color':
      return null;
  }
}

/** When an event takes place, on this device's clock; of a series, its first
 *  occurrence. */
function eventTime(event: CalendarEvent, words: PendingWords): string {
  if (event.all_day) {
    const { t, day } = words;
    const days = daysCoveredKeys(event);
    const [first, last] = [day(days[0]), day(days[days.length - 1])];
    return days.length === 1 ? first : t('pendingChanges.value.days', { from: first, to: last });
  }
  return spanText(event.start, event.end, words);
}

/** From when to when, on this device's clock. */
function spanText(from: string, to: string, { t, language, day }: PendingWords): string {
  const [start, end] = [new Date(from), new Date(to)];
  const [startDay, endDay] = [localDateKey(start), localDateKey(end)];
  const values = {
    day: day(startDay),
    time: timeText(start, language),
    end: timeText(end, language),
  };
  return endDay === startDay
    ? t('pendingChanges.value.dayTimes', values)
    : t('pendingChanges.value.timeSpan', { ...values, endDay: day(endDay) });
}

function eventRepeat(event: RecurringEventLike, { t, language }: PendingWords): string {
  const rrule = event.recurrence?.rrule?.trim();
  if (!rrule) return t('pendingChanges.value.none');
  const summary = describeRecurrence({
    rrule,
    start: seriesDayKey(event.start, seriesZoneOf(event), event.all_day ?? false),
    last_day: lastOccurrenceDayKey(event),
  });
  return recurrenceSummaryText(summary, { t, language });
}

const EVENTS: Telling<CalendarEvent, EventPart, EventPart> = {
  part: (field) => field,
  label: (part, { t }) => t(EVENT_LABELS[part]),
  text: eventText,
};

type MeetingPart = 'title' | 'time' | 'repeat' | 'occurrences';

const MEETING_LABELS: Record<MeetingPart, string> = {
  title: EVENT_LABELS.title,
  time: EVENT_LABELS.time,
  repeat: EVENT_LABELS.repeat,
  occurrences: 'pendingChanges.part.occurrences',
};

/** What a meeting takes over from its event. What it had may not be known. */
const MEETINGS: Telling<BookedMeeting, MeetingField, MeetingPart> = {
  part: (field) => (field === 'start' || field === 'end' ? 'time' : field),
  label: (part, { t }) => t(MEETING_LABELS[part]),
  text: (part, meeting, words) => {
    const { id, title, start, end, repeat } = meeting;
    if (part === 'title') return title === '' ? null : quoted(title, words.t);
    if (start == null || end == null) return null;
    if (part === 'time') return spanText(start, end, words);
    if (part === 'occurrences') return occurrencesApart(meeting, words);
    const recurrence = repeat && { rrule: repeat.rrule, exceptions: [] };
    return eventRepeat({ id, start, end, recurrence, tzid: repeat?.timezone }, words);
  },
};

/** The dates of a series that are different, on this device's clock: which are left out,
 *  and what the others are. `null` where there are too many to name. */
function occurrencesApart({ title, apart }: BookedMeeting, words: PendingWords): string | null {
  const { t } = words;
  if (apart.length === 0) return t('pendingChanges.value.none');
  if (apart.length > OCCURRENCES_NAMED) return null;
  const said = apart.map(({ slot, held }) => {
    const day = words.day(localDateKey(new Date(slot)));
    if (held == null) return t('pendingChanges.value.leftOut', { day });
    const span = spanText(held.start, held.end, words);
    const value = held.title === title ? span : `${quoted(held.title, t)}, ${span}`;
    return t('pendingChanges.value.instead', { day, value });
  });
  return said.join('; ');
}

/** So many different dates of a series are named one by one. */
const OCCURRENCES_NAMED = 5;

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
  return timeText(new Date(2000, 0, 1, hours, minutes), language);
}

const timeText = (at: Date, language: string): string =>
  at.toLocaleTimeString(language, { hour: '2-digit', minute: '2-digit' });

/**
 * What a change changes, a sentence for each part of the item: from what to
 * what, and for one you decide about also what the provider has now. Of a
 * deletion or an answer you decide about: what somebody else changed there. Where
 * the account changed, all that is different there comes first: it says whether that
 * is your item at all. Of a task to be created: its days. Of what you moved, before all
 * that from which list or calendar to which.
 */
export function pendingParts(change: PendingChange, words: PendingWords): string[] {
  const { what } = change;
  if (what == null) return [];
  if (what.of === 'contact') {
    return [...wayOf(change, words), ...partsOf(change, what, CONTACTS, words)];
  }
  if (what.of === 'event') {
    return [...wayOf(change, words), ...partsOf(change, what, EVENTS, words)];
  }
  if (what.of === 'meeting') return partsOf(change, what, MEETINGS, words);
  const creates = isNew(change) || isOfATurn(change);
  if (!creates) return partsOf(change, what, TASKS, words);
  return [...wayOf(change, words), ...daysOf(what, words)];
}

/** From which container to which `change` moves its item, where both have a name here. An occurrence can become an event of its own in the same calendar. */
function wayOf(change: PendingChange, { names, t }: PendingWords): string[] {
  const { origin, list_id } = change;
  if (origin == null || origin.list_id === list_id) return [];
  const of = pendingSubject(change);
  const ways = {
    task: [names?.list, 'moved'],
    contact: [names?.book, 'movedBook'],
    event: [names?.calendar, 'movedCalendar'],
    meeting: [undefined, ''],
  } as const;
  const [nameOf, key] = ways[of];
  const from = nameOf?.(origin.list_id);
  const to = nameOf?.(list_id);
  if (!from || !to) return [];
  return [t(`pendingChanges.changed.${key}`, { from, to })];
}

function partsOf<T, F, P>(
  change: PendingChange,
  what: PendingEdit<T, F>,
  telling: Telling<T, F, P>,
  words: PendingWords,
): string[] {
  const yours = new Set(what.fields.map(telling.part));
  const theirs = new Set(what.their_fields.map(telling.part));
  const only = [...theirs].filter((part) => !yours.has(part));
  const all = what.after == null || change.account_changed || answers(change);
  const parts = all ? [...only, ...yours] : [...yours];
  return parts.map((part) =>
    partSentence(part, what, telling, { here: yours.has(part), there: theirs.has(part) }, words),
  );
}

/** The days a task to be created has. */
function daysOf({ after }: PendingEdit<Task, TaskField>, words: PendingWords): string[] {
  if (after == null) return [];
  const days = [
    ['planned', after.scheduled_date],
    ['deadline', after.deadline_date],
    ['resurface', after.resurface_date],
  ] as const;
  return days.flatMap(([part, day]) => {
    const value = day == null ? null : taskText(part, after, words);
    const label = TASKS.label(part, words, false);
    return value == null ? [] : [words.t('pendingChanges.changed.created', { label, value })];
  });
}

/**
 * `here`: you changed the part, or it becomes as `after` has it once you insist;
 * `there`: somebody else changed it.
 */
function partSentence<T, F, P>(
  part: P,
  { before, after, theirs }: PendingEdit<T, F>,
  telling: Telling<T, F, P>,
  { here, there }: { here: boolean; there: boolean },
  words: PendingWords,
): string {
  const { t } = words;
  const name = telling.label(part, words, true);
  const label = telling.label(part, words, false);
  const from = telling.text(part, before, words);
  const now = there && theirs ? telling.text(part, theirs, words) : from;
  if (after == null || !here) {
    return from == null || now == null || now === from
      ? t('pendingChanges.changed.there', { label: name })
      : t('pendingChanges.changed.thereFrom', { label, from, now });
  }
  const to = telling.text(part, after, words);
  if (there && to != null && now != null && from === to && now !== to) {
    return t('pendingChanges.changed.undone', { label, to, now });
  }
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
  words: Pick<PendingWords, 't' | 'language' | 'day'>,
): { text: string; urgent: boolean } | null {
  const { t, language } = words;
  const bare = news.filter((change) => change.state === 'landed' && lacksItsPhoto(change));
  // Of a series whose provider brought deleted occurrences back, a sentence of its own
  // names them.
  const holed = news.filter((change) => change.back.length > 0);
  const said = NEWS.flatMap((state) => {
    const [first, ...more] = news.filter(
      (change) => change.state === state && !bare.includes(change) && !holed.includes(change),
    );
    if (first == null) return [];
    const key = `pendingChanges.news.${state}`;
    const refused = state === 'refused' ? [first, ...more].map(({ reason }) => reason) : [];
    const partly = refused.some(arrivedInPart);
    if (more.length > 0) {
      return [t(`${key}.${partly ? 'manyPartly' : 'many'}`, { count: more.length + 1 })];
    }
    const why = refused[0]?.class;
    // A change nobody can decide about, such as of a series whose occurrences
    // somebody changed meanwhile.
    const outdated = why === 'conflict' && (wordOf(first) === 'edit' || answers(first));
    const below = refused[0]?.refusal === 'subtasks-below';
    const kind =
      why === 'not_found' ? 'gone.' : below ? 'below.' : outdated ? 'outdated.' : '';
    // Nothing is deleted there again: the new part stays as it is.
    const stays = state === 'refused' && first.new_part_stays && kind !== 'gone.';
    const made = stays ? 'cutAlone' : (newWord(first) ?? wordOf(first));
    const word = partly ? 'partly' : `${kind}${made}`;
    return [t(`${key}.${word}`, { title: pendingTitle(first, words) })];
  });
  for (const [word, those] of [
    ['withoutPhoto', bare.filter((change) => change.origin == null)],
    // The original stays, as nothing else has the picture.
    ['withoutPhotoMoved', bare.filter((change) => change.origin != null)],
  ] as const) {
    if (those.length === 0) continue;
    const names = joinNames(
      those.map((change) => t('pendingChanges.value.quoted', { text: change.title })),
      t,
    );
    said.push(t(`pendingChanges.news.landed.${word}`, { count: those.length, names }));
  }
  for (const change of holed) {
    // What is left to delete is an entry of its own.
    const back = { deletions_not_restored: change.back };
    said.push(deletionsBackSentence(back, change.title, language, t) ?? '');
  }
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
  /** Open its task, contact or event. */
  open: boolean;
  /** It asks: yours or theirs. */
  decide: boolean;
  /** Yours can be kept, or sent with the mail it asks for. */
  keepMine: boolean;
}

export function pendingActions(change: PendingChange): PendingActions {
  const asks = change.state === 'question' && change.what != null;
  // Asked for the mail alone, there is nothing of anybody else's to keep.
  const decide = asks && !change.asks_for_mail;
  return {
    retry: change.state === 'waiting' || (change.state === 'refused' && change.what != null),
    discard:
      // The old part may have ended already: without the new one, all its later dates would go.
      (change.state === 'waiting' && !(change.unsure && endsOldPart(change))) ||
      change.state === 'refused' ||
      (change.state === 'question' && !decide),
    remove: change.state === 'given_up',
    open:
      change.item_id != null &&
      // Aperio has no view of a meeting.
      pendingSubject(change) !== 'meeting' &&
      // The task it knows is the one that was completed.
      !isOfATurn(change) &&
      change.state !== 'given_up' &&
      !(change.state === 'landed' && deletes(change)),
    decide,
    keepMine: asks && change.what?.can_keep_mine === true,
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
  // The end of an old series goes with its new part, which may be another account's.
  const open = list?.changes.filter(
    ({ account_id, old_series, state }) =>
      (account_id === account.id || old_series?.account_id === account.id) &&
      (state === 'waiting' || state === 'sending' || state === 'question'),
  );
  if (!open?.length) return question;
  return `${question} ${t('pendingChanges.removeAccount', { count: open.length })}`;
}

/** The two answers to a change that asks: yours or theirs. */
export function pendingChoices(change: PendingChange, t: Translate): { mine: string; theirs: string } {
  // A series that is gone is created, and neither moved nor split any more.
  const isOfSeries = seriesWord(change) != null && change.since !== 'gone';
  const made = isOfSeries ? (newWord(change) ?? 'move') : wordOf(change);
  const ends = made === 'cut' && !asksAboutBothParts(change);
  const word = asksAboutAPart(change) ? 'inPart' : ends ? 'end' : made;
  const choice = (whose: string) => t(`pendingChanges.keep.${whose}.${word}`);
  const mine = change.asks_for_mail ? 'withMail' : 'mine';
  return { mine: choice(mine), theirs: choice('theirs') };
}

/** What giving a change up costs, for the question before it. */
export function pendingDiscardMessage(change: PendingChange, words: PendingWords): string {
  const { t } = words;
  const title = pendingTitle(change, words);
  if (change.state === 'refused' && !isNew(change) && !isOfATurn(change)) {
    const part = arrivedInPart(change.reason) ? 'discardPartlyMessage' : 'discardRefusedMessage';
    return t(`pendingChanges.${part}`, { title });
  }
  const word =
    change.kind === 'edit_meeting' ? change.kind : (madeWord(change) ?? wordOf(change));
  const costs = t(`pendingChanges.discardMessage.${word}`, { title });
  if (change.in_part) return `${costs} ${t('pendingChanges.discardInPart')}`;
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

/** What discarding `change` says. Where the end of an old series was given up, the entry asks
 *  whether both parts are to stay, and nothing is discarded yet. */
export function discardedSentence(
  change: PendingChange,
  list: PendingChanges | null,
  words: PendingWords,
): string {
  return asksNext(change, list)
    ? standsNowSentence(change.id, list, words)
    : words.t('pendingChanges.discarded');
}

/** Whether `change`, which you gave up, asks you something in `list`, as read afterwards. */
const asksNext = (change: PendingChange, list: PendingChanges | null): boolean =>
  list?.changes.find((one) => one.id === change.id)?.state === 'question';

/** What your answer to the question of `change` says: for yours (`mine`) that it goes out,
 *  unless something holds it in `list`, as read afterwards. */
export function decidedSentence(
  change: PendingChange,
  mine: boolean,
  list: PendingChanges | null,
  words: PendingWords,
): string {
  if (asksAboutBothParts(change)) {
    return words.t(`pendingChanges.decidedSplit.${mine ? 'both' : 'newPartGoes'}`);
  }
  if (asksAboutAPart(change)) {
    return words.t(`pendingChanges.decidedInPart.${mine ? 'stays' : 'goes'}`);
  }
  if (mine) return decidedMineSentence(change.id, list, words);
  // Where the old part of a series is not ended, it asks about the new one next.
  return asksNext(change, list)
    ? standsNowSentence(change.id, list, words)
    : words.t('pendingChanges.decidedTheirs');
}

function decidedMineSentence(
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
