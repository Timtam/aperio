//! Quitting while changes of yours still wait to be sent (F6 in
//! `DESIGN-write-operations.md`): nothing goes out while Aperio does not run, so
//! it asks once, in its window, whichever way it is quit. Closing the window into
//! the tray quits nothing and asks nothing. The Dock's "Quit" on macOS is the one
//! way that does not ask: it ends the app without a word to it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use host_core::operations::Operations;
use tauri::menu::{Menu, MenuItem, MenuItemKind};
use tauri::{AppHandle, Emitter, Manager, State, Wry};
use tracing::warn;

use crate::tray::{show_main_window, MAIN_WINDOW};

/// The window's cue to ask; it carries how many changes wait.
const QUIT_QUESTION_EVENT: &str = "quit-question";

/// Whether the window can ask: before it can, or where it never came up, Aperio
/// quits without a question.
#[derive(Default)]
pub struct QuitQuestion(AtomicBool);

/// Whether Aperio may quit now. Where not, the window has the question.
pub fn may_quit(app: &AppHandle) -> bool {
    if !app.state::<QuitQuestion>().0.load(Ordering::Relaxed) {
        return true;
    }
    let waiting = match app.state::<Arc<Operations>>().left() {
        Ok(left) if left.waiting.is_empty() => return true,
        Ok(left) => left.waiting.len(),
        Err(err) => {
            warn!(%err, "whether changes wait is unknown; quitting without a question");
            return true;
        }
    };
    // Quit from the tray, the window may be hidden.
    show_main_window(app);
    match app.emit(QUIT_QUESTION_EVENT, waiting) {
        Ok(()) => false,
        Err(err) => {
            warn!(%err, "the question before quitting could not be asked");
            true
        }
    }
}

/// The window listens for the question from here on, or no longer does.
#[tauri::command]
pub fn quit_question_ready(question: State<'_, QuitQuestion>, ready: bool) {
    question.0.store(ready, Ordering::Relaxed);
}

/// Quit now: the answer to the question. The app-exit push of the device sync
/// runs as ever, which can take a while; the window goes before it.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.hide();
    }
    app.exit(0);
}

/// "Quit" in the app menu of macOS, and Cmd+Q with it.
pub const QUIT_ITEM: &str = "app-quit";

/// The app menu of macOS: Tauri's own, whose "Quit" ends the app without a word
/// to it, with one that asks first.
pub fn app_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    let Some(MenuItemKind::Submenu(own)) = menu.items()?.into_iter().next() else {
        return Ok(menu);
    };
    if let Some(last) = own.items()?.len().checked_sub(1) {
        own.remove_at(last)?;
    }
    let label = format!("Quit {}", app.package_info().name);
    own.append(&MenuItem::with_id(
        app,
        QUIT_ITEM,
        label,
        true,
        Some("Cmd+Q"),
    )?)?;
    Ok(menu)
}
