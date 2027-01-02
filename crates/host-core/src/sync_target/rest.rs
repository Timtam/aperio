//! What is left in the dataset of the form it had before its encryption was switched (§19.7):
//! files that are still readable, or still encrypted. The switch is one line in `meta.json`. The
//! files follow here, at once and with every round until none is left: another device may have
//! been writing meanwhile, and the storage may withhold one.

use std::collections::BTreeMap;

use serde_json::json;
use sync_core::{
    decrypt, encrypt, DeviceCursor, DeviceId, LogFile, SyncAdapter, SyncError, SyncResult, KEY_LEN,
};
use sync_engine::whitelist::PREF_E2E_REST;
use sync_engine::SecretStore;

use super::build::{e2e_key, forget_e2e_key};
use super::Rewritten;
use crate::credential_sync::{
    e2e_enabled, strip_credential_events, strip_credentials_from_snapshot,
};
use crate::db::SharedConn;
use crate::user_prefs::{UserPrefsRepo, UserPrefsResult};

/// How many files are read once more, and then written, before the next are. A device that writes
/// one of them in between loses what it added, so that is to be a moment.
const AT_ONCE: usize = 16;

/// What the snapshot is called among the files that are left.
const SNAPSHOT: &str = "snapshot.json";

/// Which files are still to be gone over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Rest {
    /// Every one: this device switched the encryption, or went along with one that ended.
    All,
    /// This device's own. What others left readable in an encrypted dataset may be anybody's.
    Own,
    /// These alone. One that did not open, or ended in the middle of a line, with its size: seen
    /// at that again, nobody is writing it.
    Named(BTreeMap<String, Option<u64>>),
}

impl Rest {
    /// What is still to be gone over; none where nothing is.
    pub fn of(prefs: &UserPrefsRepo<'_>) -> UserPrefsResult<Option<Self>> {
        let kept = prefs.get(PREF_E2E_REST)?;
        Ok(kept.map(|kept| match kept.as_str() {
            "own" => Self::Own,
            named => serde_json::from_str(named).map_or(Self::All, Self::Named),
        }))
    }

    pub fn keep(&self, prefs: &UserPrefsRepo<'_>) -> UserPrefsResult<()> {
        let kept = match self {
            Self::All => "all".into(),
            Self::Own => "own".into(),
            Self::Named(names) => json!(names).to_string(),
        };
        prefs.set(PREF_E2E_REST, &kept)
    }
}

/// Goes over what is left, and keeps what still is. Once nothing is left encrypted in a readable
/// dataset, its key goes.
pub(crate) async fn go_over(
    db: &SharedConn,
    secrets: &dyn SecretStore,
    device: &DeviceId,
    adapter: &dyn SyncAdapter,
) -> SyncResult<Rewritten> {
    let failed = |err| SyncError::internal(format!("what is left of the other form: {err}"));
    let prefs = UserPrefsRepo::new(db);
    let Some(rest) = Rest::of(&prefs).map_err(failed)? else {
        return Ok(Rewritten::default());
    };
    let Some(key) = e2e_key(secrets) else {
        // The keychain may be locked for now.
        tracing::warn!("no key at hand for what is left of the other form");
        return Ok(Rewritten::default());
    };
    let unwrapped = adapter.unwrapped();
    let form = Form {
        at: unwrapped.as_deref().unwrap_or(adapter),
        key: &key,
        encrypted: e2e_enabled(db),
        device,
    };
    let (done, left) = form.brought(&rest).await?;
    tracing::info!(?done, ?left, "went over what was left of the other form");
    match left {
        Some(left) => left.keep(&prefs).map_err(failed)?,
        None => {
            prefs.delete(PREF_E2E_REST).map_err(failed)?;
            if !form.encrypted {
                forget_e2e_key(secrets);
            }
        }
    }
    Ok(done)
}

/// Writes the snapshot over in the form the dataset gets, and answers whether it was in the
/// other one.
pub(super) async fn bring_snapshot(
    at: &dyn SyncAdapter,
    key: &[u8; KEY_LEN],
    encrypted: bool,
) -> SyncResult<bool> {
    let Some(snapshot) = at.fetch_snapshot().await? else {
        return Ok(false);
    };
    if snapshot.is_sealed() == encrypted {
        return Ok(false);
    }
    let brought = match encrypted {
        true => snapshot.seal(key)?,
        false => {
            let mut opened = snapshot.unseal(key)?;
            strip_credentials_from_snapshot(&mut opened);
            opened
        }
    };
    at.push_snapshot(&brought).await?;
    Ok(true)
}

/// The form every file of a dataset is to have.
struct Form<'a> {
    /// The place without its encryption.
    at: &'a dyn SyncAdapter,
    key: &'a [u8; KEY_LEN],
    encrypted: bool,
    device: &'a DeviceId,
}

