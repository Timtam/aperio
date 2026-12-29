// What this device shows of your calendars, task lists and address books.
//
// The host keeps what you chose, each device for itself, and what is not chosen is
// decided once (`cal_core::visibility`). Both frontends show one copy of it.

import { coreRule } from './core';
import type { ListedSource } from './generated/ListedSource';
import type { SourceKind } from './generated/SourceKind';
import type { Visibility } from './generated/Visibility';
import { hostCall } from './hostCall';
import { kept } from './kept';

export type { SourceKind, Visibility };

const ALL = 'all';
const NOTHING_CHOSEN: Visibility = { calendars: {}, tasks: {}, contacts: {} };

const chosen = kept(() => hostCall('visibility'));

/** What you chose, and `undefined` until it was read. Where it cannot be read nothing is
 *  hidden. */
export function visibilityNow(): Visibility | undefined {
  const { value, loading } = chosen.look(ALL);
  return loading ? undefined : (value ?? NOTHING_CHOSEN);
}

export const onVisibility = (listener: () => void): (() => void) =>
  chosen.watch([ALL], listener);

/** Show or hide these from now on. */
export const show = (kind: SourceKind, ids: string[], shown: boolean): Promise<Visibility> =>
  chosen.change(
    ALL,
    (now) => ({
      ...now,
      [kind]: { ...now[kind], ...Object.fromEntries(ids.map((id) => [id, shown])) },
    }),
    () => hostCall('show', { kind, ids, shown }),
  );

/** Before the host is asked for something that depends on it: it knows then what you
 *  chose last. */
export const visibilityStored = (): Promise<void> => chosen.settled(ALL);

/** Which of `listed` this device shows. */
export function shownIds(
  visibility: Visibility,
  kind: SourceKind,
  listed: readonly ListedSource[],
): Set<string> {
  const rows = listed.map(({ id, read_only }) => ({ id, read_only }));
  return new Set(coreRule('shown_ids', visibility, kind, rows));
}

export function hiddenCalendarsOf({ calendars }: Visibility): Set<string> {
  return new Set(Object.keys(calendars).filter((id) => !calendars[id]));
}

/** Which of `listed` this device shows, for who draws nothing. */
export async function readShownIds(
  kind: SourceKind,
  listed: readonly ListedSource[],
): Promise<Set<string>> {
  await visibilityStored();
  return shownIds(await hostCall('visibility'), kind, listed);
}

/** The calendars this device hides, for who draws nothing. */
export async function readHiddenCalendars(): Promise<Set<string>> {
  await visibilityStored();
  return hiddenCalendarsOf(await hostCall('visibility'));
}

/** `before` where both hold the same: what is keyed on a set then stays as it is. */
export function sameIds<Ids extends ReadonlySet<string>>(before: Ids, now: Ids): Ids {
  const same = before.size === now.size && [...now].every((id) => before.has(id));
  return same ? before : now;
}
