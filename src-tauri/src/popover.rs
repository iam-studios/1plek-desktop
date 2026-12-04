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

use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, Runtime, WebviewUrl, WebviewWindow};

use crate::shortcuts;

pub const LABEL: &str = "popover";
const WIDTH: f64 = 340.0;
const HEIGHT: f64 = 600.0;
/// A click on the icon right after the window hid itself (it lost focus to
/// that very click) must not open it again.
const REOPEN_GUARD: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Popover {
    hidden_at: Mutex<Option<Instant>>,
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
        .inner_size(WIDTH, HEIGHT)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .transparent(true)
        .shadow(true)
        .visible(false);
    #[cfg(target_os = "macos")]
    let builder = builder.visible_on_all_workspaces(true);
    match builder.build() {
        Ok(w) => {
            show(app, &w, rect);
            true
        }
        Err(_) => false,
    }
}

fn show<R: Runtime>(app: &AppHandle<R>, w: &WebviewWindow<R>, rect: Rect) {
    place(app, w, rect);
    let _ = w.show();
    let _ = w.set_focus();
    let _ = w.emit("desktop://popover-shown", ());
}

pub fn hide<R: Runtime>(app: &AppHandle<R>, w: &WebviewWindow<R>) {
    let _ = w.hide();
    if let Ok(mut at) = app.state::<Popover>().hidden_at.lock() {
        *at = Some(Instant::now());
    }
}

/// Under the icon, centred on it, inside the screen. With the icon in the
/// bottom half (Windows taskbar) it opens above the icon instead.
fn place<R: Runtime>(app: &AppHandle<R>, w: &WebviewWindow<R>, rect: Rect) {
    let pos = rect.position.to_physical::<f64>(1.0);
    let size = rect.size.to_physical::<f64>(1.0);
    let monitor = app.monitor_from_point(pos.x, pos.y).ok().flatten();
    let scale = monitor.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0);
    let (width, height, gap) = (WIDTH * scale, HEIGHT * scale, 6.0 * scale);
    let mut x = pos.x + size.width / 2.0 - width / 2.0;
    let mut y = pos.y + size.height + gap;
    if let Some(m) = &monitor {
        let area = m.work_area();
        let (ax, ay) = (area.position.x as f64, area.position.y as f64);
        let (aw, ah) = (area.size.width as f64, area.size.height as f64);
        if pos.y > ay + ah / 2.0 {
            y = pos.y - height - gap;
        }
        x = x.min(ax + aw - width - gap).max(ax + gap);
        y = y.min(ay + ah - height - gap).max(ay + gap);
    }
    let _ = w.set_size(LogicalSize::new(WIDTH, HEIGHT));
    let _ = w.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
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
