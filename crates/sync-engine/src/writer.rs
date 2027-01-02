//! Event-log writer for the cross-device sync layer (DESIGN.md §19).
//!
//! Every local mutation that participates in sync funnels through this writer:
//!
//! ```text
//! command                  EventLogWriter            Disk
//!  ───────                   ────────────             ────
//!   update_event ── append(SyncEvent) ──►   send to channel
//!                                            │
//!                                            ▼
//!                                            drain_loop
//!                                            │
//!                                            ▼
//!                                    <data_dir>/sync/log/pending/
//!                                    <session-ts>_<device>.jsonl
//! ```
//!
//! - `append()` is **non-blocking** — it sends the envelope onto a tokio mpsc
//!   and returns. The mutation never waits on disk I/O.
//! - The **background drain task** owns the file handle. One file per app
//!   session, named with the session-start timestamp + device id (matches
//!   `sync_core::LogFileName`).
//! - Files land in `<data_dir>/sync/log/pending/`; a sync adapter moves them
//!   to `log/` after a successful push.
//!
//! Platform-agnostic: it uses `tokio::fs` against an injected `data_dir` and
//! takes the `device_id` + session timestamp as parameters, so the same writer
//! runs on the desktop (Tauri) and on mobile (UniFFI). The device id is loaded
//! from `user_prefs` by the host (a DB concern) and handed in.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use chrono::{DateTime, Utc};
use sync_core::{DeviceId, EventEnvelope, LogFile, LogFileName, RowKey, SyncEvent};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, Notify};
use tracing::{debug, warn};

use crate::{RowWrite, SyncStore};

/// A message on the drain queue: an event to append, a request to roll over
/// to a new session file, or one to answer once everything before it is on
/// disk. Routing the rotation through the same ordered queue as the events
/// guarantees a clean cut: every event enqueued before a `Rotate` lands in
/// the old file, everything after in the new one.
enum DrainMsg {
    /// Boxed because `EventEnvelope` dwarfs the `Rotate` variant; an unboxed
    /// enum would pad every queued event to the larger size.
    Event(Box<EventEnvelope>),
    Rotate {
        new_session_at: DateTime<Utc>,
        /// Replies with the path of the now-closed pre-rotation file so the
        /// caller can delete it once the snapshot covering it has been pushed.
        /// `None` when no rotation happened.
        ack: oneshot::Sender<Option<PathBuf>>,
    },
    /// Answered once every message queued before it is handled and the file
    /// is flushed.
    Flush { ack: oneshot::Sender<()> },
}

/// Handle to the per-process event-log writer.
#[derive(Clone)]
pub struct EventLogWriter {
    device_id: DeviceId,
    /// Sender half of the drain queue. `send` is allocation-only — appending a
    /// mutation event is constant time and never awaits.
    sender: mpsc::UnboundedSender<DrainMsg>,
    /// Optional kick handle the scheduler hands us so we can ping it after
    /// every append. `Option<_>` because tests + the "no scheduler yet"
    /// startup path skip it.
    ///
    /// `Notify::notify_one()` is fire-and-forget — if the scheduler is already
    /// inside a debounce window, the second ping is absorbed and the same
    /// round flushes both edits (the coalescing DESIGN.md §19.8 asks for).
    kick: Option<Arc<Notify>>,
    /// Where this device's own changes advance their row's clock
    /// (`sync_row_clock`, DESIGN-sync-snapshot-coverage.md), so an older
    /// change from another device, arriving late, does not win over them.
    /// Set once the store exists ([`Self::set_row_clock`]); shared by every
    /// clone of the handle.
    row_clock: Arc<OnceLock<Arc<dyn SyncStore>>>,
    /// The time the file the writer appends to is named by: this launch's
    /// boot, then each rotation's. Shared by every clone of the handle.
    session_at: Arc<std::sync::Mutex<DateTime<Utc>>>,
}

impl std::fmt::Debug for EventLogWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventLogWriter")
            .field("device_id", &self.device_id)
            .field("kick", &self.kick.is_some())
            .field("row_clock", &self.row_clock.get().is_some())
            .finish()
    }
}

