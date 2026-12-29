// What the core answers to a deletion (`remove_event`), for tests of what a frontend makes
// of it. What it asks, and when, is tested where it is decided: in `cal_core::event_removal`
// and `host_core::event_removal`.

import type { EventRemoved, Message, Question, Step } from '@aperio/shared';

/** A message that is said as it stands. */
export const words = (text: string): Message => [{ words: text }];

/** The core says what stands under `key`. */
export const keyed = (key: string): Message => [{ key, slots: {} }];

/** The core asks `text`. `choices`: each id with its label, one that takes something away
 *  behind an exclamation mark. */
export function asks(
  id: string,
  text: string,
  choices: Record<string, string>,
): { step: 'ask' } & Question {
  return {
    step: 'ask',
    id,
    title: words(`${text} (Titel)`),
    text: words(text),
    choices: Object.entries(choices).map(([choice, label]) => ({
      id: choice,
      label: words(label.replace(/^!/, '')),
      destructive: label.startsWith('!'),
    })),
  };
}

export const removed = (said: string, more: Partial<EventRemoved> = {}): Step<EventRemoved> => ({
  step: 'done',
  said: words(said),
  to_send: null,
  series_id: null,
  ...more,
});

/** Nothing is left to ask. */
export const READY: Step<EventRemoved> = { step: 'ready', in_steps: false };

export const refused = (why: string): Step<EventRemoved> => ({ step: 'refused', why: words(why) });
