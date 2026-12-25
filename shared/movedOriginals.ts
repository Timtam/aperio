// What a move says when its original stayed behind.
//
// A move to another account writes the copy at the target and then deletes the
// original. Where that is still there, the move stands and the host marks the
// returned row with `original_left_in`: the container the original is still in, and
// what comes of it. An event's original Aperio deletes itself, later; it says when
// the provider turned that down, and when it cannot wait. A task's original the
// person deletes (decision 277). Moving it again would make a second copy at the
// target either way.

import {
  eventWriteFailureReason,
  eventWriteLeftover,
  eventWriteRefusal,
  isProviderBusy,
  metBusyProvider,
} from './eventWriteError';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { LeftOut } from './generated/LeftOut';
import type { OriginalDeletion } from './generated/OriginalDeletion';
import type { OriginalLeft } from './generated/OriginalLeft';
import type { TaskPart } from './generated/TaskPart';
import { joinNames } from './listWords';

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
  { busySaid = kept.length > 0 }: { busySaid?: boolean } = {},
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
  const settable = lefts.filter((left) => SETTABLE[left.part]);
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

/** The subtasks a move did not move: their titles, and whether the
 *  instructions how to add them again would put one at the wrong place
 *  ({@link stoppedFamily}). */
export interface StoppedSubtasks {
  missing: readonly string[];
  detached?: boolean;
}

/** A move's failure after some of its rows came back, carrying those rows
 *  and the subtasks that did not go. */
export type MovedInPart<E> = E & { moved: readonly MovedRow[]; stopped: StoppedSubtasks };

/** `err`, carrying the rows of the move that came back before it failed, and
 *  the subtasks it did not move (the failing one and every one after it). */
export function withMovedRows<E extends object>(
  err: E,
  moved: readonly MovedRow[],
  stopped: StoppedSubtasks = { missing: [] },
): MovedInPart<E> {
  return { ...err, moved, stopped };
}

/** The subtasks a failed move did not move ({@link withMovedRows}), or none. */
export function stoppedOf(err: unknown): StoppedSubtasks {
  return (err as { stopped?: StoppedSubtasks } | null)?.stopped ?? { missing: [] };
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
  return moveStoppedSentence(movedRowsOf(err), err, failure, containerName, t, {
    ...stoppedOf(err),
    unfinished: true,
  });
}

/** What the move of a whole family hands {@link moveStoppedSentence} when it
 *  stopped: the subtasks still to go (`left`), the moved task's id,
 *  and whether the subtasks were to take a new status after the move (it
 *  never ran). `detached`: one still to go whose parent went
 *  already — it is no longer under the moved task's original, and that
 *  parent's original may be gone (review round 1). One under a subtask also
 *  still to go stays where it was. */
export function stoppedFamily(
  left: readonly { id: string; title: string; parent_id: string | null }[],
  rootId: string,
  statusLeft: boolean,
): { missing: string[]; detached: boolean; statusLeft: boolean } {
  const ids = new Set(left.map((row) => row.id));
  return {
    missing: left.map((row) => row.title),
    detached: left.some(
      (row) => row.parent_id !== rootId && !(row.parent_id != null && ids.has(row.parent_id)),
    ),
    statusLeft,
  };
}

/** A move that stopped at its subtasks because the provider was busy: the
 *  step with a busy cause, or none (`afterLanded`, `metBusyProvider`). */
function busyAtSubtasks(err: unknown): boolean {
  const leftover = eventWriteLeftover(err);
  return leftover?.leftover === 'partly-saved' && leftover.step === 'subtasks' && metBusyProvider(err);
}

/**
 * What a move of tasks says when it stopped part way: `rows` came back,
 * `missing` are the titles of the subtasks it did not move, `failure` is the
 * failure's own sentence. A busy stop at the subtasks is one sentence group
 * that says the busy provider once (TODO B14, from review round 2 of #308):
 * which subtasks are missing, which originals stayed for the same reason, and
 * what to do — open the moved task at the target, add the missing subtasks
 * again under its subtasks, and only then delete the original with what is
 * under it (Toni, 2026-12-17: "Anleitung im Satz"). No other way puts them
 * under the copy: a subtask moved on its own takes its old parent along, and
 * no surface hangs a task under another. Any other stop says the rows, then
 * `failure`, as before; so does a stop with a subtask still to go whose
 * parent went already (`detached`, see {@link stoppedFamily}): the
 * instructions would put it at the wrong place (review round 1).
 * `statusLeft`: the save changed a status the subtasks were to take after
 * the move, which never ran — only when there was one to take (review
 * round 2: an open or in-progress task, or coupling off, passes none).
 */
