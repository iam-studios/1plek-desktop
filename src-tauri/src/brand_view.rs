//! The admin of a company (brand) as a second browser pane INSIDE a 1plek
//! window, exactly where the page's iframe would sit.
//!
//! Why: WebKit (Safari 18.5 to 26.1) refuses a brand's sign-in cookie inside an
//! iframe of another site, so a brand admin in an iframe stays on its login.
//! A child webview is a top-level page of its own for the browser, so the
//! brand's cookie is first-party and sticks. To the user it looks inline.
//!
//! The page decides where (logical pixels, the iframe's rectangle) and asks to
//! show, move or hide it. It may only load the hub's own sign-in route
//! (`/api/sso/issue?...`) on the current workspace: the hub then redirects to
//! the brand's callback. The pane gets no app commands: capabilities only
//! cover 1plek addresses, and the brand lives on its own domain.

use std::collections::HashMap;
use std::sync::Mutex;

use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Runtime, State, Url, WebviewUrl};

#[derive(Default)]
pub(crate) struct BrandViews(pub Mutex<HashMap<String, String>>);

const SIGN_IN_PREFIX: &str = "/api/sso/issue?";

fn label_for(window_label: &str) -> String {
    format!("brand-{window_label}")
}

/// Only finite, sane rectangles; anything else is refused.
fn rect_ok(x: f64, y: f64, w: f64, h: f64) -> bool {
    [x, y, w, h].iter().all(|v| v.is_finite()) && w >= 1.0 && h >= 1.0 && w < 20_000.0 && h < 20_000.0
}

pub(crate) fn hide_for<R: Runtime>(app: &AppHandle<R>, window_label: &str) {
    if let Some(view) = app.get_webview(&label_for(window_label)) {
        let _ = view.hide();
    }
}

#[tauri::command]
pub(crate) async fn brand_view_show(
    app: AppHandle,
    webview: tauri::Webview,
    state: State<'_, BrandViews>,
    path: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<(), String> {
    if !path.starts_with(SIGN_IN_PREFIX) || !rect_ok(x, y, w, h) {
        return Err("invalid".into());
    }
    let workspace = crate::current(&app).ok_or("no workspace")?;
    let url: Url = crate::shortcuts::in_workspace(&workspace, &path).ok_or("invalid")?;
    let window = webview.window();
    let label = label_for(window.label());
    let pos = LogicalPosition::new(x, y);
    let size = LogicalSize::new(w, h);

    if let Some(view) = app.get_webview(&label) {
        let same = state.0.lock().ok().and_then(|m| m.get(&label).cloned()) == Some(path.clone());
        if !same {
            view.navigate(url).map_err(|e| e.to_string())?;
        }
        let _ = view.set_position(pos);
        let _ = view.set_size(size);
        let _ = view.show();
    } else {
        let nav_app = app.clone();
        let new_app = app.clone();
        let builder = WebviewBuilder::new(&label, WebviewUrl::External(url))
            .disable_drag_drop_handler()
            .on_navigation(move |u| crate::keep_or_open_outside(&nav_app, u))
            .on_new_window(move |u, _features| {
                // A link the brand opens in a new tab: a 1plek window or the browser.
                if crate::keep_or_open_outside(&new_app, &u) {
                    crate::open_url_window(&new_app, u, None);
                }
                NewWindowResponse::Deny
            });
        window.add_child(builder, pos, size).map_err(|e| e.to_string())?;
    }
    if let Ok(mut m) = state.0.lock() {
        m.insert(label, path);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn brand_view_bounds(app: AppHandle, webview: tauri::Webview, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
    if !rect_ok(x, y, w, h) {
        return Err("invalid".into());
    }
    if let Some(view) = app.get_webview(&label_for(webview.window().label())) {
        let _ = view.set_position(LogicalPosition::new(x, y));
        let _ = view.set_size(LogicalSize::new(w, h));
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn brand_view_hide(app: AppHandle, webview: tauri::Webview) {
    hide_for(&app, webview.window().label());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_odd_rectangles() {
        assert!(rect_ok(10.0, 20.0, 800.0, 600.0));
        assert!(!rect_ok(f64::NAN, 0.0, 10.0, 10.0));
        assert!(!rect_ok(0.0, 0.0, 0.0, 10.0));
        assert!(!rect_ok(0.0, 0.0, 50_000.0, 10.0));
    }
}
