// What a move says when its original stayed behind (decision 277).
//
// A move to another account writes the copy at the target and then deletes the
// original. When the provider is busy for that delete, the move stands and the
// host marks the returned row with `original_left_in`: the container the
// original is still in. The person deletes it there; moving it again would
// make a second copy at the target.

import { eventWriteFailureReason, eventWriteLeftover } from './eventWriteError';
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

/** Why a part was left out: a busy provider in its own words, anything else
 *  as any write error reads. */
function leftOutReason(left: LeftOut, t: Translate): string {
  const err = { code: left.code, message: left.message };
  if (eventWriteLeftover(err)?.leftover === 'partly-saved') {
    return t('dialogs.event.writeError.reason.providerBusy');
  }
  return eventWriteFailureReason(err, t);
}

/**
 * The sentence for the rows of one move whose copies stand without some of
 * their parts — the people, the section — because a later request of the
 * create failed after the copy stood, or `null` when every copy is whole. The
 * move finished all the same, and the original went (Toni, 2026-12-16).
 */
export function leftOutSentence(rows: readonly MovedRow[], t: Translate): string | null {
  const short = rows.filter((row) => (row.left_out ?? []).length > 0);
  if (short.length === 0) return null;
  const parts = (row: MovedRow) =>
    joinNames(
      (row.left_out ?? []).map((left) => t(PART_KEYS[left.part])),
      t,
    );
  const reason = leftOutReason((short[0].left_out as LeftOut[])[0], t);
  if (short.length === 1) {
    return t('actions.leftOut', { title: short[0].title, parts: parts(short[0]), reason });
  }
  const each = joinNames(
    short.map((row) => t('actions.leftOutRow', { title: row.title, parts: parts(row) })),
    t,
  );
  return t('actions.leftOutMany', { rows: each, reason });
}

/**
 * Everything a move of tasks says beyond "moved": originals a busy provider
 * kept (decision 277), then copies that stand without a part. `null` when
 * there is nothing to say.
 */
export function movedSentence(
  rows: readonly MovedRow[],
  containerName: (id: string) => string | undefined,
  t: Translate,
): string | null {
  const said = [originalKeptSentence(rows, containerName, t), leftOutSentence(rows, t)].filter(
    (s): s is string => s !== null,
  );
  return said.length > 0 ? said.join(' ') : null;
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
): string | null {
  const kept = rows.filter((row) => row.original_left_in);
  if (kept.length === 0) return null;
  const sourceId = kept[0].original_left_in as string;
  const source = containerName(sourceId) ?? sourceId;
  if (kept.length === 1) {
    return t('actions.originalKept', { title: kept[0].title, source });
  }
  const titles = joinNames(
    kept.map((row) => t('actions.quotedTitle', { title: row.title })),
    t,
  );
  return t('actions.originalsKept', { titles, source });
}
