//! `SyncAdapter` — the storage-backend trait every sync adapter
//! implements.
//!
//! Adapters carry the on-disk shape from §19.2 to/from a remote
//! storage:
//!
//! ```text
//! sync/
//! ├── log/
//! │   ├── <timestamp>_<device_id>.jsonl
//! │   └── …
//! ├── snapshot.json
//! ├── assets/
//! │   └── sounds/<sha256>.{mp3,wav,…}
//! └── meta.json
//! ```
//!
//! Implementations:
//!
//! - `adapter-local` — local filesystem / NAS mount
//! - `adapter-webdav` — Nextcloud, ownCloud, generic WebDAV
//! - `adapter-sftp` — SFTP over SSH
//! - `adapter-ftp` — FTPS
//! - `adapter-dropbox` — Dropbox API v2
//! - `adapter-google::drive` — Google Drive API v3, the storage role
//!   of the same account that serves its calendars
//!
//! ## Layering: encryption sits ABOVE the adapter
//!
//! The adapter operates on raw bytes. When the user enables E2E
//! (§19.7), the bytes the adapter sees are already
//! AES-256-GCM-encrypted on push and still encrypted on fetch — a
//! decryption wrapper at the command layer is responsible for the
//! conversion. This keeps adapters dumb-and-fast and means new
//! adapters don't have to re-implement the crypto.
//!
//! Two files are explicitly **always unencrypted** even under E2E:
//! `meta.json` (the version/device registry that bootstrapping
//! needs before a password prompt) and any encryption probe blob.
//! Adapters don't know that — they push whatever bytes the layer
//! above hands them.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::SyncResult;
use crate::log::LogFile;
use crate::snapshot::Snapshot;

/// Cursor used by `fetch_new_logs` to ask "give me everything
/// strictly newer than this point". The adapter compares against
/// the encoded timestamp in each log file's name; it does NOT
/// peek inside the bytes.
///
/// Devices remember their cursor between sync runs and bump it
/// after a successful pull so the next run only pulls genuinely
/// new files.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceCursor {
    /// Highest log-file timestamp we've already fetched.
    /// `fetch_new_logs(since)` returns every log whose
    /// `LogFileName.timestamp > since.last_seen_log`.
    pub last_seen_log: DateTime<Utc>,
    /// Device whose log files the adapter should SKIP before even
    /// fetching their bytes. The sync round sets this to the local
    /// device id: its own session files sit above the cursor (the
    /// cursor only advances on FOREIGN logs) and used to be fully
    /// re-downloaded every round just for the orchestrator to discard
    /// them post-fetch. `None` = no exclusion — the compactor's GC
    /// coverage scan and onboarding genuinely want every file.
    /// `serde(default)` keeps the plugin-ABI encoding compatible.
    #[serde(default)]
    pub exclude_device: Option<crate::device::DeviceId>,
    /// Byte lengths of already-APPLIED log files, keyed by filename.
    /// The growth-refetch signal: a peer keeps appending to its live
    /// session file after we first fetched it, but the file's name (and
    /// so its timestamp) never changes — the plain cursor filter would
    /// hide the appended events until the peer rotates its session.
    /// An adapter whose listing carries sizes re-fetches a file that is
    /// AT/BELOW the cursor when its listed size is not the recorded
    /// applied length (per-event idempotency makes the re-apply safe).
    /// One recorded with [`ANY_LEN`] is fetched whatever is listed, and
    /// the only one without listing sizes (append-miss persists there
    /// until rotation).
    /// `serde(default)` keeps the wire compatible.
    #[serde(default)]
    pub known_lengths: Vec<KnownLogLength>,
    /// Fetch a file at/below the cursor that has NO recorded length
    /// (DESIGN-sync-snapshot-coverage.md). The cursor goes by file name, so
    /// a session file a peer wrote offline and pushed late, named before the
    /// cursor, was never fetched by anyone; nor one pushed again after a GC
    /// deleted it. Set only by a device whose applied record is exact —
    /// there re-applying weighs each change against its row. No floor: such
    /// a file can be named below the GC horizon. `false` = the old rule: an
    /// unknown file at/below the cursor is never fetched.
    #[serde(default)]
    pub fetch_unknown: bool,
}

/// Recorded for a log file that is to be fetched once more, whatever size it has. Not 0: a file may
/// well be empty, and stay so.
pub const ANY_LEN: u64 = u64::MAX;

