// What you do with an event outside its editor (`host_core::event_actions`). Deleting one is
// in `eventRemoval.ts`.

import { eventWriteErrorMessage } from './eventWriteError';
import type { Stands } from './generated/Stands';
import { hostCall } from './hostCall';
import { isProviderOverride, seriesIdOf } from './recurrence';
import { say } from './say';
import type { CalendarEvent } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** Give an event another colour, or none, and where it is an occurrence, its series. Never
 *  rejects: it says what became of it. */
export async function colourEvent(
  event: CalendarEvent,
  label: string | null,
  t: Translate,
  language: string,
): Promise<{ said: string; stands: Stands }> {
  // An occurrence that was never changed goes by its series.
  const id = isProviderOverride(event) ? event.id : seriesIdOf(event);
  try {
    const colouring = { event: { ...event, id }, label };
    const { said, stands } = await hostCall('colour_event', { colouring });
    return { said: say(said, t, language), stands };
  } catch (err) {
    return { said: eventWriteErrorMessage(err, t), stands: 'nothing' };
  }
}
