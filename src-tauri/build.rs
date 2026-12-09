fn main() {
    // The app's own commands are listed in a manifest, so the permissions in
    // capabilities/ have to allow each one explicitly (nothing is allowed by default).
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "desktop_info",
            "set_unread",
            "notify",
            "choose_workspace",
            "current_workspace",
            "set_autostart",
            "set_shortcuts",
            "open_window",
            "open_in_main",
            "close_window",
            "browser_login",
            "allow_frame",
            "brand_view_show",
            "brand_view_bounds",
            "brand_view_hide",
            "set_theme",
            "restart_app",
            "check_update",
        ])),
    )
    .expect("tauri-build");
}