/// One applied-length record for [`DeviceCursor::known_lengths`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnownLogLength {
    /// The log's exact filename (`LogFileName::to_filename`).
    pub name: String,
    /// Bytes of that file this device has fetched AND applied.
    pub len: u64,
}

impl DeviceCursor {
    /// Cursor that asks for "everything" — used by a brand-new
    /// install during onboarding before a snapshot has been
    /// pulled.
    pub fn epoch() -> Self {
        Self {
            last_seen_log: DateTime::<Utc>::MIN_UTC,
            exclude_device: None,
            known_lengths: Vec::new(),
            fetch_unknown: false,
        }
    }

    /// Cursor that asks for the log file `name` alone.
    pub fn only(name: &crate::log::LogFileName) -> Self {
        Self::named([name.to_filename()])
    }

    /// Cursor that asks for the log files of these `names`, whatever they hold.
    pub fn named(names: impl IntoIterator<Item = String>) -> Self {
        let names = names.into_iter();
        Self {
            last_seen_log: DateTime::<Utc>::MAX_UTC,
            known_lengths: names
                .map(|name| KnownLogLength { name, len: ANY_LEN })
                .collect(),
            ..Self::epoch()
        }
    }

    /// Whether a listed log file should be fetched under this cursor:
    /// strictly newer than the horizon and not from the excluded
    /// device. The single filter every adapter's listing loop applies,
    /// so the exclusion semantics can't drift between backends.
    pub fn wants(&self, name: &crate::log::LogFileName) -> bool {
        self.wants_sized(name, &name.to_filename(), None)
    }

    /// Size-aware variant of [`Self::wants`] for adapters whose listing
    /// reports byte sizes: additionally re-fetches a file at/below the
    /// cursor whose listed size is not the recorded applied length: a
    /// peer's live session file gained events, or lost the credentials in
    /// it with the encryption and gained others since. A file with
    /// no recorded length at/below the cursor is fetched only under
    /// [`Self::fetch_unknown`]: without it, it counts as applied before
    /// length tracking existed, and treating "unknown" as grown would
    /// re-download the whole history once per upgrade.
    pub fn wants_sized(
        &self,
        name: &crate::log::LogFileName,
        filename: &str,
        listed_len: Option<u64>,
    ) -> bool {
        if self.exclude_device.as_ref() == Some(&name.device_id) {
            return false;
        }
        if name.timestamp > self.last_seen_log {
            return true;
        }
        let known = self.known_lengths.iter().filter(|it| it.name == filename);
        let mut known = known.map(|it| it.len).peekable();
        if known.peek().is_none() {
            return self.fetch_unknown;
        }
        !known.any(|len| len != ANY_LEN && listed_len.is_none_or(|listed| listed == len))
    }
}

/// The `meta.json` of a dataset that has to be there. Only choosing a place begins a dataset:
/// where one this device syncs through is gone, the folder may only be away, a share that is
/// not mounted or a drive that is not plugged in. Written anew, it would take the changes
/// that are waiting, and no other device would ever see them.
pub async fn dataset_meta(adapter: &dyn SyncAdapter) -> SyncResult<crate::meta::MetaJson> {
    let gone = || crate::SyncError::not_found("there is no meta.json at the sync target");
    adapter.fetch_meta().await?.ok_or_else(gone)
}

/// The storage-backend trait every sync adapter implements.
///
/// Adapters are stateful (they hold connection pools, refresh
/// tokens, etc.) so the trait takes `&self`. Concurrent access is
/// safe — internal mutability lives in `Mutex` / `OnceLock`
/// inside the adapter.
#[async_trait]
pub trait SyncAdapter: Send + Sync {
    /// Quick health check. Used by the settings dialog's "Test
    /// connection" button and by the scheduler before its first
    /// real round-trip after the adapter is reconfigured.
    ///
    /// Should be cheap: a HEAD against the root URL, a SFTP
    /// `realpath` on the home directory, an open-close on a local
    /// path. NOT a full directory listing.
    async fn test_connection(&self) -> SyncResult<()>;

    /// Read `meta.json` from the remote root, parse it, return.
    /// Returns `None` when the file doesn't exist — that's the
    /// "fresh dataset, you're the first device" case the
    /// onboarding flow (§19.11) keys off.
    async fn fetch_meta(&self) -> SyncResult<Option<crate::meta::MetaJson>>;

