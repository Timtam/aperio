import { hostCall, type EventLocalReminders, type HostCalls } from '@aperio/shared';

/** Every row. Small by nature — one per event with a private reminder. */
export const listEventLocalReminders = async (): Promise<EventLocalReminders[]> =>
  hostCall('list_event_local_reminders');

/** Write one event's private reminders. `title`/`startsAt` are the event's
 *  CURRENT signature. An empty list is stored, not deleted. */
export const setEventLocalReminders = (
  payload: HostCalls['set_event_local_reminders']['arguments'],
): Promise<EventLocalReminders> => hostCall('set_event_local_reminders', payload);
