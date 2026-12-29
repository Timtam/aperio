// Where something new goes, and what a form offers for its item (`cal_core::home`). Which
// one you used last, every device keeps for itself.

import { coreRule } from './core';
import type { LastUsed } from './generated/LastUsed';
import { hostCall } from './hostCall';
import { kept } from './kept';
import { settingsSettled } from './settings';
import type { Settings } from './settings';
import { readShownIds, type SourceKind } from './visibility';

export type { LastUsed };

interface Listed {
  id: string;
  read_only: boolean;
}

/** The calendars, the task lists or the address books, as places for an item. */
export interface Homes<H> {
  /** What a form offers, always with the one its item is in. */
  offered(current?: string): H[];
  /** Where something new goes unless you choose, `asked` for by whoever makes it. Before
   *  anything is listed that is where it goes. */
  forNew(asked?: string | null): string | null;
}

export function homesOf<H extends Listed>(
  listed: readonly H[],
  facts: { shown: ReadonlySet<string>; hiddenToo: boolean; lastUsed?: string },
): Homes<H> {
  const rows = listed.map(({ id, read_only }) => ({ id, read_only, shown: facts.shown.has(id) }));
  return {
    offered(current) {
      const ids = new Set(coreRule('homes_offered', rows, facts.hiddenToo, current ?? null));
      return listed.filter(({ id }) => ids.has(id));
    },
    forNew(asked = null) {
      if (listed.length === 0) return asked;
      return coreRule('home_for_new', rows, facts.hiddenToo, asked, facts.lastUsed ?? null);
    },
  };
}

/** Whether the hidden ones are offered too. Of the address books they always are. */
export function offersHidden(settings: Settings, kind: SourceKind): boolean {
  if (kind === 'contacts') return true;
  return kind === 'calendars'
    ? settings.showHiddenCalendarTargets
    : settings.showHiddenTaskListTargets;
}

const ALL = 'all';
const NONE: LastUsed = {};
const used = kept(() => hostCall('last_used'));

/** Where you put something new last, of each kind. */
export const lastUsedNow = (): LastUsed => used.look(ALL).value ?? NONE;

export const onLastUsed = (listener: () => void): (() => void) => used.watch([ALL], listener);

/** Kept from the start of the app, so that whatever opens knows it at once. */
export const keepLastUsed = (): (() => void) => onLastUsed(() => {});

/** Something new was put there. */
export function noteUsed(kind: SourceKind, id: string): void {
  used
    .change(
      ALL,
      (now) => ({ ...now, [kind]: id }),
      () => hostCall('used', { kind, id }),
    )
    .catch((err: unknown) => console.error('what was used last cannot be kept', err));
}

/** Where something new goes, for who draws nothing. */
export async function readHomeForNew(
  kind: SourceKind,
  listed: readonly Listed[],
  asked?: string | null,
): Promise<string | null> {
  const [shown, settings, lastUsed] = await Promise.all([
    readShownIds(kind, listed),
    settingsSettled(),
    hostCall('last_used'),
  ]);
  const facts = { shown, hiddenToo: offersHidden(settings, kind), lastUsed: lastUsed[kind] };
  return homesOf(listed, facts).forNew(asked);
}
