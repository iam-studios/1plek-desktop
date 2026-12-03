//! 1plek als desktop-app: een venster dat je werkruimte laadt (dezelfde app als
//! in de browser), plus wat een browser niet kan: een icoon in de systeembalk
//! met het aantal dat op je wacht, meldingen van het systeem, `oneplek://`-links,
//! starten bij inloggen en automatische updates.
//!
//! De 1plek-code zelf staat hier niet in: de app laadt de werkruimte van de
//! server. Wat de pagina mag aanroepen staat in `capabilities/`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

mod browser_login;
mod workspace;

use browser_login::BrowserLogin;

const MAIN: &str = "main";
const TRAY: &str = "tray";

#[derive(Default)]
struct Workspace(Mutex<Option<Url>>);

static WINDOW_SEQ: AtomicU32 = AtomicU32::new(1);

fn current<R: Runtime>(app: &AppHandle<R>) -> Option<Url> {
    app.state::<Workspace>().0.lock().ok().and_then(|w| w.clone())
}

/// Buiten 1plek? Dan openen we het in de gewone browser en blijft de app staan.
/// Zo gaan ook inloggen bij Google en links in mails naar de browser.
fn keep_or_open_outside<R: Runtime>(app: &AppHandle<R>, url: &Url) -> bool {
    if workspace::is_ours(url, current(app).as_ref()) {
        return true;
    }
    if matches!(url.scheme(), "https" | "http" | "mailto" | "tel") {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
    false
}

/// Een venster met de regels die voor elk 1plek-venster gelden.
fn window_builder<'a, R: Runtime>(
    app: &'a AppHandle<R>,
    label: &str,
    url: WebviewUrl,
) -> WebviewWindowBuilder<'a, R, AppHandle<R>> {
    let nav_app = app.clone();
    let new_app = app.clone();
    WebviewWindowBuilder::new(app, label, url)
        .title("1plek")
        .on_navigation(move |url| keep_or_open_outside(&nav_app, url))
        .on_new_window(move |url, features| {
            // Een los venster van 1plek zelf (nieuw bericht, antwoorden,
            // gesprek in een eigen venster) wordt een echt app-venster.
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

fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = main_window(app) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Naar een adres binnen 1plek in het hoofdvenster (deep link, menu).
fn navigate_main<R: Runtime>(app: &AppHandle<R>, url: Url) {
    if let Some(w) = main_window(app) {
        let _ = w.navigate(url);
    }
    show_main(app);
}

/// `oneplek://iam.1plek.com/inbox?conversation=12` → https://iam.1plek.com/inbox?conversation=12.
/// `oneplek://open?url=…` mag ook. Alleen adressen van 1plek; de rest negeren we.
fn handle_deep_link<R: Runtime>(app: &AppHandle<R>, raw: &Url) {
    // Terug van inloggen in de browser.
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

// ---------------------------------------------------------------- commando's

/// Laat de pagina weten dat hij in de app draait, en welke versie.
#[tauri::command]
fn desktop_info(app: AppHandle) -> serde_json::Value {
    serde_json::json!({
        "app": "1plek-desktop",
        "version": app.package_info().version.to_string(),
        "platform": std::env::consts::OS,
    })
}

/// Het aantal dat op je wacht: op het Dock-icoon (Mac, Linux) en in de
/// systeembalk (overal).
#[tauri::command]
fn set_unread(app: AppHandle, count: u32) {
    let count = count.min(9999);
    if let Some(w) = main_window(&app) {
        let _ = w.set_badge_count(if count == 0 { None } else { Some(count as i64) });
    }
    if let Some(tray) = app.tray_by_id(TRAY) {
        let tip = if count == 0 { "1plek".to_string() } else { format!("1plek · {count} wacht op je") };
        let _ = tray.set_tooltip(Some(tip));
    }
}

/// Een melding van het systeem. De pagina zegt wat erin staat.
#[tauri::command]
fn notify(app: AppHandle, title: String, body: Option<String>) -> Result<(), String> {
    let title: String = title.chars().take(120).collect();
    let body: String = body.unwrap_or_default().chars().take(400).collect();
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

/// De werkruimte kiezen (vanaf het startscherm of "Werkruimte wisselen").
#[tauri::command]
fn choose_workspace(app: AppHandle, state: State<Workspace>, address: String) -> Result<String, String> {
    let url = workspace::normalize(&address).ok_or("Dit is geen geldig adres.")?;
    workspace::save(&app, Some(&url))?;
    *state.0.lock().map_err(|_| "op slot")? = Some(url.clone());
    navigate_main(&app, url.clone());
    Ok(url.to_string())
}

#[tauri::command]
fn current_workspace(state: State<Workspace>) -> Option<String> {
    state.0.lock().ok().and_then(|w| w.as_ref().map(|u| u.to_string()))
}

/// Inloggen via je gewone browser: opent de inlogpagina daar en wacht op de
/// `oneplek://`-link terug (zie browser_login.rs).
#[tauri::command]
fn browser_login(app: AppHandle, login: State<BrowserLogin>) -> Result<(), String> {
    let ws = current(&app).ok_or("Kies eerst een werkruimte.")?;
    let url = browser_login::start(&login, &ws).ok_or("Kon niet beginnen.")?;
    app.opener().open_url(url.as_str(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    if enabled { launcher.enable() } else { launcher.disable() }.map_err(|e| e.to_string())?;
    launcher.is_enabled().map_err(|e| e.to_string())
}

// ------------------------------------------------------------ systeembalk

/// Terug naar het startscherm (de keuze van de werkruimte), uit de app zelf.
fn start_screen_url() -> Url {
    let raw = if cfg!(any(target_os = "macos", target_os = "linux")) {
        "tauri://localhost/index.html"
    } else {
        "http://tauri.localhost/index.html"
    };
    raw.parse().unwrap()
}

fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "1plek openen", true, None::<&str>)?;
    let switch = MenuItem::with_id(app, "switch", "Werkruimte wisselen…", true, None::<&str>)?;
    let autostart_on = app.autolaunch().is_enabled().unwrap_or(false);
    let autostart = CheckMenuItem::with_id(app, "autostart", "Starten bij inloggen", true, autostart_on, None::<&str>)?;
    let update = MenuItem::with_id(app, "update", "Zoeken naar updates", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "1plek afsluiten", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &switch, &sep, &autostart, &update, &sep2, &quit])?;

    let autostart_item = autostart.clone();
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("1plek")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "switch" => {
                if let Ok(mut w) = app.state::<Workspace>().0.lock() {
                    *w = None;
                }
                let _ = workspace::save(app, None);
                if let Some(win) = main_window(app) {
                    let _ = win.navigate(start_screen_url());
                }
                show_main(app);
            }
            "autostart" => {
                let launcher = app.autolaunch();
                let on = launcher.is_enabled().unwrap_or(false);
                let _ = if on { launcher.disable() } else { launcher.enable() };
                let _ = autostart_item.set_checked(launcher.is_enabled().unwrap_or(false));
            }
            "update" => check_updates(app.clone(), true),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                if !cfg!(target_os = "macos") {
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

/// Kijkt of er een nieuwe versie is en installeert die. Hij wordt actief bij
/// de volgende start; de app vraagt het niet midden in je werk.
fn check_updates<R: Runtime>(app: AppHandle<R>, from_menu: bool) {
    use tauri_plugin_updater::UpdaterExt;
    tauri::async_runtime::spawn(async move {
        let Ok(updater) = app.updater() else { return };
        match updater.check().await {
            Ok(Some(update)) => {
                let version = update.version.clone();
                if update.download_and_install(|_, _| {}, || {}).await.is_ok() {
                    let _ = app
                        .notification()
                        .builder()
                        .title("Nieuwe versie van 1plek")
                        .body(format!("Versie {version} staat klaar en wordt actief als je 1plek opnieuw start."))
                        .show();
                    let _ = app.emit("desktop://update-installed", version);
                }
            }
            Ok(None) if from_menu => {
                let _ = app
                    .notification()
                    .builder()
                    .title("1plek is bijgewerkt")
                    .body("Je hebt de nieuwste versie.")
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
        // Eén keer open: een tweede start (of een oneplek://-link) gaat naar het
        // venster dat er al is.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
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
        .invoke_handler(tauri::generate_handler![
            desktop_info,
            set_unread,
            notify,
            choose_workspace,
            current_workspace,
            set_autostart,
            browser_login
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let saved = workspace::load(&handle);
            *app.state::<Workspace>().0.lock().unwrap() = saved.clone();

            let start = match saved {
                Some(url) => WebviewUrl::External(url),
                None => WebviewUrl::App("index.html".into()),
            };
            // Gestart bij inloggen: alleen in de systeembalk, geen venster.
            let hidden = std::env::args().any(|a| a == "--hidden");
            window_builder(&handle, MAIN, start)
                .inner_size(1360.0, 860.0)
                .min_inner_size(900.0, 600.0)
                .visible(!hidden)
                .build()?;

            build_tray(&handle)?;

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
                check_updates(handle.clone(), false);
                let again = handle.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(6 * 60 * 60));
                    check_updates(again.clone(), false);
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Sluiten van het hoofdvenster = verbergen; 1plek blijft in de
            // systeembalk staan voor meldingen. Afsluiten gaat via het menu.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("1plek kon niet starten")
        .run(|app, event| {
            // Mac: klik op het Dock-icoon terwijl het venster verborgen is.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_main(app);
            }
            let _ = (app, event);
        });
}
