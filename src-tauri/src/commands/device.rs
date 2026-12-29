//! What this computer knows of itself.

/// The name this computer goes by, to suggest for the list of synced devices.
/// `None` where the system does not say.
#[tauri::command]
pub fn suggested_device_name() -> Option<String> {
    let name = hostname::get().ok()?.into_string().ok()?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}
