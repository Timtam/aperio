//! Whether this device may go on with the dataset at the sync target (DESIGN.md §19.11): only
//! with the one it joined or began, and encrypted as that is. Asked before anything is read or
//! written there. What is pending stays pending until then.

use sync_core::{DeviceId, MetaJson, SyncAdapter, SyncError, SyncResult};

use crate::{StoreError, SyncStore};

/// `user_prefs` key for the dataset this device syncs with ([`MetaJson::dataset_id`]). For this
/// device alone.
pub const SYNC_DATASET_PREF_KEY: &str = "sync.dataset";

/// Held instead of an id by a device whose own dataset has none yet, once it turned to another
/// one: that got a record of the device, and may keep it where the join is taken back.
pub const WITHOUT_ID: &str = "";

/// Whether the dataset of `meta` is the one this `device` `held` so far. One from before
/// datasets had an id got its own since, and has a record of the device; one begun anew has none.
/// An id that is missing in one of this format an older build took out.
pub fn is_own_dataset(held: Option<&str>, meta: &MetaJson, device: &DeviceId) -> bool {
    let is_listed = || meta.device(device).is_some();
    match (held, meta.dataset_id.as_deref()) {
        (None, Some(_)) => is_listed(),
        (None | Some(WITHOUT_ID), None) => true,
        (Some(_), None) => meta.schema_version >= sync_core::SCHEMA_VERSION && is_listed(),
        (Some(held), Some(id)) => held == id,
    }
}

/// Refuses another dataset than that of this `device`.
pub(crate) fn same_dataset(
    store: &dyn SyncStore,
    device: &DeviceId,
    meta: &MetaJson,
) -> SyncResult<()> {
    let backend = |err: StoreError| SyncError::internal(err.to_string());
    let held = store.get_pref(SYNC_DATASET_PREF_KEY).map_err(backend)?;
    if !is_own_dataset(held.as_deref(), meta, device) {
        return Err(SyncError::OtherDataset);
    }
    match (&meta.dataset_id, held.as_deref()) {
        (Some(id), None) => store.set_pref(SYNC_DATASET_PREF_KEY, id).map_err(backend),
        // Back at the one without an id, which may get one now.
        (None, Some(WITHOUT_ID)) => store.delete_pref(SYNC_DATASET_PREF_KEY).map_err(backend),
        _ => Ok(()),
    }
}

/// Refuses a dataset that is encrypted otherwise than this device encrypts (§19.7): one side's
/// files would be rubbish to the other, or readable where nothing should be.
pub(crate) fn same_encryption(
    store: &dyn SyncStore,
    adapter: &dyn SyncAdapter,
    meta: &MetaJson,
) -> SyncResult<()> {
    match (meta.e2e_enabled, store.e2e_enabled()) {
        (true, false) => Err(SyncError::EncryptionRequired),
        (false, true) => Err(SyncError::EncryptionOff),
        (true, true) => adapter.check_key(meta),
        (false, false) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{unnamed_meta, FakeStore};
    use sync_core::DeviceRecord;

    fn listed(mut meta: MetaJson, device: &DeviceId) -> MetaJson {
        let record = serde_json::json!({
            "last_seen_log": "2027-01-02T10:00:00Z",
            "app_version": "1.0.0",
        });
        let record: DeviceRecord = serde_json::from_value(record).unwrap();
        meta.upsert_device(device, record);
        meta
    }

    #[test]
    fn a_dataset_is_known_by_its_id() {
        let device = DeviceId::from_string("dev-a".into());
        let [meta, anew] = [(); 2].map(|()| MetaJson::fresh("1.0.0"));
        let id = meta.dataset_id.clone().unwrap();
        let mut old = unnamed_meta("1.0.0");
        old.schema_version = sync_core::SCHEMA_VERSION - 1;
        let is_own = |held: Option<&str>, meta: &MetaJson| is_own_dataset(held, meta, &device);

        // Whether the device is listed does not matter: another one may have struck it off.
        assert!(is_own(Some(&id), &meta));
        assert!(!is_own(Some(&id), &listed(anew.clone(), &device)));
        assert!(!is_own(Some(&id), &listed(old.clone(), &device)));
        // One from before gets its id while this device is in it.
        assert!(is_own(None, &old));
        assert!(is_own(None, &listed(meta, &device)));
        assert!(!is_own(None, &anew));
        // Another one this device turned to has a record of it, and is not its own for that.
        assert!(is_own(Some(WITHOUT_ID), &old));
        assert!(!is_own(Some(WITHOUT_ID), &listed(anew, &device)));
    }

    /// A build from before that was at it while the dataset got its id takes that out again.
    #[test]
    fn an_id_that_was_taken_out_comes_back() {
        let device = DeviceId::from_string("dev-a".into());
        let mut meta = listed(MetaJson::fresh("1.0.0"), &device);
        let id = meta.dataset_id.take();
        assert!(is_own_dataset(id.as_deref(), &meta, &device));
        assert!(!meta.has_format());
        meta.take_format("2.0.0", id.as_deref());
        assert_eq!((meta.dataset_id.clone(), meta.has_format()), (id, true));
        assert_eq!(meta.min_app_version, "1.0.0");

        // Whoever turned to another one goes on with the one without an id as before.
        let store = FakeStore::default();
        store.set_pref(SYNC_DATASET_PREF_KEY, WITHOUT_ID).unwrap();
        let old = listed(unnamed_meta("1.0.0"), &device);
        same_dataset(&store, &device, &old).unwrap();
        assert_eq!(store.get_pref(SYNC_DATASET_PREF_KEY).unwrap(), None);
    }

    /// The id is taken over where it is read, and not before: two devices may give one at once.
    #[test]
    fn a_dataset_that_got_its_id_keeps_it() {
        let device = DeviceId::from_string("dev-a".into());
        let store = FakeStore::default();
        let held = || store.get_pref(SYNC_DATASET_PREF_KEY).unwrap();
        let mut meta = listed(unnamed_meta("1.0.0"), &device);
        meta.schema_version = sync_core::SCHEMA_VERSION - 1;
        same_dataset(&store, &device, &meta).unwrap();
        assert_eq!(held(), None);

        meta.take_format("2.0.0", held().as_deref());
        assert_eq!(meta.min_app_version, "2.0.0");
        same_dataset(&store, &device, &meta).unwrap();
        assert_eq!(held(), meta.dataset_id);
        let anew = listed(MetaJson::fresh("2.0.0"), &device);
        let refused = same_dataset(&store, &device, &anew);
        assert!(matches!(refused, Err(SyncError::OtherDataset)));
        assert_eq!(held(), meta.dataset_id);
    }
}
