//! 1plek as a desktop app: a window that loads your workspace (the same app as
//! in the browser), plus what a browser can't do: a tray icon with the number
//! of things waiting for you, system notifications, `oneplek://` links,
//! opening at login and automatic updates.
//!
//! The 1plek code itself isn't here: the app loads the workspace from the
//! server. What the page may call is listed in `capabilities/`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use shortcuts::Shortcuts;
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

mod brand_view;
mod browser_login;
mod day_icons;
mod i18n;
mod menus;
mod notifications;
mod popover;
mod shortcuts;
mod workspace;

use browser_login::BrowserLogin;
use i18n::{t, Text};

pub(crate) const MAIN: &str = "main";
pub(crate) const TRAY: &str = "tray";

#[derive(Default)]
struct Workspace(Mutex<Option<Url>>);

/// The version that is installed and waits for a restart, if any.
#[derive(Default)]
struct UpdateReady(Mutex<Option<String>>);

pub(crate) fn update_ready<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.state::<UpdateReady>().0.lock().ok().and_then(|v| v.clone())
}

/// A newer version exists but is not installed yet. On Windows installing
/// closes the app, so that only happens when you ask for it (the page's
/// "Update" button, or the menu).
#[derive(Default)]
struct UpdateAvailable(Mutex<Option<String>>);

pub(crate) fn update_available<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.state::<UpdateAvailable>().0.lock().ok().and_then(|v| v.clone())
}

/// When the page last asked to look for a new version (seconds since start).
static LAST_PAGE_CHECK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What the page told us for the menus (see shortcuts.rs).
#[derive(Default)]
pub(crate) struct ShortcutState(pub(crate) Mutex<Shortcuts>);

/// Domains of windows inside a 1plek page (an order chat or brand admin on
/// the brand's own domain), announced by the page right before it loads one.
#[derive(Default)]
struct FrameOrigins(Mutex<Vec<String>>);

/// Where the Mac window buttons sit: vertically centred in the 44px-high
/// 1plek menu bar (and the start screen keeps that spot free too).
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHTS_X: f64 = 18.0;
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHTS_Y: f64 = 22.0;
/// Tells the page the window has no title bar of its own (see
/// `src/lib/desktop-bridge.ts` in 1plek).
#[cfg(target_os = "macos")]
const OVERLAY_FLAG: &str = "window.__ONEPLEK_DESKTOP__ = Object.freeze({ titleBar: 'overlay' });";

static WINDOW_SEQ: AtomicU32 = AtomicU32::new(1);

pub(crate) fn current<R: Runtime>(app: &AppHandle<R>) -> Option<Url> {
    app.state::<Workspace>().0.lock().ok().and_then(|w| w.clone())
}

/// Outside 1plek? Open it in the regular browser and keep the app where it is.
/// That's also how Google sign-in and links in emails end up in the browser.
pub(crate) fn keep_or_open_outside<R: Runtime>(app: &AppHandle<R>, url: &Url) -> bool {
    if workspace::is_ours(url, current(app).as_ref()) {
        return true;
    }
    // Every frame load comes through here, also an embedded brand window (the
    // order chat on the brand's own domain). Those stay in the app.
    let brand = app
        .state::<ShortcutState>()
        .0
        .lock()
        .map(|s| shortcuts::is_brand_origin(url, &s.origins))
        .unwrap_or(false)
        || app
            .state::<FrameOrigins>()
            .0
            .lock()
            .map(|o| shortcuts::is_brand_origin(url, &o))
            .unwrap_or(false)
        || shortcuts::is_video_player(url);
    if brand {
        return true;
    }
    if matches!(url.scheme(), "https" | "http" | "mailto" | "tel") {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
    false
}

/// A window with the rules every 1plek window follows.
pub(crate) fn window_builder<'a, R: Runtime>(
    app: &'a AppHandle<R>,
    label: &str,
    url: WebviewUrl,
) -> WebviewWindowBuilder<'a, R, AppHandle<R>> {
    let nav_app = app.clone();
    let new_app = app.clone();
    let load_app = app.clone();
    WebviewWindowBuilder::new(app, label, url)
        .title("1plek")
        // Let the page handle dropped files itself (a screenshot dragged
        // onto a chat or note). With the native handler on, the page never
        // gets the drop.
        .disable_drag_drop_handler()
        // A new page in the window: the brand pane of the old page goes away.
        .on_page_load(move |webview, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                brand_view::hide_for(&load_app, webview.label());
            }
        })
        .on_navigation(move |url| keep_or_open_outside(&nav_app, url))
        .on_new_window(move |url, features| {
            // A separate 1plek window (new message, reply, conversation in
            // its own window) becomes a real app window.
            if !keep_or_open_outside(&new_app, &url) {
                return NewWindowResponse::Deny;
            }
            let label = format!("w{}", WINDOW_SEQ.fetch_add(1, Ordering::Relaxed));
            match window_builder(&new_app, &label, WebviewUrl::External("about:blank".parse().unwrap()))
                .window_features(features)
                .on_document_title_changed(|w, title| {
                    let _ = w.set_title(&title);
                })
                .build()
            {
                Ok(window) => NewWindowResponse::Create { window },
                Err(_) => NewWindowResponse::Deny,
            }
        })
}

