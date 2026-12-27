// What a move says when its original stayed behind.
//
// A move to another account writes the copy at the target and then deletes the
// original. Where that is still there, the move stands and the host marks the
// returned row with `original_left_in`: the container the original is still in, and
// what comes of it. Aperio deletes it itself, later; it says when the provider turned
// that down, when it cannot wait, and when it left it on purpose, as a subtask below it
// did not go along. Moving it again would make a second copy at the target either way.

import {
  eventWriteFailureReason,
  eventWriteLeftover,
  eventWriteRefusal,
  isProviderBusy,
  metBusyProvider,
  partlySavedCauseReason,
  writeNeverLanded,
} from './eventWriteError';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { FamilyStopped } from './generated/FamilyStopped';
import type { LeftOut } from './generated/LeftOut';
import type { OriginalDeletion } from './generated/OriginalDeletion';
import type { OriginalLeft } from './generated/OriginalLeft';
import type { TaskPart } from './generated/TaskPart';
import type { WriteError } from './generated/WriteError';
import { joinNames, joinSentences, quotedTitles } from './listWords';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** A row a move returned, as both shells' Event and Task carry it. */
export interface MovedRow {
  title: string;
  /** The list a task's copy stands in (the move's target); events have none. */
  list_id?: string | null;
  original_left_in?: OriginalLeft | null;
  /** A task's copy that stands without some of its parts (`Task::left_out`). */
  left_out?: LeftOut[] | null;
}

/** What each part reads as after "without" (`actions.leftOutPart.*`). Typed
 *  by the generated union, so a new part in the core is a compile error here. */
const PART_KEYS: Record<TaskPart, string> = {
  assignees: 'actions.leftOutPart.assignees',
  section: 'actions.leftOutPart.section',
  parent: 'actions.leftOutPart.parent',
  status: 'actions.leftOutPart.status',
};

/** The parts an editor can set again. A subtask's parent it cannot: no
 *  surface hangs an existing task under another. */
const SETTABLE: Record<TaskPart, boolean> = {
  assignees: true,
  section: true,
  parent: false,
  status: true,
};

/** Why a part was left out — a busy provider in its own words, anything else
 *  as any write error reads — or `null` when the provider filed it elsewhere
 *  without an error. */
function leftOutReason(left: LeftOut, t: Translate): string | null {
  if (!left.cause) return null;
  if (isProviderBusy(left.cause)) return t('dialogs.event.writeError.reason.providerBusy');
  return eventWriteFailureReason(left.cause, t);
}

/**
 * The sentences for the rows of one move whose copies stand without some of
 * their parts — the people, the section — because a later request of the
 * create failed after the copy stood, or as the people belong to the list the
 * task left; or `null` when every copy is whole. The move finished all the
 * same, and the original went (Toni, 2026-12-16).
 *
 * `kept` are the rows whose originals stayed, said just before by
 * {@link originalKeptSentence}: a copy among them reads "the copy also …". `busySaid`:
 * a busy provider was said already, and is not said again.
 */
export function leftOutSentence(
  rows: readonly MovedRow[],
  t: Translate,
  kept: readonly MovedRow[] = [],
  { busySaid = kept.some(keptByBusy) }: { busySaid?: boolean } = {},
): string | null {
  const short = rows.filter((row) => (row.left_out ?? []).length > 0);
  if (short.length === 0) return null;
  const leftOf = (row: MovedRow) => row.left_out ?? [];
  const parts = (row: MovedRow) =>
    joinNames(
      leftOf(row).map((left) => t(PART_KEYS[left.part])),
      t,
    );
  const lefts = short.flatMap(leftOf);
  const said: string[] = [];
  if (short.length === 1) {
    const [row] = short;
    said.push(
      kept.length === 1 && kept[0] === row
        ? t('actions.leftOutAlso', { parts: parts(row) })
        : t('actions.leftOut', { title: row.title, parts: parts(row) }),
    );
  } else {
    const each = joinNames(
      short.map((row) => t('actions.leftOutRow', { title: row.title, parts: parts(row) })),
      t,
    );
    const key = kept.length > 0 ? 'actions.leftOutManyAlso' : 'actions.leftOutMany';
    said.push(t(key, { rows: each }));
  }
  // A full section is the reason said when there is one: the advice to make
  // room there leans on it (review round 2).
  const isFull = (left: LeftOut) =>
    left.cause != null && eventWriteRefusal(left.cause)?.refusal === 'section-full';
  const reasoned = lefts.find(isFull) ?? lefts.find((left) => left.cause);
  const reason = reasoned ? leftOutReason(reasoned, t) : null;
  if (reason && !(busySaid && reasoned?.cause && isProviderBusy(reasoned.cause))) {
    said.push(t('actions.leftOutReason', { reason }));
  }
  // "Later" only for a part to be set again whose provider was busy: a busy
  // parent link, which no editor sets, does not put off the section. A full
  // section turns the same request away until there is room (review round 1).
  // Nor for the people who stayed with the list the task left: they may not be in this one.
  const stayed = (left: LeftOut) => left.part === 'assignees' && !left.cause;
  const settable = lefts.filter((left) => SETTABLE[left.part] && !stayed(left));
  if (settable.length > 0) {
    const full = settable.some(isFull);
    const busy = settable.some((left) => left.cause && isProviderBusy(left.cause));
    const key = full
      ? busy
        ? 'actions.leftOutSetAgainAfterRoomLater'
        : 'actions.leftOutSetAgainAfterRoom'
      : busy
        ? 'actions.leftOutSetAgainLater'
        : 'actions.leftOutSetAgain';
    said.push(t(key));
  }
  const flat = short.filter((row) => leftOf(row).some((left) => left.part === 'parent'));
  if (flat.length > 0) {
    said.push(
      t('actions.leftOutOnItsOwn', {
        count: flat.length,
        titles: quotedTitles(
          flat.map((row) => row.title),
          t,
        ),
      }),
    );
  }
  return said.join(' ');
}

