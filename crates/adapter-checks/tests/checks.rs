//! The checks themselves, on an adapter of nobody: as it is it passes every one, and with one
//! thing changed the check that is there for it says so.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use adapter_checks::*;
use plugin_core::manager::{LinkedPlugin, PluginManager};
use plugin_core::PluginManifest;
use serde_json::{json, Value};

#[path = "tiny/src/lib.rs"]
mod tiny;
#[path = "tiny-plugin/src/lib.rs"]
mod tiny_plugin;

every_check!(
    @in concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tiny-plugin");
    tiny_plugin,
    kinds: ["tiny", "wee"],
    secrets: ["api_token"],
);

const ADAPTER: &str = "tiny/src/lib.rs";
const CARGO: &str = "tiny-plugin/Cargo.toml";
const PLUGIN: &str = "tiny-plugin/src/lib.rs";
const SAYS: &str = "tiny-plugin/plugin.json";

/// What `check` says against something.
fn refused(check: impl FnOnce()) -> String {
    let said = catch_unwind(AssertUnwindSafe(check)).expect_err("nobody noticed");
    match said.downcast::<String>() {
        Ok(text) => *text,
        Err(said) => said.downcast_ref::<&str>().unwrap().to_string(),
    }
}

/// A copy of the tiny adapter in which each `(file, from, to)` is done, with its manifest and the
/// folder of its plugin. The copy goes with what is returned first.
#[track_caller]
fn changed(changes: &[(&str, &str, &str)]) -> (tempfile::TempDir, PluginManifest, String) {
    let there = tempfile::tempdir().unwrap();
    for name in [ADAPTER, CARGO, PLUGIN, SAYS] {
        let ours = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let text = std::fs::read_to_string(ours.join(name)).unwrap();
        // As git writes it on Windows, a line ends otherwise there.
        let mut text = text.replace("\r\n", "\n");
        for (_, from, to) in changes.iter().filter(|(file, ..)| *file == name) {
            assert_eq!(text.matches(from).count(), 1, "{from}");
            text = text.replace(from, to);
        }
        let copy = there.path().join(name);
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(copy, text).unwrap();
    }
    let folder = there.path().join("tiny-plugin");
    let manifest = std::fs::read(folder.join("plugin.json")).unwrap();
    let manifest = PluginManifest::from_bytes(&manifest).unwrap();
    let folder = folder.to_str().unwrap().to_string();
    (there, manifest, folder)
}

/// `check` on the tiny adapter, once `from` in one of its files reads `to`.
#[track_caller]
fn caught(check: fn(&PluginManifest, &str), file: &str, (from, to): (&str, &str), expected: &str) {
    let (_there, manifest, folder) = changed(&[(file, from, to)]);
    let said = refused(|| check(&manifest, &folder));
    assert!(said.contains(expected), "{said}");
}

/// The tiny plugin, once `change` has been at its manifest.
fn saying(change: impl FnOnce(&mut Value)) -> LinkedPlugin {
    let mut manifest = serde_json::from_slice(tiny_plugin::MANIFEST).unwrap();
    change(&mut manifest);
    // A manifest is part of the program, so this one lives as long.
    tiny_plugin::linked().saying(manifest.to_string().into_bytes().leak())
}

#[test]
fn a_form_that_asks_for_something_else_is_caught() {
    let caught = |file, change, expected| caught(asks_for_what_it_reads, file, change, expected);
    let server = ("    server: String,", "    host: String,");
    caught(PLUGIN, server, "does not read [\"server\"]");
    let state = ("_field\": \"state_dir\"", "_field\": \"state\"");
    caught(SAYS, state, "does not read [\"state\"]");
    let token = ("\"__aperio_host_token\"", "\"host_token\"");
    caught(PLUGIN, token, "does not read [\"__aperio_host_token\"]");

    let field = "    state_dir: Option<String>,";
    let needed = (field, "    state_dir: String,");
    caught(PLUGIN, needed, "cannot do without [\"state_dir\"]");
    let unasked = (field, "    state_dir: Option<String>,\n    team: String,");
    caught(PLUGIN, unasked, "cannot do without [\"team\"]");
}

