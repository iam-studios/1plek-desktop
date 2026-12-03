//! What the 1plek page tells the app for its menus: the parts of 1plek you use
//! (Inbox, Calendar, …) and the top of "Waiting for you". Only plain labels and
//! relative paths inside the workspace; the app checks both before using them.

use serde::Deserialize;
use tauri::Url;

pub const MAX_APPS: usize = 12;
pub const MAX_WAITING: usize = 5;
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
        }
    }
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
        }
        .cleaned();
        assert_eq!(s.apps, vec![Shortcut { label: "Inbox".into(), path: "/admin/inbox".into() }]);
        assert_eq!(s.waiting.len(), MAX_WAITING);
        assert_eq!(s.waiting[0].label, "Row 0 next");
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
