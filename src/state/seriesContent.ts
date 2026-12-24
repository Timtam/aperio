import type { CalendarEvent, Reminder } from '../api/types';

/** What an event says of itself, apart from when it takes place. */
export type EventContent = Pick<
  CalendarEvent,
  'title' | 'description' | 'location' | 'reminders' | 'attendees'
>;

const text = (value: string | null): string => value?.trim() ?? '';
const asKey = ({ kind, sound }: Reminder): string => JSON.stringify([kind, sound ?? null]);
const reminders = (rows: readonly Reminder[]): string => rows.map(asKey).sort().join();
const people = (rows: readonly string[]): string =>
  rows.map((row) => row.trim().toLowerCase()).sort().join();

/**
 * What a save of the whole series writes where its fields, `typed`, were filled from
 * one `occurrence` a view had expanded: what the user left alone is what the `series`
 * has there, as it was read when the editor opened. Written as the form has it, a save
 * could undo what somebody changed between the view's read and that one. `opened` is the
 * series the save is made from: what the user changed stands there as the form showed
 * it, so that the host sees where somebody else changed the same thing.
 */
export function seriesContent(
  typed: EventContent,
  occurrence: EventContent,
  series: EventContent,
): { write: EventContent; opened: EventContent } {
  const kept = {
    title: text(typed.title) === text(occurrence.title),
    description: text(typed.description) === text(occurrence.description),
    location: text(typed.location) === text(occurrence.location),
    reminders: reminders(typed.reminders) === reminders(occurrence.reminders),
    attendees: people(typed.attendees) === people(occurrence.attendees),
  };
  const over = (form: EventContent): EventContent => ({
    title: (kept.title ? series : form).title,
    description: (kept.description ? series : form).description,
    location: (kept.location ? series : form).location,
    reminders: (kept.reminders ? series : form).reminders,
    attendees: (kept.attendees ? series : form).attendees,
  });
  return { write: over(typed), opened: over(occurrence) };
}
