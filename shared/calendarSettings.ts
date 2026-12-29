// What you set for one calendar, the sounds you chose, and your signatures.
//
// The host reads and writes them; which keys they are stored under only Rust
// knows. A frontend shows them through one of the three below (`kept.ts`) and
// changes one thing at a time.

import type { CalendarSetting } from './generated/CalendarSetting';
import type { CalendarSettings } from './generated/CalendarSettings';
import type { Signature } from './generated/Signature';
import type { SoundConfig } from './generated/SoundConfig';
import type { SoundOf } from './generated/SoundOf';
import { hostCall } from './hostCall';
import { kept } from './kept';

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

/** Your signatures, under one key. */
export const signatures = kept(() => hostCall('list_signatures'));
export const ALL_SIGNATURES = 'all';

/** Make one; its id is known once it is stored. */
export const addSignature = (name: string, body: string): Promise<Signature[]> =>
  signatures.change(
    ALL_SIGNATURES,
    (now) => now,
    () => hostCall('add_signature', { name, body }),
  );

export const changeSignature = (signature: Signature): Promise<Signature[]> =>
  signatures.change(
    ALL_SIGNATURES,
    (now) => now.map((one) => (one.id === signature.id ? signature : one)),
    () => hostCall('change_signature', { signature }),
  );

/** Delete one, which shows until it is gone: focus is on it. The calendars that had it
 *  start with none. */
export const removeSignature = (id: string): Promise<Signature[]> =>
  signatures.change(
    ALL_SIGNATURES,
    (now) => now,
    () => hostCall('remove_signature', { id }),
  );