fn main_window<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window(MAIN)
}

pub(crate) fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = main_window(app) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Go to an address inside 1plek in the main window (deep link, menu).
fn navigate_main<R: Runtime>(app: &AppHandle<R>, url: Url) {
    if let Some(w) = main_window(app) {
        let _ = w.navigate(url);
    }
    show_main(app);
}

/// `oneplek://iam.1plek.com/inbox?conversation=12` → https://iam.1plek.com/inbox?conversation=12.
/// `oneplek://open?url=…` works too. Only 1plek addresses; anything else is ignored.
fn handle_deep_link<R: Runtime>(app: &AppHandle<R>, raw: &Url) {
    // A mailto: link anywhere on the computer (Mac, once 1plek is the default
    // mail app): a new message in its own window.
    if raw.scheme() == "mailto" {
        match current(app).and_then(|ws| shortcuts::compose_from_mailto(&ws, raw)) {
            Some(url) => open_url_window(app, url, Some((900.0, 760.0))),
            None => show_main(app),
        }
        return;
    }
    // Back from signing in through the browser.
    if raw.path() == "/desktop-callback" {
        if let Some(redeem) = browser_login::finish(&app.state::<BrowserLogin>(), raw) {
            navigate_main(app, redeem);
        } else {
            show_main(app);
        }
        return;
    }
    let target = if raw.host_str() == Some("open") {
        raw.query_pairs()
            .find(|(k, _)| k == "url")
            .and_then(|(_, v)| Url::parse(&v).ok())
    } else {
        let host = raw.host_str().unwrap_or_default();
        let query = raw.query().map(|q| format!("?{q}")).unwrap_or_default();
        Url::parse(&format!("https://{host}{}{query}", raw.path())).ok()
    };
    let Some(target) = target else { return };
    if target.scheme() == "https" && workspace::is_ours(&target, current(app).as_ref()) {
        navigate_main(app, target);
    } else {
        show_main(app);
    }
}

/// A new app window on a 1plek address (new message, part of 1plek in its own window).
pub(crate) fn open_url_window<R: Runtime>(app: &AppHandle<R>, url: Url, size: Option<(f64, f64)>) {
    let label = format!("w{}", WINDOW_SEQ.fetch_add(1, Ordering::Relaxed));
    let (w, h) = size.unwrap_or((1280.0, 820.0));
    let _ = window_builder(app, &label, WebviewUrl::External(url))
        .inner_size(w, h)
        .on_document_title_changed(|w, title| {
            let _ = w.set_title(&title);
        })
        .build();
}

/// A named window (settings): one per key, opening it again brings it forward.
fn open_keyed_window<R: Runtime>(app: &AppHandle<R>, key: &str, path: &str) {
    let Some(url) = current(app).and_then(|ws| shortcuts::in_workspace(&ws, path)) else {
        show_main(app);
        return;
    };
    let label = format!("k-{key}");
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.navigate(url);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let _ = window_builder(app, &label, WebviewUrl::External(url))
        .inner_size(1080.0, 760.0)
        .min_inner_size(720.0, 520.0)
        .on_document_title_changed(|w, title| {
            let _ = w.set_title(&title);
        })
        .build();
}

fn open_path_in_window<R: Runtime>(app: &AppHandle<R>, path: &str, size: Option<(f64, f64)>) {
    match current(app).and_then(|ws| shortcuts::in_workspace(&ws, path)) {
        Some(url) => open_url_window(app, url, size),
        None => show_main(app),
    }
}

