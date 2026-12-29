// Live Activities for events (DESIGN-live-activities.md). One reminder scan
// answers with BOTH the notification list and the plan, so the two can never
// disagree about which reminders the activity has taken over.

import { hostCall, type LiveActivityAnswer } from '@aperio/shared';

export type { LiveActivityAnswer, PlannedReminder } from '@aperio/shared';

/** The notification list and the Live Activity plan within `horizonMinutes`
 *  from now. A calendar this device hides has neither. */
export const liveActivityPlan = (horizonMinutes: number): Promise<LiveActivityAnswer> =>
  hostCall('live_activity_plan', { horizon_minutes: horizonMinutes });
