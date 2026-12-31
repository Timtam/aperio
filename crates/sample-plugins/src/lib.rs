//! Adapters of nobody, for the core's own tests.
//!
//! The adapters people use live in repositories of their own, and the core is tested without
//! them. What it does with an adapter follows from the manifest and from what the plugin
//! answers, so each module here is a whole plugin that stands for one kind of provider. Its
//! manifest is `src/<name>.json`, the kind of its accounts is `<name>`. None reaches a network:
//! where a provider would be asked, nobody is there.

use std::ffi::{c_char, c_void};

use plugin_sdk::cal_core::Error;
use plugin_sdk::plugin_core::ffi::PluginCallResult;
use plugin_sdk::plugin_core::manager::LinkedPlugin;
use plugin_sdk::plugin_core::vtables::SyncVtable;
use plugin_sdk::plugin_core::{OpenInstanceResult, PluginManager, PluginManifest};
use plugin_sdk::{
    cal_error_to_response, guarded, guarded_void, open_instance_with, PluginInstance,
};
use serde_json::Value;

mod sign_in;

/// Every sample.
pub const ALL: [fn() -> LinkedPlugin; 8] = [
    board::linked,
    feed::linked,
    mailbox::linked,
    rooms::linked,
    server::linked,
    storage::linked,
    suite::linked,
    vault::linked,
];

/// An app that has `samples` and nothing else.
pub fn with(samples: &[fn() -> LinkedPlugin]) -> PluginManager {
    let plugins = PluginManager::new(plugin_sdk::cal_core::VERSION);
    for sample in samples {
        learns(&plugins, *sample);
    }
    plugins
}

/// `plugins` has `sample` from now on.
pub fn learns(plugins: &PluginManager, sample: fn() -> LinkedPlugin) {
    plugins.register_linked(sample()).expect("it is taken in");
}

/// The same, once `change` has been at its manifest: for a rule no sample is a case of.
pub fn learns_as(
    plugins: &PluginManager,
    sample: fn() -> LinkedPlugin,
    change: impl FnOnce(&mut Value),
) {
    let mut manifest = serde_json::from_slice(sample().manifest()).expect("it is JSON");
    change(&mut manifest);
    // A manifest is part of the program, so this one lives as long.
    let plugin = sample().saying(manifest.to_string().into_bytes().leak());
    plugins.register_linked(plugin).expect("it is taken in");
}

/// What `sample` says of itself (`server::MANIFEST`).
pub fn manifest(sample: &[u8]) -> PluginManifest {
    PluginManifest::from_bytes(sample).expect("a sample's manifest is read")
}

/// A sample that is opened: what the host said of the account.
struct Opened(Value);

impl Opened {
    fn says(&self, key: &str) -> &str {
        self.0[key].as_str().unwrap_or_default()
    }
}

/// Opens a sample once `takes` has nothing against what it is told.
unsafe fn open_where(
    config: *const c_char,
    takes: impl FnOnce(&Opened) -> Result<(), String>,
) -> OpenInstanceResult {
    open_instance_with(config, |json| {
        let opened = Opened(serde_json::from_str(json).map_err(|err| err.to_string())?);
        takes(&opened).map(|()| opened)
    })
}

unsafe extern "C" fn open(config: *const c_char) -> OpenInstanceResult {
    open_where(config, |_| Ok(()))
}

unsafe extern "C" fn close(handle: *mut c_void) {
    guarded_void("close_instance", || {
        PluginInstance::<Opened>::drop_handle(handle)
    })
}

/// What a provider answers where nobody is there.
unsafe extern "C" fn unreached(_: *mut c_void, _: *const u8, _: usize) -> PluginCallResult {
    guarded(|| cal_error_to_response(Error::unreached("a sample reaches nobody")))
}

/// A place for the dataset where nobody is there.
static PLACE: SyncVtable = SyncVtable {
    fetch_meta: Some(unreached),
    push_meta: Some(unreached),
    fetch_new_logs: Some(unreached),
    push_log: Some(unreached),
    ..SyncVtable::empty()
};