/// What happens when you pick something in the tray menu or the menu bar.
fn handle_menu<R: Runtime>(app: &AppHandle<R>, menu_id: &str) {
    use menus::id;
    let state = app.state::<ShortcutState>();
    let shortcuts = state.0.lock().map(|s| s.clone()).unwrap_or_default();
    let indexed = |prefix: &str, list: &[shortcuts::Shortcut]| -> Option<String> {
        let i: usize = menu_id.strip_prefix(prefix)?.parse().ok()?;
        list.get(i).map(|s| s.path.clone())
    };
    match menu_id {
        id::OPEN => show_main(app),
        id::NEW_MESSAGE => open_path_in_window(app, "/admin/compose?popup=1", Some((900.0, 760.0))),
        id::NEW_WINDOW => open_path_in_window(app, "/", None),
        // Your account, over the page in the main window (as on the web).
        id::SETTINGS => {
            show_main(app);
            let _ = app.emit_to(MAIN, "desktop://account", ());
        }
        id::SEARCH => menus::search(app),
        // "What's new" opens over the page (1plek's own list of changes).
        id::WHATS_NEW => {
            show_main(app);
            let _ = app.emit_to(MAIN, "desktop://whats-new", ());
        }
        id::RELOAD => menus::reload_focused(app),
        id::SWITCH => {
            if let Ok(mut w) = app.state::<Workspace>().0.lock() {
                *w = None;
            }
            let _ = workspace::save(app, None);
            if let Some(win) = main_window(app) {
                let _ = win.navigate(start_screen_url());
            }
            show_main(app);
        }
        id::AUTOSTART => {
            let launcher = app.autolaunch();
            let on = launcher.is_enabled().unwrap_or(false);
            let _ = if on { launcher.disable() } else { launcher.enable() };
            menus::refresh(app, &shortcuts);
        }
        // Installed already: restart into it. Otherwise look for one now.
        id::UPDATE if update_ready(app).is_some() => app.restart(),
        id::UPDATE => check_updates(app.clone(), true, update_available(app).is_some()),
        id::QUIT => app.exit(0),
        other => {
            if let Some(path) = indexed(id::WINDOW, &shortcuts.windows) {
                let key = path.trim_start_matches('/').replace('/', "-");
                open_keyed_window(app, &key, &path);
            } else if let Some(path) = indexed(id::APP_WINDOW, &shortcuts.apps) {
                open_path_in_window(app, &path, None);
            } else if let Some(path) = indexed(id::APP, &shortcuts.apps) {
                menus::open_in_main(app, &path);
            } else if let Some(path) = indexed(id::WAITING, &shortcuts.waiting) {
                menus::open_in_main(app, &path);
            } else {
                let _ = other;
            }
        }
    }
}

// ---------------------------------------------------------------- commands

/// Tells the page it runs inside the app, and which version.
#[tauri::command]
fn desktop_info(app: AppHandle) -> serde_json::Value {
    serde_json::json!({
        "app": "1plek-desktop",
        "version": app.package_info().version.to_string(),
        "platform": std::env::consts::OS,
        "updateReady": update_ready(&app),
        "updateAvailable": update_available(&app),
        "autostart": app.autolaunch().is_enabled().unwrap_or(false),
    })
}

/// The page's "Update" button: restart into the version that's installed, or
/// install the one that's waiting and then restart.
#[tauri::command]
fn restart_app(app: AppHandle) {
    if update_ready(&app).is_some() {
        app.restart();
    } else {
        check_updates(app, true, true);
    }
}

/// The page asks (when you open the bell menu, at most every 10 minutes)
/// whether there is a new version. The answer comes as an event.
#[tauri::command]
fn check_update(app: AppHandle) {
    let now = START.elapsed().as_secs() + 1;
    let last = LAST_PAGE_CHECK.load(std::sync::atomic::Ordering::Relaxed);
    if last != 0 && now.saturating_sub(last) < 600 {
        return;
    }
    LAST_PAGE_CHECK.store(now, std::sync::atomic::Ordering::Relaxed);
    check_updates(app, false, false);
}

static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

/// The number of things waiting for you: on the Dock icon (Mac, Linux) and in
/// the tray (everywhere).
#[tauri::command]
fn set_unread(app: AppHandle, count: u32) {
    let count = count.min(9999);
    if let Some(w) = main_window(&app) {
        let _ = w.set_badge_count(if count == 0 { None } else { Some(count as i64) });
    }
    if let Some(tray) = app.tray_by_id(TRAY) {
        let tip = if count == 0 { "1plek".to_string() } else { i18n::waiting(count) };
        let _ = tray.set_tooltip(Some(tip));
    }
}