const keptByBusy = (row: MovedRow): boolean => row.original_left_in?.deletion === 'busy';

/**
 * Everything a move says beyond "moved": originals that stayed, then copies that stand
 * without a part. `null` when there is nothing to say.
 */
export function movedSentence(
  rows: readonly MovedRow[],
  containerName: (id: string) => string | undefined,
  t: Translate,
): string | null {
  const kept = rows.filter((row) => row.original_left_in);
  const said = joinSentences(
    originalKeptSentence(rows, containerName, t),
    leftOutSentence(rows, t, kept),
  );
  return said || null;
}

/**
 * What the move of a family says that stopped at a subtask, after `rows` came to stand
 * in the target: which subtasks are missing and why, which originals stayed, and what to
 * do. Open the moved task there, add again what is missing, and only then delete the
 * original with what is under it (Toni, 2026-12-17: "Anleitung im Satz"). No other way
 * puts them under the copy: a subtask moved on its own takes its old parent along, and
 * no surface hangs a task under another.
 *
 * `statusLeft`: the save changed a status the subtasks were to take after the move.
 * `inPlace`: the task kept its id, as in a move to another section, so what is missing
 * is under it still and needs only to be moved.
 */
export function moveStoppedSentence(
  rows: readonly MovedRow[],
  { failure, missing, deeper }: FamilyStopped,
  containerName: (id: string) => string | undefined,
  t: Translate,
  { statusLeft = false, inPlace = false }: { statusLeft?: boolean; inPlace?: boolean } = {},
): string {
  const [task] = rows;
  const { title } = task;
  const name = (id: string) => containerName(id) ?? id;
  const busy = metBusyProvider(failure);
  const said = [whyStopped(title, failure, missing, t)];
  // Right after the stop it follows from: its "for the same reason" must not lean on a
  // later sentence's cause. Every subtask missed it, the moved ones and the missing ones.
  if (statusLeft) {
    const count = rows.length - 1 + missing.length;
    said.push(t('actions.subtasksStoppedStatusLeft', { title, count }));
  }
  // The task's own original stands for those below it that Aperio left with it, in the
  // same list. A subtask can come from another one, and is named there.
  const leftIn = ({ original_left_in: left }: MovedRow) =>
    left?.deletion === 'kept' ? left.container : null;
  const own = leftIn(task);
  const shown =
    own == null ? rows : rows.filter((row) => row === task || leftIn(row) !== own);
  const kept = shown.filter((row) => row.original_left_in);
  const busySaid = busy || kept.some(keptByBusy);
  said.push(
    originalKeptSentence(shown, containerName, t) ?? '',
    leftOutSentence(rows, t, kept, { busySaid }) ?? '',
  );
  if (inPlace) return joinSentences(...said, t('actions.subtasksStoppedInPlace', { title }));

  const target = name(task.list_id ?? '');
  const section = t('dialogs.task.subtasks.heading');
  const when = busy ? 'actions.subtasksStoppedAddAgainLater' : 'actions.subtasksStoppedAddAgain';
  said.push(t(when, { title, target, section }));
  if (deeper) said.push(t('actions.subtasksStoppedDeeper'));
  const sources = [...new Set(rows.flatMap((row) => leftIn(row) ?? []))].map(name);
  said.push(
    sources.length === 0
      ? t('actions.subtasksStoppedThenDeleteOld')
      : sources.length === 1
        ? t('actions.subtasksStoppedThenDelete', { source: sources[0] })
        : t('actions.subtasksStoppedThenDeleteAll', { sources: quotedTitles(sources, t) }),
  );
  return joinSentences(...said);
}

