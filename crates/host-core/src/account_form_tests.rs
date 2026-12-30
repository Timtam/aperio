//! Every field of a connect form reaches the frontends whole.
//!
//! The bug this pins was not a wrong value, it was a missing key.
//! The phone's binding built the account-form JSON by hand with `serde_json::json!`
//! and left out `options`, `default_bool`, `default_text` and `device_local`,
//! while the phone's `src/components/AccountSchemaForm.tsx` renders a `choice` field
//! with `field.options.map(…)`. The FTP and SFTP plugins both declare a choice
//! field, so adding either account on a phone dereferenced `undefined` and took
//! the form down.
//!
//! Nothing caught it: the TypeScript type said the key was there, because a person had
//! typed it there.
//!
//! There is one builder now and the TypeScript is generated from it, so the class of
//! bug is structurally gone. This makes that checkable rather than merely believed.

use std::collections::BTreeMap;

use plugin_core::manifest::PluginManifest;
use plugin_core::strings::StringCatalogue;

use super::form_of_manifest;

fn empty_catalogue() -> StringCatalogue {
    StringCatalogue(BTreeMap::new())
}

/// A manifest declaring one field of each interesting kind.
///
/// Written here, so that each kind is in it whatever the samples declare.
const MANIFEST_JSON: &str = r#"{
  "id": "com.example.formshapes",
  "name": "Form shapes",
  "version": "0.1.0",
  "plugin_type": "adapter",
  "capabilities": ["sync"],
  "abi_version": 7,
  "min_app_version": "0.1.0",
  "author": "Aperio Contributors",
  "description": "A fixture that declares one field of each interesting kind.",
  "adapter_kind": "formshapes",
  "account": {
    "fields": [
      {
        "key": "transport",
        "kind": "choice",
        "label": "Transport",
        "options": [
          { "value": "explicit", "label": "Explicit" },
          { "value": "implicit", "label": "Implicit" }
        ]
      },
      { "key": "root", "kind": "directory", "label": "Root", "device_local": true },
      { "key": "passive", "kind": "bool", "label": "Passive", "default": true },
      { "key": "host", "kind": "text", "label": "Host", "default": "example.org" }
    ]
  }
}"#;

#[test]
fn every_field_carries_every_key_the_forms_read() {
    let manifest: PluginManifest =
        serde_json::from_str(MANIFEST_JSON).expect("the fixture manifest parses");
    let spec = form_of_manifest(&manifest, &empty_catalogue(), "en", None)
        .expect("the fixture declares an account form");
    let json = serde_json::to_value(&spec).expect("the spec serialises");

    let fields = json["fields"].as_array().expect("fields is an array");
    assert_eq!(
        fields.len(),
        4,
        "the fixture's four fields all came through"
    );

    // Named, not counted: these are the keys the forms read and the
    // hand-built JSON omitted. A field missing any of them is the crash.
    for field in fields {
        for key in [
            "key", "kind", "label", "hint", "required", "options", "value",
        ] {
            assert!(
                field.get(key).is_some(),
                "field {:?} has no `{key}` — the mobile form reads it without a guard",
                field["key"],
            );
        }
    }

    let choice = fields
        .iter()
        .find(|f| f["kind"] == "choice")
        .expect("the fixture declares a choice field");
    let options = choice["options"].as_array().expect("options is an array");
    assert_eq!(
        options.len(),
        2,
        "a choice field's options must survive; `AccountSchemaForm` maps over them",
    );
    assert_eq!(options[0]["value"], "explicit");
    assert_eq!(options[0]["label"], "Explicit");

    // The other three shapes, each of which had its own missing key.
    let by_key = |k: &str| {
        fields
            .iter()
            .find(|f| f["key"] == k)
            .unwrap_or_else(|| panic!("the fixture declares {k}"))
    };
    assert_eq!(by_key("root")["value"], "");
    assert_eq!(by_key("passive")["value"], true);
    assert_eq!(by_key("host")["value"], "example.org");
    // A field that is not a choice publishes an EMPTY list, never a null: the
    // mobile form maps over it unconditionally.
    assert_eq!(
        by_key("host")["options"].as_array().map(|o| o.len()),
        Some(0),
    );
}
