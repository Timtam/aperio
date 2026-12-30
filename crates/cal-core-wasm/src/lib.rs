//! The desktop's binding to the core's rules.
//!
//! The desktop draws its UI in a webview, and the only road from there to the
//! Tauri process is `invoke`, which is asynchronous. A rule asked while a view
//! is drawn, or inside a sort, cannot wait. So the core is compiled into the
//! webview as WebAssembly: loading the module is asynchronous once, at the
//! start, and every call after that is an ordinary function call. The phone
//! calls the same rules through its native module (`cal-ffi`), and a frontend
//! in Rust calls the functions themselves.
//!
//! # Translating is all it does
//!
//! When the desktop moves to a repository of its own, this crate moves with
//! it, and no rule may leave the core that way. Which rules there are, and what
//! each takes and answers, stands in [`cal_core::rule_call`].
//!
//! # No `JsValue` in a host test
//!
//! `JsValue` is not inert off the wasm target: `JsValue::from_str` aborts the
//! whole test binary there. The rules are tested in `cal-core`, and the way
//! through this crate by the tests of `shared/`, which run against the real module
//! (`shared/testing/core.ts`).

use cal_core::CollationLanguage;
use wasm_bindgen::prelude::*;

/// Ask the core's rule `name`: its arguments as a JSON array in, its answer as
/// JSON out ([`cal_core::call_rule`]).
#[wasm_bindgen(js_name = coreRule)]
pub fn core_rule(name: &str, arguments_json: &str) -> Result<String, JsValue> {
    cal_core::call_rule(name, arguments_json).map_err(|e| JsError::new(&e.to_string()).into())
}

/// Which of two names comes first: -1, 0 or 1. See [`cal_core::compare_names`].
#[wasm_bindgen(js_name = compareNames)]
pub fn compare_names(a: &str, b: &str, language_tag: &str) -> i32 {
    cal_core::compare_names(a, b, CollationLanguage::from_tag(language_tag)) as i32
}

/// Which of two titles comes first. See [`cal_core::compare_titles`].
#[wasm_bindgen(js_name = compareTitles)]
pub fn compare_titles(a: &str, b: &str, language_tag: &str) -> i32 {
    cal_core::compare_titles(a, b, CollationLanguage::from_tag(language_tag)) as i32
}

/// The tzdata release the zones of this module are from (104a).
#[wasm_bindgen(js_name = tzdataVersion)]
pub fn tzdata_version() -> String {
    cal_core::tzdata_version().to_string()
}
