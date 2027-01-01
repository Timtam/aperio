// What you do with an event outside its editor (`host_core::event_actions`,
// `host_core::event_anew` for moving, copying and duplicating it, `host_core::event_drop`
// for dragging it to another time). Deleting one is in `eventRemoval.ts`.

import { acting, type Became } from './acting';
import { offerToSend } from './eventRemoval';
import type { AnewWay } from './generated/AnewWay';
import type { DropPlace } from './generated/DropPlace';
import type { EventBrought } from './generated/EventBrought';
import type { EventToAdd } from './generated/EventToAdd';
import type { EventToBring } from './generated/EventToBring';
import type { EventToDrop } from './generated/EventToDrop';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import {
  isProviderOverride,
  isSeriesOccurrence,
  localTimeZone,
  occurrenceIsoOf,
  seriesIdOf,
} from './recurrence';
import { noteSavedEvent } from './savedEventIds';
import type { Asker, Step } from './steps';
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

export type { AnewWay, DropPlace, EventBrought, EventToBring, EventToDrop };

/** Where an event goes, and what of it. */
export interface Bringing {
  way: AnewWay;
  /** The calendar it goes to; a duplicate stays in its own. */
  into?: string;
  /** The occurrence alone, where it is one, as an event of its own; otherwise the whole
   *  series. */
  onlyThis?: boolean;
}

type Call<T> = () => Promise<Step<T>>;

/** How a frontend shows that it waits, around a call. */
export interface Waits<T> {
  /** While a series is read before it may ask. */
  read(call: Call<T>): ReturnType<Call<T>>;
  /** While it is written, `inSteps` where that can take up to a minute. */
  write(inSteps: boolean, call: Call<T>): ReturnType<Call<T>>;
}

/** Move, copy or duplicate an event; `null` where you did not agree to what that loses. */
export async function bringEvent(
  event: CalendarEvent,
  { way, into, onlyThis }: Bringing,
  t: Translate,
  language: string,
  asker: Asker,
  waits: Waits<EventBrought>,
): Promise<Became<EventBrought> | null> {
  const id = seriesIdOf(event);
  const { calendar_id, title } = event;
  const leaves = onlyThis && isSeriesOccurrence(event);
  const bringing: EventToBring = {
    event_id: id,
    calendar_id,
    title,
    occurrence: leaves ? occurrenceIsoOf(event) : null,
    only_this: leaves,
    way,
    into,
    language,
  };
  const readsSeries = !leaves && (event.recurrence != null || isSeriesOccurrence(event));
  const told = await acting(t, language).asked((said, inSteps) => {
    const call = () => hostCall('bring_event', { event: bringing, said });
    if (said.go) return waits.write(inSteps, call);
    return readsSeries ? waits.read(call) : call();
  }, asker);
  if (way === 'move' && !leaves) noteSavedEvent({ id, calendar_id }, told?.answer?.event);
  return told;
}

/** Take an event to where it was let go; `null` where you left a question about it open: how
 *  much of its series goes along, whether its guests hear of it, what that loses. */
export async function dropEvent(
  event: CalendarEvent,
  to: DropPlace,
  t: Translate,
  language: string,
  asker: Asker,
): Promise<Became<EventBrought> | null> {
  const id = seriesIdOf(event);
  const { calendar_id, title } = event;
  const isOccurrence = isSeriesOccurrence(event);
  const dropping: EventToDrop = {
    event_id: id,
    calendar_id,
    title,
    occurrence: isOccurrence ? occurrenceIsoOf(event) : null,
    to,
    device: localTimeZone(),
    language,
  };
  const told = await acting(t, language).asked(
    (said) => hostCall('drop_event', { event: dropping, said }),
    asker,
  );
  const there = told?.answer?.event;
  // An occurrence that went alone is another event than its series.
  if (!isOccurrence || there?.recurrence != null) noteSavedEvent({ id, calendar_id }, there);
  offerToSend(told?.answer?.to_send ?? []);
  return told;
}
