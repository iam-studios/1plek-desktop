//! Signing in through the regular browser (Google refuses sign-in inside an
//! app window).
//!
//! Like OAuth with PKCE: the app makes up a secret (verifier) and only sends
//! its hash to the browser. After signing in, the browser opens
//! `oneplek://<host>/desktop-callback?code=…&state=…`; only this app knows the
//! verifier and can exchange the code with the server. The server side lives
//! in the 1plek repo: src/lib/auth/desktop-login-rules.ts.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use tauri::Url;

pub struct Pending {
    pub host: String,
    pub state: String,
    pub verifier: String,
    pub started: Instant,
}

#[derive(Default)]
pub struct BrowserLogin(pub Mutex<Option<Pending>>);

const VALID_FOR: Duration = Duration::from_secs(15 * 60);

fn random_b64(len: usize) -> String {
    let mut buf = vec![0u8; len];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn challenge_for(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// An email address worth passing on: one `@`, no spaces or control characters.
fn plausible_email(s: &str) -> bool {
    s.len() <= 254 && s.matches('@').count() == 1 && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Start: keep what we need later and return the address for the browser.
/// `hint` (the address typed in the app) and `google` (the button you chose)
/// go along, so the browser doesn't ask for them again.
pub fn start(state: &BrowserLogin, workspace: &Url, hint: Option<&str>, google: bool) -> Option<Url> {
    let host = workspace.host_str()?.to_string();
    let pending = Pending {
        host: host.clone(),
        state: random_b64(24),
        verifier: random_b64(32),
        started: Instant::now(),
    };
    let mut url = workspace.join("/api/auth/desktop-login/start").ok()?;
    url.query_pairs_mut()
        .append_pair("challenge", &challenge_for(&pending.verifier))
        .append_pair("state", &pending.state);
    if let Some(h) = hint.map(str::trim).filter(|h| plausible_email(h)) {
        url.query_pairs_mut().append_pair("hint", h);
    }
    if google {
        url.query_pairs_mut().append_pair("via", "google");
    }
    *state.0.lock().ok()? = Some(pending);
    Some(url)
}

/// The `oneplek://…/desktop-callback` link: if it matches what we started,
/// return the address where the window exchanges the code. One use only.
pub fn finish(state: &BrowserLogin, link: &Url) -> Option<Url> {
    if link.path() != "/desktop-callback" {
        return None;
    }
    let mut code = None;
    let mut got_state = None;
    for (k, v) in link.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => got_state = Some(v.into_owned()),
            _ => {}
        }
    }
    let pending = state.0.lock().ok()?.take()?;
    if pending.started.elapsed() > VALID_FOR
        || link.host_str() != Some(pending.host.as_str())
        || got_state.as_deref() != Some(pending.state.as_str())
    {
        return None;
    }
    let mut url = Url::parse(&format!("https://{}/api/auth/desktop-login/redeem", pending.host)).ok()?;
    url.query_pairs_mut()
        .append_pair("code", &code?)
        .append_pair("verifier", &pending.verifier);
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = BrowserLogin::default();
        let ws = Url::parse("https://iam.1plek.com/").unwrap();
        let start_url = start(&s, &ws, Some("jan@x.nl"), true).unwrap();
        assert!(start_url.query().unwrap().contains("hint=jan%40x.nl"));
        assert!(start_url.query().unwrap().contains("via=google"));
        assert_eq!(start_url.path(), "/api/auth/desktop-login/start");
        let st = s.0.lock().unwrap().as_ref().unwrap().state.clone();
        let v = s.0.lock().unwrap().as_ref().unwrap().verifier.clone();
        let challenge = start_url.query_pairs().find(|(k, _)| k == "challenge").unwrap().1.into_owned();
        assert_eq!(challenge, challenge_for(&v));
        assert_eq!(challenge.len(), 43);

        let bad = Url::parse(&format!("oneplek://iam.1plek.com/desktop-callback?code=c&state=x{st}")).unwrap();
        assert!(finish(&s, &bad).is_none());
        // A failed attempt discards it: start over.
        let good = Url::parse(&format!("oneplek://iam.1plek.com/desktop-callback?code=c&state={st}")).unwrap();
        assert!(finish(&s, &good).is_none());

        start(&s, &ws, None, false).unwrap();
        let st = s.0.lock().unwrap().as_ref().unwrap().state.clone();
        let other_host = Url::parse(&format!("oneplek://evil.1plek.com/desktop-callback?code=c&state={st}")).unwrap();
        assert!(finish(&s, &other_host).is_none());

        start(&s, &ws, None, false).unwrap();
        let st = s.0.lock().unwrap().as_ref().unwrap().state.clone();
        let good = Url::parse(&format!("oneplek://iam.1plek.com/desktop-callback?code=c&state={st}")).unwrap();
        let redeem = finish(&s, &good).unwrap();
        assert_eq!(redeem.host_str(), Some("iam.1plek.com"));
        assert!(redeem.query().unwrap().contains("verifier="));

        // Only a plausible address goes along.
        assert!(!start(&s, &ws, Some("geen adres"), false).unwrap().query().unwrap().contains("hint"));
    }
}
