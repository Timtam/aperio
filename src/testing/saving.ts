// What the host answers to the form an editor saves (`save_event`) and to the change its other
// copies follow (`carry_change`), for tests of the editors.
// What it asks, writes and says is tested where that is decided: in `cal_core::event_form`,
// `cal_core::save_question` and `host_core::event_edit`.

import type {
  ChangeToCarry,
  EventSaved,
  EventWritten,
  HostCalls,
  Question,
  Step,
} from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import { words } from './removals';
import { question, wentOut } from './taskActions';

export { asksFirst } from './taskActions';

type Save = HostCalls['save_event']['arguments']['save'];

/** The form a call hands to the host. */
export const toSave = (payload: unknown) => (payload as { save: Save }).save;

/** It stands, and there is nothing to ask after it. */
export const saved = (payload: unknown, more: Partial<EventSaved> = {}): Step<EventSaved> => ({
  step: 'done',
  said: words(`${toSave(payload).form.title} gespeichert.`),
  stands: 'whole',
  notice: false,
  may_stand: false,
  written: null,
  carry: null,
  ...more,
});

/** Nothing was written, because of `why`. */
export const notSaved = (why: string, more: Partial<EventSaved> = {}): Step<EventSaved> => ({
  step: 'done',
  said: words(why),
  stands: 'nothing',
  notice: false,
  may_stand: false,
  written: null,
  carry: null,
  ...more,
});

/** `stood` as it was written, with what `change` says. */
export function written(
  stood: CalendarEvent,
  part: EventWritten['part'],
  change: Partial<CalendarEvent> = {},
): EventWritten {
  const saved = { ...stood, ...change };
  return { part, sent: saved, saved, stood, occurrence: null, head: null };
}

/** Before a save that loses something. */
export const SAVE_LOSES: Question = {
  ...question('save', 'Trotzdem speichern?', 'yes', 'Etwas ginge verloren.'),
  then: { in_steps: false },
};

/** What was saved, in order, without the calls answered with a question. */
export const savedBy = (calls: readonly unknown[][]): Save[] =>
  wentOut(calls, 'save_event').map(toSave);

/** What a save gives a frontend to hand on to the other copies. It never looks into it. */
export const CARRY = { language: 'de', made: [] } as unknown as ChangeToCarry;

/** Before the other copies follow a change. */
export const COPIES_FOLLOW: Question = {
  ...question('carry', 'Auch in den anderen Kalendern?', 'yes', '„Privat“ bekommt die Uhrzeit.'),
  then: { in_steps: false },
};
