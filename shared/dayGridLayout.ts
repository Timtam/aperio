// Where the timed items of a day stand on an hour grid (`cal_core::day_grid`), and how tall
// a block of the plain list is.

import { coreRule } from './core';
import type { DayWindow } from './generated/DayWindow';
import type { GridItem } from './generated/GridItem';
import type { GridSlot } from './generated/GridSlot';

export type { DayWindow, GridItem, GridSlot };

export const MINUTES_PER_DAY = 24 * 60;

/** "HH:MM" for minutes after midnight. */
export function clockText(minutes: number): string {
  const two = (count: number) => String(count).padStart(2, '0');
  return `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`;
}

/** The starts a day window offers, every half hour from 00:00 to 23:30 (24:00
 *  is no start). */
export const DAY_WINDOW_STARTS: readonly number[] = Array.from({ length: 48 }, (_, i) => i * 30);

/** The ends a day window offers, every half hour from 00:30 to 24:00 (00:00 is
 *  no end; 1440 reads as 24:00). */
export const DAY_WINDOW_ENDS: readonly number[] = Array.from(
  { length: 48 },
  (_, i) => (i + 1) * 30,
);

/**
 * The places of `items` on the grid, by their index. `place` says what one takes up; an
 * item for which it says nothing has no place there. Their order stays as it is: it is what
 * a screen reader and the keyboard walk.
 */
export function gridSlots<Item>(
  items: readonly Item[],
  place: (item: Item) => GridItem | null,
  window: DayWindow,
): Map<number, GridSlot> {
  const placed = items.flatMap((item, at) => {
    const takes = place(item);
    return takes === null ? [] : [{ at, takes }];
  });
  if (placed.length === 0) return new Map();
  const slots = coreRule(
    'day_grid',
    placed.map(({ takes }) => takes),
    window,
  );
  return new Map(placed.map(({ at }, nth) => [at, slots[nth]]));
}

/** The minute of the day something dropped on the grid begins; `pointerY` within `canvas`. */
export function dropMinute(
  pointerY: number,
  canvas: { top: number; height: number },
  window: DayWindow,
): number {
  const fraction = canvas.height > 0 ? (pointerY - canvas.top) / canvas.height : 0;
  return coreRule('drop_minute', fraction, window);
}

// ── Compact list view ───────────────────────────────────────────────────────
// The lighter alternative to the hour-grid: a chronological LIST where each
// event block's size still reflects its DURATION (a long meeting reads as a
// bigger block than a short one) — but BOUNDED, so an all-afternoon event
// doesn't dwarf the rest. This returns a unitless size FACTOR; each platform
// multiplies it by its own base unit (em on desktop CSS, px in React Native)
// so the SHAPE of the curve lives in one tested place while the absolute scale
// stays platform-native. Tasks in the list view are sized by EFFORT instead
// (they have no duration), via the existing effort-size classes/styles.

/** Floor factor: events at/under 1 hour share the one-line minimum so a short
 *  event stays legible (and the block height never drops below one line). */
const LIST_BLOCK_MIN_FACTOR = 1;
/** Hard cap so a very long event stays bounded (≈ a 6h+ block). */
const LIST_BLOCK_MAX_FACTOR = 6;

/**
 * Size factor for a list-view event block — roughly the duration in HOURS, so
 * the rendered height reads the duration RATIO at a glance (a 4h event is ≈ 4×
 * a 1h event). Floored at LIST_BLOCK_MIN_FACTOR (events ≤ 1h share the one-line
 * minimum for legibility) and capped at LIST_BLOCK_MAX_FACTOR. A zero/negative/
 * NaN duration (or a point) returns the floor. Multiply by a per-surface
 * one-line base unit to get the (STRICT) block height.
 */
export function eventBlockFactor(durationMin: number): number {
  if (!Number.isFinite(durationMin) || durationMin <= 0) {
    return LIST_BLOCK_MIN_FACTOR;
  }
  const hours = durationMin / 60;
  return Math.min(Math.max(hours, LIST_BLOCK_MIN_FACTOR), LIST_BLOCK_MAX_FACTOR);
}