/// A system notification. The page decides what it says, what a click opens
/// (`path`, inside the workspace) and whether it can be answered from the
/// notification (`replyTo`, a conversation id; Mac only).
#[tauri::command]
fn notify(
    app: AppHandle,
    title: String,
    body: Option<String>,
    path: Option<String>,
    reply_to: Option<i64>,
) -> Result<(), String> {
    let title: String = title.chars().take(120).collect();
    let body: String = body.unwrap_or_default().chars().take(400).collect();
    notifications::show(&app, title, body, path, reply_to)
}

/// Choose the workspace (from the start screen or "Switch workspace").
#[tauri::command]
fn choose_workspace(
    app: AppHandle,
    state: State<Workspace>,
    address: String,
    email: Option<String>,
) -> Result<String, String> {
    let url = workspace::normalize(&address).ok_or(t(Text::InvalidAddress))?;
    workspace::save(&app, Some(&url))?;
    *state.0.lock().map_err(|_| "locked")? = Some(url.clone());
    // From the start screen with an e-mail address: straight to signing in,
    // with the address already filled in.
    let target = match email.as_deref().filter(|e| workspace::plausible_email(e)) {
        Some(e) => {
            let mut login = url.join("/login").unwrap_or_else(|_| url.clone());
            login.query_pairs_mut().append_pair("email", e.trim());
            login
        }
        None => url.clone(),
    };
    navigate_main(&app, target);
    Ok(url.to_string())
}

#[tauri::command]
fn current_workspace(state: State<Workspace>) -> Option<String> {
    state.0.lock().ok().and_then(|w| w.as_ref().map(|u| u.to_string()))
}

/// Sign in through the regular browser: opens the sign-in page there and waits
/// for the `oneplek://` link back (see browser_login.rs).
#[tauri::command]
fn browser_login(
    app: AppHandle,
    login: State<BrowserLogin>,
    hint: Option<String>,
    google: Option<bool>,
) -> Result<(), String> {
    let ws = current(&app).ok_or(t(Text::ChooseWorkspaceFirst))?;
    let url = browser_login::start(&login, &ws, hint.as_deref(), google.unwrap_or(false))
        .ok_or(t(Text::CouldNotStartLogin))?;
    app.opener().open_url(url.as_str(), None::<&str>).map_err(|e| e.to_string())
}

/// A page asks for its settings as a window of their own (account, company
/// settings). `key` keeps one window per kind; the path stays in the workspace.
#[tauri::command]
// async: on Windows, building a window inside a synchronous command
// deadlocks (the new window stays white and won't close).
async fn open_window(app: AppHandle, path: String, key: String) -> Result<(), String> {
    let key_ok = !key.is_empty() && key.len() <= 30 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !key_ok || !shortcuts::safe_path(&path) {
        return Err("invalid".into());
    }
    open_keyed_window(&app, &key, &path);
    Ok(())
}

/// From a separate window: open something in the main window (and close this one).
#[tauri::command]
fn open_in_main(app: AppHandle, window: tauri::WebviewWindow, path: String, close: Option<bool>) -> Result<(), String> {
    if !shortcuts::safe_path(&path) {
        return Err("invalid".into());
    }
    menus::open_in_main(&app, &path);
    if close.unwrap_or(false) && window.label() != MAIN {
        let _ = window.close();
    }
    Ok(())
}

/// Close the separate window the page runs in (never the main window).
#[tauri::command]
fn close_window(app: AppHandle, window: tauri::WebviewWindow) {
    if window.label() == popover::LABEL {
        popover::hide(&app, &window);
    } else if window.label() != MAIN {
        let _ = window.close();
    }
}

/// The parts of 1plek and the top of "Waiting for you", for the menus.
#[tauri::command]
fn set_shortcuts(app: AppHandle, state: State<ShortcutState>, shortcuts: Shortcuts) {
    let cleaned = shortcuts.cleaned();
    // The menus in the language of your account (not of the computer).
    let lang_changed = cleaned.lang.as_deref().is_some_and(i18n::set_from_page);
    if let Ok(mut s) = state.0.lock() {
        let popover_same = s.popover == cleaned.popover && !lang_changed;
        let menus_same = popover_same
            && s.apps == cleaned.apps
            && s.waiting == cleaned.waiting
            && s.windows == cleaned.windows
            && s.labels.waiting == cleaned.labels.waiting;
        let origins_same = s.origins == cleaned.origins;
        if menus_same && origins_same {
            return;
        }
        if menus_same {
            *s = cleaned;
            return;
        }
        *s = cleaned.clone();
    }
    menus::refresh(&app, &cleaned);
    popover::refresh_icon(&app);
}

