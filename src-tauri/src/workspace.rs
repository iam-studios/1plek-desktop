//! Which workspace the app opens (e.g. https://iam.1plek.com), stored in the
//! app's data folder. Only an https address; the server decides who gets in.

use std::fs;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};
use url::Url;

fn file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    fs::create_dir_all(&dir).ok()?;
    Some(dir.join("workspace"))
}

/// Input like "iam.1plek.com" or "https://iam.1plek.com/inbox" becomes the
/// origin "https://iam.1plek.com". Anything that isn't a plain https host: None.
pub fn normalize(input: &str) -> Option<Url> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") { trimmed.to_string() } else { format!("https://{trimmed}") };
    let url = Url::parse(&with_scheme).ok()?;
    if url.scheme() != "https" || url.username() != "" || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
        return None;
    }
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Url::parse(&format!("https://{host}{port}/")).ok()
}

/// Looks like an e-mail address (the server checks it properly).
pub fn plausible_email(e: &str) -> bool {
    let e = e.trim();
    e.len() <= 254 && !e.chars().any(|c| c.is_control() || c.is_whitespace()) && e.split('@').count() == 2 && e.contains('.')
}

pub fn load<R: Runtime>(app: &AppHandle<R>) -> Option<Url> {
    let raw = fs::read_to_string(file(app)?).ok()?;
    normalize(&raw)
}

pub fn save<R: Runtime>(app: &AppHandle<R>, url: Option<&Url>) -> Result<(), String> {
    let path = file(app).ok_or("no data folder for the app")?;
    match url {
        Some(u) => fs::write(&path, u.as_str()).map_err(|e| e.to_string()),
        None => {
            let _ = fs::remove_file(&path);
            Ok(())
        }
    }
}

/// Does this address belong to 1plek (the chosen workspace or a host under
/// 1plek.com)? Then it stays in the app; otherwise it goes to the browser.
pub fn is_ours(url: &Url, workspace: Option<&Url>) -> bool {
    match url.scheme() {
        "tauri" | "about" | "data" | "blob" => return true,
        // Windows serves the app's own pages (the start screen) from
        // http://tauri.localhost; without this the window stays empty.
        "http" if url.host_str().is_some_and(|h| h.eq_ignore_ascii_case("tauri.localhost")) => return true,
        "http" if cfg!(debug_assertions) => {}
        "https" => {}
        _ => return false,
    }
    let Some(host) = url.host_str() else { return false };
    let host = host.to_ascii_lowercase();
    if host == "1plek.com" || host.ends_with(".1plek.com") {
        return true;
    }
    if host == "tauri.localhost" {
        return true;
    }
    workspace.and_then(|w| w.host_str()).is_some_and(|w| w.eq_ignore_ascii_case(&host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_inputs() {
        assert_eq!(normalize("iam.1plek.com").unwrap().as_str(), "https://iam.1plek.com/");
        assert_eq!(normalize(" https://IAM.1plek.com/inbox?x=1 ").unwrap().as_str(), "https://iam.1plek.com/");
        assert!(normalize("http://iam.1plek.com").is_none());
        assert!(normalize("https://user:pw@iam.1plek.com").is_none());
        assert!(normalize("javascript:alert(1)").is_none());
        assert!(normalize("localhost").is_none());
        assert!(normalize("").is_none());
    }

    #[test]
    fn knows_what_is_ours() {
        let ws = normalize("werk.voorbeeld.nl");
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(is_ours(&u("https://iam.1plek.com/inbox"), None));
        assert!(is_ours(&u("https://1plek.com/"), None));
        assert!(is_ours(&u("https://werk.voorbeeld.nl/x"), ws.as_ref()));
        assert!(!is_ours(&u("https://accounts.google.com/o/oauth2"), ws.as_ref()));
        assert!(!is_ours(&u("https://evil1plek.com/"), None));
        assert!(!is_ours(&u("mailto:a@b.nl"), None));
        assert!(is_ours(&u("http://tauri.localhost/index.html"), None));
        assert!(is_ours(&u("https://tauri.localhost/index.html"), None));
    }
}
