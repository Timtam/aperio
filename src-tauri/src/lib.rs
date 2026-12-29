//! Aperio — Tauri backend.
//!
//! Opens the host (`aperio_host`), which has the database, the accounts, the
//! pending changes and the sync, hands the window's questions to it, and does
//! what only a desktop does: reminders while the window is closed, the tray, the
//! menus, plugins, the mail program.

pub mod audio;
pub mod bundled_plugins;
pub mod commands;
pub mod host;
pub mod logging;
pub mod mail_handoff;
pub mod notification_shortcut;
pub mod os_notification;
mod platform;
pub mod quit;
pub mod reminders;
pub mod secrets;
pub mod sound;
pub mod toast;
pub mod tray;
mod window_state;
pub mod words;

use host_core::paths::resolve_data_dir;
use reminders::ReminderScheduler;
use std::sync::Arc;
use tauri::Manager;
use tracing::info;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Resolve the data dir first: the file-logging layer lives under it, and
    // logging must be up before anything else emits a trace.
    let data_dir = resolve_data_dir();
    let log_state = Arc::new(logging::init(&data_dir.path));
    // With logging up, route panics into the logs so a hard crash leaves a
    // report the user can send (release builds are `panic = "abort"`, so this
    // writes the crash file synchronously).
    logging::install_panic_hook(log_state.logs_dir.clone());

    // The Tauri context, built once here: its identifier is the id Aperio's
    // toasts go out under (`toast`), and the platform setup below
    // needs it before the first window (the process pin; see `platform`).
    let context = tauri::generate_context!();
    platform::setup(&context.config().identifier);
    // The Start menu shortcut Windows needs before it shows a notification
    // (`notification_shortcut`): named after the product, carrying the
    // identifier as its app id.
    let notification_shortcut = Arc::new(notification_shortcut::NotificationShortcutState::new(
        context.config().identifier.clone(),
        context
            .config()
            .product_name
            .clone()
            .unwrap_or_else(|| "Aperio".into()),
    ));

    info!(
        kind = ?data_dir.kind,
        path = %data_dir.path.display(),
        "resolved data directory"
    );

    // Every external adapter is a plugin, loaded from `plugins/bundled/` or,
    // where a user installed it, from `plugins/user/`: before the host opens the
    // accounts, which look their adapter up.
    let plugin_manager = bundled_plugins::build_manager(env!("CARGO_PKG_VERSION"), &data_dir.path);
    info!(
        plugin_count = plugin_manager.len(),
        "registered bundled + user plugins",
    );
    let user_plugins_dir = bundled_plugins::user_plugins_dir(&data_dir.path);

    let listeners = Arc::new(host::Listeners::default());
    let host = host::open(
        &data_dir.path,
        Arc::clone(&plugin_manager),
        Arc::clone(&log_state),
        &listeners,
    );
    let host_for_setup = Arc::clone(&host);
    let host_for_exit = Arc::clone(&host);

    // The sounds you imported (§14.4), for the reminders and the SoundPicker's Test button.
    let sounds_dir = host_core::sound_assets::sounds_dir_under(&data_dir.path);
    let sounds_dir_for_scheduler = sounds_dir.clone();

    // §14.4: one process-wide audio thread owns the output stream and
    // plays custom notification sounds. Shared between the reminder
    // scheduler (which plays on fire) and the `preview_sound` command
    // (the Test button in the SoundPicker UI).
    let audio_player = crate::audio::AudioPlayer::spawn();
    let audio_for_scheduler = audio_player.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        // §17.4 Autostart. The registered command carries `--autostart` to mark
        // the launch source; the setup hook then decides whether to start hidden
        // in the tray based on the `window.autostartMinimized` pref. A
        // hand-launch has no such arg and always opens normally. The OS
        // registration is the single source of truth, toggled from the
        // `autostart_*` commands.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .manage(audio_player)
        .manage(notification_shortcut)
        .manage(quit::QuitQuestion::default())
        .manage(words::Words::default())
        // Before setup: the app-start reminders fire early, and a click on
        // one stores its tap here.
        .manage(toast::ReminderTapState::default())
        .manage(commands::SoundsDir(sounds_dir))
        // What the commands of `commands` still work on themselves.
        .manage(host.db().clone())
        .manage(Arc::clone(host.registry()))
        .manage(Arc::clone(host.writer()))
        .manage(Arc::clone(host.refresher()))
        .manage(host)
        .manage(plugin_manager)
        // §20.7 install commands need to know where to extract
        // user plugins; the newtype wrapper keeps the State
        // lookup unambiguous.
        .manage(commands::UserPluginsDir(user_plugins_dir))
        // Diagnostics: the file-logging state (writer guard + reload handle).
        // Managing it keeps the non-blocking writer's WorkerGuard alive for
        // the whole process and lets the log commands change verbosity.
        .manage(log_state)
        // Window events → tray. The custom title-bar buttons route through
        // `request_window_close` / `request_window_minimize`; this global
        // handler covers the paths that DON'T go through a button:
        //   - CloseRequested: OS-level close (Alt+F4, window-manager X).
        //   - Resized + minimized: OS-level minimize (Win+M, taskbar, the
        //     window menu) — Tauri has no dedicated minimize event, so we
        //     watch resizes and check the minimized state.
        .on_window_event(|window, event| {
            // Hide the MAIN *webview* window to the tray (the same object the
            // title-bar command hides) — hiding the bare `&Window` the event
            // hands us leaves it on screen.
            let hide_main = || {
                if let Some(w) = window.app_handle().get_webview_window("main") {
                    let _ = w.hide();
                }
            };
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    // §15.3: remember the window's size + position before it
                    // closes (or hides to the tray). Captures the last visible
                    // geometry either way.
                    window_state::flush(window);
                    let app = window.app_handle();
                    let tray = app.state::<tray::TrayHandles>();
                    if tray.available && tray::pref_is_true(app, tray::CLOSE_TO_TRAY_PREF) {
                        api.prevent_close();
                        hide_main();
                    } else if !quit::may_quit(app) {
                        api.prevent_close();
                    }
                }
                tauri::WindowEvent::Moved(_) => {
                    // §15.3: track position changes into the in-memory store.
                    window_state::remember(window);
                }
                tauri::WindowEvent::Resized(_) => {
                    // §15.3: track size changes into the in-memory store.
                    window_state::remember(window);
                    // Cheap state check first; only touch the DB pref when the
                    // window actually became minimized, not every resize frame.
                    if matches!(window.is_minimized(), Ok(true)) {
                        let app = window.app_handle();
                        let tray = app.state::<tray::TrayHandles>();
                        if tray.available && tray::pref_is_true(app, tray::MINIMIZE_TO_TRAY_PREF) {
                            // Clear the minimized state first so the window
                            // isn't stuck minimized-and-hidden, then tuck it
                            // into the tray.
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.unminimize();
                            }
                            hide_main();
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            autostart_is_enabled,
            autostart_set,
            frontend_log,
            // Everything the host answers, by name.
            host::host_call,
            commands::export_logs,
            commands::logs_dir_path,
            commands::open_external_url,
            commands::list_upcoming_reminders,
            commands::invalidate_reminders,
            commands::set_reminder_hidden_calendars,
            // The SoundPicker's Test button.
            commands::preview_sound,
            // The sign-ins that open a browser.
            commands::reconnect_account,
            commands::connect_google_account,
            commands::connect_account,
            commands::connect_microsoft_account,
            commands::show_context_menu,
            // §19 device registry: the name to suggest for this one.
            commands::suggested_device_name,
            // An invitation handed to the mail program, or saved
            // (DESIGN-invitation-file.md).
            commands::send_invitation_mail,
            // §20.10 Settings → Plugins panel: what is loaded, what is not and
            // why, what other devices have (§20.8), and the `.aperio` archives
            // (§20.7), which are looked into before they are installed.
            commands::list_plugins,
            commands::set_plugin_enabled,
            commands::inspect_plugin_archive,
            commands::install_plugin_archive,
            commands::uninstall_plugin,
            commands::list_remote_plugins,
            commands::list_failed_plugins,
            // System tray: availability gate + close/minimize routing
            // (the title-bar buttons call these so close/minimize can hide
            // to the tray when the user opted in).
            tray::tray_available,
            tray::request_window_close,
            quit::quit_question_ready,
            quit::quit_app,
            tray::request_window_minimize,
            words::set_language,
            // The OS notifications the frontend sends, with the system sound.
            os_notification::notify_system,
            // The Start menu shortcut Windows needs before it shows them.
            notification_shortcut::notification_shortcut_status,
            notification_shortcut::notification_shortcut_create,
            notification_shortcut::notification_shortcut_remove,
            notification_shortcut::notification_shortcut_hint_pending,
            notification_shortcut::notification_shortcut_hint_shown,
            // What a click on a reminder's toast asked to open.
            toast::take_reminder_tap,
        ])
        .setup(move |app| {
            // The Start menu shortcut, off the main thread: repaired when ours
            // points at another copy, and known before most reminders fire.
            notification_shortcut::spawn_startup_check(app.handle().clone());
            // What plans the reminders reads what the host holds, and hears of every
            // write from it.
            let reminders = ReminderScheduler::spawn(
                host_for_setup.db().shared(),
                Arc::clone(host_for_setup.registry()),
                Arc::clone(host_for_setup.cache()),
                sounds_dir_for_scheduler.clone(),
                audio_for_scheduler.clone(),
                app.handle().clone(),
            );
            listeners.listen(app.handle().clone(), Arc::clone(&reminders));
            app.manage(reminders);
            // From here on the host runs by itself, and what it tells is heard.
            host_for_setup.start_pending_changes();
            host_for_setup.start_refreshing();
            host_for_setup.start_rounds();

            // Shared state for the native context-menu popups. The
            // global `on_menu_event` handler below routes selections
            // from any popup back to the awaiting command via a
            // oneshot channel held in this state.
            app.manage(commands::ContextMenuState::new());
            let handle = app.handle().clone();
            app.on_menu_event(move |app, event| {
                if event.id() == quit::QUIT_ITEM {
                    if quit::may_quit(app) {
                        app.exit(0);
                    }
                    return;
                }
                let state = handle.state::<commands::ContextMenuState>();
                let mut guard = state.pending.lock().expect("ctx menu poisoned");
                if let Some((_, tx)) = guard.take() {
                    let _ = tx.send(event.id().as_ref().to_string());
                }
            });

            if cfg!(target_os = "macos") {
                app.set_menu(quit::app_menu(app.handle())?)?;
            }

            // System tray (close/minimize to tray). Best-effort: a desktop
            // without a tray reports `available = false` and the Settings
            // toggles disable themselves. Built here, after the window
            // exists.
            let tray_handles = tray::build(app.handle());
            // Captured before `manage` moves it — the setup below needs to know
            // whether a tray exists to decide if an autostart `--minimized`
            // launch may start hidden.
            let tray_available = tray_handles.available;
            app.manage(tray_handles);

            // §15.3: restore the saved window size + position (device-local,
            // `app_config.json`). Register the geometry store FIRST so the
            // resize/move events that `set_size` / `maximize` emit below can
            // find it.
            app.manage(window_state::Store::default());
            if let Some(win) = app.get_webview_window("main") {
                // Restore the saved geometry when there is one; otherwise the
                // window keeps the config default (1280×800 logical).
                if let Some(geom) = window_state::load() {
                    window_state::restore(&win, &geom);
                    if let Some(store) = app.try_state::<window_state::Store>() {
                        *store.lock().expect("window-state mutex poisoned") = Some(geom);
                    }
                }
                // Either way, shrink the window if it ends up larger than the
                // monitor it's on — at high display scaling even the default
                // size exceeds the screen, leaving the toolbar's right edge
                // (the sync indicator) off-canvas. The resize it may emit is
                // picked up by the geometry store registered just above.
                window_state::fit_to_current_monitor(&win);
                // §17.4: the window is created hidden (`visible: false` in
                // tauri.conf.json) to avoid a flash. Show it now — UNLESS this
                // is an autostart launch (marked `--autostart`; `--minimized`
                // also matches any entry a pre-toggle build registered), a tray
                // exists to reach it from, AND the "start minimized" pref is on
                // (default on). Without a tray we always show, so the app can
                // never launch invisible-and-unreachable.
                let is_autostart_launch =
                    std::env::args().any(|a| a == "--autostart" || a == "--minimized");
                let start_hidden = is_autostart_launch
                    && tray_available
                    && tray::pref_bool(app.handle(), tray::AUTOSTART_MINIMIZED_PREF, true);
                if !start_hidden {
                    let _ = win.show();
                }
            }
            Ok(())
        })
        .build(context)
        .expect("failed to build the Tauri app");

    // The callback runs on the main thread after the event loop stopped taking new
    // work, so it may wait.
    app.run(move |_app, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            host::push_before_exit(&host_for_exit);
        }
    });
}

