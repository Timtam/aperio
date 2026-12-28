//! Contact list and contact commands (DESIGN.md §10).
//!
//! Mirrors the shape of `tasks.rs` / `calendars.rs`:
//!
//!   - The local adapter (`LocalAdapter`) is always available
//!     directly via Tauri State. The default
//!     `local-default-contacts` list is seeded by migration 0007,
//!     so the implicit local-only flow has a destination from
//!     day one.
//!   - External adapters with `ContactsFeature` (still none in
//!     Phase 10a — CardDAV, Google People, MS Graph Contacts
//!     come in 10b+) sit behind the `AdapterRegistry`. Routes
//!     are filled lazily during `list_contact_lists` and
//!     re-resolved per command from the `list_id`.

use cal_core::contact_limits::ContactLoss;
use cal_core::{Contact, ContactPhoto, NewContact};
use serde::Deserialize;
use std::sync::Arc;
use tauri::{AppHandle, State};

use super::reads::read_host;
use super::writes::{contact_writes, containers};
use super::{CommandError, CommandResult};
use crate::contact_sync::{ContactSync, ContactsSyncStatus, PREF_INCLUDE_READ_ONLY_ON_SYNC};
use crate::db::DbHandle;
// The row shape is declared once, in host-core, so the desktop and the mobile
// bridge cannot answer with different fields — see `host_core::wire`.
use host_core::contact_save;
use host_core::wire::ContactListRow;

use crate::registry::LOCAL_ID;
use crate::user_prefs::UserPrefsRepo;

/// Every address book with its account
/// (`host_core::reads::ReadHost::contact_lists`, the phone's
/// `contact_lists_json`).
#[tauri::command]
pub async fn list_contact_lists(app: AppHandle) -> CommandResult<Vec<ContactListRow>> {
    Ok(read_host(&app).contact_lists().await?)
}

/// The contacts of one address book (`host_core::reads::ReadHost::contacts`,
/// the phone's `contacts_json`).
#[tauri::command]
pub async fn get_contacts(app: AppHandle, list_id: String) -> CommandResult<Vec<Contact>> {
    Ok(read_host(&app).contacts(&list_id).await?)
}

/// Contacts of every account that match a query
/// (`host_core::reads::ReadHost::search_contacts`, the phone's
/// `search_contacts_json`). The local store caps its own hits at 50; each
/// provider does what it does.
#[tauri::command]
pub async fn search_contacts(app: AppHandle, query: String) -> CommandResult<Vec<Contact>> {
    Ok(read_host(&app).search_contacts(&query).await?)
}

#[derive(Debug, Deserialize)]
pub struct CreateContactRequest {
    pub list_id: String,
    #[serde(flatten)]
    pub contact: NewContact,
}

/// Create a contact (`host_core::contact_save::create_contact`, the phone's
/// `create_contact_json`).
#[tauri::command]
pub async fn create_contact(
    app: AppHandle,
    request: CreateContactRequest,
) -> CommandResult<Contact> {
    let host = contact_writes(&app);
    Ok(contact_save::create_contact(&host, &request.list_id, request.contact).await?)
}

/// Save an edited contact (`host_core::contact_save::update_contact`, the
/// phone's `update_contact_json`). `before` is the contact as the editor opened it, and
/// `photo` what the save makes of its picture: taken along where the contact is still to be
/// created, `set_contact_photo`'s to write otherwise.
#[tauri::command]
pub async fn update_contact(
    app: AppHandle,
    contact: Contact,
    before: Option<Contact>,
    photo: Option<contact_save::PhotoChange>,
) -> CommandResult<Contact> {
    let host = contact_writes(&app);
    Ok(contact_save::update_contact(&host, contact, before, photo).await?)
}

/// What would be lost of `contact`, saved over `before`, by moving it to its book
/// (`host_core::contact_save::contact_losses`, the phone's `contact_losses_json`).
#[tauri::command]
pub async fn contact_losses(
    app: AppHandle,
    contact: Contact,
    before: Contact,
) -> CommandResult<Vec<ContactLoss>> {
    let host = contact_writes(&app);
    Ok(contact_save::contact_losses(&host, &contact, &before).await?)
}

/// Delete a contact by id (`host_core::contact_save::delete_contact`, the
/// phone's `delete_contact`). The adapters' own call names no book, and the
/// frontend always knows it (it just rendered the row), so `list_id` says whose
/// contact it is; without one it is the local store's. The contact as it is shown
/// where the deletion waits for its provider; `None` once it is gone.
#[tauri::command]
pub async fn delete_contact(
    app: AppHandle,
    id: String,
    list_id: Option<String>,
) -> CommandResult<Option<Contact>> {
    Ok(contact_save::delete_contact(&contact_writes(&app), &id, list_id.as_deref()).await?)
}

#[derive(Debug, Deserialize)]
pub struct CreateContactListRequest {
    pub name: String,
    /// Bind the new address book's color to this color-label id (or
    /// `None` for no color).
    #[serde(default)]
    pub color_label: Option<String>,
}

