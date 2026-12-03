fn main() {
    // De eigen commando's staan in een manifest, zodat de rechten in
    // capabilities/ ze per stuk moeten toestaan (niets mag zomaar).
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "desktop_info",
            "set_unread",
            "notify",
            "choose_workspace",
            "current_workspace",
            "set_autostart",
            "browser_login",
        ])),
    )
    .expect("tauri-build");
}
