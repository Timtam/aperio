// The start of a day: what Aperio does with your tasks by itself, and the review of what is
// left to decide (DESIGN.md §9.5). The core does it, says it, and knows on which days it did
// (`host_core::day_start`); a frontend says when it may, and shows the review.

import { acting, type Became } from './acting';
import { notePersonFound } from './currentUserMemo';
import { writeFailedSaid } from './errors';
import { FAILED_WRITE_WATCH_MS } from './eventWriteError';
import type { CarryBack } from './generated/CarryBack';
import type { DayBegun } from './generated/DayBegun';
import type { DayStartReview } from './generated/DayStartReview';
import type { ReviewDecision } from './generated/ReviewDecision';
import type { ReviewReminders } from './generated/ReviewReminders';
import type { ReviewRow } from './generated/ReviewRow';
import type { Stands } from './generated/Stands';
import { hostCall } from './hostCall';
import { localTimeZone } from './recurrence';
import { pendingSuffix } from './pendingChanges';
import { say } from './say';
import type { Asker } from './steps';
import type { TaskActions, TaskTold } from './taskActions';
import type { Task } from './types';

export type { CarryBack, DayBegun, DayStartReview, ReviewReminders, ReviewRow };

type Translate = (key: string, values?: Record<string, unknown>) => string;

const here = () => ({ device: localTimeZone() });

/** Whether the day is still to begin on this device. */
export const isDayDue = (): Promise<boolean> => hostCall('day_start_due', here());

/** Begin it, once the accounts were read: that may take a minute. `ringsAhead`: this device
 *  rings for the days to come by itself. */
export const beginDay = (ringsAhead: boolean): Promise<DayBegun> =>
  hostCall('begin_day', { ...here(), rings_ahead: ringsAhead });

export const readDayStartReview = (): Promise<DayStartReview> =>
  hostCall('day_start_review', here());

/** What is left of a review once some of its tasks were decided on. */
export interface ReviewLeft {
  overdue: ReviewRow[];
  slipped: ReviewRow[];
  reminders: ReviewReminders[];
  /** Rows to decide on, only reminders, or nothing at all. */
  holds: 'decisions' | 'reminders' | 'nothing';
}

/** `gone` are the ids of the tasks that were decided on. */
function reviewLeft(review: DayStartReview, gone: ReadonlySet<string>): ReviewLeft {
  const left = (rows: ReviewRow[]) => rows.filter(({ task }) => !gone.has(task.id));
  const overdue = left(review.overdue);
  const slipped = left(review.slipped);
  const { reminders } = review;
  const rest = reminders.length > 0 ? 'reminders' : 'nothing';
  const holds = overdue.length + slipped.length > 0 ? 'decisions' : rest;
  return { overdue, slipped, reminders, holds };
}

/** What became of something you decided in the review. */
export interface ReviewTold {
  said: string;
  stands: Stands;
  /** The ids of the tasks that are decided on. */
  gone: string[];
}

/** What you do about the start of a day. Each says what became of it and never rejects. */
export interface DayStartActions {
  decide(decision: ReviewDecision): Promise<ReviewTold>;
  /** `null` where the question was left without an answer. */
  remove(task: Task, asker: Asker): Promise<ReviewTold | null>;
  done(task: Task): Promise<ReviewTold>;
  /** Later: the answer says when. */
  putOff(): Promise<string>;
  /** It was gone through: one that was put off does not come again. */
  end(): void;
  /** Take back what the start of the day carried by itself. */
  takeBack(back: CarryBack): Promise<Became>;
}

export function dayStartActions(
  t: Translate,
  language: string,
  { press, remove }: Pick<TaskActions, 'press' | 'remove'>,
): DayStartActions {
  const { done } = acting(t, language);
  const told = ({ id }: Task, { said, stands }: TaskTold): ReviewTold => ({
    said,
    stands,
    gone: stands === 'nothing' ? [] : [id],
  });
  return {
    async decide(decision) {
      const { said, stands, answer } = await done(
        hostCall('decide_in_review', { ...here(), decision }),
      );
      if (answer) notePersonFound(answer);
      return { said, stands, gone: answer?.gone ?? [] };
    },
    async remove(task, asker) {
      const removed = await remove(task, asker);
      return removed && told(task, removed);
    },
    done: async (task) => told(task, await press(task, 'completed')),
    async putOff() {
      try {
        return say(await hostCall('put_off_review'), t, language);
      } catch (err) {
        return writeFailedSaid(err, t);
      }
    },
    end() {
      hostCall('end_review').catch((err: unknown) =>
        console.warn('that the review was gone through was not told', err),
      );
    },
    takeBack: (back) => done(hostCall('take_back_carry', { ...here(), back })),
  };
}