#[tauri::command]
pub async fn create_contact_list(
    app: AppHandle,
    request: CreateContactListRequest,
) -> CommandResult<ContactListRow> {
    let colour = request.color_label.map(cal_core::ColorLabelId);
    Ok(ContactListRow {
        inner: containers(&app).create_contact_list(&request.name, colour)?,
        account_id: LOCAL_ID.to_string(),
    })
}

#[tauri::command]
pub async fn delete_contact_list(app: AppHandle, id: String) -> CommandResult<()> {
    Ok(containers(&app).delete_contact_list(&id)?)
}

/// Pull the avatar bytes for a contact. Returns `None` when the
/// contact has no photo (a frontend that calls this opportunistically
/// because `has_photo` was true would have surfaced the no-photo
/// placeholder; getting `Ok(None)` keeps it from showing a broken
/// image instead). Read by `host_core::contact_save::contact_photo`.
#[tauri::command]
pub async fn get_contact_photo(
    app: AppHandle,
    id: String,
    list_id: Option<String>,
) -> CommandResult<Option<ContactPhoto>> {
    let host = contact_writes(&app);
    Ok(contact_save::contact_photo(&host, &id, list_id.as_deref()).await?)
}

/// Replace (or set) the contact's avatar
/// (`host_core::contact_save::set_contact_photo`). `photo.data` arrives from the
/// frontend already base64-decoded via the serde shape on `ContactPhoto`.
#[tauri::command]
pub async fn set_contact_photo(
    app: AppHandle,
    id: String,
    list_id: Option<String>,
    photo: ContactPhoto,
) -> CommandResult<()> {
    let host = contact_writes(&app);
    Ok(contact_save::set_contact_photo(&host, &id, list_id.as_deref(), photo).await?)
}

/// Run a contact sync pass on demand — used by the "Refresh"
/// button in the contacts view and the equivalent action in
/// Settings → Kontakte.
///
/// `include_read_only`: explicit per-call override of the
/// read-only-directory toggle. `Some(true)` always pulls the
/// expensive sentinel lists (EWS GAL, Google Other Contacts /
/// Workspace Directory, Graph Suggested People); `Some(false)`
/// always skips them; `None` reads the user's persisted
/// `contacts.includeReadOnlyOnSync` pref so the manual button
/// matches whatever a periodic pass would do. Most callers
/// should pass `None` to keep the behaviour consistent.
///
/// A contacts-only pass of the cache refresher. `true` when it ran
/// within this call, `false` when it waits behind a running pass;
/// `contacts-synced` follows either way.
#[tauri::command]
pub async fn sync_contacts_now(
    contacts: State<'_, Arc<ContactSync>>,
    include_read_only: Option<bool>,
) -> CommandResult<bool> {
    let effective = include_read_only.unwrap_or_else(|| contacts.read_include_read_only_on_sync());
    Ok(contacts.sync_now(effective).await)
}

/// Snapshot the contact sync status — used by the contacts view
/// footer to render "Last synced at …" + the configured interval.
#[tauri::command]
pub async fn get_contacts_sync_status(
    contacts: State<'_, Arc<ContactSync>>,
) -> CommandResult<ContactsSyncStatus> {
    Ok(contacts.status())
}

/// Forget what this device keeps of the external address books, and answer of how many
/// accounts. Backs the "Cache leeren" button in Settings → Kontakte (DESIGN.md §10.6).
#[tauri::command]
pub async fn clear_contacts_cache(app: AppHandle) -> CommandResult<usize> {
    Ok(read_host(&app).clear_contacts().await?)
}

/// Persist the "also pull read-only directories" toggle from
/// Settings → Kontakte. Writes the literal string `"true"` /
/// `"false"` to `user_prefs.contacts.includeReadOnlyOnSync`; the
/// scheduler re-reads on every tick so the new value applies on
/// the next pass without a restart.
///
/// Typed thin wrapper around `set_user_pref` — used in preference
/// to the generic command so the wire shape (a real boolean
/// rather than a string) catches typos at the TypeScript boundary.
#[tauri::command]
pub async fn set_contacts_include_read_only_on_sync(
    db: State<'_, DbHandle>,
    enabled: bool,
) -> CommandResult<()> {
    let shared = db.shared();
    let repo = UserPrefsRepo::new(&shared);
    repo.set(
        PREF_INCLUDE_READ_ONLY_ON_SYNC,
        if enabled { "true" } else { "false" },
    )
    .map_err(|err| CommandError {
        code: "internal",
        message: err.to_string(),
    })?;
    Ok(())
}

/// Clear the avatar without touching any other field
/// (`host_core::contact_save::delete_contact_photo`). Fine for a contact that
/// has none.
#[tauri::command]
pub async fn delete_contact_photo(
    app: AppHandle,
    id: String,
    list_id: Option<String>,
) -> CommandResult<()> {
    let host = contact_writes(&app);
    Ok(contact_save::delete_contact_photo(&host, &id, list_id.as_deref()).await?)
}