/// An account opens on the user's other devices too, with what goes there.
#[test]
fn what_stays_on_one_device_cannot_be_what_an_account_needs() {
    let caught = |change, expected| caught(asks_for_what_it_reads, SAYS, change, expected);
    let field = "\"label_key\": \"account.server\",";
    let here = format!("{field} \"device_local\": true,");
    caught((field, &here), "cannot do without [\"server\"]");

    // Nor would it with a credential Aperio does not send, whatever the plugin makes of it.
    let slot = ("\"api_token\"", "\"access_token\"");
    caught(slot, "requires Some(\"token\")");

    let account = "\"account\": {";
    let oauth = "{ \"client_id_field\": \"server\", \"access_token_field\": \"token\" }";
    let signs_in = format!("{account} \"oauth\": {oauth},");
    caught((account, &signs_in), "cannot do without [\"token\"]");
}

/// A key this cannot read is no key that is fine.
#[test]
fn what_serde_is_told_otherwise_is_caught() {
    let caught = |change: (&str, &str), expected: &str| {
        caught(asks_for_what_it_reads, PLUGIN, change, expected)
    };
    let all = "#[serde(rename_all = \"camelCase\")]\nstruct InitConfig";
    caught(("struct InitConfig", all), "at its fields");
    let field = "    state_dir: Option<String>,";
    for told in [
        "skip",
        "deserialize_with = \"read\"",
        "rename(deserialize = \"dir\")",
    ] {
        let told = format!("    #[serde({told})]\n{field}");
        caught((field, &told), "only `default` and `rename = \"…\"`");
    }
    caught(
        ("struct InitConfig", "struct Config"),
        "no `struct InitConfig`",
    );
}

/// A key of Rust's own words is read as serde reads it, and an account that asks for nothing
/// needs no `InitConfig`.
#[test]
fn what_is_right_in_another_way_passes() {
    let raw = [
        (PLUGIN, "    server: String,", "    r#type: String,"),
        (SAYS, "\"key\": \"server\"", "\"key\": \"type\""),
        (
            SAYS,
            "{ \"server\": \"server\" },",
            "{ \"server\": \"type\" },",
        ),
        (
            SAYS,
            "{ \"server\": \"server\" }\n",
            "{ \"type\": \"server\" }\n",
        ),
    ];
    let (_there, manifest, folder) = changed(&raw);
    asks_for_what_it_reads(&manifest, &folder);

    // An account of a place for the dataset goes to no other device.
    let field = "\"label_key\": \"account.server\",";
    let here = format!("{field} \"device_local\": true,");
    let place = [
        (SAYS, field, &*here),
        (SAYS, "[\"contacts\"]", "[\"sync\"]"),
    ];
    let (_there, manifest, folder) = changed(&place);
    asks_for_what_it_reads(&manifest, &folder);

    let nothing = |changes| {
        let (there, mut manifest, folder) = changed(changes);
        manifest.account = Some(serde_json::from_value(json!({ "fields": [] })).unwrap());
        (there, manifest, folder)
    };
    let (_there, manifest, folder) = nothing(&[(PLUGIN, "struct InitConfig", "struct Another")]);
    asks_for_what_it_reads(&manifest, &folder);
    // One that has it all the same is held to it.
    let (_there, manifest, folder) = nothing(&[]);
    let said = refused(|| asks_for_what_it_reads(&manifest, &folder));
    assert!(said.contains("cannot do without"), "{said}");
}

#[test]
fn an_entry_point_that_can_unwind_is_caught() {
    let bare = "unsafe extern \"C\" fn bare() {}\n\nstatic CONTACTS:";
    caught(
        |_, it| catches_its_panics(it),
        PLUGIN,
        ("static CONTACTS:", bare),
        "lib.rs: bare",
    );
}

#[test]
fn what_is_not_handed_over_or_not_there_is_caught() {
    let caught = |file, change, expected| caught(hands_over_what_it_does, file, change, expected);
    let slot = ("    get_contact_photo: Some(nobody),", "");
    caught(PLUGIN, slot, "ContactsVtable: get_contact_photo");
    let more = ("[\"contacts\"]", "[\"contacts\", \"tasks\"]");
    caught(SAYS, more, "`impl TasksFeature`");
}

#[test]
fn a_crate_behind_the_sdk_is_caught() {
    let named = ("[dependencies]", "[dependencies]\ncal-core = \"0.3\"");
    caught(|_, it| names_only_the_sdk(it), CARGO, named, "cal-core = ");
}

#[test]
fn a_refusal_written_by_hand_is_caught() {
    let check = |_: &PluginManifest, it: &str| writes_no_marker_text(it);
    let text = ("\"nobody is there\"", "\"provider-busy: http-429\"");
    caught(check, ADAPTER, text, "provider-busy");
    caught(check, PLUGIN, text, "provider-busy");
}