/// §17.4 Autostart — is Aperio registered to launch at OS login? The OS
/// registration (Windows Run key / macOS LaunchAgent / Linux `.desktop`
/// autostart) is the single source of truth; the Settings toggle reads it here
/// so it always reflects reality even if the entry is changed outside the app.
#[tauri::command]
fn autostart_is_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

/// §17.4 Autostart — enable or disable launch-at-login (see
/// [`autostart_is_enabled`]).
#[tauri::command]
fn autostart_set(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    if enabled {
        manager.enable()
    } else {
        manager.disable()
    }
    .map_err(|e| e.to_string())
}

/// Mirror a webview `console.*` call into the Rust tracing stream (target
/// `aperio::webview`) so frontend logs land in the same sinks as backend logs
/// — the dev terminal AND the persistent log file. The frontend forwards in
/// every build now (release included) so a user's exported log captures
/// frontend errors too.
#[tauri::command]
fn frontend_log(level: String, message: String) {
    // Map to INFO and above so everything is visible under the default
    // (INFO) log filter — the whole point is to surface webview output
    // without raising the global level.
    match level.as_str() {
        "error" => tracing::error!(target: "aperio::webview", "{message}"),
        "warn" => tracing::warn!(target: "aperio::webview", "{message}"),
        other => tracing::info!(target: "aperio::webview", level = %other, "{message}"),
    }
}
