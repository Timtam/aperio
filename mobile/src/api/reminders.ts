// Mobile reminders api-client — JSON passthrough over the cal-ffi Host's
// `upcoming_reminders_json`, which runs the SAME `host_core::reminders`
// enumeration the desktop scheduler uses (one source of truth for what fires
// when). The on-device scheduler turns these into OS local notifications.

import { hostCall, type UpcomingReminder } from '@aperio/shared';

export type { SoundConfig, SoundSource, UpcomingReminder } from '@aperio/shared';

/** Upcoming reminder triggers within `horizonMinutes` from now — local +
 *  external sources, sorted ascending, future-only, deduped. */
export const upcomingReminders = async (
  horizonMinutes: number,
): Promise<UpcomingReminder[]> =>
  hostCall('upcoming_reminders', { horizon_minutes: horizonMinutes });

/** The "on next app start" reminders due at this opening of the app, events
 *  of the hidden calendars left out. They ring now (`trigger_at` is now). */
export const appStartReminders = async (
  hidden: ReadonlySet<string>,
): Promise<UpcomingReminder[]> =>
  hostCall('app_start_reminders', { hidden_calendars: [...hidden] });

/** Remember that these app-start reminders were shown on this device, so no
 *  later opening rings them again. */
export const markAppStartRung = (shown: UpcomingReminder[]): Promise<void> =>
  hostCall('mark_app_start_rung', { rung: shown });