impl EventLogWriter {
    /// Initialise the writer and spawn its background drain task. The drain
    /// task lives for the process lifetime; on `drop` of the last `Arc` the
    /// sender side closes and the loop exits cleanly.
    ///
    /// **Must be called from within a Tokio runtime context** (it starts the
    /// drain task with `tokio::spawn`). A caller with no ambient runtime — e.g.
    /// a desktop startup path that runs before the event loop — must enter one
    /// first (`Handle::enter`, or wrap the call in `block_on`), or it panics
    /// with "there is no reactor running".
    pub fn spawn(data_dir: PathBuf, device_id: DeviceId) -> Arc<Self> {
        Self::spawn_with_kick(data_dir, device_id, None, Utc::now())
    }

    /// Variant that wires the writer into a scheduler kick channel.
    ///
    /// `session_at` is THIS launch's boot timestamp and names the session's
    /// JSONL file. It MUST be the same instant the orchestrator stores as its
    /// `boot_at`: the orchestrator's empty-stub cleanup deletes pending files
    /// whose session timestamp is `< boot_at`, so a mismatched (earlier)
    /// instant here would let it delete the live session file out from under
    /// the open handle (on Windows `FILE_SHARE_DELETE` → silent event loss).
    /// Sharing one instant makes the comparison `session_at == boot_at` (never
    /// `<`), killing the race.
    ///
    /// Like [`Self::spawn`], **must be called from within a Tokio runtime
    /// context** — it `tokio::spawn`s the drain task.
    pub fn spawn_with_kick(
        data_dir: PathBuf,
        device_id: DeviceId,
        kick: Option<Arc<Notify>>,
        session_at: DateTime<Utc>,
    ) -> Arc<Self> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let writer = Arc::new(Self {
            device_id: device_id.clone(),
            sender,
            kick,
            row_clock: Arc::new(OnceLock::new()),
            session_at: Arc::new(std::sync::Mutex::new(session_at)),
        });
        let pending_dir = data_dir.join("sync").join("log").join("pending");
        tokio::spawn(drain_loop(pending_dir, device_id, session_at, receiver));
        writer
    }

    /// The time the file the writer appends to is named by. A pending file
    /// named before it is finished: nothing appends to it any more.
    pub fn session_at(&self) -> DateTime<Utc> {
        *self.session_at.lock().expect("session_at mutex poison")
    }

    /// Borrow the device id this writer is tagging events with.
    pub fn device_id(&self) -> &DeviceId {
        &self.device_id
    }

    /// Hand the writer the store whose row clocks this device's own changes
    /// advance. Once; a second call is ignored.
    pub fn set_row_clock(&self, store: Arc<dyn SyncStore>) {
        let _ = self.row_clock.set(store);
    }

    /// Queue one [`SyncEvent`] for writing. Returns immediately — the actual
    /// disk write happens in the drain task. A `send` error (only possible if
    /// the drain task has exited, which it doesn't in production) logs a
    /// warning; the mutation itself already succeeded against the store.
    pub fn append(&self, event: SyncEvent) {
        let mut envelope = EventEnvelope::new(self.device_id.clone(), event);
        // This change is the newest its row has seen: an older one from
        // another device, arriving later, must not win over it.
        if let (Some(store), Some(key)) = (self.row_clock.get(), envelope.event.row_key()) {
            // Newer than anything the row has seen, even where this device's
            // clock lags the one that wrote it: stamped older, every other
            // device would skip it for good (review round 2 of #130).
            match store.row_clock(&key) {
                Ok(Some(clock)) if clock.changed >= envelope.timestamp => {
                    envelope.timestamp = clock.changed + chrono::Duration::microseconds(1);
                }
                Ok(_) => {}
                Err(err) => warn!(?err, kind = key.kind, "couldn't read the row's clock"),
            }
            let write = RowWrite::of(&envelope.event);
            if let Err(err) = store.advance_row_clock(&key, envelope.timestamp, write) {
                warn!(?err, kind = key.kind, "couldn't advance the row's clock");
            }
        }
        self.send(envelope);
    }

    /// Queue an event that says again what a row holds, for devices that never heard of it:
    /// dated as the row changed last, or a change they know and this device does not yet would
    /// give way to it. Where nobody knows when that was, every change is newer.
    pub fn repeat(&self, event: SyncEvent) {
        let clock = match (self.row_clock.get(), event.row_key()) {
            (Some(store), Some(key)) => store.row_clock(&key),
            _ => Ok(None),
        };
        let clock = clock.unwrap_or_else(|err| {
            warn!(?err, "couldn't read the row's clock");
            None
        });
        let mut envelope = EventEnvelope::new(self.device_id.clone(), event);
        envelope.timestamp = clock.map_or(DateTime::UNIX_EPOCH, |clock| clock.changed);
        self.send(envelope);
    }

    fn send(&self, envelope: EventEnvelope) {
        if let Err(err) = self.sender.send(DrainMsg::Event(Box::new(envelope))) {
            warn!(?err, "event-log writer channel closed; event lost");
        }
        // Tell the scheduler something happened. Notify is a one-shot latch —
        // extra `notify_one()` calls during a debounce window are absorbed, so
        // bulk operations don't fan out to N pushes.
        if let Some(kick) = &self.kick {
            kick.notify_one();
        }
    }

    /// Remembers that `key` changed just now, without telling anybody.
    pub fn note(&self, key: &RowKey) {
        let Some(store) = self.row_clock.get() else {
            return;
        };
        if let Err(err) = store.advance_row_clock(key, Utc::now(), RowWrite::Whole) {
            warn!(?err, kind = key.kind, "couldn't advance the row's clock");
        }
    }

    /// Roll over to a fresh session file stamped `new_session_at`.
    ///
    /// Flushes + closes the current session file and opens a new one, then
    /// returns the path of the now-closed file so the caller can delete it.
    /// The compactor calls this so a compaction's snapshot makes the closed
    /// file redundant; post-compaction edits land in the newer file.
    ///
    /// Ordered through the same queue as [`append`](Self::append): every event
    /// enqueued before this call lands in the OLD file, everything after in the
    /// new one. Returns `None` when no rotation happened.
    pub async fn rotate(&self, new_session_at: DateTime<Utc>) -> Option<PathBuf> {
        let (ack, rx) = oneshot::channel();
        if self
            .sender
            .send(DrainMsg::Rotate {
                new_session_at,
                ack,
            })
            .is_err()
        {
            warn!("event-log writer channel closed; rotation skipped");
            return None;
        }
        // `Err` here means the drain task dropped the ack without replying (it
        // exited mid-rotation) — treat as "no rotation".
        let closed = rx.await.ok().flatten();
        if closed.is_some() {
            // Only after the swap: until then the old file is the live one.
            *self.session_at.lock().expect("session_at mutex poison") = new_session_at;
        }
        closed
    }

    /// Wait until every event queued before this call is written (or, where
    /// its write failed, dropped) and the file is flushed. Ordered through
    /// the same queue as [`append`](Self::append). `false` when the drain
    /// task has stopped, so nothing queued will be written.
    pub async fn flush(&self) -> bool {
        let (ack, rx) = oneshot::channel();
        if self.sender.send(DrainMsg::Flush { ack }).is_err() {
            return false;
        }
        rx.await.is_ok()
    }
}

