# 1plek for Mac, Windows and Linux

The desktop app of [1plek](https://1plek.com). It opens your workspace (the same
1plek as in the browser) in a window of its own, and adds what a browser can't:
a tray icon with what's waiting for you, system notifications, `oneplek://`
links, opening at login and automatic updates.

This repo is only the shell. 1plek itself runs on the server; there is no
1plek application code and no secret in here.

**Download:** [1plek.com/download](https://1plek.com/download)

## Development

```bash
pnpm install
pnpm dev        # start the app
cargo test --manifest-path src-tauri/Cargo.toml
```

New version: `git tag v0.3.0 && git push origin v0.3.0`. GitHub then builds for
all three systems and publishes a release that installed apps update from.

## Language

The app's own text (start screen, tray menu, notifications) is Dutch when the
computer is set to Dutch, English otherwise (`src-tauri/src/i18n.rs` and
`dist/index.html`). The workspace itself follows the language you chose in 1plek.

## What a 1plek page may do in the app

Only what `src-tauri/capabilities/workspace.json` allows: tell that it runs in
the app (`desktop_info`), pass on the number of things waiting (`set_unread`),
show a notification (`notify`), turn opening at login on or off
(`set_autostart`) and start signing in through the browser (`browser_login`).
Links outside 1plek open in your regular browser.

## Signing

The Mac build is signed and notarized once the `APPLE_*` secrets are set;
`scripts/apple-signing-setup.sh` stores them from a Developer ID certificate.