/** One button of a review: `T` is what it is pressed for. */
export interface ReviewButton<T> {
  label: string;
  look?: 'primary' | 'danger';
  act(on: T): Promise<ReviewTold | null>;
}

/** Tasks to decide on, for one and the same reason. */
export interface ReviewSection {
  heading: string;
  /** Names the list of them. */
  listLabel: string;
  rows: ReviewRow[];
  each: ReviewButton<Task>[];
  all: ReviewButton<Task[]>[];
}

/** The sections with something to decide, and what their buttons do. `begin` gives the way to
 *  ask, `null` while something else is asked. */
export function reviewSections(
  left: ReviewLeft,
  t: Translate,
  { decide, done, remove }: DayStartActions,
  begin: () => Asker | null,
): Record<'deadlines' | 'carryOver', ReviewSection | null> {
  const section = (
    part: 'deadlines' | 'carryOver',
    rows: ReviewRow[],
    buttons: (words: (key: string) => string) => Pick<ReviewSection, 'each' | 'all'>,
  ): ReviewSection | null => {
    if (rows.length === 0) return null;
    const words = (key: string, values?: Record<string, unknown>) =>
      t(`dialogs.dayStartReview.${part}.${key}`, values);
    return {
      heading: words('heading', { count: rows.length }),
      listLabel: words('listLabel'),
      rows,
      ...buttons(words),
    };
  };
  const removes: ReviewButton<Task> = {
    label: t('dialogs.dayStartReview.delete'),
    look: 'danger',
    async act(task) {
      const asker = begin();
      return asker && remove(task, asker);
    },
  };
  const carry = (to: 'today' | 'tomorrow' | 'backlog') => (task: Task) =>
    decide({ decision: 'carry', task, to });
  const all = (act: 'done' | 'today' | 'backlog') => (tasks: Task[]) =>
    decide({ decision: 'all', tasks, act });
  return {
    deadlines: section('deadlines', left.overdue, (words) => ({
      each: [
        { label: words('actions.done'), look: 'primary', act: done },
        {
          label: words('actions.today'),
          act: (task) => decide({ decision: 'due_today', task }),
        },
        {
          label: words('actions.backlog'),
          act: (task) => decide({ decision: 'undate', task }),
        },
        removes,
      ],
      all: [{ label: words('bulk.allDone'), act: all('done') }],
    })),
    carryOver: section('carryOver', left.slipped, (words) => ({
      each: [
        { label: words('actions.today'), look: 'primary', act: carry('today') },
        { label: words('actions.tomorrow'), act: carry('tomorrow') },
        { label: words('actions.backlog'), act: carry('backlog') },
        { label: words('actions.done'), act: done },
        removes,
      ],
      all: [
        { label: words('bulk.allToday'), act: all('today') },
        { label: words('bulk.allBacklog'), act: all('backlog') },
      ],
    })),
  };
}

/** A row as a screen reader says it. `priority` is the suffix with its priority. */
export const rowSaid = (
  { task, why }: ReviewRow,
  t: Translate,
  language: string,
  priority = '',
): string => `${task.title}${priority}, ${say(why, t, language)}${pendingSuffix(t, task)}`;

/** What an open review shows. */
export interface ReviewShown {
  /** `null` until it was read: it has no words for its own state before. */
  left: ReviewLeft | null;
  /** In place of the review, with a way to close it alone. */
  notice: string | null;
  isBusy: boolean;
}

export const NOT_READ: ReviewShown = { left: null, notice: null, isBusy: false };

/** What a review does on its surface. */
export interface ReviewSurface {
  t: Translate;
  actions: DayStartActions;
  show(shown: ReviewShown): void;
  say(said: string): void;
  /** What the start of the day did was said. */
  leadSaid?(): void;
  close(): void;
  /** Tasks have changed: whoever shows some reads again, the review too. */
  changed(): void;
}

export interface OpenReview {
  /** Now, and again whenever tasks may have changed. */
  read(): Promise<void>;
  /** One at a time. */
  act(acts: () => Promise<ReviewTold | null>): Promise<void>;
  putOff(): Promise<void>;
  acknowledge(): void;
  /** The surface is gone, whatever closed it. */
  leave(): void;
}

