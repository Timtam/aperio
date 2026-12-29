//! What the desktop's Rust side says itself: the menu of the tray, and what stands under
//! the title of a reminder, which rings with the window closed. The texts are those of
//! the window, in the language it names.

use std::sync::RwLock;

use cal_core::message::{Message, Sentence, Texts};
use chrono::Local;
use tauri::{AppHandle, Manager, State};

const FILES: [(&str, &str); 2] = [
    ("de", include_str!("../../locales/de/translation.json")),
    ("en", include_str!("../../locales/en/translation.json")),
];

/// The texts of the language the window is in; none before it has named one.
#[derive(Default)]
pub struct Words(RwLock<Option<Texts>>);

impl Words {
    /// `message` in words. Before the window has named its language only what needs none
    /// can be said, a time of day for instance.
    pub fn say(&self, message: &Message) -> Option<String> {
        let texts = self.0.read().expect("words poisoned");
        if let Some(texts) = texts.as_ref() {
            return Some(texts.say(message, &Local));
        }
        let is_plain = |sentence: &Sentence| matches!(sentence, Sentence::Words { .. });
        let plain = message.0.iter().all(is_plain);
        plain.then(|| Texts::default().say(message, &Local))
    }

    /// Speak `language`; one Aperio has no texts for changes nothing.
    fn speak(&self, language: &str) {
        let Some((_, file)) = FILES.iter().find(|(name, _)| *name == language) else {
            return;
        };
        let texts = Texts::read(file).expect("a locale file is JSON");
        *self.0.write().expect("words poisoned") = Some(texts);
    }
}

/// The language the window is in, as it starts and whenever another is chosen.
#[tauri::command]
pub fn set_language(app: AppHandle, words: State<'_, Words>, language: String) {
    words.speak(&language);
    if let Some(texts) = words.0.read().expect("words poisoned").as_ref() {
        crate::tray::label(&app, texts.text("tray.show"), texts.text("tray.quit"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::message::{key, words};

    #[test]
    fn it_speaks_the_language_of_the_window() {
        let speaker = Words::default();
        let all_day = key("dialogs.reminders.allDay").into();
        // Nothing rather than a guess.
        assert_eq!(speaker.say(&all_day), None);
        let time = words("14:30").into();
        assert_eq!(speaker.say(&time).as_deref(), Some("14:30"));
        for (language, said) in [("de", "Ganztägig"), ("en", "All day"), ("fr", "All day")] {
            speaker.speak(language);
            assert_eq!(speaker.say(&all_day).as_deref(), Some(said));
        }
    }
}
