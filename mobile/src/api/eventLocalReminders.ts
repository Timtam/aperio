import { hostCall, type EventLocalReminders, type HostCalls } from '@aperio/shared';

import { scheduleBackgroundPush } from './syncTriggers';

/** Every row. Small by nature — one per event with a private reminder. */
export const listEventLocalReminders = async (): Promise<EventLocalReminders[]> =>
  hostCall('list_event_local_reminders');

/** Write one event's private reminders. `title`/`startsAt` are the event's
 *  CURRENT signature. An empty list is stored, not deleted. */
export const setEventLocalReminders = async (
  payload: HostCalls['set_event_local_reminders']['arguments'],
): Promise<EventLocalReminders> => {
  const row = await hostCall('set_event_local_reminders', payload);
  // A synced record: push it now rather than at the next periodic round, the
  // way every other mobile mutation does.
  scheduleBackgroundPush();
  return row;
};
