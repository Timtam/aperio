// What a move says when its original stayed behind (decision 277).
//
// A move to another account writes the copy at the target and then deletes the
// original. When the provider is busy for that delete, the move stands and the
// host marks the returned row with `original_left_in`: the container the
// original is still in. The person deletes it there; moving it again would
// make a second copy at the target.

import { eventWriteFailureReason, isProviderBusy } from './eventWriteError';
import type { LeftOut } from './generated/LeftOut';
import type { TaskPart } from './generated/TaskPart';
import { joinNames } from './listWords';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** A row a move returned, as both shells' Event and Task carry it. */
export interface MovedRow {
  title: string;
  original_left_in?: string | null;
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
 * create failed after the copy stood, or `null` when every copy is whole. The
 * move finished all the same, and the original went (Toni, 2026-12-16).
 *
 * `kept` are the rows whose originals stayed, said just before by
 * {@link originalKeptSentence}: a copy among them reads "the copy also …",
 * and a busy provider, said there already, is not said again.
 */
export function leftOutSentence(
  rows: readonly MovedRow[],
  t: Translate,
  kept: readonly MovedRow[] = [],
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
    said.push(t(kept.length > 0 ? 'actions.leftOutManyAlso' : 'actions.leftOutMany', { rows: each }));
  }
  const reasoned = lefts.find((left) => left.cause);
  const reason = reasoned ? leftOutReason(reasoned, t) : null;
  if (reason && !(kept.length > 0 && reasoned?.cause && isProviderBusy(reasoned.cause))) {
    said.push(t('actions.leftOutReason', { reason }));
  }
  // "Later" only for a part to be set again whose provider was busy: a busy
  // parent link, which no editor sets, does not put off the section.
  const settable = lefts.filter((left) => SETTABLE[left.part]);
  if (settable.length > 0) {
    const busy = settable.some((left) => left.cause && isProviderBusy(left.cause));
    said.push(t(busy ? 'actions.leftOutSetAgainLater' : 'actions.leftOutSetAgain'));
  }
  const flat = short.filter((row) => leftOf(row).some((left) => left.part === 'parent'));
  if (flat.length > 0) {
    said.push(
      t('actions.leftOutOnItsOwn', {
        count: flat.length,
        titles: joinNames(
          flat.map((row) => t('actions.quotedTitle', { title: row.title })),
          t,
        ),
      }),
    );
  }
  return said.join(' ');
}

/**
 * Everything a move of tasks says beyond "moved": originals a busy provider
 * kept (decision 277), then copies that stand without a part. `null` when
 * there is nothing to say. `unfinished`: the move stopped before every
 * subtask went, so a kept original still holds the ones left.
 */
export function movedSentence(
  rows: readonly MovedRow[],
  containerName: (id: string) => string | undefined,
  t: Translate,
  options: { unfinished?: boolean } = {},
): string | null {
  const kept = rows.filter((row) => row.original_left_in);
  const said = [
    originalKeptSentence(rows, containerName, t, options),
    leftOutSentence(rows, t, kept),
  ].filter((s): s is string => s !== null);
  return said.length > 0 ? said.join(' ') : null;
}

/** A move's failure after some of its rows came back, carrying those rows. */
export type MovedInPart<E> = E & { moved: readonly MovedRow[] };

/** `err`, carrying the rows of the move that came back before it failed. */
export function withMovedRows<E extends object>(err: E, moved: readonly MovedRow[]): MovedInPart<E> {
  return { ...err, moved };
}

/** The rows a failed move carries ({@link withMovedRows}), or none. */
export function movedRowsOf(err: unknown): readonly MovedRow[] {
  const moved = (err as { moved?: unknown } | null)?.moved;
  return Array.isArray(moved) ? (moved as MovedRow[]) : [];
}

/**
 * What a move of tasks that failed part way says: what its rows that came
 * back need said first — an original kept, a copy short of a part — then
 * `failure`, the failure's own sentence. A kept original still holds the
 * subtasks that did not go, so it is never to be deleted by hand.
 */
export function movedThenFailedSentence(
  err: unknown,
  failure: string,
  containerName: (id: string) => string | undefined,
  t: Translate,
): string {
  const said = movedSentence(movedRowsOf(err), containerName, t, { unfinished: true });
  return said ? `${said} ${failure}` : failure;
}

/**
 * What an editor says when it saved one occurrence of a series as an event of
 * its own and a busy provider kept the occurrence in its series (decision
 * 277). Saved to another calendar, it is a move whose original stayed; in the
 * series' own calendar nothing moved — it was an edit, and saving again would
 * make a second event.
 */
export function carvedOccurrenceKeptSentence(
  title: string,
  sourceId: string,
  targetId: string,
  containerName: (id: string) => string | undefined,
  t: Translate,
): string {
  const source = containerName(sourceId) ?? sourceId;
  return t(targetId === sourceId ? 'actions.occurrenceKept' : 'actions.originalKept', {
    title,
    source,
  });
}

/**
 * The sentence for the rows of one move (the item, then the subtasks that
 * followed it) whose originals stayed, or `null` when every original went.
 * `containerName` names the list or calendar by its id.
 */
export function originalKeptSentence(
  rows: readonly MovedRow[],
  containerName: (id: string) => string | undefined,
  t: Translate,
  options: { unfinished?: boolean } = {},
): string | null {
  const kept = rows.filter((row) => row.original_left_in);
  if (kept.length === 0) return null;
  const sourceId = kept[0].original_left_in as string;
  const source = containerName(sourceId) ?? sourceId;
  // A move that stopped part way: the original still holds the subtasks
  // that did not go, and deleting it would take them along.
  const unfinished = options.unfinished ? 'Unfinished' : '';
  if (kept.length === 1) {
    return t(`actions.originalKept${unfinished}`, { title: kept[0].title, source });
  }
  const titles = joinNames(
    kept.map((row) => t('actions.quotedTitle', { title: row.title })),
    t,
  );
  return t(`actions.originalsKept${unfinished}`, { titles, source });
}
