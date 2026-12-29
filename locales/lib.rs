//! The texts of the app for a frontend written in Rust (`cal_core::message::Texts`), one
//! file for each language. TypeScript imports the same files as `@aperio/locales`.

/// What the file of `language` holds; `None` where there are no texts for it.
pub fn file(language: &str) -> Option<&'static str> {
    Some(match language {
        "de" => include_str!("de/translation.json"),
        "en" => include_str!("en/translation.json"),
        _ => return None,
    })
}
