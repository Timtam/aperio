//! Which kinds the connect form writes a row for, what such a row is called,
//! and which rows letting go of a target removes.

use crate::accounts::{Account, LOCAL_ACCOUNT_ID};

/// The kinds [`super::connect`] and [`super::preview_adapter`] accept.
///
/// Listed rather than asked of the plugins: a host's resolver answers for
/// every kind a loaded plugin declares, CalDAV included, and a CalDAV row is
/// not a place to keep a dataset. A kind outside this list is refused with
/// [`super::ConnectError::UnknownKind`] before anything is written.
///
/// `googledrive` is here for the rows devices migrated in August still hold.
/// The Google adapter adopts the kind and opens such a row with its Drive half
/// alone.
pub(super) const SYNC_TARGET_KINDS: &[&str] =
    &["local", "webdav", "sftp", "ftp", "dropbox", "googledrive"];

/// Whether the connect form may write a row of `kind`.
pub(super) fn is_sync_target_kind(kind: &str) -> bool {
    SYNC_TARGET_KINDS.contains(&kind)
}

/// The kinds whose plugin can do nothing but hold a dataset; a test holds
/// this list to the shipped manifests.
///
/// A row of one of these exists to hold a sync target, and nothing else hangs
/// off it. `googledrive` is not here: the Google adapter serves such a row as
/// a full Google account, and after a reconnect it holds calendars too. It
/// also travels, and a delete here would reach no other device; the accounts
/// screen deletes it everywhere.
pub(super) const SYNC_ONLY_KINDS: &[&str] = &["webdav", "sftp", "ftp", "dropbox"];

/// Whether letting go of this row deletes it: a disconnect, or a switch to
/// another target through the connect form. Choosing another account in the
/// sync screen's picker only moves the pointer and lets go of nothing.
///
/// Only a row that holds the target and nothing else. Left behind, it would be
/// a target the user replaced, still in their account list with a live
/// credential. That is a row of a sync-only kind, or a second row the built-in
/// store serves: the August migration wrote one per folder device (kind
/// `local` with an id of its own, or the old `local_folder`), and the built-in
/// store never registers it for calendars.
///
/// Never the built-in store itself: every calendar without a provider hangs off
/// it, and the folder it mirrors into stays for the next time it is chosen.
/// And never any other row. The sync screen can choose an account the user
/// added for its calendars (a Google account syncs as well), and deleting that
/// row would take its calendars, task lists and contacts with it. Stopping the
/// sync must not do that.
pub(super) fn removed_on_release(account: &Account) -> bool {
    if account.id == LOCAL_ACCOUNT_ID {
        return false;
    }
    let kind = account.adapter_kind.as_str();
    SYNC_ONLY_KINDS.contains(&kind) || crate::builtin_adapters::sync_plugin_for(kind).is_some()
}

/// The field a kind names a new row after, under the plugin's own key.
pub(super) fn name_source(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "local" => "remote_root",
        "dropbox" => "base_path",
        "webdav" => "url",
        "sftp" | "ftp" => "host",
        "googledrive" => "folder_name",
        _ => return None,
    })
}

/// Turn the value a kind names itself after into the name the row gets.
pub(super) fn name_from(kind: &str, named_after: Option<String>) -> String {
    match kind {
        "local" => named_after
            .map(|path| last_segment(&path).unwrap_or(path))
            .unwrap_or_else(|| "Sync folder".to_string()),
        "webdav" => named_after
            .map(|url| url_host(&url).unwrap_or(url))
            .unwrap_or_else(|| "WebDAV".to_string()),
        "sftp" => named_after.unwrap_or_else(|| "SFTP".to_string()),
        "ftp" => named_after.unwrap_or_else(|| "FTP".to_string()),
        // The two OAuth services have no host to name, and their folder is
        // usually the provider default, so the service leads and the folder
        // qualifies it where there is one.
        "dropbox" => qualified("Dropbox", named_after),
        "googledrive" => qualified("Google Drive", named_after),
        other => other.to_string(),
    }
}

fn qualified(service: &str, detail: Option<String>) -> String {
    match detail {
        Some(detail) => format!("{service} ({detail})"),
        None => service.to_string(),
    }
}

/// The last component of a path, with either separator: the folder the user
/// picked, rather than the whole route to it.
fn last_segment(path: &str) -> Option<String> {
    path.split(['/', '\\'])
        .map(str::trim)
        .rfind(|part| !part.is_empty())
        .map(str::to_string)
}

/// The `host[:port]` of a URL.
///
/// Hand-rolled rather than pulled in with a URL parser: this decides a display
/// name and nothing else, so being wrong about an exotic input costs a name the
/// user can edit, and `host-core` does not otherwise depend on one. Userinfo is
/// dropped: a name that reads `anna@cloud.example.com` puts an account name in
/// a place people copy out of.
fn url_host(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
        .trim();
    (!host.is_empty()).then(|| host.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name someone can pick out of a list, taken from the target itself.
    #[test]
    fn the_name_says_which_target_this_is() {
        for (kind, value, expected) in [
            ("local", "/srv/aperio/", "aperio"),
            (
                "webdav",
                "https://cloud.example.test/dav/",
                "cloud.example.test",
            ),
            ("sftp", "backup.example.test", "backup.example.test"),
            ("ftp", "ftp.example.test", "ftp.example.test"),
            ("dropbox", "/Apps/Aperio", "Dropbox (/Apps/Aperio)"),
            ("googledrive", "Aperio", "Google Drive (Aperio)"),
        ] {
            assert!(
                name_source(kind).is_some(),
                "{kind} names itself after nothing"
            );
            assert_eq!(name_from(kind, Some(value.to_string())), expected, "{kind}");
        }
        assert_eq!(name_from("dropbox", None), "Dropbox");
    }

    /// Userinfo in a WebDAV URL must not become the account's name: it is the
    /// one part of a URL people are told not to leave lying around.
    #[test]
    fn a_url_name_drops_the_user_and_keeps_the_port() {
        assert_eq!(
            url_host("https://anna:pw@cloud.example.test:8443/dav/"),
            Some("cloud.example.test:8443".to_string()),
        );
        assert_eq!(
            url_host("cloud.example.test/dav"),
            Some("cloud.example.test".into())
        );
        assert_eq!(url_host(""), None);
    }

    fn row(id: &str, kind: &str) -> Account {
        Account {
            id: id.to_string(),
            adapter_kind: crate::accounts::AdapterKind::new(kind),
            display_name: kind.to_string(),
            config_json: "{}".to_string(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    /// Letting go removes a row that holds the target and nothing else.
    #[test]
    fn only_a_sync_only_row_is_removed_on_release() {
        for kind in ["webdav", "sftp", "ftp", "dropbox"] {
            assert!(removed_on_release(&row("a1", kind)), "{kind}");
        }
        // What the August migration left on folder devices.
        assert!(
            removed_on_release(&row("a1", "local")),
            "a second local row"
        );
        assert!(
            removed_on_release(&row("a1", "local_folder")),
            "local_folder"
        );

        assert!(
            !removed_on_release(&row(LOCAL_ACCOUNT_ID, "local")),
            "the built-in store"
        );
        for kind in [
            "googledrive",
            "google",
            "caldav",
            "vikunja",
            "device_calendar",
        ] {
            assert!(!removed_on_release(&row("a1", kind)), "{kind}");
        }
    }
}