/// A page is about to load a window on another domain inside itself (an
/// order chat, a brand's admin). Works for any company with its own app,
/// without a list in the app. Only plain https origins; at most a few dozen.
#[tauri::command]
fn allow_frame(state: State<FrameOrigins>, origin: String) -> Result<(), String> {
    let mut list = state.0.lock().map_err(|_| "locked")?;
    shortcuts::add_origin(&mut list, &origin).then_some(()).ok_or_else(|| "invalid".into())
}

/// Light or dark, following the theme of 1plek: the title bar on Windows,
/// the window background everywhere (no white flash in a dark theme).
#[tauri::command]
fn set_theme(app: AppHandle, dark: bool) {
    app.set_theme(Some(if dark { tauri::Theme::Dark } else { tauri::Theme::Light }));
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    if enabled { launcher.enable() } else { launcher.disable() }.map_err(|e| e.to_string())?;
    let on = launcher.is_enabled().map_err(|e| e.to_string())?;
    // The check mark in the app and tray menu follows the switch on the page.
    let shortcuts = app.state::<ShortcutState>().0.lock().map(|s| s.clone()).unwrap_or_default();
    menus::refresh(&app, &shortcuts);
    Ok(on)
}

// ------------------------------------------------------------------- tray

/// Back to the start screen (choosing a workspace), served by the app itself.
fn start_screen_url() -> Url {
    let raw = if cfg!(any(target_os = "macos", target_os = "linux")) {
        "tauri://localhost/index.html"
    } else {
        "http://tauri.localhost/index.html"
    };
    raw.parse().unwrap()
}

fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let menu = menus::tray_menu(app, &Shortcuts::default())?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("1plek")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } =
                event
            {
                // The calendar under the icon; without one, as before.
                if !popover::toggle(tray.app_handle(), rect) && !cfg!(target_os = "macos") {
                    show_main(tray.app_handle());
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

// --------------------------------------------------------------- updates

/// Checks for a new version and installs it. It takes effect at the next
/// start; the app never interrupts your work to ask.
fn check_updates<R: Runtime>(app: AppHandle<R>, from_menu: bool, restart: bool) {
    use tauri_plugin_updater::UpdaterExt;
    tauri::async_runtime::spawn(async move {
        let Ok(updater) = app.updater() else { return };
        match updater.check().await {
            Ok(Some(update)) => {
                let version = update.version.clone();
                let refresh = |app: &AppHandle<R>| {
                    let shortcuts = app.state::<ShortcutState>().0.lock().map(|s| s.clone()).unwrap_or_default();
                    menus::refresh(app, &shortcuts);
                };
                // Windows closes the app to install, so there we only say a new
                // version is there and install when you ask (button or menu).
                if cfg!(target_os = "windows") && !from_menu {
                    if let Ok(mut available) = app.state::<UpdateAvailable>().0.lock() {
                        *available = Some(version.clone());
                    }
                    refresh(&app);
                    let _ = app.emit("desktop://update-available", version);
                    return;
                }
                let _ = app.emit("desktop://update-installing", version.clone());
                if update.download_and_install(|_, _| {}, || {}).await.is_ok() {
                    // No system notification (those are for messages from
                    // people): the page shows a quiet "Update" button, and the
                    // menus say "Restart to update". Doing nothing is fine too;
                    // the new version starts next time.
                    if let Ok(mut ready) = app.state::<UpdateReady>().0.lock() {
                        *ready = Some(version.clone());
                    }
                    if let Ok(mut available) = app.state::<UpdateAvailable>().0.lock() {
                        *available = None;
                    }
                    refresh(&app);
                    let _ = app.emit("desktop://update-installed", version);
                    if restart {
                        app.restart();
                    }
                } else {
                    let _ = app.emit("desktop://update-failed", version);
                }
            }
            Ok(None) if from_menu => {
                let _ = app
                    .notification()
                    .builder()
                    .title(t(Text::UpToDateTitle))
                    .body(t(Text::UpToDateBody))
                    .show();
            }
            _ => {}
        }
    });
}

// ------------------------------------------------------------------ start

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // One instance: a second launch (or a oneplek:// link) goes to the
        // window that's already open.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(
            // The calendar under the tray icon is placed by us every time it
            // opens; a remembered spot (and "was visible") must not win.
            tauri_plugin_window_state::Builder::default().with_denylist(&[popover::LABEL]).build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .manage(Workspace::default())
        .manage(BrowserLogin::default())
        .manage(ShortcutState::default())
        .manage(FrameOrigins::default())
        .manage(popover::Popover::default())
        .manage(UpdateReady::default())
        .manage(UpdateAvailable::default())
        .manage(brand_view::BrandViews::default())
        .manage(notifications::Targets::default())
        .invoke_handler(tauri::generate_handler![
            desktop_info,
            set_unread,
            notify,
            choose_workspace,
            current_workspace,
            set_autostart,
            set_shortcuts,
            open_window,
            open_in_main,
            close_window,
            browser_login,
            allow_frame,
            brand_view::brand_view_show,
            brand_view::brand_view_bounds,
            brand_view::brand_view_hide,
            set_theme,
            restart_app,
            check_update
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let saved = workspace::load(&handle);
            *app.state::<Workspace>().0.lock().unwrap() = saved.clone();

            // Development only: start on a given 1plek address (a sign-in
            // link for testing against the Mini). Never in a release build.
            #[cfg(debug_assertions)]
            let saved = match std::env::var("ONEPLEK_START_URL").ok().and_then(|u| Url::parse(&u).ok()) {
                Some(u) if workspace::is_ours(&u, saved.as_ref()) => Some(u),
                _ => saved,
            };
            let start = match saved {
                Some(url) => WebviewUrl::External(url),
                None => WebviewUrl::App("index.html".into()),
            };
            // Opened at login: only in the tray, no window.
            let hidden = std::env::args().any(|a| a == "--hidden");
            let main = window_builder(&handle, MAIN, start)
                .inner_size(1360.0, 860.0)
                .min_inner_size(900.0, 600.0)
                .visible(!hidden);
            // Mac: no grey title bar above the page. The window buttons sit in
            // the 1plek menu bar (as in Spotify and Notion); the page leaves
            // room for them and makes its empty spots the handle to drag the
            // window, once it reads this flag.
            #[cfg(target_os = "macos")]
            let main = main
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                .traffic_light_position(tauri::LogicalPosition::new(TRAFFIC_LIGHTS_X, TRAFFIC_LIGHTS_Y))
                .initialization_script(OVERLAY_FLAG);
            main.build()?;

            build_tray(&handle)?;
            notifications::listen(&handle);
            popover::watch_date(handle.clone());
            // Mac: our own menu bar (new message, ⌘1-⌘9, search). Windows and
            // Linux would draw it inside the window, so there it stays off.
            #[cfg(target_os = "macos")]
            menus::install_app_menu(&handle, menus::app_menu(&handle, &Shortcuts::default())?)?;
            // One handler for every menu (tray and menu bar), so nothing runs twice.
            app.on_menu_event(|app, event| handle_menu(app, event.id().as_ref()));

            #[cfg(any(windows, target_os = "linux"))]
            {
                let _ = app.deep_link().register_all();
            }
            let dl = handle.clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    handle_deep_link(&dl, &url);
                }
            });

            if !cfg!(debug_assertions) {
                check_updates(handle.clone(), false, false);
                let again = handle.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(6 * 60 * 60));
                    check_updates(again.clone(), false, false);
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window hides it; 1plek stays in the tray for
            // notifications. Quitting goes through the menu.
            // The calendar under the tray icon closes when you click elsewhere.
            if let tauri::WindowEvent::Focused(false) = event {
                if window.label() == popover::LABEL {
                    if let Some(w) = window.app_handle().get_webview_window(popover::LABEL) {
                        popover::hide(window.app_handle(), &w);
                    }
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("1plek failed to start")
        .run(|app, event| {
            // Mac: clicking the Dock icon while the window is hidden.
            #[cfg(target_os = "macos")]
            // Not when it comes from opening the calendar under the tray icon.
            if let tauri::RunEvent::Reopen { .. } = event {
                if !popover::just_shown(app) {
                    show_main(app);
                }
            }
            let _ = (app, event);
        });
}