/// The drain task. Lives for the process lifetime — exits only when every
/// `EventLogWriter` clone has been dropped and the channel is empty.
async fn drain_loop(
    pending_dir: PathBuf,
    device_id: DeviceId,
    session_at: DateTime<Utc>,
    mut receiver: mpsc::UnboundedReceiver<DrainMsg>,
) {
    if let Err(err) = tokio::fs::create_dir_all(&pending_dir).await {
        warn!(
            path = %pending_dir.display(),
            ?err,
            "failed to create event-log staging directory; sync writes will be lost",
        );
        return;
    }

    // One open file at a time. Starts as this session's file; a `Rotate` swaps
    // it for a fresh one. Naming follows `sync_core::LogFileName` exactly so a
    // sync adapter can pick it up without reformatting.
    let mut path = session_file_path(&pending_dir, &device_id, session_at);
    debug!(path = %path.display(), "event-log writer opening session file");
    let Some(mut file) = open_append(&path).await else {
        return;
    };
    // An append that failed may have left part of its line in the file.
    let mut cut_short = false;

    while let Some(msg) = receiver.recv().await {
        match msg {
            DrainMsg::Event(envelope) => match write_one(&mut file, &envelope, cut_short).await {
                Ok(()) => cut_short = false,
                Err(err) => {
                    cut_short = true;
                    warn!(
                        event_id = %envelope.id,
                        ?err,
                        "failed to write event to log; dropping it",
                    );
                }
            },
            DrainMsg::Rotate {
                new_session_at,
                ack,
            } => {
                // Flush the closing file so its bytes are durable before the
                // caller (the compactor) deletes it.
                if let Err(err) = file.flush().await {
                    warn!(?err, "flush before session rotation failed");
                }
                let new_path = session_file_path(&pending_dir, &device_id, new_session_at);
                match open_append(&new_path).await {
                    Some(new_file) => {
                        let old_path = std::mem::replace(&mut path, new_path);
                        file = new_file;
                        cut_short = false;
                        debug!(
                            old = %old_path.display(),
                            new = %path.display(),
                            "event-log writer rotated session file",
                        );
                        let _ = ack.send(Some(old_path));
                    }
                    None => {
                        // Couldn't open the new file — keep the current one so
                        // events aren't lost; signal "no rotation".
                        let _ = ack.send(None);
                    }
                }
            }
            DrainMsg::Flush { ack } => {
                if let Err(err) = file.flush().await {
                    warn!(?err, "flush on request failed");
                }
                let _ = ack.send(());
            }
        }
    }

    // Channel closed (every writer Arc dropped). Make sure the last batch hit
    // disk before we exit.
    if let Err(err) = file.flush().await {
        warn!(?err, "flush on event-log shutdown failed");
    }
}

