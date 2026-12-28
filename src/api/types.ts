// The types of what the desktop asks for. All that the host answers is generated
// from Rust and comes through `@aperio/shared`; by hand stands only what the
// desktop's own commands answer (`src-tauri/src/commands/`).

export type * from '@aperio/shared';

export interface CommandError {
  code:
    | 'auth'
    | 'forbidden'
    | 'not_found'
    | 'conflict'
    | 'network'
    | 'protocol'
    | 'invalid_input'
    | 'unsupported'
    | 'internal'
    // Cross-device sync error codes. The Rust
    // side maps `SyncError` variants into these so the frontend can
    // pattern-match on a stable string.
    | 'io'
    // Reconnecting a bring-your-own OAuth account on a device that does not
    // hold its client secret — the dialog asks for the secret and retries.
    | 'client_secret_required'
    // "Re-sync from scratch" on an account with no registered adapter: there
    // is nothing to wipe or fetch, and the honest answer is a refusal that
    // points at reconnecting.
    | 'not_registered'
    | 'encryption_required'
    // A key this device already held, tried against the target's dataset and
    // refused by it. Distinct from `decryption_failed`, which is the same
    // wrongness discovered mid-round, after the choice was already made.
    | 'encryption_key_mismatch'
    | 'decryption_failed'
    | 'schema_too_old'
    // A sync round is running, so "Sync now" started none.
    | 'already_running'
    | 'not_configured'
    // §20 plugin-system surface — `list_plugins` and friends
    // emit these when a plugin is missing from the
    // `PluginManager` or doesn't export a required entry point.
    | 'plugin_missing'
    // `set_plugin_enabled` refuses to disable the sync plugin
    // the user is currently configured to sync with — letting
    // them through would silently break every subsequent sync
    // round.
    | 'active_sync_conflict'
    // `install_plugin_archive` refuses an in-place upgrade
    // when the plugin id is already loaded — v1 needs a
    // restart to swap libraries safely.
    | 'restart_required'
    // §19.5 — `select_sync_account` refuses an account whose protocol pins
    // host keys until this device has confirmed the server's fingerprint.
    // Its own code because the repair is its own gesture: the sync settings
    // offer the trust dialog rather than a message the user cannot act on.
    | 'host_key_not_trusted'
    // The server shows another host key than the confirmed one: the same
    // dialog, with both fingerprints.
    | 'host_key_changed'
    // `group_events` refuses to merge two existing groups. Its own code
    // because the answer is a sentence only the user can act on ("take one of
    // them out first"), not a failure to report.
    | 'event_group_conflict'
    // A group needs at least two events. The UI never sends fewer, so this is
    // a guard rather than a message anyone should meet.
    | 'event_group_too_few';
  message: string;
}

/** Snapshot of one loaded plugin from `list_plugins`. Mirrors
 *  `src-tauri/src/commands/plugins.rs::PluginInfo`. */
export interface PluginInfo {
  id: string;
  name: string;
  version: string;
  capabilities: string[];
  abi_version: number;
  min_app_version: string;
  author: string | null;
  description: string | null;
  has_interactive_auth: boolean;
  has_discover: boolean;
  has_probe_host_key: boolean;
  /** `true` when the plugin is currently routable; `false`
   *  when the user has toggled it off via the Settings panel.
   *  The cdylib stays loaded either way — the host's
   *  PluginManager.get() acts as if a disabled plugin weren't
   *  installed. */
  enabled: boolean;
  /** Where the plugin lives on disk. `"bundled"` plugins ship
   *  with the app and CANNOT be uninstalled; `"user"` plugins
   *  were installed via the §20.7 `.aperio` flow and have an
   *  Uninstall button in the panel. */
  source: 'bundled' | 'user';
}

/** A plugin directory the host's PluginManager refused to
 *  load at startup. Returned by `list_failed_plugins`;
 *  PluginsPanel renders these as the "Konnten nicht geladen
 *  werden"-section so stale community plugins after an
 *  Aperio update aren't invisible to the user. */
export interface FailedPluginInfo {
  plugin_dir: string;
  /** Manifest fields, populated when plugin.json parsed
   *  successfully (most failure modes apart from JSON parse
   *  errors). `null` for parse-time failures — the panel
   *  falls back to `plugin_dir`'s basename. */
  id: string | null;
  name: string | null;
  version: string | null;
  plugin_type: string | null;
  author: string | null;
  reason: FailedPluginReason;
  error_message: string;
}

/** Discriminated reason for the failure. The panel branches
 *  on `kind` to render an actionable hint per type. */
export type FailedPluginReason =
  | { kind: 'abi_mismatch'; host: number; plugin: number }
  | { kind: 'app_too_old'; required: string; running: string }
  | { kind: 'manifest_invalid' }
  | { kind: 'library_load' }
  | { kind: 'other' };

/** A plugin announcement another device has emitted into
 *  the shared Event Log (DESIGN.md §20.8) that THIS device
 *  doesn't have installed locally. Returned by
 *  `list_remote_plugins` + rendered as the "Plugin benötigt"
 *  section in the Settings → Plugins panel. */
export interface RemotePluginAnnouncement {
  id: string;
  /** May be null when the announcement came from a
   *  pre-iteration-21 Aperio (the optional `name` field
   *  wasn't part of the payload back then). */
  name: string | null;
  version: string;
  plugin_type: string | null;
  source: string | null;
  announced_by_device: string;
  /** Resolved name of the announcing device — populated by
   *  the host from meta.json's DeviceRecord. May be `null`
   *  when we haven't yet synced a meta.json that names the
   *  device; the UI falls back to `announced_by_device` in
   *  that case. */
  announced_by_device_name: string | null;
  /** RFC 3339. */
  announced_at: string;
}

/** Preview of a `.aperio` archive's manifest, returned by
 *  `inspect_plugin_archive`. Mirrors
 *  `src-tauri/src/commands/plugins.rs::PluginArchivePreview`. */
export interface PluginArchivePreview {
  id: string;
  name: string;
  version: string;
  capabilities: string[];
  abi_version: number;
  min_app_version: string;
  author: string | null;
  description: string | null;
  /** `true` when a plugin with the same id is already
   *  loaded. The install dialog rephrases itself as an
   *  update prompt + shows the currently-installed version
   *  next to the incoming one. */
  already_installed: boolean;
  /** Currently-installed version, or `null` when
   *  [`Self::already_installed`] is false. */
  installed_version: string | null;
}


// The per-account refresh-error surface: generated from host-core
// (`cache::AccountRefreshErrors`), so Rust and TypeScript cannot drift. A
// surface picks its wording by `cause` and compares by `rank` — the order is
// the core's.
export type { AccountRefreshErrors, ContainerRefreshError } from '@aperio/shared';