/** Which subtasks of the moved task `title` are `missing`, and why. The first may stand
 *  all the same, where its answer was lost. */
function whyStopped(
  title: string,
  failure: WriteError,
  missing: readonly string[],
  t: Translate,
): string {
  // Without a reason of its own it was a busy provider.
  const reason =
    partlySavedCauseReason(failure, t) ?? t('dialogs.event.writeError.reason.providerBusy');
  const cause = eventWriteLeftover(failure)?.cause;
  if (cause == null || writeNeverLanded(cause)) {
    const all = { title, missing: quotedTitles(missing, t), count: missing.length, reason };
    return t('actions.subtasksStopped', all);
  }
  const [first, ...rest] = missing;
  const values = { title, missing: quotedTitles([first], t), reason };
  const unclear = t('actions.subtasksStoppedUnclear', values);
  if (rest.length === 0) return unclear;
  const others = { missing: quotedTitles(rest, t), count: rest.length };
  return joinSentences(unclear, t('actions.subtasksStoppedRest', others));
}

/** An occurrence has nothing below it for whose sake it would be left. */
const SLOT_KEYS: Record<Exclude<OriginalDeletion, 'kept'>, string> = {
  busy: 'actions.occurrenceKept',
  waits: 'actions.occurrenceWaits',
  refused: 'actions.occurrenceRefused',
  failed: 'actions.occurrenceFailed',
};

/**
 * What a save says that made one occurrence of a series an event of its own
 * (`detached`) while its slot stayed in the series, or `null` where that is gone. In
 * another calendar it is a move whose original stayed; in the series' own nothing
 * moved: it was an edit, and saving again would make a second event.
 */
export function detachedOccurrenceKeptSentence(
  detached: MovedRow & { calendar_id: string },
  containerName: (id: string) => string | undefined,
  t: Translate,
): string | null {
  const left = detached.original_left_in;
  if (left?.container !== detached.calendar_id || left.deletion === 'kept') {
    return originalKeptSentence([detached], containerName, t);
  }
  const source = containerName(left.container) ?? left.container;
  return t(SLOT_KEYS[left.deletion], { title: detached.title, source });
}

/** Whether its series is without a detached occurrence: only then is there a gap to tell
 *  its guests of. Not yet while the event or the deletion of its slot waits, as what they
 *  are sent is made from the series as its provider has it. */
export function leavesItsSeries(
  { original_left_in: left, pending }: MovedRow & Pick<CalendarEvent, 'pending'>,
): boolean {
  return left == null && pending == null;
}

/** What is said of an original by what comes of it, of one and of several; first what a
 *  person is to know first. */
const DELETION_KEYS: Record<OriginalDeletion, { one: string; several: string }> = {
  kept: { one: 'actions.originalStays', several: 'actions.originalsStay' },
  busy: { one: 'actions.originalKept', several: 'actions.originalsKept' },
  waits: { one: 'actions.originalWaits', several: 'actions.originalsWait' },
  refused: { one: 'actions.originalRefused', several: 'actions.originalsRefused' },
  failed: { one: 'actions.originalFailed', several: 'actions.originalsFailed' },
};

/**
 * The sentences for the rows of one move (the item, then the subtasks that
 * followed it) whose originals stayed, or `null` when every original went.
 * `containerName` names the list or calendar by its id.
 */
export function originalKeptSentence(
  rows: readonly MovedRow[],
  containerName: (id: string) => string | undefined,
  t: Translate,
): string | null {
  const said = (Object.keys(DELETION_KEYS) as OriginalDeletion[]).flatMap((deletion) => {
    // A family can come from several lists.
    const titles = new Map<string, string[]>();
    for (const { title, original_left_in: left } of rows) {
      if (left?.deletion !== deletion) continue;
      titles.set(left.container, [...(titles.get(left.container) ?? []), title]);
    }
    return Array.from(titles, ([container, of]) => {
      const source = containerName(container) ?? container;
      const { one, several } = DELETION_KEYS[deletion];
      return of.length === 1
        ? t(one, { title: of[0], source })
        : t(several, { titles: quotedTitles(of, t), source });
    });
  });
  return said.length > 0 ? said.join(' ') : null;
}