#[test]
fn a_text_somebody_would_miss_is_caught() {
    let list = "\"list.all\".into()";
    caught(
        names_what_it_lists,
        ADAPTER,
        (list, "\"list.none\".into()"),
        "list.none in de",
    );
    caught(
        names_what_it_lists,
        ADAPTER,
        (list, "named()"),
        "write each `name_key` out",
    );

    // Nor one that is given later on.
    let made = "        Ok(vec![ContactList {";
    let later = format!("        list.name_key = Some(\"list.none\".into());\n{made}");
    caught(
        names_what_it_lists,
        ADAPTER,
        (made, &later),
        "list.none in de",
    );

    // Nor is one that stands where nobody can read it.
    let torn = ("id: \"all\".into(),", "id: \"all\".into();");
    caught(
        names_what_it_lists,
        ADAPTER,
        torn,
        "write each `name_key` out",
    );

    let says = |change, expected| {
        caught(
            |it, _| says_it_in_every_language(it),
            SAYS,
            change,
            expected,
        )
    };
    says(
        ("      \"kind.wee\": \"Winziger Server\",", ""),
        "kind.wee in de",
    );
    says(
        ("\"label_key\": \"account.token\",", ""),
        "one language only",
    );
    let kinds = ("[\"wee\"]", "[\"wee\", \"bee\"]");
    caught(
        |it, _| names_its_kinds(it),
        SAYS,
        kinds,
        "bee has no kind_names entry",
    );
}

#[test]
fn a_path_that_would_go_to_other_devices_is_caught() {
    let here = ("\"device_local\": true", "\"device_local\": false");
    caught(
        |it, _| has_a_form(it),
        SAYS,
        here,
        "`certificate` is a path on this device",
    );
}

#[test]
fn what_needs_a_reason_is_caught_without_one_and_with_an_idle_one() {
    let gap = ("\"min_call_gap_ms\": 100,", "");
    caught(
        |it, _| says_its_gap(it, &[]),
        SAYS,
        gap,
        "declares no min_call_gap_ms",
    );
    let both = ("[\"contacts\"]", "[\"contacts\", \"sync\"]");
    caught(
        |it, _| says_why_it_travels(it, &[]),
        SAYS,
        both,
        "say why with `travels`",
    );

    let tiny = manifest_of(&tiny_plugin::linked());
    let idle = refused(|| says_its_gap(&tiny, &["so"]));
    assert!(idle.contains("needs no `slow_enough` (so)"), "{idle}");
    let idle = refused(|| says_why_it_travels(&tiny, &["so"]));
    assert!(idle.contains("needs no `travels` (so)"), "{idle}");
}

#[test]
fn accounts_that_would_not_find_their_adapter_or_their_password_are_caught() {
    let tiny = manifest_of(&tiny_plugin::linked());
    let kinds = refused(|| answers_to(&tiny, &["tiny"]));
    assert!(kinds.contains("name these kinds"), "{kinds}");
    let secrets = refused(|| keeps_its_secrets(&tiny, &["password"]));
    assert!(
        secrets.contains("have their credentials there"),
        "{secrets}"
    );
    let people = refused(|| assigns(&tiny, &[TaskAssignment::Single]));
    assert!(people.contains("com.example.tiny"), "{people}");
}

#[test]
fn a_plugin_that_says_something_else_than_it_is_is_caught() {
    let quiet = || taken_in(saying(|it| it["account"]["actions"] = json!([])));
    let said = refused(|| exports_what_it_says(&quiet()));
    assert!(
        said.contains("discover: an account.actions entry"),
        "{said}"
    );

    let named = || saying(|it| it["name"] = json!("Another"));
    let said = refused(|| is_taken_in(named));
    assert!(said.contains("name the plugin differently"), "{said}");
}

#[test]
fn adapters_that_do_not_go_together_are_caught() {
    let app = PluginManager::new(cal_core::VERSION);
    let said = refused(|| together(&app, [], &["en"]));
    assert!(said.contains("no adapter at all"), "{said}");

    app.register_linked(tiny_plugin::linked()).unwrap();
    together(&app, [], &["en", "de"]);
    let said = refused(|| together(&app, [], &["en", "fr"]));
    assert!(said.contains("com.example.tiny in fr"), "{said}");
    let tiny = manifest_of(&tiny_plugin::linked());
    let said = refused(|| together(&app, [&tiny], &["en"]));
    assert!(said.contains("two adapters under one id"), "{said}");
    let other = manifest_of(&saying(|it| it["id"] = json!("com.example.other")));
    let said = refused(|| together(&app, [&other], &["en"]));
    assert!(
        said.contains("more than one adapter answers to a kind"),
        "{said}"
    );
}