    /// Write the entire `meta.json` content back atomically. The
    /// adapter is responsible for the write-temp + rename dance
    /// so a half-written meta never wins a race. No backend locks:
    /// where two devices write it at a time, the last write wins,
    /// which the spec tolerates for this file.
    async fn push_meta(&self, meta: &crate::meta::MetaJson) -> SyncResult<()>;

    /// Whether what this adapter encrypts with opens the dataset of `meta`, as far as that says.
    /// Only the encrypting wrapper has anything to check.
    fn check_key(&self, _meta: &crate::meta::MetaJson) -> SyncResult<()> {
        Ok(())
    }

    /// What this adapter writes through, where it is the encrypting wrapper.
    fn unwrapped(&self) -> Option<Arc<dyn SyncAdapter>> {
        None
    }

    /// Enumerate log files newer than `since`. The return order
    /// MAY be chronological (some backends already sort) but the
    /// caller treats it as unordered — applier sorts by
    /// timestamp + id before replay.
    ///
    /// Returns `Vec<LogFile>` with the actual bytes loaded. For
    /// large backlogs, the caller will set a sensible cursor
    /// (e.g. only fetch the last 90 days when bootstrapping) so
    /// the adapter doesn't have to stream.
    async fn fetch_new_logs(&self, since: &DeviceCursor) -> SyncResult<Vec<LogFile>>;

    /// Upload one log file. The adapter writes it to
    /// `sync/log/<filename>` exactly. Idempotent: if a file by
    /// that name already exists, return Ok — log filenames are
    /// timestamp + device id, collisions only happen on retries.
    async fn push_log(&self, log: &LogFile) -> SyncResult<()>;

    /// Read `snapshot.json` from the remote, decode, return.
    /// `Ok(None)` when there isn't one yet (brand-new dataset
    /// before the first compaction).
    async fn fetch_snapshot(&self) -> SyncResult<Option<Snapshot>>;

    /// Atomically replace the remote snapshot. Same write-temp +
    /// rename pattern as `push_meta`. After this lands, the
    /// caller updates `meta.json.snapshot_timestamp` to match.
    async fn push_snapshot(&self, snapshot: &Snapshot) -> SyncResult<()>;

    /// Delete a log file that's been folded into the snapshot
    /// and is older than every device's cursor. The caller
    /// computes the list and issues one delete per file; we
    /// don't expose a bulk-delete because some backends don't
    /// implement it natively and the per-file pattern is
    /// universal.
    async fn delete_log(&self, name: &crate::log::LogFileName) -> SyncResult<()>;

    /// The names of every log file on the remote, whatever they hold — for
    /// "Neu beginnen", which deletes them all (DESIGN-sync-snapshot-coverage.md).
    /// The default fetches every file and keeps the names; a wrapper that
    /// transforms contents passes this through, so a file it cannot read
    /// (another dataset's key) is still named.
    async fn list_log_names(&self) -> SyncResult<Vec<crate::log::LogFileName>> {
        Ok(self
            .fetch_new_logs(&DeviceCursor::epoch())
            .await?
            .into_iter()
            .map(|log| log.name)
            .collect())
    }

    /// Upload a binary asset (sound file). Keyed by its sha256
    /// hash so the adapter writes to
    /// `assets/sounds/<hash>.<ext>`. One that is there already is
    /// written over: it may be in the form from before the
    /// encryption of the dataset was switched.
    async fn push_sound_asset(&self, hash: &str, extension: &str, bytes: &[u8]) -> SyncResult<()>;

    /// Fetch a sound file by hash. `Ok(None)` when missing —
    /// callers fall back to silence for that particular sound
    /// reference without erroring the whole sync.
    async fn fetch_sound_asset(&self, hash: &str, extension: &str) -> SyncResult<Option<Vec<u8>>>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::DeviceId;
    use crate::log::LogFileName;
    use chrono::TimeZone;

    fn name(ts_secs: i64, device: &str) -> LogFileName {
        LogFileName {
            timestamp: Utc.timestamp_opt(ts_secs, 0).unwrap(),
            device_id: DeviceId::from_string(device.into()),
        }
    }

    #[test]
    fn wants_applies_cursor_and_exclusion() {
        let cursor = DeviceCursor {
            last_seen_log: Utc.timestamp_opt(1_000, 0).unwrap(),
            exclude_device: Some(DeviceId::from_string("me".into())),
            known_lengths: Vec::new(),
            fetch_unknown: false,
        };
        // Newer + foreign → fetch.
        assert!(cursor.wants(&name(2_000, "peer")));
        // Newer but OWN → skipped at the listing stage (the round used to
        // download these in full just to discard them post-fetch).
        assert!(!cursor.wants(&name(2_000, "me")));
        // Older foreign → skipped by the horizon.
        assert!(!cursor.wants(&name(500, "peer")));
        // No exclusion (compactor GC scan) → own files still fetched.
        let epoch = DeviceCursor::epoch();
        assert!(epoch.wants(&name(2_000, "me")));
    }