/// `<pending_dir>/<session-ts>_<device>.jsonl` — formatted exactly like
/// `sync_core::LogFileName` so a sync adapter can pick it up without
/// reformatting.
fn session_file_path(
    pending_dir: &Path,
    device_id: &DeviceId,
    session_at: DateTime<Utc>,
) -> PathBuf {
    let name = LogFileName::new(session_at, device_id.clone());
    pending_dir.join(name.to_filename())
}

/// Open a session file for append, creating it if absent. `None` on error
/// (logged) — the caller treats that as "writer can't persist".
async fn open_append(path: &Path) -> Option<File> {
    match OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await
    {
        Ok(f) => Some(f),
        Err(err) => {
            warn!(
                path = %path.display(),
                ?err,
                "failed to open event-log file; sync writes will be lost",
            );
            None
        }
    }
}

/// Serialise one envelope and append it as a JSONL line. Flushes after every
/// write — mutations happen at user speed (one at a time, not bursts), so the
/// per-event flush cost is invisible and gives durability across crashes.
/// `after_failure`: the last append failed and may have left part of its
/// line; this one starts on a line of its own, so it is not glued to that
/// half (review round 14 of #130).
async fn write_one(
    file: &mut (impl AsyncWrite + Unpin),
    envelope: &EventEnvelope,
    after_failure: bool,
) -> Result<(), std::io::Error> {
    let mut line = Vec::new();
    if after_failure {
        line.push(b'\n');
    }
    serde_json::to_writer(&mut line, envelope)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    line.push(b'\n');
    file.write_all(&line).await?;
    file.flush().await?;
    Ok(())
}

