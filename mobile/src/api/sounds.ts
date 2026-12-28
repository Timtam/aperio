// Custom-sound api-client — the content-addressed audio store behind
// SoundSource::Custom (§14.4 / §19.2.2), over the cal-ffi Host. Files live at
// <data_dir>/assets/sounds/<sha256>.<ext> and sync between devices through the
// regular sync round (host-core's DesktopSyncRoundHooks). Bytes never cross the
// bridge — each method returns the on-disk PATH, which the UI plays (expo-audio)
// and the scheduler turns into the Android notification-channel sound.

import { hostCall, type CustomSound } from '@aperio/shared';

export type { CustomSound } from '@aperio/shared';

/** Import an audio file (a local `path`/uri from the document picker) into the
 *  store; returns the imported sound. Rejects (throws) on an unsupported format
 *  or an over-cap size — the validation lives in the shared Rust importer. */
export const importSound = async (path: string): Promise<CustomSound> =>
  hostCall('import_sound', { path });

/** Every custom sound currently in the store. */
export const listCustomSounds = async (): Promise<CustomSound[]> =>
  hostCall('list_custom_sounds');

/** The absolute on-disk path of a custom sound by hash, or null when it isn't
 *  present locally (not yet synced / deleted). */
export const customSoundPath = (sha256: string): Promise<string | null> =>
  hostCall('custom_sound_path', { sha256 });

/** Delete a custom sound from the store by hash (idempotent). Any pref still
 *  referencing it falls back to the system sound at resolve time. */
export const deleteCustomSound = (sha256: string): Promise<void> =>
  hostCall('delete_custom_sound', { sha256 });