export function moveStoppedSentence(
  rows: readonly MovedRow[],
  err: unknown,
  failure: string,
  containerName: (id: string) => string | undefined,
  t: Translate,
  {
    missing = [],
    unfinished = missing.length > 0,
    detached = false,
    statusLeft = false,
  }: {
    missing?: readonly string[];
    unfinished?: boolean;
    detached?: boolean;
    statusLeft?: boolean;
  } = {},
): string {
  const [task] = rows;
  if (task && missing.length > 0 && !detached && busyAtSubtasks(err)) {
    return subtasksStoppedSentence(rows, missing, containerName, t, statusLeft);
  }
  const said = movedSentence(rows, containerName, t, { unfinished });
  return said ? `${said} ${failure}` : failure;
}

function subtasksStoppedSentence(
  rows: readonly MovedRow[],
  missing: readonly string[],
  containerName: (id: string) => string | undefined,
  t: Translate,
  statusLeft: boolean,
): string {
  const [task] = rows;
  const quoted = (titles: readonly string[]) =>
    joinNames(
      titles.map((title) => t('actions.quotedTitle', { title })),
      t,
    );
  const name = (id: string | null | undefined) => (id ? (containerName(id) ?? id) : '');
  const target = name(task.list_id);
  const kept = rows.filter((row) => row.original_left_in);
  const source = name(kept[0]?.original_left_in?.container);
  const count = missing.length;
  const said = [t('actions.subtasksStopped', { title: task.title, missing: quoted(missing), count })];
  // Right after the busy stop it follows from: its "for the same reason"
  // must not lean on a later sentence's cause (review round 3). Every
  // subtask missed it, the moved ones and the missing ones alike.
  if (statusLeft) {
    said.push(
      t('actions.subtasksStoppedStatusLeft', {
        title: task.title,
        count: rows.length - 1 + missing.length,
      }),
    );
  }
  if (kept.length > 0) {
    said.push(
      t('actions.subtasksStoppedKept', {
        count: kept.length,
        titles: quoted(kept.map((row) => row.title)),
        source,
        target,
      }),
    );
  }
  const taskKept = Boolean(task.original_left_in);
  if (taskKept) said.push(t('actions.subtasksStoppedStillUnder', { title: task.title, count }));
  // A copy short of a part reads "the copy also …" when its own original
  // was the one kept, by its title otherwise (review round 1), and never
  // says the busy provider again.
  const short = leftOutSentence(rows, t, kept, { busySaid: true });
  if (short) said.push(short);
  said.push(
    t(taskKept ? 'actions.subtasksStoppedAddAgainThenDelete' : 'actions.subtasksStoppedAddAgain', {
      title: task.title,
      target,
      source,
      section: t('dialogs.task.subtasks.heading'),
      count,
    }),
  );
  return said.join(' ');
}

const SLOT_KEYS: Record<OriginalDeletion, string> = {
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
  if (left?.container !== detached.calendar_id) {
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

/** What a row says whose original no busy provider kept: that one has the
 *  sentences of its own below, which take several rows at once. */
const DELETION_KEYS: Record<Exclude<OriginalDeletion, 'busy'>, string> = {
  waits: 'actions.originalWaits',
  refused: 'actions.originalRefused',
  failed: 'actions.originalFailed',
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
  options: { unfinished?: boolean } = {},
): string | null {
  const name = (id: string) => containerName(id) ?? id;
  const said: string[] = [];
  const kept: MovedRow[] = [];
  for (const row of rows) {
    const left = row.original_left_in;
    if (!left) continue;
    if (left.deletion === 'busy') kept.push(row);
    else {
      const source = name(left.container);
      said.push(t(DELETION_KEYS[left.deletion], { title: row.title, source }));
    }
  }
  const busy = busyKeptSentence(kept, name, t, options);
  if (busy) said.unshift(busy);
  return said.length > 0 ? said.join(' ') : null;
}

/** {@link originalKeptSentence} for the rows a busy provider kept. */
function busyKeptSentence(
  kept: readonly MovedRow[],
  name: (id: string) => string,
  t: Translate,
  options: { unfinished?: boolean },
): string | null {
  const sourceId = kept[0]?.original_left_in?.container;
  if (!sourceId) return null;
  const source = name(sourceId);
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
