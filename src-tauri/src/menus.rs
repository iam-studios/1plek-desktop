//! The tray menu and (on Mac) the menu bar of the app, with shortcuts.
//!
//! What's in them comes partly from the 1plek page (`set_shortcuts`): the parts
//! of 1plek you use and the top of "Waiting for you". Choosing one tells the
//! page to open it (`desktop://open`), so the page doesn't reload.

use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_autostart::ManagerExt as _;

use crate::i18n::{t, Text};
use crate::shortcuts::Shortcuts;

/// Ids of menu items. App and waiting items carry their index in the list.
pub mod id {
    pub const OPEN: &str = "open";
    pub const NEW_MESSAGE: &str = "new-message";
    pub const NEW_WINDOW: &str = "new-window";
    pub const SETTINGS: &str = "settings";
    pub const SEARCH: &str = "search";
    pub const RELOAD: &str = "reload";
    pub const SWITCH: &str = "switch";
    pub const AUTOSTART: &str = "autostart";
    pub const UPDATE: &str = "update";
    pub const QUIT: &str = "quit";
    pub const WHATS_NEW: &str = "whats-new";
    pub const APP: &str = "app:";
    pub const APP_WINDOW: &str = "appwin:";
    pub const WAITING: &str = "wait:";
    pub const WINDOW: &str = "win:";
}

type Items<'a, R> = Vec<Box<dyn IsMenuItem<R> + 'a>>;

/// "Check for updates", or "Restart to update" once a new version is installed.
fn update_item<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<MenuItem<R>> {
    let label = if crate::update_ready(app).is_some() {
        t(Text::RestartToUpdate)
    } else if crate::update_available(app).is_some() {
        t(Text::UpdateNow)
    } else {
        t(Text::TrayUpdate)
    };
    item(app, id::UPDATE, label, None)
}

fn item<R: Runtime>(app: &AppHandle<R>, id: &str, label: &str, accel: Option<&str>) -> tauri::Result<MenuItem<R>> {
    MenuItem::with_id(app, id, label, true, accel)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn app_items<R: Runtime>(app: &AppHandle<R>, s: &Shortcuts, prefix: &str, with_keys: bool) -> tauri::Result<Items<'static, R>> {
    let mut out: Items<R> = Vec::new();
    for (i, a) in s.apps.iter().enumerate() {
        let accel = (with_keys && i < 9).then(|| format!("CmdOrCtrl+{}", i + 1));
        out.push(Box::new(item(app, &format!("{prefix}{i}"), &a.label, accel.as_deref())?));
    }
    Ok(out)
}

fn refs<'a, R: Runtime>(items: &'a Items<'_, R>) -> Vec<&'a dyn IsMenuItem<R>> {
    items.iter().map(|b| b.as_ref() as &dyn IsMenuItem<R>).collect()
}

/// The tray menu: only quick things (Jasper 2026-12-03: "inbox, HR,
/// declaraties, voorraad horen hier niet"). Open, new message, the calendar
/// and attendance in a window of their own, what's waiting, updates, quit.
/// Switching workspace and opening at login live in the app menu on Mac; on
/// Windows and Linux there is no app menu, so they stay here.
pub fn tray_menu<R: Runtime>(app: &AppHandle<R>, s: &Shortcuts) -> tauri::Result<Menu<R>> {
    let mut items: Items<R> = Vec::new();
    items.push(Box::new(item(app, id::OPEN, t(Text::TrayOpen), None)?));
    items.push(Box::new(item(app, id::NEW_MESSAGE, t(Text::NewMessage), None)?));
    for (i, w) in s.windows.iter().enumerate() {
        items.push(Box::new(item(app, &format!("{}{i}", id::WINDOW), &w.label, None)?));
    }

    if !s.labels.waiting.is_empty() {
        items.push(Box::new(PredefinedMenuItem::separator(app)?));
        items.push(Box::new(MenuItem::new(app, &s.labels.waiting, false, None::<&str>)?));
        if s.waiting.is_empty() {
            items.push(Box::new(MenuItem::new(app, &s.labels.nothing_waiting, false, None::<&str>)?));
        }
        for (i, w) in s.waiting.iter().enumerate() {
            items.push(Box::new(item(app, &format!("{}{i}", id::WAITING), &w.label, None)?));
        }
    }

    items.push(Box::new(PredefinedMenuItem::separator(app)?));
    if !cfg!(target_os = "macos") {
        items.push(Box::new(item(app, id::SETTINGS, t(Text::Settings), None)?));
        items.push(Box::new(item(app, id::SWITCH, t(Text::TraySwitch), None)?));
        items.push(Box::new(autostart_item(app)?));
    }
    items.push(Box::new(update_item(app)?));
    items.push(Box::new(PredefinedMenuItem::separator(app)?));
    items.push(Box::new(item(app, id::QUIT, t(Text::TrayQuit), None)?));

    Menu::with_items(app, &refs(&items))
}

