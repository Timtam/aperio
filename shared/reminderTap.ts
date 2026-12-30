/** What a tap on a notification opens, or a row in the list of reminders (DESIGN §14.3).
 *  The rule is the core's (`cal_core::reminder_tap`). */

import { hostCall } from './hostCall';
import type { Tap, TapOpens } from './types';

export const tapOpens = (tap: Tap): Promise<TapOpens> => hostCall('tap_opens', { tap });
