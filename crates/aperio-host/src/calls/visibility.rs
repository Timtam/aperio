//! What this device shows of your calendars, task lists and address books. Every device
//! keeps that for itself.

use cal_core::visibility::{SourceKind, Visibility};
use host_core::db::SharedConn;
use host_core::user_prefs::UserPrefsRepo;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

/// Not among the keys that go to the other devices (`sync_engine::whitelist`).
const KEY: &str = "device.visibility";

host_calls! { VisibilityCalls, host;
    /// What you chose to show and to hide on this device.
    Short visibility() -> Visibility = stored(&host.db.shared());
    /// Show or hide these. A hidden calendar rings no more either.
    Short show(kind: SourceKind, ids: Vec<String>, shown: bool) -> Visibility =
        host.show(kind, ids, shown);
}

fn stored(shared: &SharedConn) -> HostResult<Visibility> {
    let text = UserPrefsRepo::new(shared)
        .get(KEY)
        .map_err(HostError::internal)?;
    let read = text.map(|text| serde_json::from_str(&text)).transpose();
    Ok(read
        .unwrap_or_else(|err| {
            tracing::warn!(%err, "what this device hides cannot be read");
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
    pub(super) fn visibility(&self) -> HostResult<Visibility> {
        stored(&self.db.shared())
    }

    fn show(&self, kind: SourceKind, ids: Vec<String>, shown: bool) -> HostResult<Visibility> {
        let was = self.visibility()?;
        let mut now = was.clone();
        now.set(kind, ids, shown);
        if now != was {
            let text = serde_json::to_string(&now).map_err(HostError::internal)?;
            self.set_pref(KEY.to_owned(), Some(text))?;
            if kind == SourceKind::Calendars {
                self.notice.changed();
            }
        }
        Ok(now)
    }
}
