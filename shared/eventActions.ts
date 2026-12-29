// What you do with an event outside its editor (`host_core::event_actions`). Deleting one is
// in `eventRemoval.ts`.

import { acting, type Became } from './acting';
import type { EventToAdd } from './generated/EventToAdd';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import { isProviderOverride, localTimeZone, seriesIdOf } from './recurrence';
import type { CalendarEvent } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** Create an event of a title, a day and a time. It lasts an hour. */
export async function addEvent(
  event: Omit<EventToAdd, 'device'>,
  t: Translate,
  language: string,
): Promise<Became> {
  const adding = hostCall('add_event', { event: { ...event, device: localTimeZone() } });
  const became = await acting(t, language).done(adding);
  if (became.stands !== 'nothing') noteUsed('calendars', event.calendar_id);
  return became;
}

/** Give an event another colour, or none, and where it is an occurrence, its series. */
export function colourEvent(
  event: CalendarEvent,
  label: string | null,
  t: Translate,
  language: string,
): Promise<Became> {
  // An occurrence that was never changed goes by its series.
  const id = isProviderOverride(event) ? event.id : seriesIdOf(event);
  const colouring = { event: { ...event, id }, label };
  return acting(t, language).done(hostCall('colour_event', { colouring }));
}
