import { hostCall, type EventLocalReminders } from '@aperio/shared';

/** Every row. Small by nature — one per event with a private reminder. */
export const listEventLocalReminders = async (): Promise<EventLocalReminders[]> =>
  hostCall('list_event_local_reminders');