    #[test]
    fn an_unknown_file_below_the_cursor_is_fetched_on_an_exact_device() {
        // DESIGN-sync-snapshot-coverage.md: a peer's session pushed late,
        // named before the cursor, with no recorded length.
        let cursor = DeviceCursor {
            last_seen_log: Utc.timestamp_opt(5_000, 0).unwrap(),
            exclude_device: Some(DeviceId::from_string("me".into())),
            known_lengths: vec![KnownLogLength {
                name: "known.jsonl".into(),
                len: 100,
            }],
            fetch_unknown: true,
        };
        let late = name(3_000, "peer");
        assert!(cursor.wants_sized(&late, "late.jsonl", Some(10)));
        assert!(
            cursor.wants_sized(&late, "late.jsonl", None),
            "no size needed to be unknown"
        );
        assert!(cursor.wants(&late));
        // No floor: pushed again after a GC, named below its horizon.
        assert!(cursor.wants_sized(&name(999, "peer"), "old.jsonl", Some(10)));
        // Known and unchanged: still skipped.
        assert!(!cursor.wants_sized(&late, "known.jsonl", Some(100)));
        // Own: still excluded.
        assert!(!cursor.wants_sized(&name(3_000, "me"), "own.jsonl", Some(10)));
        // Not exact: the old rule.
        let legacy = DeviceCursor {
            fetch_unknown: false,
            ..cursor
        };
        assert!(!legacy.wants_sized(&late, "late.jsonl", Some(10)));
    }

    #[test]
    fn wants_sized_refetches_changed_files_only() {
        let file = name(1_000, "peer");
        let filename = "the-file.jsonl";
        let cursor = DeviceCursor {
            // Cursor AT the file's timestamp — the plain filter skips it.
            last_seen_log: Utc.timestamp_opt(1_000, 0).unwrap(),
            exclude_device: Some(DeviceId::from_string("me".into())),
            known_lengths: vec![KnownLogLength {
                name: filename.into(),
                len: 100,
            }],
            fetch_unknown: false,
        };
        // Listed size grew past the applied length → refetch.
        assert!(cursor.wants_sized(&file, filename, Some(150)));
        // Unchanged → skip.
        assert!(!cursor.wants_sized(&file, filename, Some(100)));
        // It lost what was no longer to stand in it, and may have gained since → refetch.
        assert!(cursor.wants_sized(&file, filename, Some(90)));
        // No listed size (server omits it) → skip, plain semantics, but for a file that is
        // asked for by name.
        assert!(!cursor.wants_sized(&file, filename, None));
        let asked = DeviceCursor::only(&file);
        let sent = serde_json::to_string(&asked).unwrap();
        assert_eq!(serde_json::from_str::<DeviceCursor>(&sent).unwrap(), asked);
        for listed in [None, Some(150)] {
            assert!(asked.wants_sized(&file, &file.to_filename(), listed));
            let other = name(2_000, "peer");
            assert!(!asked.wants_sized(&other, &other.to_filename(), listed));
        }
        // One that was empty is as good as any other until it grows.
        let empty = DeviceCursor {
            known_lengths: vec![KnownLogLength {
                name: filename.into(),
                len: 0,
            }],
            ..cursor.clone()
        };
        assert!(!empty.wants_sized(&file, filename, Some(0)));
        assert!(empty.wants_sized(&file, filename, Some(1)));
        // Unknown filename (applied before tracking) → never refetched.
        assert!(!cursor.wants_sized(&file, "other.jsonl", Some(9_999)));
        // Own file → excluded even when grown.
        let own = name(1_000, "me");
        let own_cursor = DeviceCursor {
            known_lengths: vec![KnownLogLength {
                name: "own.jsonl".into(),
                len: 10,
            }],
            ..cursor.clone()
        };
        assert!(!own_cursor.wants_sized(&own, "own.jsonl", Some(20)));
        // Above the cursor → fetched regardless of sizes.
        assert!(cursor.wants_sized(&name(2_000, "peer"), "new.jsonl", None));
    }
}
