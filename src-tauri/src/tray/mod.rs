use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, WebviewWindowBuilder};

use crate::commands::downloads::{pause_all_downloads, resume_all_downloads};
use crate::models::AppState;

pub const MAIN_WINDOW_LABEL: &str = "main";
const TRAY_ID: &str = "kinetixdm-tray";
const TRAY_TOOLTIP: &str = "KinetixDM — Download Manager";

const MENU_ID_SHOW_HIDE: &str = "tray_show_hide";
const MENU_ID_PAUSE_ALL: &str = "tray_pause_all";
const MENU_ID_RESUME_ALL: &str = "tray_resume_all";
const MENU_ID_EXIT: &str = "tray_exit";

pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let show_hide = MenuItem::with_id(app, MENU_ID_SHOW_HIDE, "Hide / Show", true, None::<&str>)?;
    let sep_top = PredefinedMenuItem::separator(app)?;
    let pause_all = MenuItem::with_id(app, MENU_ID_PAUSE_ALL, "Pause All", true, None::<&str>)?;
    let resume_all = MenuItem::with_id(app, MENU_ID_RESUME_ALL, "Resume All", true, None::<&str>)?;
    let sep_bottom = PredefinedMenuItem::separator(app)?;
    let exit_item = MenuItem::with_id(app, MENU_ID_EXIT, "Exit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&show_hide, &sep_top, &pause_all, &resume_all, &sep_bottom, &exit_item],
    )?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(TRAY_TOOLTIP)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        })
        .on_tray_icon_event(|tray, event| {
            let is_left_click_up = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            );
            if is_left_click_up {
                toggle_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

fn handle_menu_event(app: &AppHandle, menu_id: &str) {
    match menu_id {
        MENU_ID_SHOW_HIDE => {
            toggle_main_window(app);
        }
        MENU_ID_PAUSE_ALL => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let state_ref = Arc::clone(state.inner());
                let app_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = pause_all_downloads(Some(app_handle), state_ref).await;
                });
            }
        }
        MENU_ID_RESUME_ALL => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let state_ref = Arc::clone(state.inner());
                let app_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = resume_all_downloads(Some(app_handle), state_ref).await;
                });
            }
        }
        MENU_ID_EXIT => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                state.request_exit();
            }
            app.exit(0);
        }
        _ => {}
    }
}

/// Toggles the main WebView2 window. When `minimize_to_tray` is enabled, hiding destroys
/// the window to keep background idle RAM minimal, recreating it on demand from config.
pub fn toggle_main_window(app: &AppHandle) {
    let minimize_to_tray = app
        .try_state::<Arc<AppState>>()
        .map(|s| s.should_minimize_to_tray())
        .unwrap_or(true);

    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let is_visible = window.is_visible().unwrap_or(false);
        let is_minimized = window.is_minimized().unwrap_or(false);
        let should_hide = is_visible && !is_minimized;

        if should_hide {
            if minimize_to_tray {
                let _ = window.close();
            } else {
                let _ = window.hide();
            }
        } else {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        return;
    }

    recreate_main_window(app);
}

fn bring_window_to_front(window: &tauri::WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    // Temporarily toggle topmost so Windows lifts KinetixDM above the active browser window.
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
    let _ = window.set_always_on_top(false);
}

/// Ensures the main WebView2 window is visible and focused, recreating it if destroyed
/// in low-RAM tray mode.
pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        bring_window_to_front(&window);
        return;
    }
    recreate_main_window(app);
}

fn recreate_main_window(app: &AppHandle) {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW_LABEL)
        .or_else(|| app.config().app.windows.first());

    let Some(window_config) = config else {
        return;
    };

    if let Ok(builder) = WebviewWindowBuilder::from_config(app, window_config) {
        if let Ok(window) = builder.build() {
            bring_window_to_front(&window);
        }
    }
}

pub fn should_prevent_exit(exit_code: Option<i32>, is_exiting: bool, minimize_to_tray: bool) -> bool {
    let explicit_exit = exit_code.is_some() || is_exiting;
    !explicit_exit && minimize_to_tray
}

#[cfg(test)]
mod tests {
    use super::should_prevent_exit;

    #[test]
    fn should_prevent_exit_respects_flag_and_exit_intent() {
        assert!(should_prevent_exit(None, false, true));
        assert!(!should_prevent_exit(None, false, false));
        assert!(!should_prevent_exit(None, true, true));
        assert!(!should_prevent_exit(Some(0), false, true));
    }
}