/**
 * An open review: what it says and shows as you decide, on every surface alike.
 *
 * What an action did is said together with what the review shows after it: of two sentences in
 * a row a screen reader keeps the last. Once nothing is left the review says so and closes. A
 * failure would go with it and stays on screen instead (Toni, 2026-10-24). Reminders keep the
 * review open: it does not come again today, and they may be unread. While an action runs, what
 * is read may be half of what it does: the review is read again once it is over.
 *
 * `lead` is what the start of the day did. `opensOnHint`: the focus goes to the hint on
 * opening, which reads it.
 */
export function openReview(
  { lead, opensOnHint }: { lead: string; opensOnHint: boolean },
  surface: () => ReviewSurface,
): OpenReview {
  let shown = NOT_READ;
  let leadLeft = lead;
  /** Of the last action, until the review was read after it. */
  let told: ReviewTold | null = null;
  /** One that failed, while what it did may still turn up. */
  let failed: { said: string; until: number } | null = null;
  let reads = 0;
  /** What was read while an action ran is not shown. */
  let isStale = false;
  let isClosing = false;
  let hasLeft = false;
  const gone = new Set<string>();

  const show = (change: Partial<ReviewShown>) => {
    shown = { ...shown, ...change };
    surface().show(shown);
  };
  const withLead = (...said: string[]): string => {
    const all = [leadLeft, ...said].filter((part) => part !== '').join(' ');
    if (leadLeft !== '') surface().leadSaid?.();
    leadLeft = '';
    return all;
  };
  const tell = (...said: string[]) => {
    const all = withLead(...said);
    if (all !== '') surface().say(all);
  };
  const takeTold = () => {
    const last = told;
    told = null;
    return last;
  };
  const finish = (...said: string[]) => {
    isClosing = true;
    tell(...said);
    surface().close();
  };

  const arrive = (next: DayStartReview) => {
    const last = takeTold();
    for (const id of last?.gone ?? []) gone.add(id);
    const left = reviewLeft(next, gone);
    if (last !== null && last.stands !== 'whole') {
      failed = { said: last.said, until: Date.now() + FAILED_WRITE_WATCH_MS };
    }
    const { t } = surface();
    const said = [last?.said ?? ''];
    if (left.holds === 'nothing') {
      const isFailed = failed !== null && Date.now() < failed.until;
      if (isFailed && last === null) said.push(failed?.said ?? '');
      said.push(t('dialogs.dayStartReview.allHandled'));
      surface().actions.end();
      if (isFailed) show({ notice: withLead(...said), isBusy: false });
      else finish(...said);
      return;
    }
    if (left.holds === 'reminders' && shown.left?.holds !== 'reminders') {
      const isYours = last !== null || gone.size > 0;
      if (isYours) said.push(t('dialogs.dayStartReview.allHandled'));
      else if (shown.left !== null || !opensOnHint) {
        said.push(t('dialogs.dayStartReview.hintRemindersOnly'));
      }
    }
    show({ left, isBusy: false });
    tell(...said);
  };

  const read = async () => {
    hasLeft = false;
    reads += 1;
    const its = reads;
    let next = shown.left as DayStartReview | null;
    let why = '';
    try {
      next = await readDayStartReview();
    } catch (err) {
      why = writeFailedSaid(err, surface().t);
    }
    if (hasLeft || isClosing || its !== reads || shown.notice !== null) return;
    isStale = shown.isBusy && told === null;
    if (isStale) return;
    if (next === null) show({ notice: withLead(why) });
    // What was read before stands in for a read that failed.
    else if (why === '' || told !== null) arrive(next);
  };

  return {
    read,
    async act(acts) {
      if (shown.isBusy) return;
      failed = null;
      show({ isBusy: true });
      const became = await acts();
      if (became === null) {
        show({ isBusy: false });
        if (isStale && !hasLeft) await read();
        return;
      }
      if (hasLeft) surface().say(became.said);
      else told = became;
      // Also after a failure: part of it may have landed.
      surface().changed();
    },
    async putOff() {
      if (isClosing) return;
      isClosing = true;
      const later = await surface().actions.putOff();
      finish(takeTold()?.said ?? '', later);
    },
    acknowledge() {
      if (isClosing) return;
      if (shown.left !== null) surface().actions.end();
      finish(takeTold()?.said ?? '');
    },
    leave() {
      hasLeft = true;
      const last = takeTold();
      if (last !== null) surface().say(last.said);
    },
  };
}