/// Declares the plugin of a module: its id and name, its manifest, its vtable, and what else
/// it exports.
macro_rules! sample {
    ($id:literal, $name:literal, $manifest:literal, open: $open:ident $(, $also:ident)*) => {
        use crate::close;

        pub const MANIFEST: &[u8] = include_bytes!($manifest);

        plugin_sdk::declare_lifecycle! {
            id: $id,
            name: $name,
            version: "0.1.0",
            plugin_type: "adapter",
            vtable: VTABLE,
            open_instance: $open,
            close_instance: close,
        }

        plugin_sdk::declare_linked! {
            manifest: MANIFEST
            $(, $also: yes)*
        }
    };
}

/// A server of the user's own, with a password: calendars, task lists and address books.
pub mod server {
    use plugin_sdk::plugin_core::vtables::*;

    use crate::{open, unreached};

    static CALENDARS: CalendarVtable = CalendarVtable {
        list_calendars: Some(unreached),
        get_events: Some(unreached),
        ..CalendarVtable::empty()
    };
    static TASKS: TasksVtable = TasksVtable {
        list_task_lists: Some(unreached),
        get_tasks: Some(unreached),
        ..TasksVtable::empty()
    };
    static CONTACTS: ContactsVtable = ContactsVtable {
        list_contact_lists: Some(unreached),
        get_contacts: Some(unreached),
        ..ContactsVtable::empty()
    };
    static VTABLE: AdapterVtable = AdapterVtable {
        calendar: &CALENDARS,
        tasks: &TASKS,
        contacts: &CONTACTS,
        ..AdapterVtable::empty()
    };

    sample!("com.aperio.sample-server", "Aperio Sample server", "server.json", open: open);
}

/// Everything of one provider behind one sign-in in the browser, a place for the dataset
/// among it. It took on the accounts of another adapter (`suitedrive`).
pub mod suite {
    use plugin_sdk::plugin_core::vtables::*;
    use plugin_sdk::AuthFailure;

    use crate::{open, unreached, PLACE};

    static CALENDARS: CalendarVtable = CalendarVtable {
        list_calendars: Some(unreached),
        get_events: Some(unreached),
        ..CalendarVtable::empty()
    };
    static TASKS: TasksVtable = TasksVtable {
        list_task_lists: Some(unreached),
        get_tasks: Some(unreached),
        ..TasksVtable::empty()
    };
    static CONTACTS: ContactsVtable = ContactsVtable {
        list_contact_lists: Some(unreached),
        get_contacts: Some(unreached),
        ..ContactsVtable::empty()
    };
    static VTABLE: AdapterVtable = AdapterVtable {
        calendar: &CALENDARS,
        tasks: &TASKS,
        contacts: &CONTACTS,
        sync: &PLACE,
        ..AdapterVtable::empty()
    };

    async fn sign_in(args: String) -> Result<Vec<u8>, AuthFailure> {
        crate::sign_in::answer("suite", &args)
    }

    plugin_sdk::declare_interactive_auth! { handler: sign_in }
    sample!(
        "com.aperio.sample-suite", "Aperio Sample suite", "suite.json",
        open: open, interactive_auth
    );
}

/// A calendar that is only read, and files of its format.
pub mod feed {
    use std::collections::BTreeSet;
    use std::ffi::{c_char, c_void};
    use std::sync::Mutex;

    use plugin_sdk::cal_core::{BusyDetail, BusyReach, Calendar, Error, Event, FileImport};
    use plugin_sdk::plugin_core::ffi::PluginCallResult;
    use plugin_sdk::plugin_core::vtables::*;
    use plugin_sdk::plugin_core::OpenInstanceResult;
    use plugin_sdk::ImportRequest;
    use serde_json::json;

    use crate::{open_where, Opened};

    plugin_sdk::cal_dispatch_helpers!(Opened);

    static BUSY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

    /// From now on the feed at `url` turns every request away for ten minutes, or answers.
    pub fn is_busy(url: &str, busy: bool) {
        let mut all = BUSY.lock().unwrap();
        match busy {
            true => all.insert(url.to_owned()),
            false => all.remove(url),
        };
    }