/// What is to become of a file.
enum Becomes {
    /// It stays: it has the form already, or nobody can read it.
    Same,
    Written(LogFile),
    /// Not to be said yet; with the size it was seen at, where it is to be seen at that again.
    Later(Option<u64>),
}

impl Form<'_> {
    /// Brings what is left into this form, and answers what still is.
    async fn brought(&self, rest: &Rest) -> SyncResult<(Rewritten, Option<Rest>)> {
        let mut done = Rewritten::default();
        let mut left = BTreeMap::new();
        let seen = match rest {
            Rest::Named(seen) => seen.clone(),
            _ => self.in_the_other(rest).await?,
        };
        let names: Vec<&String> = seen.keys().filter(|name| *name != SNAPSHOT).collect();
        for names in names.chunks(AT_ONCE) {
            let cursor = DeviceCursor::named(names.iter().map(|name| (*name).clone()));
            for log in self.at.fetch_new_logs(&cursor).await? {
                let name = log.name.to_filename();
                let Some(seen) = seen.get(&name) else {
                    continue;
                };
                match self.of(&log, *seen) {
                    Becomes::Same => {}
                    Becomes::Later(size) => {
                        left.insert(name, size);
                    }
                    Becomes::Written(log) => match self.at.push_log(&log).await {
                        Ok(()) => done.logs_rewritten += 1,
                        Err(err) => {
                            self.passed_over(&name, err)?;
                            left.insert(name, None);
                        }
                    },
                }
            }
        }
        if *rest == Rest::All || seen.contains_key(SNAPSHOT) {
            match bring_snapshot(self.at, self.key, self.encrypted).await {
                Ok(rewritten) => done.snapshot_rewritten = rewritten,
                // Nothing reads it, before or after.
                Err(err @ SyncError::DecryptionFailed(_)) => {
                    tracing::warn!(%err, "the snapshot stays as it is");
                }
                Err(err) => {
                    self.passed_over(SNAPSHOT, err)?;
                    left.insert(SNAPSHOT.into(), None);
                }
            }
        }
        let left = match (done == Rewritten::default(), left.is_empty()) {
            // Whoever wrote these may still be writing.
            (false, _) => Some(rest.clone()),
            (true, false) => Some(Rest::Named(left)),
            (true, true) => None,
        };
        Ok((done, left))
    }

    /// The files that do not have this form.
    async fn in_the_other(&self, rest: &Rest) -> SyncResult<BTreeMap<String, Option<u64>>> {
        let logs = self.at.fetch_new_logs(&DeviceCursor::epoch()).await?;
        let logs = logs.iter().filter(|log| {
            (*rest == Rest::All || log.name.device_id == *self.device)
                && !matches!(self.of(log, None), Becomes::Same)
        });
        Ok(logs.map(|log| (log.name.to_filename(), None)).collect())
    }

    /// A file that cannot be written waits; where the storage cannot be reached, nothing can.
    fn passed_over(&self, name: &str, err: SyncError) -> SyncResult<()> {
        match err {
            SyncError::Forbidden(_)
            | SyncError::Protocol(_)
            | SyncError::Io(_)
            | SyncError::Internal(_) => {
                tracing::warn!(%name, %err, "a file keeps the form it had for now");
                Ok(())
            }
            err => Err(err),
        }
    }

    /// What is to become of `log`, which was `seen` at a size before.
    fn of(&self, log: &LogFile, seen: Option<u64>) -> Becomes {
        if log.unread.is_some() {
            return Becomes::Later(None);
        }
        let size = log.size();
        let rests = seen == Some(size);
        let named = |bytes| LogFile::new(log.name.clone(), bytes);
        match (decrypt(self.key, &log.bytes), self.encrypted) {
            (Ok(_), true) => Becomes::Same,
            // The secrets in it stay in the keychains. What cannot be read through, for it is a
            // newer version's, may hold one.
            (Ok(opened), false) => match strip_credential_events(&named(opened)) {
                Ok(log) => Becomes::Written(log),
                Err(_) => Becomes::Later(None),
            },
            (Err(_), true) if !is_readable(log) => Becomes::Same,
            (Err(_), true) if log.is_torn() && !rests => Becomes::Later(Some(size)),
            (Err(_), true) => match encrypt(self.key, &log.bytes) {
                Ok(bytes) => Becomes::Written(named(bytes)),
                Err(_) => Becomes::Later(None),
            },
            // Of another key, or only half of it was there.
            (Err(_), false) if !is_readable(log) && !rests => Becomes::Later(Some(size)),
            (Err(_), false) => Becomes::Same,
        }
    }
}

/// Whether anybody can read `log`, this version of Aperio or not.
fn is_readable(log: &LogFile) -> bool {
    let text = std::str::from_utf8(&log.bytes).map(str::trim_start);
    text.is_ok_and(|text| text.is_empty() || text.starts_with('{'))
}

#[cfg(test)]
#[path = "rest_tests.rs"]
mod tests;
