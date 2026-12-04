//! What the 1plek page tells the app for its menus: the parts of 1plek you use
//! (Inbox, Calendar, …) and the top of "Waiting for you". Only plain labels and
//! relative paths inside the workspace; the app checks both before using them.

use serde::Deserialize;
use tauri::Url;

pub const MAX_APPS: usize = 12;
pub const MAX_WAITING: usize = 5;
pub const MAX_ORIGINS: usize = 10;
pub const MAX_WINDOWS: usize = 4;
const MAX_LABEL: usize = 80;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Shortcut {
    pub label: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Labels {
    #[serde(default)]
    pub waiting: String,
    #[serde(default, rename = "nothingWaiting")]
    pub nothing_waiting: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Shortcuts {
    #[serde(default)]
    pub apps: Vec<Shortcut>,
    #[serde(default)]
    pub waiting: Vec<Shortcut>,
    #[serde(default)]
    pub labels: Labels,
    /// Own domains of brands whose admin is embedded in 1plek (order chat,
    /// brand admin). Their frames load in the app instead of the browser.
    #[serde(default)]
    pub origins: Vec<String>,
    /// Parts of 1plek you'd keep open next to your work (calendar,
    /// attendance), with their own window page; the tray offers these.
    #[serde(default)]
    pub windows: Vec<Shortcut>,
    /// The page shown under the tray icon (the calendar), if you have one.
    #[serde(default)]
    pub popover: Option<String>,
    /// The language of the user's 1plek account, for the app's own menus.
    #[serde(default)]
    pub lang: Option<String>,
}

/// A path inside the workspace: starts with one `/`, no scheme, no backslash,
/// no control characters. Anything else is dropped.
pub fn safe_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.contains("://")
        && path.len() <= 512
        && !path.chars().any(|c| c.is_control())
}

fn clean_label(label: &str) -> String {
    let one_line: String = label.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    one_line.trim().chars().take(MAX_LABEL).collect()
}

fn clean_list(list: Vec<Shortcut>, max: usize) -> Vec<Shortcut> {
    list.into_iter()
        .filter(|s| safe_path(&s.path))
        .map(|s| Shortcut { label: clean_label(&s.label), path: s.path })
        .filter(|s| !s.label.is_empty())
        .take(max)
        .collect()
}

impl Shortcuts {
    pub fn cleaned(self) -> Self {
        Shortcuts {
            apps: clean_list(self.apps, MAX_APPS),
            waiting: clean_list(self.waiting, MAX_WAITING),
            labels: Labels {
                waiting: clean_label(&self.labels.waiting),
                nothing_waiting: clean_label(&self.labels.nothing_waiting),
            },
            origins: clean_origins(self.origins),
            windows: clean_list(self.windows, MAX_WINDOWS),
            popover: self.popover.filter(|p| safe_path(p)),
            lang: self.lang.filter(|l| l.len() <= 16 && l.chars().all(|c| c.is_ascii_alphabetic() || c == '-')),
        }
    }
}

/// Only plain https origins with a real host name ("https://14voices.com").
fn clean_origins(list: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in list {
        let Ok(url) = Url::parse(raw.trim()) else { continue };
        let Some(host) = url.host_str() else { continue };
        if url.scheme() != "https" || !host.contains('.') || url.username() != "" || url.password().is_some() {
            continue;
        }
        let origin = url.origin().ascii_serialization();
        if !out.contains(&origin) {
            out.push(origin);
        }
        if out.len() == MAX_ORIGINS {
            break;
        }
    }
    out
}

/// Add one origin announced by the page (see `allow_frame`). False if it isn't
/// a plain https origin. The oldest falls off past `MAX_FRAME_ORIGINS`.
pub const MAX_FRAME_ORIGINS: usize = 40;
pub fn add_origin(list: &mut Vec<String>, raw: &str) -> bool {
    let Some(origin) = clean_origins(vec![raw.to_string()]).pop() else { return false };
    if !list.contains(&origin) {
        list.push(origin);
        if list.len() > MAX_FRAME_ORIGINS {
            list.remove(0);
        }
    }
    true
}

/// Video players a wiki page may embed (same list as the page itself).
pub fn is_video_player(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(url.host_str(), Some("www.youtube-nocookie.com" | "player.vimeo.com" | "www.loom.com"))
}

/// Does this address belong to one of the embedded brand domains?
pub fn is_brand_origin(url: &Url, origins: &[String]) -> bool {
    url.scheme() == "https" && origins.iter().any(|o| *o == url.origin().ascii_serialization())
}

/// The full address of a path in the chosen workspace.
pub fn in_workspace(workspace: &Url, path: &str) -> Option<Url> {
    if !safe_path(path) {
        return None;
    }
    let url = workspace.join(path).ok()?;
    (url.origin() == workspace.origin()).then_some(url)
}

/// A `mailto:` link as a "new message" page: only the addresses and the
/// subject. The body of a link from somewhere else never ends up in your mail.
pub fn compose_from_mailto(workspace: &Url, link: &Url) -> Option<Url> {
    if link.scheme() != "mailto" {
        return None;
    }
    let mut to: Vec<String> = link.path().split(',').map(|s| decode(s).trim().to_string()).filter(|s| !s.is_empty()).collect();
    let mut subject = String::new();
    for (k, v) in link.query_pairs() {
        match k.to_ascii_lowercase().as_str() {
            "to" => to.extend(v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty())),
            "subject" => subject = v.into_owned(),
            _ => {}
        }
    }
    let mut url = workspace.join("/admin/compose").ok()?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("popup", "1");
        if !to.is_empty() {
            q.append_pair("to", &to.join(","));
        }
        if !subject.is_empty() {
            q.append_pair("subject", &subject.chars().take(200).collect::<String>());
        }
    }
    Some(url)
}

