// How an event repeats while it is edited (`cal_core::event_repeat`).

import { coreRule } from './core';
import { localDateKey, typedDayKey } from './dateKey';
import type {
  EventRepeat,
  EventRepeatChange,
  EventRepeatShown,
  RepeatEndClock,
  RepeatGiven,
  RepeatTakes,
} from './types';

export const eventRepeat = (rrule: string | null, clock: RepeatEndClock | null): EventRepeat =>
  coreRule('event_repeat', rrule, clock);

export const eventRepeatWith = (
  repeat: EventRepeat,
  change: EventRepeatChange,
  given: RepeatGiven,
): EventRepeat => coreRule('event_repeat_with', repeat, change, given);

export const eventRepeatShown = (repeat: EventRepeat, given: RepeatGiven): EventRepeatShown =>
  coreRule('event_repeat_shown', repeat, given);

/** Whether its controls show all of a stored rule. Where they do not, a change saves another
 *  one. */
export const showsWholeRepeat = (rrule: string | null | undefined): boolean =>
  coreRule('event_repeat_is_whole', rrule ?? null);

/** What a repeat is changed on. Until the start is a day it counts from today. */
export const repeatGiven = (
  startDay: string | undefined,
  clock: RepeatEndClock | null,
  takes: RepeatTakes | null | undefined,
): RepeatGiven => ({
  first: typedDayKey(startDay ?? '') ?? localDateKey(new Date()),
  clock,
  ...(takes && { takes }),
});

/**
 * The repeats of one editor that holds the rule alone. A repeat keeps what does not count now,
 * for as long as the rule is the one it wrote.
 */
export function repeatsOfRules() {
  let held: { of: string; repeat: EventRepeat } | null = null;
  const key = (rrule: string | null, clock: RepeatEndClock | null) =>
    JSON.stringify([rrule, clock]);
  return {
    of(rrule: string | null, clock: RepeatEndClock | null): EventRepeat {
      const of = key(rrule, clock);
      if (held?.of !== of) held = { of, repeat: eventRepeat(rrule, clock) };
      return held.repeat;
    },
    with(repeat: EventRepeat, change: EventRepeatChange, given: RepeatGiven): string | null {
      const next = eventRepeatWith(repeat, change, given);
      held = { of: key(next.rrule, given.clock ?? null), repeat: next };
      return next.rrule;
    },
  };
}
