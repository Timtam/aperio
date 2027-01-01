// What the core answers to an event moved, copied or duplicated (`bring_event`) or dragged to
// another time (`drop_event`), for tests of the surfaces that ask for it. What it asks, writes
// and says is tested where that is decided: in `cal_core::written_anew`,
// `cal_core::event_drop`, `host_core::event_anew` and `host_core::event_drop`.

import type { EventBrought, EventToBring, EventToDrop, Question, Step } from '../index';

import { words } from './removals';
import { question, wentOut } from './taskActions';

export { asksFirst } from './taskActions';

/** It is done, said with `text`. */
export const brought = (text: string, more: Partial<EventBrought> = {}): Step<EventBrought> => ({
  step: 'done',
  said: words(text),
  stands: 'whole',
  event: null,
  to_send: [],
  ...more,
});

/** Before the new event loses something of the old one. Nothing is asked after it. */
export const LOSES: Question = {
  ...question('anew', 'Trotzdem?', 'yes', 'Etwas ginge verloren.'),
  then: { in_steps: false },
};

/** What went to the host to be written, without the calls answered with a question. */
export const broughtBy = (calls: readonly unknown[][]): EventToBring[] =>
  wentOut(calls, 'bring_event').map((asked) => (asked as unknown as { event: EventToBring }).event);

/** The drops that went to the host, without those answered with a question. */
export const droppedBy = (calls: readonly unknown[][]): EventToDrop[] =>
  wentOut(calls, 'drop_event').map((asked) => (asked as unknown as { event: EventToDrop }).event);