fn decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_inside_the_workspace() {
        assert!(safe_path("/admin/inbox?conversation=12"));
        assert!(!safe_path("//evil.com/x"));
        assert!(!safe_path("https://evil.com"));
        assert!(!safe_path("/\\evil.com"));
        assert!(!safe_path("admin/inbox"));
        assert!(!safe_path("/admin\n/x"));
        let ws = Url::parse("https://iam.1plek.com/").unwrap();
        assert_eq!(in_workspace(&ws, "/admin/calendar").unwrap().as_str(), "https://iam.1plek.com/admin/calendar");
        assert!(in_workspace(&ws, "//evil.com").is_none());
    }

    #[test]
    fn cleans_what_the_page_sends() {
        let s = Shortcuts {
            apps: vec![
                Shortcut { label: " Inbox ".into(), path: "/admin/inbox".into() },
                Shortcut { label: "Bad".into(), path: "https://evil.com".into() },
                Shortcut { label: "".into(), path: "/admin/x".into() },
            ],
            waiting: (0..9).map(|i| Shortcut { label: format!("Row {i}\nnext"), path: format!("/admin/inbox?conversation={i}") }).collect(),
            labels: Labels::default(),
            origins: vec![],
            windows: vec![],
            popover: Some("//evil.com".into()),
            lang: None,
        }
        .cleaned();
        assert_eq!(s.popover, None);
        assert_eq!(s.apps, vec![Shortcut { label: "Inbox".into(), path: "/admin/inbox".into() }]);
        assert_eq!(s.waiting.len(), MAX_WAITING);
        assert_eq!(s.waiting[0].label, "Row 0 next");
    }

    #[test]
    fn keeps_only_https_brand_origins() {
        let s = Shortcuts {
            origins: vec![
                "https://14voices.com".into(),
                "https://14voices.com/admin".into(),
                "http://plain.nl".into(),
                "https://user:pw@x.nl".into(),
                "https://localhost".into(),
                "javascript:alert(1)".into(),
                "https://x.stemacteren.nl".into(),
            ],
            ..Default::default()
        }
        .cleaned();
        assert_eq!(s.origins, vec!["https://14voices.com".to_string(), "https://x.stemacteren.nl".to_string()]);
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(is_brand_origin(&u("https://14voices.com/admin/order-chat/venster?c=1"), &s.origins));
        assert!(!is_brand_origin(&u("https://evil14voices.com/"), &s.origins));
        assert!(!is_brand_origin(&u("http://14voices.com/"), &s.origins));
    }

    #[test]
    fn page_can_announce_frame_origins() {
        let mut list = Vec::new();
        assert!(add_origin(&mut list, "https://14voices.com/admin/order-chat?c=1"));
        assert!(add_origin(&mut list, "https://14voices.com"));
        assert!(!add_origin(&mut list, "http://plain.nl"));
        assert!(!add_origin(&mut list, "javascript:alert(1)"));
        assert_eq!(list, vec!["https://14voices.com".to_string()]);
        for i in 0..50 {
            add_origin(&mut list, &format!("https://a{i}.nl"));
        }
        assert_eq!(list.len(), MAX_FRAME_ORIGINS);
        assert!(is_video_player(&Url::parse("https://player.vimeo.com/video/1").unwrap()));
        assert!(!is_video_player(&Url::parse("https://vimeo.com/1").unwrap()));
    }

    #[test]
    fn mailto_becomes_a_new_message() {
        let ws = Url::parse("https://iam.1plek.com/").unwrap();
        let link = Url::parse("mailto:Jan@Voorbeeld.nl,piet@x.nl?subject=Hallo%20daar&body=niet%20overnemen").unwrap();
        let url = compose_from_mailto(&ws, &link).unwrap();
        assert_eq!(url.host_str(), Some("iam.1plek.com"));
        assert_eq!(url.path(), "/admin/compose");
        let q: Vec<(String, String)> = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
        assert!(q.contains(&("to".into(), "Jan@Voorbeeld.nl,piet@x.nl".into())));
        assert!(q.contains(&("subject".into(), "Hallo daar".into())));
        assert!(!url.as_str().contains("body"));
        assert!(compose_from_mailto(&ws, &Url::parse("https://x.nl").unwrap()).is_none());
    }
}