/// What this device's writer put into a pending file: every line that
/// parses, and whether any did not (review round 14 of #130). Such a line is
/// damage — a crash or a full disk left it half written, at the end or, before
/// this build, with the next line glued to it —, and the lines around it
/// stand. `None` where a line is whole JSON this build cannot read: a newer
/// build's, no damage, and not this build's to drop.
pub fn written_lines(log: &LogFile) -> Option<(Vec<EventEnvelope>, bool)> {
    let text = String::from_utf8_lossy(&log.bytes);
    let mut lines = Vec::new();
    let mut damaged = false;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<EventEnvelope>(trimmed) {
            Ok(envelope) => lines.push(envelope),
            Err(_) if serde_json::from_str::<serde_json::Value>(trimmed).is_ok() => return None,
            Err(_) => damaged = true,
        }
    }
    Some((lines, damaged))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sync_core::{EventPayload, IdPayload};
    use tempfile::TempDir;

    /// The one file the writer staged under `data_dir`.
    fn the_pending_file(data_dir: &Path) -> PathBuf {
        let pending = data_dir.join("sync").join("log").join("pending");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&pending)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        files.pop().unwrap()
    }

    #[tokio::test]
    async fn append_writes_one_jsonl_line_per_event() {
        let tmp = TempDir::new().unwrap();
        let writer = EventLogWriter::spawn(
            tmp.path().to_path_buf(),
            DeviceId::from_string("dev-test".into()),
        );

        writer.append(SyncEvent::EventCreated(EventPayload::new(
            "ev-1".into(),
            serde_json::json!({ "title": "hello" }),
        )));
        writer.append(SyncEvent::EventDeleted(IdPayload { id: "ev-1".into() }));

        assert!(writer.flush().await, "the drain task stopped");
        let text = std::fs::read_to_string(the_pending_file(tmp.path())).unwrap();
        let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 2, "got: {text}");
        assert!(
            lines[0].contains(r#""type":"event.created""#),
            "got: {}",
            lines[0]
        );
        assert!(
            lines[1].contains(r#""type":"event.deleted""#),
            "got: {}",
            lines[1]
        );
    }

    #[tokio::test]
    async fn flush_says_when_nothing_will_be_written() {
        // A staging directory that cannot be made stops the drain task.
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();
        let writer = EventLogWriter::spawn(blocker, DeviceId::from_string("dev-stopped".into()));
        writer.append(SyncEvent::EventDeleted(IdPayload { id: "x".into() }));
        assert!(!writer.flush().await);
    }

    #[tokio::test]
    async fn filename_matches_sync_core_log_file_name_format() {
        let tmp = TempDir::new().unwrap();
        let writer = EventLogWriter::spawn(
            tmp.path().to_path_buf(),
            DeviceId::from_string("dev-format".into()),
        );
        writer.append(SyncEvent::EventDeleted(IdPayload { id: "x".into() }));
        assert!(writer.flush().await, "the drain task stopped");
        let file = the_pending_file(tmp.path());
        let name = file.file_name().unwrap().to_string_lossy();
        let parsed = LogFileName::from_filename(&name).expect("filename parseable");
        assert_eq!(parsed.device_id.as_str(), "dev-format");
    }

    #[tokio::test]
    async fn rotate_closes_old_file_opens_new_and_routes_events_cleanly() {
        use chrono::{TimeZone, Utc};
        let boot = Utc.with_ymd_and_hms(2026, 6, 1, 8, 0, 0).unwrap();
        let cut = Utc.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let tmp = TempDir::new().unwrap();
        let device = DeviceId::from_string("dev-rot".into());
        let writer =
            EventLogWriter::spawn_with_kick(tmp.path().to_path_buf(), device.clone(), None, boot);

        writer.append(SyncEvent::EventDeleted(IdPayload {
            id: "evt-pre-rotation".into(),
        }));
        let old_path = writer
            .rotate(cut)
            .await
            .expect("rotation returns the closed file's path");
        writer.append(SyncEvent::EventDeleted(IdPayload {
            id: "evt-post-rotation".into(),
        }));
        assert!(writer.flush().await, "the drain task stopped");

        let pending = tmp.path().join("sync").join("log").join("pending");
        let new_path = pending.join(LogFileName::new(cut, device.clone()).to_filename());
        let old = std::fs::read_to_string(&old_path).unwrap();
        let new = std::fs::read_to_string(&new_path).unwrap();
        assert!(old.contains("evt-pre-rotation"), "old file: {old}");
        assert!(new.contains("evt-post-rotation"), "new file: {new}");
        assert!(
            !old.contains("evt-post-rotation"),
            "old file leaked the post-rotation event: {old}",
        );
        assert!(
            !new.contains("evt-pre-rotation"),
            "new file leaked the pre-rotation event: {new}",
        );
        assert_ne!(old_path, new_path);
    }

    #[tokio::test]
    async fn own_changes_advance_their_rows_clock_as_they_are_written() {
        // DESIGN-sync-snapshot-coverage.md: this device's own change is the
        // newest its row has seen, so an older one from another device,
        // arriving later, does not win over it.
        let tmp = TempDir::new().unwrap();
        let writer =
            EventLogWriter::spawn(tmp.path().to_path_buf(), DeviceId::from_string("me".into()));
        let store = Arc::new(crate::test_support::FakeStore::default());
        writer.set_row_clock(store.clone());
        let before = Utc::now();
        writer.append(SyncEvent::SettingsUpdated(sync_core::SettingsPayload {
            key: "view.startOnToday".into(),
            value: serde_json::json!(true),
        }));
        let key = sync_core::RowKey {
            kind: "setting",
            id: "view.startOnToday".into(),
        };
        let clock = store.row_clocks.lock().unwrap().get(&key).cloned();
        // A setting is written whole: both times move.
        assert!(
            clock.as_ref().is_some_and(
                |clock| clock.changed >= before && clock.written == Some(clock.changed)
            ),
            "{clock:?}",
        );
    }

    /// Of a row nobody knew a time of, only what was changed has one: that is what the others
    /// hear, and they would go on with an older change of another field.
    #[tokio::test]
    async fn an_edit_dates_what_it_names() {
        let tmp = TempDir::new().unwrap();
        let writer =
            EventLogWriter::spawn(tmp.path().to_path_buf(), DeviceId::from_string("me".into()));
        let store = Arc::new(crate::test_support::FakeStore::default());
        writer.set_row_clock(store.clone());
        let fields = serde_json::json!({ "name": "Work", "hex": "#112233" });
        let renamed = SyncEvent::ColorLabelUpdated(sync_core::EventPayload {
            changed: Some(vec!["name".into()]),
            ..sync_core::EventPayload::new("label".into(), fields)
        });
        let key = renamed.row_key().unwrap();
        writer.append(renamed);
        let clock = store.row_clocks.lock().unwrap().get(&key).cloned().unwrap();
        assert_eq!(clock.time_of("name"), clock.changed);
        assert_eq!(clock.time_of("hex"), DateTime::UNIX_EPOCH);
    }

    #[tokio::test]
    async fn an_own_change_is_newer_than_its_row_even_when_this_clock_lags() {
        // The row's newest change came from a device whose clock runs ahead:
        // stamped with this device's time, this later change would count as
        // older everywhere else.
        let tmp = TempDir::new().unwrap();
        let writer =
            EventLogWriter::spawn(tmp.path().to_path_buf(), DeviceId::from_string("me".into()));
        let store = Arc::new(crate::test_support::FakeStore::default());
        writer.set_row_clock(store.clone());
        let key = sync_core::RowKey {
            kind: "setting",
            id: "view.startOnToday".into(),
        };
        let ahead = Utc::now() + chrono::Duration::minutes(5);
        store
            .advance_row_clock(&key, ahead, RowWrite::Whole)
            .unwrap();
        writer.append(SyncEvent::SettingsUpdated(sync_core::SettingsPayload {
            key: "view.startOnToday".into(),
            value: serde_json::json!(false),
        }));
        let stamped = ahead + chrono::Duration::microseconds(1);
        let clock = store.row_clocks.lock().unwrap().get(&key).cloned().unwrap();
        assert_eq!(clock.changed, stamped);
        // And that is the time the peers read in the file.
        assert!(writer.flush().await, "the drain task stopped");
        let written = std::fs::read(the_pending_file(tmp.path())).unwrap();
        let line = String::from_utf8(written).unwrap();
        let envelope: EventEnvelope = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(envelope.timestamp, stamped);
    }

    /// What a row holds already is told with the time it changed, or as older than any change.
    #[tokio::test]
    async fn what_is_repeated_keeps_its_time() {
        let changed = Utc::now() - chrono::Duration::days(3);
        for at in [None, Some(changed)] {
            let tmp = TempDir::new().unwrap();
            let me = DeviceId::from_string("me".into());
            let writer = EventLogWriter::spawn(tmp.path().to_path_buf(), me);
            let store = Arc::new(crate::test_support::FakeStore::default());
            writer.set_row_clock(store.clone());
            let setting = SyncEvent::SettingsUpdated(sync_core::SettingsPayload {
                key: "view.startOnToday".into(),
                value: serde_json::json!(true),
            });
            if let Some(at) = at {
                let (key, whole) = (setting.row_key().unwrap(), RowWrite::Whole);
                store.advance_row_clock(&key, at, whole).unwrap();
            }
            writer.repeat(setting);
            assert!(writer.flush().await, "the drain task stopped");
            let line = std::fs::read(the_pending_file(tmp.path())).unwrap();
            let told: EventEnvelope = serde_json::from_slice(&line).unwrap();
            assert_eq!(told.timestamp, at.unwrap_or(DateTime::UNIX_EPOCH));
        }
    }

    #[tokio::test]
    async fn session_file_is_named_with_the_injected_boot_instant() {
        use chrono::{TimeZone, Utc};
        let boot = Utc.with_ymd_and_hms(2026, 5, 31, 7, 0, 0).unwrap();
        let tmp = TempDir::new().unwrap();
        let writer = EventLogWriter::spawn_with_kick(
            tmp.path().to_path_buf(),
            DeviceId::from_string("dev-boot".into()),
            None,
            boot,
        );
        writer.append(SyncEvent::EventDeleted(IdPayload { id: "x".into() }));
        assert!(writer.flush().await, "the drain task stopped");
        let file = the_pending_file(tmp.path());
        let parsed = LogFileName::from_filename(&file.file_name().unwrap().to_string_lossy())
            .expect("filename parseable");
        assert_eq!(parsed.timestamp, boot);
    }

    /// Takes `room` more bytes, then fails as a full disk does.
    struct FullDisk {
        written: Vec<u8>,
        room: usize,
    }

    impl AsyncWrite for FullDisk {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            if self.room == 0 {
                return std::task::Poll::Ready(Err(std::io::Error::other("no space left")));
            }
            let taken = buf.len().min(self.room);
            self.written.extend_from_slice(&buf[..taken]);
            self.room -= taken;
            std::task::Poll::Ready(Ok(taken))
        }

        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }

        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    fn deleted(id: &str) -> EventEnvelope {
        EventEnvelope::new(
            DeviceId::from_string("dev-test".into()),
            SyncEvent::EventDeleted(IdPayload { id: id.into() }),
        )
    }

    fn pending(bytes: Vec<u8>) -> LogFile {
        LogFile::new(
            LogFileName::new(chrono::Utc::now(), DeviceId::from_string("dev-test".into())),
            bytes,
        )
    }

    fn ids(lines: &[EventEnvelope]) -> Vec<String> {
        lines
            .iter()
            .map(|envelope| match &envelope.event {
                SyncEvent::EventDeleted(payload) => payload.id.clone(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[tokio::test]
    async fn an_append_after_a_failed_one_starts_on_a_line_of_its_own() {
        // Review round 14 of #130: glued to the half line a full disk left,
        // the next change was lost with it.
        let mut disk = FullDisk {
            written: Vec::new(),
            room: 10,
        };
        assert!(write_one(&mut disk, &deleted("a"), false).await.is_err());
        disk.room = usize::MAX;
        write_one(&mut disk, &deleted("b"), true).await.unwrap();
        write_one(&mut disk, &deleted("c"), false).await.unwrap();

        let (lines, damaged) = written_lines(&pending(disk.written)).unwrap();
        assert_eq!(ids(&lines), ["b", "c"]);
        assert!(damaged);
    }

    #[test]
    fn the_whole_lines_of_a_damaged_file_stand() {
        // Review round 14 of #130: a half line in the middle, and a tail a
        // crash filled with zeros.
        let mut bytes = Vec::new();
        for (id, tail) in [("a", "\n{\"id\":\"half\n"), ("b", "\n\0\0\0")] {
            bytes.extend(serde_json::to_vec(&deleted(id)).unwrap());
            bytes.extend(tail.as_bytes());
        }
        let (lines, damaged) = written_lines(&pending(bytes)).unwrap();
        assert_eq!(ids(&lines), ["a", "b"]);
        assert!(damaged);
        let whole = serde_json::to_vec(&deleted("a")).unwrap();
        let (lines, damaged) = written_lines(&pending(whole)).unwrap();
        assert_eq!(ids(&lines), ["a"]);
        assert!(!damaged);
    }

    #[test]
    fn a_line_of_a_newer_build_is_no_damage() {
        let mut bytes = serde_json::to_vec(&deleted("a")).unwrap();
        bytes.extend(b"\n{\"id\":\"x\",\"type\":\"from.a.newer.build\"}\n");
        assert!(written_lines(&pending(bytes)).is_none());
    }
}