    /// `T` as the feed answers it: a busy one says how long to wait, one at an `.invalid`
    /// address nobody serves.
    fn answers<T>(feed: &Opened, with: T) -> Result<T, Error> {
        let url = feed.says("feed_url");
        if BUSY.lock().unwrap().contains(url) {
            let wait = std::time::Duration::from_secs(600);
            let (detail, reach) = (BusyDetail::TooManyRequests, BusyReach::Account);
            return Err(Error::provider_busy_waiting(detail, reach, Some(wait)));
        }
        match url.contains(".invalid/") {
            true => Err(Error::unreached("a sample reaches nobody")),
            false => Ok(with),
        }
    }

    unsafe extern "C" fn calendars(h: *mut c_void, _: *const u8, _: usize) -> PluginCallResult {
        dispatch(h, |feed| async move {
            let calendar =
                json!({ "id": feed.says("feed_url"), "name": "Feed", "read_only": true });
            answers::<Vec<Calendar>>(feed, vec![serde_json::from_value(calendar).unwrap()])
        })
    }

    unsafe extern "C" fn events(h: *mut c_void, _: *const u8, _: usize) -> PluginCallResult {
        dispatch(h, |feed| async move { answers::<Vec<Event>>(feed, vec![]) })
    }

    static CALENDARS: CalendarVtable = CalendarVtable {
        list_calendars: Some(calendars),
        get_events: Some(events),
        ..CalendarVtable::empty()
    };
    static VTABLE: AdapterVtable = AdapterVtable {
        calendar: &CALENDARS,
        ..AdapterVtable::empty()
    };

    unsafe extern "C" fn open(config: *const c_char) -> OpenInstanceResult {
        open_where(config, |feed| {
            match feed.says("feed_url").starts_with("http") {
                true => Ok(()),
                false => Err("that is no address".into()),
            }
        })
    }

    /// A file is what is read from it, as JSON (`FileImport`). Any other text is the title of
    /// its one event, but for `broken`, which is none.
    fn import(file: ImportRequest) -> Result<FileImport, String> {
        let text = String::from_utf8(file.content).unwrap_or_default();
        if text == "broken" {
            return Err("not a calendar file".into());
        }
        let read = match text.starts_with('{') {
            true => serde_json::from_str(&text),
            false => serde_json::from_value(json!({ "events": [{
                "title": text, "all_day": false,
                "start": "2026-11-16T09:00:00Z", "end": "2026-11-16T10:00:00Z",
            }] })),
        };
        read.map_err(|err| err.to_string())
    }

    plugin_sdk::declare_import_file! { handler: import }
    sample!("com.aperio.sample-feed", "Aperio Sample feed", "feed.json", open: open, import_file);
}

/// Meetings of a provider that signs in in the browser, those among them that are in no
/// calendar.
pub mod rooms {
    use std::ffi::c_void;

    use plugin_sdk::plugin_core::ffi::PluginCallResult;
    use plugin_sdk::plugin_core::vtables::*;
    use plugin_sdk::vc_core::Meeting;
    use plugin_sdk::AuthFailure;

    use crate::{open, unreached, Opened};

    plugin_sdk::cal_dispatch_helpers!(Opened);

    unsafe extern "C" fn meetings(h: *mut c_void, _: *const u8, _: usize) -> PluginCallResult {
        dispatch(h, |_| async move { Ok(Vec::<Meeting>::new()) })
    }

    static MEETINGS: VcVtable = VcVtable {
        create_meeting: Some(unreached),
        get_meeting: Some(unreached),
        delete_meeting: Some(unreached),
        list_meetings: Some(meetings),
        ..VcVtable::empty()
    };
    static VTABLE: AdapterVtable = AdapterVtable {
        videoconference: &MEETINGS,
        ..AdapterVtable::empty()
    };

    async fn sign_in(args: String) -> Result<Vec<u8>, AuthFailure> {
        crate::sign_in::answer("rooms", &args)
    }

    plugin_sdk::declare_interactive_auth! { handler: sign_in }
    sample!(
        "com.aperio.sample-rooms", "Aperio Sample rooms", "rooms.json",
        open: open, interactive_auth
    );
}

/// Nothing but a place for the dataset.
pub mod storage {
    use std::ffi::c_char;