fn autostart_item<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<CheckMenuItem<R>> {
    let on = app.autolaunch().is_enabled().unwrap_or(false);
    CheckMenuItem::with_id(app, id::AUTOSTART, t(Text::TrayAutostart), true, on, None::<&str>)
}

/// The menu bar on Mac: the standard app and edit menus (copy and paste need
/// them), plus new message/window, search, the parts of 1plek under ⌘1-⌘9 and
/// the window menu.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn app_menu<R: Runtime>(app: &AppHandle<R>, s: &Shortcuts) -> tauri::Result<Menu<R>> {
    let app_menu = Submenu::with_items(
        app,
        "1plek",
        true,
        &[
            &PredefinedMenuItem::about(app, None, None)?,
            &update_item(app)?,
            &PredefinedMenuItem::separator(app)?,
            &item(app, id::SETTINGS, t(Text::Settings), Some("CmdOrCtrl+,"))?,
            &item(app, id::SWITCH, t(Text::TraySwitch), None)?,
            &autostart_item(app)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        t(Text::MenuFile),
        true,
        &[
            &item(app, id::NEW_MESSAGE, t(Text::NewMessage), Some("CmdOrCtrl+N"))?,
            &item(app, id::NEW_WINDOW, t(Text::NewWindow), Some("CmdOrCtrl+Shift+N"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        t(Text::MenuEdit),
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let mut view_items: Items<R> = Vec::new();
    view_items.push(Box::new(item(app, id::SEARCH, t(Text::Search), Some("CmdOrCtrl+K"))?));
    if !s.apps.is_empty() {
        view_items.push(Box::new(PredefinedMenuItem::separator(app)?));
        view_items.extend(app_items(app, s, id::APP, true)?);
    }
    view_items.push(Box::new(PredefinedMenuItem::separator(app)?));
    view_items.push(Box::new(item(app, id::RELOAD, t(Text::Reload), Some("CmdOrCtrl+R"))?));
    view_items.push(Box::new(PredefinedMenuItem::fullscreen(app, None)?));
    let view = Submenu::with_items(app, t(Text::MenuView), true, &refs(&view_items))?;
    let window = Submenu::with_items(
        app,
        t(Text::MenuWindow),
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &item(app, id::OPEN, t(Text::TrayOpen), None)?,
        ],
    )?;
    // The Help menu: macOS puts its search field here, which finds any menu
    // item by name.
    let help = Submenu::with_items(
        app,
        t(Text::MenuHelp),
        true,
        &[&item(app, id::WHATS_NEW, t(Text::WhatsNew), None)?],
    )?;
    Menu::with_items(app, &[&app_menu, &file, &edit, &view, &window, &help])
}

/// Set the menu bar and tell macOS which menus are the Window and Help menu:
/// it then lists the open windows in the first (main window, a new message, a
/// calendar window) and puts its search field in the second. Only works once
/// the menu is the app's menu, so always set the menu through here.
#[cfg(target_os = "macos")]
pub fn install_app_menu<R: Runtime>(app: &AppHandle<R>, menu: Menu<R>) -> tauri::Result<()> {
    app.set_menu(menu.clone())?;
    for entry in menu.items()? {
        if let tauri::menu::MenuItemKind::Submenu(sub) = entry {
            let text = sub.text().unwrap_or_default();
            if text == t(Text::MenuWindow) {
                let _ = sub.set_as_windows_menu_for_nsapp();
            } else if text == t(Text::MenuHelp) {
                let _ = sub.set_as_help_menu_for_nsapp();
            }
        }
    }
    Ok(())
}

/// Rebuild the tray menu and (Mac) the menu bar with the latest shortcuts.
pub fn refresh<R: Runtime>(app: &AppHandle<R>, s: &Shortcuts) {
    if let Some(tray) = app.tray_by_id(crate::TRAY) {
        if let Ok(menu) = tray_menu(app, s) {
            let _ = tray.set_menu(Some(menu));
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(menu) = app_menu(app, s) {
        let _ = install_app_menu(app, menu);
    }
}

/// Ask the page in the main window to open a path without reloading.
pub fn open_in_main<R: Runtime>(app: &AppHandle<R>, path: &str) {
    crate::show_main(app);
    let _ = app.emit_to(crate::MAIN, "desktop://open", serde_json::json!({ "path": path }));
}

/// Search in the window you're working in (or the main window).
pub fn search<R: Runtime>(app: &AppHandle<R>) {
    let target = app
        .webview_windows()
        .into_values()
        .find(|w| w.is_focused().unwrap_or(false))
        .map(|w| w.label().to_string())
        .unwrap_or_else(|| crate::MAIN.to_string());
    if target == crate::MAIN {
        crate::show_main(app);
    }
    let _ = app.emit_to(target.as_str(), "desktop://search", ());
}

pub fn reload_focused<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.webview_windows().into_values().find(|w| w.is_focused().unwrap_or(false)) {
        let _ = w.eval("window.location.reload()");
    }
}
