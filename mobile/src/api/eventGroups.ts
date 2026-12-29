// The groups of events that mean the same appointment. Nothing here reaches a provider.

import { hostCall } from '@aperio/shared';

/** Dissolve a whole group. The events themselves are untouched. */
export const dissolveEventGroup = (groupId: string): Promise<void> =>
  hostCall('dissolve_event_group', { group_id: groupId });
