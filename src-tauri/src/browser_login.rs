//! Inloggen via je gewone browser (Google weigert inloggen in een app-venster).
//!
//! Zoals OAuth met PKCE: de app bedenkt een geheim (verifier) en stuurt alleen
//! de hash mee naar de browser. Na het inloggen opent de browser
//! `oneplek://<host>/desktop-callback?code=…&state=…`; alleen deze app kent de
//! verifier en kan de code bij de server inwisselen. De server-kant staat in
//! de 1plek-repo: src/lib/auth/desktop-login-rules.ts.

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

/// Begin: bewaar wat we straks nodig hebben en geef het adres voor de browser.
pub fn start(state: &BrowserLogin, workspace: &Url) -> Option<Url> {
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
    *state.0.lock().ok()? = Some(pending);
    Some(url)
}

/// De `oneplek://…/desktop-callback`-link: klopt hij bij wat we begonnen, dan het
/// adres waar het venster de code inwisselt. Eenmalig: daarna is het weg.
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
        let start_url = start(&s, &ws).unwrap();
        assert_eq!(start_url.path(), "/api/auth/desktop-login/start");
        let st = s.0.lock().unwrap().as_ref().unwrap().state.clone();
        let v = s.0.lock().unwrap().as_ref().unwrap().verifier.clone();
        let challenge = start_url.query_pairs().find(|(k, _)| k == "challenge").unwrap().1.into_owned();
        assert_eq!(challenge, challenge_for(&v));
        assert_eq!(challenge.len(), 43);

        let bad = Url::parse(&format!("oneplek://iam.1plek.com/desktop-callback?code=c&state=x{st}")).unwrap();
        assert!(finish(&s, &bad).is_none());
        // Een mislukte poging gooit het weg: opnieuw beginnen.
        let good = Url::parse(&format!("oneplek://iam.1plek.com/desktop-callback?code=c&state={st}")).unwrap();
        assert!(finish(&s, &good).is_none());

        start(&s, &ws).unwrap();
        let st = s.0.lock().unwrap().as_ref().unwrap().state.clone();
        let other_host = Url::parse(&format!("oneplek://evil.1plek.com/desktop-callback?code=c&state={st}")).unwrap();
        assert!(finish(&s, &other_host).is_none());

        start(&s, &ws).unwrap();
        let st = s.0.lock().unwrap().as_ref().unwrap().state.clone();
        let good = Url::parse(&format!("oneplek://iam.1plek.com/desktop-callback?code=c&state={st}")).unwrap();
        let redeem = finish(&s, &good).unwrap();
        assert_eq!(redeem.host_str(), Some("iam.1plek.com"));
        assert!(redeem.query().unwrap().contains("verifier="));
    }
}
