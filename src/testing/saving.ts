// What the core answers to an event an editor saves (`save_event`) and to the change its other
// copies follow (`carry_change`), for tests of the editors.
// What it asks, writes and says is tested where that is decided: in `cal_core::event_edit`,
// `cal_core::written_anew`, `cal_core::save_question` and `host_core::event_edit`.

import type {
  CalendarEvent,
  ChangeToCarry,
  EditedEvent,
  EventSaved,
  EventToSave,
  EventWritten,
  Question,
  Step,
} from '@aperio/shared';

import { anEvent } from './items';
import { words } from './removals';
import { question, wentOut } from './taskActions';

export { asksFirst } from './taskActions';

/** The event a call hands to the core. */
export const toSave = (payload: unknown) => (payload as { event: EventToSave }).event;

/** It stands, and there is nothing to ask after it. */
export const saved = (payload: unknown, more: Partial<EventSaved> = {}): Step<EventSaved> => ({
  step: 'done',
  said: words(`„${toSave(payload).edited.title}“ gespeichert.`),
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

/** What was written: the event as it was edited, with `more` of what its provider answered. */
export function written(
  payload: unknown,
  part: EventWritten['part'],
  more: Partial<CalendarEvent> = {},
): EventWritten {
  const { opened, edited } = toSave(payload);
  const { title, location, description, start, end, tzid, end_tzid, all_day } = edited;
  const { calendar_id, attendees, by_file, repeat } = edited;
  const stood = opened?.shown ?? null;
  const zones = { tzid: tzid ?? null, end_tzid: end_tzid ?? null };
  const times = { start, end, ...zones, all_day };
  const guests = { attendees, invites_by_file: by_file };
  const recurrence =
    repeat.rrule == null ? null : { rrule: repeat.rrule, exceptions: repeat.exceptions ?? [] };
  const sent = {
    ...(stood ?? anEvent({ id: 'made' })),
    ...{ calendar_id, title, location, description, recurrence, ...times, ...guests },
  };
  const row = { ...sent, ...more };
  return { part, sent, saved: row, stood, occurrence: opened?.occurrence ?? null, head: null };
}

/** Before a save that loses something. */
export const SAVE_LOSES: Question = {
  ...question('save', 'Trotzdem speichern?', 'yes', 'Etwas ginge verloren.'),
  then: { in_steps: false },
};

/** What was saved, in order, without the calls answered with a question. */
export const savedBy = (calls: readonly unknown[][]): EventToSave[] =>
  wentOut(calls, 'save_event').map((payload) => {
    const event = toSave(payload);
    return { ...event, edited: spelledAlike(event.edited) };
  });

/** `event` with its instants spelled as a test spells them: the core gives some without
 *  milliseconds, and reads both. */
export function spelledAlike<T extends Pick<EditedEvent, 'start' | 'end' | 'repeat'>>(event: T): T {
  const { start, end, repeat } = event;
  const at = (instant: string) => new Date(instant).toISOString();
  const occurrence_start = repeat.occurrence_start && at(repeat.occurrence_start);
  return { ...event, start: at(start), end: at(end), repeat: { ...repeat, occurrence_start } };
}

/** What a save gives a frontend to hand on to the other copies. It never looks into it. */
export const CARRY = { language: 'de', made: [] } as unknown as ChangeToCarry;

/** Before the other copies follow a change. */
export const COPIES_FOLLOW: Question = {
  ...question('carry', 'Auch in den anderen Kalendern?', 'yes', '„Privat“ bekommt die Uhrzeit.'),
  then: { in_steps: false },
};
