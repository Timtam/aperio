// Live Activities for events (DESIGN-live-activities.md) — JSON passthrough
// over the cal-ffi Host's `live_activity_plan_json`. One reminder scan answers
// with BOTH the notification list and the plan, so the two can never disagree
// about which reminders the activity has taken over.

import { hostCall, type LiveActivityAnswer } from '@aperio/shared';

export type { LiveActivityAnswer, PlannedReminder } from '@aperio/shared';

/** The notification list and the Live Activity plan within `horizonMinutes`
 *  from now. `hiddenCalendars` are the calendars hidden on this device: they
 *  open no window (their reminders stay in the list, as everywhere, and the
 *  scheduler filters them as it always has). */
export const liveActivityPlan = async (
  horizonMinutes: number,
  hiddenCalendars: readonly string[],
): Promise<LiveActivityAnswer> =>
  hostCall('live_activity_plan', {
    horizon_minutes: horizonMinutes,
    hidden_calendars: hiddenCalendars,
  });