    use plugin_sdk::plugin_core::vtables::*;
    use plugin_sdk::plugin_core::OpenInstanceResult;

    use crate::{open_where, PLACE};

    static VTABLE: AdapterVtable = AdapterVtable {
        sync: &PLACE,
        ..AdapterVtable::empty()
    };

    unsafe extern "C" fn open(config: *const c_char) -> OpenInstanceResult {
        open_where(config, |storage| match storage.says("url") {
            "" => Err("nobody said where it is".into()),
            _ => Ok(()),
        })
    }

    sample!("com.aperio.sample-storage", "Aperio Sample storage", "storage.json", open: open);
}

/// A place for the dataset on a server that is trusted by its fingerprint. Nobody shows one.
pub mod vault {
    use std::ffi::c_char;

    use plugin_sdk::plugin_core::vtables::*;
    use plugin_sdk::plugin_core::OpenInstanceResult;

    use crate::{open_where, PLACE};

    static VTABLE: AdapterVtable = AdapterVtable {
        sync: &PLACE,
        ..AdapterVtable::empty()
    };

    unsafe extern "C" fn open(config: *const c_char) -> OpenInstanceResult {
        open_where(config, |vault| match vault.says("pinned_fingerprint") {
            "" => Err("the host handed over no fingerprint".into()),
            _ => Ok(()),
        })
    }

    async fn probe(_args: String) -> Result<Vec<u8>, String> {
        Err("nobody shows a key".into())
    }

    plugin_sdk::declare_probe_host_key! { handler: probe }
    sample!(
        "com.aperio.sample-vault", "Aperio Sample vault", "vault.json",
        open: open, probe_host_key
    );
}

/// Tasks of a team, with a token.
pub mod board {
    use plugin_sdk::plugin_core::vtables::*;

    use crate::{open, unreached};

    static TASKS: TasksVtable = TasksVtable {
        list_task_lists: Some(unreached),
        get_tasks: Some(unreached),
        current_user: Some(unreached),
        ..TasksVtable::empty()
    };
    static VTABLE: AdapterVtable = AdapterVtable {
        tasks: &TASKS,
        ..AdapterVtable::empty()
    };

    sample!("com.aperio.sample-board", "Aperio Sample board", "board.json", open: open);
}

/// A calendar whose server can be looked up.
pub mod mailbox {
    use plugin_sdk::plugin_core::vtables::*;
    use serde_json::{json, Value};

    use crate::{open, unreached};

    static CALENDARS: CalendarVtable = CalendarVtable {
        list_calendars: Some(unreached),
        get_events: Some(unreached),
        ..CalendarVtable::empty()
    };
    static VTABLE: AdapterVtable = AdapterVtable {
        calendar: &CALENDARS,
        ..AdapterVtable::empty()
    };

    async fn look_up(args: String) -> Result<Vec<u8>, String> {
        let args: Value = serde_json::from_str(&args).map_err(|err| err.to_string())?;
        match args["email"].as_str().unwrap_or_default().split_once('@') {
            Some((_, at)) => Ok(json!({ "address": format!("https://{at}/") })
                .to_string()
                .into_bytes()),
            None => Err("that is no e-mail address".into()),
        }
    }

    plugin_sdk::declare_discover! { handler: look_up }
    sample!(
        "com.aperio.sample-mailbox", "Aperio Sample mailbox", "mailbox.json",
        open: open, discover
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is asked of the adapters people use, but for the checks of their sources: a sample
    /// that broke a rule would have the core tested against something no app would take in.
    #[test]
    fn the_samples_keep_to_the_rules_for_adapters() {
        for sample in ALL {
            adapter_checks::is_taken_in(sample);
            let manifest = adapter_checks::manifest_of(&sample());
            adapter_checks::names_its_kinds(&manifest);
            adapter_checks::says_it_in_every_language(&manifest);
            adapter_checks::has_a_form(&manifest);
            adapter_checks::says_its_gap(&manifest, &[]);
            adapter_checks::exports_what_it_says(&adapter_checks::taken_in(sample()));
        }
        adapter_checks::together(&with(&ALL), [], &["de", "en"]);
    }
}
