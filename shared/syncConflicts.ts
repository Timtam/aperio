// What two devices changed at once, as both apps show it: the host puts it into words, a
// card for each item (`crates/host-core/src/pending_words/conflicts.rs`).

import type { ConflictCard } from './generated/ConflictCard';
import type { ResolutionChoice } from './generated/ResolutionChoice';
import { hostCall } from './hostCall';
import { localTimeZone } from './recurrence';
import type { Message } from './say';

export type { ConflictCard };
export type { ConflictField } from './generated/ConflictField';

/** What is to be decided. */
export const syncConflicts = (): Promise<ConflictCard[]> =>
  hostCall('sync_conflicts', { device: localTimeZone() });

/** Decides the fields `ids`, all of them the same way; answers what to say of it. */
export const resolveSyncConflicts = (
  ids: number[],
  choice: ResolutionChoice,
): Promise<Message> => hostCall('resolve_sync_conflicts', { ids, choice });

/** The ids of everything on `card`. */
export const fieldIds = (card: ConflictCard): number[] => card.fields.map((field) => field.id);

/** `cards` as they are once the fields `ids` are decided. */
export function stillOpen(cards: readonly ConflictCard[], ids: readonly number[]): ConflictCard[] {
  return cards
    .map((card) => ({ ...card, fields: card.fields.filter((field) => !ids.includes(field.id)) }))
    .filter((card) => card.fields.length > 0);
}
