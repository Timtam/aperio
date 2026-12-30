// What you set for one calendar, the sounds you chose, and your signatures.
//
// The host reads and writes them; which keys they are stored under only Rust
// knows. A frontend shows them through one of the three below (`kept.ts`) and
// changes one thing at a time.

import type { CalendarSetting } from './generated/CalendarSetting';
import type { CalendarSettings } from './generated/CalendarSettings';
import type { PlacedReminder } from './generated/PlacedReminder';
import type { Signature } from './generated/Signature';
import type { SoundConfig } from './generated/SoundConfig';
import type { SoundOf } from './generated/SoundOf';
import { hostCall } from './hostCall';
import { kept } from './kept';
import { type Asker, through } from './steps';

export type { CalendarSetting, CalendarSettings, Signature, SoundOf };

/** What is set for a calendar, by its id. */
export const calendarSettings = kept((calendar_id) =>
  hostCall('calendar_settings', { calendar_id }),
);

/** Set one thing of a calendar anew. */
export const setForCalendar = (
  calendar_id: string,
  change: CalendarSetting,
): Promise<CalendarSettings> =>
  calendarSettings.change(
    calendar_id,
    (now) => ({ ...now, [change.set]: change.to }),
    () => hostCall('set_calendar_setting', { calendar_id, change }),
  );

/** Set what a calendar reminds you of. What of it would not arrive is asked about, and
 *  without an answer it stays as it was. */
export const setDefaultReminders = (
  calendar_id: string,
  to: PlacedReminder[],
  asker: Asker,
): Promise<CalendarSettings> =>
  calendarSettings.change(
    calendar_id,
    (now) => ({ ...now, default_reminders: to }),
    async () => {
      const set = await through(
        (answers, go) =>
          hostCall('set_default_reminders', { calendar_id, to, said: { answers, go } }),
        asker,
      );
      if (set?.step !== 'done') return hostCall('calendar_settings', { calendar_id });
      const { step: _, ...settings } = set;
      return settings;
    },
  );

/** What a sound is set for, as a key of [`sounds`]. */
export const soundKey = (of: SoundOf): string => JSON.stringify(of);

/** The sound set for something; `null` where it takes the one of what it belongs to. */
export const sounds = kept((key) =>
  hostCall('sound_of', { sound_of: JSON.parse(key) as SoundOf }),
);

export const setSound = (
  of: SoundOf,
  sound: SoundConfig | null,
): Promise<SoundConfig | null> =>
  sounds.change(
    soundKey(of),
    () => sound,
    () => hostCall('set_sound', { sound_of: of, sound }),
  );

/** Your signatures, under one key; `containerActions` writes them. */
export const signatures = kept(() => hostCall('list_signatures'));
export const ALL_SIGNATURES = 'all';
