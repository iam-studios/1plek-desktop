//! System notifications you can act on (2026-12-04): a click opens what the
//! notification is about (a conversation) in the main window, and on a Mac a
//! chat message can be answered right from the notification.
//!
//! What a notification is about is a path inside the workspace that the page
//! passes along; the app checks it like every other path. A reply goes back to
//! the page (`desktop://notification-reply`), which sends it the same way the
//! inbox does, so the app never talks to the server itself.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_notification::NotificationExt;

/// Paths of recent notifications by id, so a click can be resolved later.
#[derive(Default)]
pub struct Targets(Mutex<HashMap<i32, String>>);

const MAX_TRACKED: usize = 50;
static NEXT_ID: AtomicI32 = AtomicI32::new(1);

pub fn show<R: Runtime>(
    app: &AppHandle<R>,
    title: String,
    body: String,
    path: Option<String>,
    reply_to: Option<i64>,
) -> Result<(), String> {
    let path = path.filter(|p| crate::shortcuts::safe_path(p));
    #[cfg(target_os = "macos")]
    if path.is_some() || reply_to.is_some() {
        show_mac(app.clone(), title, body, path, reply_to);
        return Ok(());
    }
    let _ = reply_to;
    let mut builder = app.notification().builder().title(title).body(body);
    if let Some(path) = path {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut map) = app.state::<Targets>().0.lock() {
            if map.len() >= MAX_TRACKED {
                if let Some(oldest) = map.keys().min().copied() {
                    map.remove(&oldest);
                }
            }
            map.insert(id, path);
        }
        builder = builder.id(id);
    }
    builder.show().map_err(|e| e.to_string())
}

/// Windows and Linux: a click on a notification reaches us through the
/// notification plugin. Register once at start.
pub fn listen<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    let _ = app.notification().on_action(move |action| {
        if action.action_id() != "tap" {
            return;
        }
        let Some(id) = action.notification().map(|n| n.id()) else { return };
        let path = handle.state::<Targets>().0.lock().ok().and_then(|mut m| m.remove(&id));
        if let Some(path) = path {
            crate::menus::open_in_main(&handle, &path);
        }
    });
}

/// Mac: wait for the click or the typed reply on a thread of its own.
#[cfg(target_os = "macos")]
fn show_mac<R: Runtime>(app: AppHandle<R>, title: String, body: String, path: Option<String>, reply_to: Option<i64>) {
    use mac_notification_sys::{MainButton, Notification, NotificationResponse};
    use tauri::Emitter;
    let identifier = app.config().identifier.clone();
    let _ = std::thread::Builder::new().name("notification".into()).spawn(move || {
        // Already set by the plugin's first notification; that error is fine.
        let _ = mac_notification_sys::set_application(&identifier);
        let reply_label = crate::i18n::t(crate::i18n::Text::Reply);
        let mut n = Notification::new();
        n.title(&title).message(&body).default_sound().wait_for_click(true);
        if reply_to.is_some() {
            n.main_button(MainButton::Response(reply_label));
        }
        match n.send() {
            Ok(NotificationResponse::Reply(text)) if !text.trim().is_empty() => {
                if let Some(conversation_id) = reply_to {
                    let _ = app.emit_to(
                        crate::MAIN,
                        "desktop://notification-reply",
                        serde_json::json!({ "conversationId": conversation_id, "text": text }),
                    );
                }
            }
            Ok(NotificationResponse::Click) | Ok(NotificationResponse::ActionButton(_)) => {
                match path {
                    Some(p) => crate::menus::open_in_main(&app, &p),
                    None => crate::show_main(&app),
                }
            }
            _ => {}
        }
    });
}
