use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{AboutMetadata, Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_window_state::StateFlags;
use windfall_core::agent::RunControl;
use windfall_core::readiness::{Readiness, PANIC_SHORTCUT};

pub mod engine;
pub mod platform;
pub mod recorder;
pub mod updater;

static CONTROL: RunControl = RunControl::new();

const EVENT_STOP: &str = "windfall://stop";
const EVENT_MENU: &str = "windfall://menu";

const MENU_CHECK: &str = "agent.check";
const MENU_STOP: &str = "agent.stop";
const MENU_HIDE: &str = "window.hide";
const MENU_SHOW: &str = "window.show";
const MENU_QUIT: &str = "app.quit";

static QUITTING: AtomicBool = AtomicBool::new(false);

pub const EVENT_PUSH_TO_TALK: &str = "windfall://push-to-talk";

#[derive(Default)]
pub struct PanicShortcut(pub AtomicBool);

#[derive(Default)]
pub struct PushToTalk(pub AtomicBool);

#[derive(Default)]
pub struct Hotkeys {
    panic: std::sync::Mutex<Option<Shortcut>>,
    push_to_talk: std::sync::Mutex<Option<Shortcut>>,
}

#[tauri::command]
fn get_readiness(shortcut: tauri::State<'_, PanicShortcut>) -> Readiness {
    Readiness::collect(env!("CARGO_PKG_VERSION"), shortcut.0.load(Ordering::SeqCst))
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn hide_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

#[tauri::command]
fn stop_agent() {
    CONTROL.stop();
    engine::release_input();
}

#[tauri::command]
fn resume_agent() -> Result<(), String> {
    CONTROL.resume()
}

fn panic_stop(app: &AppHandle) {
    stop_agent();
    show_main(app);
    let _ = app.emit(EVENT_STOP, ());
}

fn quit_gracefully(app: &AppHandle) {
    stop_agent();
    let _ = app.emit(EVENT_STOP, ());
    QUITTING.store(true, Ordering::SeqCst);
    app.exit(0);
}

fn handle_menu_action(app: &AppHandle, id: &str) {
    match id {
        MENU_CHECK => {
            show_main(app);
            let _ = app.emit(EVENT_MENU, "check");
        }
        MENU_STOP => panic_stop(app),
        MENU_HIDE => hide_main(app),
        MENU_SHOW => show_main(app),
        MENU_QUIT => quit_gracefully(app),
        _ => {}
    }
}

fn build_app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let metadata = AboutMetadata {
        name: Some("Windfall".into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        comments: Some("Voice and screen operator for Windows.".into()),
        ..Default::default()
    };

    let check = MenuItemBuilder::with_id(MENU_CHECK, "Run System Check")
        .accelerator("CmdOrCtrl+Shift+R")
        .build(app)?;
    let stop = MenuItemBuilder::with_id(MENU_STOP, "Stop Everything")
        .accelerator("CmdOrCtrl+Alt+Escape")
        .build(app)?;
    let hide = MenuItemBuilder::with_id(MENU_HIDE, "Hide Windfall")
        .accelerator("CmdOrCtrl+W")
        .build(app)?;
    let quit = MenuItemBuilder::with_id(MENU_QUIT, "Quit Windfall")
        .accelerator("CmdOrCtrl+Q")
        .build(app)?;

    let app_menu = SubmenuBuilder::new(app, "Windfall")
        .about(Some(metadata))
        .separator()
        .item(&check)
        .item(&stop)
        .separator()
        .item(&hide)
        .item(&quit)
        .build()?;

    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;

    MenuBuilder::new(app)
        .items(&[&app_menu, &edit_menu])
        .build()
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItemBuilder::with_id(MENU_SHOW, "Open Windfall").build(app)?;
    let stop = MenuItemBuilder::with_id(MENU_STOP, "Stop Everything").build(app)?;
    let quit = MenuItemBuilder::with_id(MENU_QUIT, "Quit Windfall").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&show)
        .item(&stop)
        .separator()
        .item(&quit)
        .build()?;

    let mut builder = TrayIconBuilder::with_id("windfall-tray")
        .tooltip("Windfall")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| handle_menu_action(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let hotkeys = app.state::<Hotkeys>();
                    let is_ptt = hotkeys
                        .push_to_talk
                        .lock()
                        .map(|s| s.as_ref() == Some(shortcut))
                        .unwrap_or(false);
                    if is_ptt {
                        let pressed = event.state == ShortcutState::Pressed;
                        let _ = app.emit(EVENT_PUSH_TO_TALK, pressed);
                    } else if event.state == ShortcutState::Pressed {
                        panic_stop(app);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            get_readiness,
            stop_agent,
            resume_agent,
            engine::set_provider_key,
            engine::has_provider_key,
            engine::clear_provider_key,
            engine::get_settings,
            engine::save_settings,
            engine::plan_next,
            engine::perform_action,
            engine::run_agent,
            engine::get_onboarding,
            engine::get_last_journal,
            engine::get_support_bundle,
            engine::test_provider,
            engine::start_recording,
            engine::stop_recording,
            updater::check_update,
            updater::download_update,
            updater::install_update,
            updater::get_rollback,
            updater::run_rollback
        ])
        .setup(|app| {
            let handle = app.handle();
            platform::enable_dpi_awareness();
            if let Ok(dir) = handle.path().app_data_dir() {
                let crash_dir = dir.join("crash");
                let default_hook = std::panic::take_hook();
                std::panic::set_hook(Box::new(move |info| {
                    let message = info
                        .payload()
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| info.payload().downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "unknown panic".into());
                    let location = info
                        .location()
                        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                        .unwrap_or_default();
                    let _ = windfall_core::crash::write_crash(
                        &crash_dir,
                        &message,
                        &location,
                        env!("CARGO_PKG_VERSION"),
                    );
                    default_hook(info);
                }));
            }
            app.manage(PanicShortcut::default());
            app.manage(engine::ProviderTested::default());
            app.manage(PushToTalk::default());
            app.manage(Hotkeys::default());

            let menu = build_app_menu(handle)?;
            app.set_menu(menu)?;
            app.on_menu_event(|app, event| handle_menu_action(app, event.id().as_ref()));

            match PANIC_SHORTCUT.parse::<Shortcut>() {
                Ok(shortcut) => match app.global_shortcut().register(shortcut) {
                    Ok(()) => {
                        app.state::<PanicShortcut>().0.store(true, Ordering::SeqCst);
                        if let Ok(mut slot) = app.state::<Hotkeys>().panic.lock() {
                            *slot = Some(shortcut);
                        }
                    }
                    Err(error) => {
                        eprintln!("Windfall: panic shortcut unavailable: {error}");
                    }
                },
                Err(error) => {
                    eprintln!("Windfall: invalid panic shortcut: {error}");
                }
            }

            let settings = engine::get_settings(handle.clone());
            engine::apply_launch_at_login(settings.launch_at_login);
            match settings.push_to_talk.parse::<Shortcut>() {
                Ok(shortcut) => match app.global_shortcut().register(shortcut) {
                    Ok(()) => {
                        app.state::<PushToTalk>().0.store(true, Ordering::SeqCst);
                        if let Ok(mut slot) = app.state::<Hotkeys>().push_to_talk.lock() {
                            *slot = Some(shortcut);
                        }
                    }
                    Err(error) => {
                        eprintln!("Windfall: push-to-talk shortcut unavailable: {error}");
                    }
                },
                Err(error) => {
                    eprintln!("Windfall: invalid push-to-talk shortcut: {error}");
                }
            }

            build_tray(handle)?;
            show_main(handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if !QUITTING.load(Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Windfall");
}
