//! What the desktop's Rust side says itself: the menu of the tray, and what stands under
//! the title of a reminder, which rings with the window closed. The texts are those of
//! the window, in the language it names: the core's, and the desktop's own (`locales/`).

use std::sync::RwLock;

use cal_core::message::{Message, Sentence, Texts};
use chrono::Local;
use host_core::db::{DbHandle, SharedConn};
use host_core::user_prefs::UserPrefsRepo;
use tauri::{AppHandle, State};

/// The language the window was in last. What rings at the start of the app rings before
/// the window is there. Of this device: another may be in another.
const LAST_LANGUAGE: &str = "window.lastLanguage";

/// The texts of the language the window is in; none before it has ever named one.
#[derive(Default)]
pub struct Words(RwLock<Option<Spoken>>);

struct Spoken {
    texts: Texts,
    own: Texts,
}

/// What only the desktop says, in `language`.
fn own(language: &str) -> &'static str {
    match language {
        "de" => include_str!("../../locales/de.json"),
        _ => include_str!("../../locales/en.json"),
    }
}

impl Words {
    /// In the language the window was in last.
    pub fn as_last_time(db: &SharedConn) -> Self {
        let speaker = Self::default();
        if let Ok(Some(language)) = UserPrefsRepo::new(db).get(LAST_LANGUAGE) {
            speaker.speak(&language);
        }
        speaker
    }

    /// `message` in words. Before the window has named its language only what needs none
    /// can be said, a time of day for instance.
    pub fn say(&self, message: &Message) -> Option<String> {
        let spoken = self.0.read().expect("words poisoned");
        if let Some(spoken) = spoken.as_ref() {
            return Some(spoken.texts.say(message, &Local));
        }
        let is_plain = |sentence: &Sentence| matches!(sentence, Sentence::Words { .. });
        let plain = message.0.iter().all(is_plain);
        plain.then(|| Texts::default().say(message, &Local))
    }

    /// Speak `language`; one Aperio has no texts for changes nothing.
    fn speak(&self, language: &str) {
        let Some(file) = aperio_locales::file(language) else {
            return;
        };
        let read = |file: &str| Texts::read(file).expect("a locale file is JSON");
        *self.0.write().expect("words poisoned") = Some(Spoken {
            texts: read(file),
            own: read(own(language)),
        });
    }
}

/// The language the window is in, as it starts and whenever another is chosen.
#[tauri::command]
pub fn set_language(
    app: AppHandle,
    words: State<'_, Words>,
    db: State<'_, DbHandle>,
    language: String,
) {
    words.speak(&language);
    if let Err(err) = UserPrefsRepo::new(&db.shared()).set(LAST_LANGUAGE, &language) {
        tracing::warn!(%err, "the language of the window is not kept for the next start");
    }
    if let Some(Spoken { own, .. }) = words.0.read().expect("words poisoned").as_ref() {
        crate::tray::label(&app, own.text("tray.show"), own.text("tray.quit"));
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

    /// A text that is not there would stand in the menu by its key.
    #[test]
    fn the_menu_of_the_tray_has_its_texts() {
        for language in ["de", "en"] {
            let own = Texts::read(own(language)).unwrap();
            for named in ["tray.show", "tray.quit"] {
                assert_ne!(own.text(named), named, "{language}");
            }
        }
    }
}
