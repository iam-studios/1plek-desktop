//! The calendar under the tray icon, like Fantastical: a click on the icon
//! opens a small window right under it (Mac: menu bar at the top; Windows:
//! above the icon by the clock) with the month, your next appointments and a
//! button for a new one. Clicking elsewhere closes it. The menu moves to a
//! right-click.
//!
//! The page itself is 1plek (`/admin/calendar/popover`), so it shows the same
//! calendars as the app. Only when the page told us that path (the calendar is
//! on for you); otherwise the icon keeps opening the menu.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, LogicalSize, Manager, Monitor, Rect, Runtime, WebviewUrl, WebviewWindow};

use crate::shortcuts;

pub const LABEL: &str = "popover";
const WIDTH: f64 = 320.0;
/// As tall as the screen allows, like Fantastical, up to this height.
const MAX_HEIGHT: f64 = 760.0;
const MIN_HEIGHT: f64 = 420.0;
/// A click on the icon right after the window hid itself (it lost focus to
/// that very click) must not open it again.
const REOPEN_GUARD: Duration = Duration::from_millis(400);
/// Space between the icon and the window, in points.
const GAP: f64 = 4.0;
/// Showing the window can make macOS send "reopen" (as if you clicked the
/// Dock icon); for this long after showing, that must not bring up the main
/// window.
const SHOWN_GUARD: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Popover {
    hidden_at: Mutex<Option<Instant>>,
    shown_at: Mutex<Option<Instant>>,
    /// The day shown in the icon (Mac), so it only changes once a day.
    icon_day: Mutex<Option<u32>>,
}

fn path<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.state::<crate::ShortcutState>().0.lock().ok().and_then(|s| s.popover.clone())
}

/// Left click on the tray icon. `false` = there is no calendar here; the
/// caller does what the icon did before.
pub fn toggle<R: Runtime>(app: &AppHandle<R>, rect: Rect) -> bool {
    let Some(path) = path(app) else { return false };
    let state = app.state::<Popover>();
    if let Some(w) = app.get_webview_window(LABEL) {
        if w.is_visible().unwrap_or(false) {
            hide(app, &w);
            return true;
        }
        let recent = state
            .hidden_at
            .lock()
            .ok()
            .and_then(|h| *h)
            .is_some_and(|at| at.elapsed() < REOPEN_GUARD);
        if !recent {
            show(app, &w, rect);
        }
        return true;
    }
    let Some(url) = crate::current(app).and_then(|ws| shortcuts::in_workspace(&ws, &path)) else {
        return false;
    };
    let builder = crate::window_builder(app, LABEL, WebviewUrl::External(url))
        .inner_size(WIDTH, MIN_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false);
    // Mac: a real window (native rounded corners and shadow) without a title
    // bar or window buttons, like Fantastical's panel.
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .visible_on_all_workspaces(true);
    // Windows and Linux: a plain panel without a frame.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false).shadow(true);
    match builder.build() {
        Ok(w) => {
            #[cfg(target_os = "macos")]
            hide_window_buttons(&w);
            show(app, &w, rect);
            true
        }
        Err(_) => false,
    }
}

/// The close, minimise and zoom buttons don't belong on a panel: clicking
/// elsewhere closes it.
#[cfg(target_os = "macos")]
fn hide_window_buttons<R: Runtime>(w: &WebviewWindow<R>) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    let Ok(ptr) = w.ns_window() else { return };
    let window = ptr as *mut AnyObject;
    if window.is_null() {
        return;
    }
    // NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton.
    for kind in 0usize..3 {
        unsafe {
            let button: *mut AnyObject = msg_send![window, standardWindowButton: kind];
            if !button.is_null() {
                let _: () = msg_send![button, setHidden: true];
            }
        }
    }
}

fn show<R: Runtime>(app: &AppHandle<R>, w: &WebviewWindow<R>, rect: Rect) {
    // Size and place first, so it never appears somewhere else and jumps.
    place(app, w, rect);
    if let Ok(mut at) = app.state::<Popover>().shown_at.lock() {
        *at = Some(Instant::now());
    }
    #[cfg(target_os = "macos")]
    bring_forward_alone(w);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = w.emit("desktop://popover-shown", ());
}

/// Mac: show only this window. The usual show + focus activates the app, and
/// activating brings the app's MAIN window forward too (the 1plek window
/// jumped up over whatever you were doing). So this window first becomes key
/// AND main, and only then is the app activated: activation brings forward
/// the key and main window, which are now both the calendar.
#[cfg(target_os = "macos")]
fn bring_forward_alone<R: Runtime>(w: &WebviewWindow<R>) {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::msg_send;
    let Ok(ptr) = w.ns_window() else {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    };
    let window = ptr as *mut AnyObject;
    if window.is_null() {
        return;
    }
    unsafe {
        let _: () = msg_send![window, orderFrontRegardless];
        let _: () = msg_send![window, makeKeyWindow];
        let can_be_main: bool = msg_send![window, canBecomeMainWindow];
        if can_be_main {
            let _: () = msg_send![window, makeMainWindow];
        }
        if let Some(cls) = AnyClass::get(c"NSApplication") {
            let ns_app: *mut AnyObject = msg_send![cls, sharedApplication];
            if !ns_app.is_null() {
                let _: () = msg_send![ns_app, activateIgnoringOtherApps: true];
            }
        }
    }
}

