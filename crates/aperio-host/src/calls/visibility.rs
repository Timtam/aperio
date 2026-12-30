//! What this device shows of your calendars, task lists and address books, and which of
//! them you used last for something new. Every device keeps that for itself.

use cal_core::visibility::{LastUsed, SourceKind, Visibility};
use host_core::db::SharedConn;
use host_core::user_prefs::UserPrefsRepo;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

/// Not among the keys that go to the other devices (`sync_engine::whitelist`).
const KEY: &str = "device.visibility";
pub(super) const LAST_USED: &str = "device.lastUsed";

host_calls! { VisibilityCalls, host;
    /// What you chose to show and to hide on this device.
    Short visibility() -> Visibility = stored(&host.db.shared());
    /// Show or hide these. A hidden calendar rings no more either.
    Short show(kind: SourceKind, ids: Vec<String>, shown: bool) -> Visibility =
        host.show(kind, ids, shown);
    /// Where you put something new last, of each kind.
    Short last_used() -> LastUsed = kept(&host.db.shared(), LAST_USED);
    /// Something new was put there.
    Short used(kind: SourceKind, id: String) -> LastUsed = host.used(kind, id);
}

fn stored(shared: &SharedConn) -> HostResult<Visibility> {
    kept(shared, KEY)
}

/// What is kept under `key`; as if nothing was where it makes no sense.
pub(super) fn kept<T: Default + DeserializeOwned>(shared: &SharedConn, key: &str) -> HostResult<T> {
    let text = UserPrefsRepo::new(shared)
        .get(key)
        .map_err(HostError::internal)?;
    let read = text.map(|text| serde_json::from_str(&text)).transpose();
    Ok(read
        .unwrap_or_else(|err| {
            tracing::warn!(%err, key, "what this device keeps cannot be read");
            None
        })
        .unwrap_or_default())
}

/// The calendars this device hides. None where that cannot be read: a reminder too many is
/// better than one too few.
pub(crate) fn hidden_calendars(shared: &SharedConn) -> std::collections::BTreeSet<String> {
    let read = stored(shared).unwrap_or_else(|err| {
        tracing::warn!(?err, "what this device hides cannot be read");
        Visibility::default()
    });
    read.hidden_calendars()
}

impl Host {
    /// Keep it for this device ([`kept`]).
    pub(super) fn keep(&self, key: &str, what: &impl Serialize) -> HostResult<()> {
        let text = serde_json::to_string(what).map_err(HostError::internal)?;
        self.set_pref(key.to_owned(), Some(text))
    }

    pub(super) fn visibility(&self) -> HostResult<Visibility> {
        stored(&self.db.shared())
    }

    fn show(&self, kind: SourceKind, ids: Vec<String>, shown: bool) -> HostResult<Visibility> {
        let was = self.visibility()?;
        let mut now = was.clone();
        now.set(kind, ids, shown);
        if now != was {
            self.keep(KEY, &now)?;
            if kind == SourceKind::Calendars {
                self.notice.changed();
            }
        }
        Ok(now)
    }

    fn used(&self, kind: SourceKind, id: String) -> HostResult<LastUsed> {
        let mut now: LastUsed = kept(&self.db.shared(), LAST_USED)?;
        if now.0.insert(kind, id.clone()) != Some(id) {
            self.keep(LAST_USED, &now)?;
        }
        Ok(now)
    }
}