/// True right after the calendar opened (or while it is open): a "reopen"
/// from macOS then belongs to the calendar, not to the main window.
pub fn just_shown<R: Runtime>(app: &AppHandle<R>) -> bool {
    if app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false)) {
        return true;
    }
    app.state::<Popover>()
        .shown_at
        .lock()
        .ok()
        .and_then(|s| *s)
        .is_some_and(|at| at.elapsed() < SHOWN_GUARD)
}

pub fn hide<R: Runtime>(app: &AppHandle<R>, w: &WebviewWindow<R>) {
    let _ = w.hide();
    if let Ok(mut at) = app.state::<Popover>().hidden_at.lock() {
        *at = Some(Instant::now());
    }
}

/// The screen the tray icon is on. Everything here is in physical pixels of
/// that screen (tray rect and monitor rects use the same convention), so a
/// plain containment test works; `monitor_from_point` on Mac expects points,
/// which with a Retina screen picked the wrong screen (or none).
fn monitor_for_icon<R: Runtime>(app: &AppHandle<R>, cx: f64, cy: f64) -> Option<Monitor> {
    let monitors = app.available_monitors().unwrap_or_default();
    let contains = |m: &Monitor| {
        let (p, s) = (m.position(), m.size());
        cx >= p.x as f64 && cx < p.x as f64 + s.width as f64 && cy >= p.y as f64 && cy < p.y as f64 + s.height as f64
    };
    if let Some(m) = monitors.iter().find(|m| contains(m)) {
        return Some(m.clone());
    }
    // A point just off the edge (icon on the very border): the nearest screen.
    let distance = |m: &Monitor| {
        let (p, s) = (m.position(), m.size());
        let dx = (p.x as f64 - cx).max(0.0).max(cx - (p.x as f64 + s.width as f64));
        let dy = (p.y as f64 - cy).max(0.0).max(cy - (p.y as f64 + s.height as f64));
        dx * dx + dy * dy
    };
    monitors
        .into_iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .or_else(|| app.primary_monitor().ok().flatten())
}

/// Under the icon, centred on it, inside the work area of the icon's screen.
/// With the icon in the bottom half (Windows taskbar) it opens above the icon.
fn place<R: Runtime>(app: &AppHandle<R>, w: &WebviewWindow<R>, rect: Rect) {
    let scale_hint = w.scale_factor().unwrap_or(1.0);
    let pos = rect.position.to_physical::<f64>(scale_hint);
    let size = rect.size.to_physical::<f64>(scale_hint);
    let (cx, cy) = (pos.x + size.width / 2.0, pos.y + size.height / 2.0);
    let monitor = monitor_for_icon(app, cx, cy);
    let scale = monitor.as_ref().map(|m| m.scale_factor()).unwrap_or(scale_hint);
    let gap = GAP * scale;
    // Tall: the work area of this screen minus some air, within bounds.
    let logical_height = monitor
        .as_ref()
        .map(|m| m.work_area().size.height as f64 / scale - 40.0)
        .unwrap_or(MAX_HEIGHT)
        .clamp(MIN_HEIGHT, MAX_HEIGHT);
    let (width, height) = (WIDTH * scale, logical_height * scale);
    let mut x = cx - width / 2.0;
    let mut y = pos.y + size.height + gap;
    if let Some(m) = &monitor {
        let area = m.work_area();
        let (ax, ay) = (area.position.x as f64, area.position.y as f64);
        let (aw, ah) = (area.size.width as f64, area.size.height as f64);
        if cy > ay + ah / 2.0 {
            // Taskbar at the bottom: above the icon.
            y = pos.y - height - gap;
        }
        x = x.min(ax + aw - width - gap).max(ax + gap);
        y = y.min(ay + ah - height).max(ay);
    }
    let _ = w.set_size(LogicalSize::new(WIDTH, logical_height));
    // Mac positions windows in points; a physical position would be converted
    // with the scale of the screen the window is on NOW, which is wrong when it
    // last opened on another screen. Windows/Linux: physical pixels.
    #[cfg(target_os = "macos")]
    let _ = w.set_position(tauri::LogicalPosition::new(x / scale, y / scale));
    #[cfg(not(target_os = "macos"))]
    let _ = w.set_position(tauri::PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

/// The tray icon: on Mac today's date (with the calendar) or the 1plek mark;
/// the menu on a left click only when there is no calendar.
pub fn refresh_icon<R: Runtime>(app: &AppHandle<R>) {
    let Some(tray) = app.tray_by_id(crate::TRAY) else { return };
    let calendar = path(app).is_some();
    let _ = tray.set_show_menu_on_left_click(!calendar && cfg!(target_os = "macos"));
    #[cfg(target_os = "macos")]
    {
        use chrono::Datelike;
        let day = calendar.then(|| chrono::Local::now().day());
        let state = app.state::<Popover>();
        let Ok(mut shown) = state.icon_day.lock() else { return };
        if *shown == day {
            return;
        }
        let image = match day {
            Some(d) => tauri::image::Image::from_bytes(crate::day_icons::DAY_ICONS[(d as usize - 1).min(30)]).ok(),
            None => app.default_window_icon().cloned(),
        };
        if let Some(image) = image {
            let _ = if day.is_some() { tray.set_icon_templated(Some(image)) } else { tray.set_icon(Some(image)) };
            *shown = day;
        }
    }
}

/// Keeps the date in the icon right after midnight.
pub fn watch_date<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(60));
        refresh_icon(&app);
    });
}
