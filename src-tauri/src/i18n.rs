//! The app's own text (tray menu, notifications, errors) in Dutch or English.
//! It follows the language of your 1plek account once the page tells it
//! (`set_shortcuts`), and the language of the computer until then.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// 0 = not told yet, 1 = Dutch, 2 = English.
static CHOSEN: AtomicU8 = AtomicU8::new(0);

/// The page's language ("nl", "en-GB" …). Returns true when it changed.
pub fn set_from_page(locale: &str) -> bool {
    let next = match lang_from_locale(Some(locale)) {
        Lang::Nl => 1,
        Lang::En => 2,
    };
    CHOSEN.swap(next, Ordering::Relaxed) != next
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Nl,
    En,
}

/// Dutch when the system's preferred language is Dutch, English otherwise.
pub fn lang_from_locale(locale: Option<&str>) -> Lang {
    match locale {
        Some(l) if l.to_ascii_lowercase().starts_with("nl") => Lang::Nl,
        _ => Lang::En,
    }
}

pub fn lang() -> Lang {
    match CHOSEN.load(Ordering::Relaxed) {
        1 => return Lang::Nl,
        2 => return Lang::En,
        _ => {}
    }
    static LANG: OnceLock<Lang> = OnceLock::new();
    *LANG.get_or_init(|| lang_from_locale(sys_locale::get_locale().as_deref()))
}

pub enum Text {
    TrayOpen,
    TraySwitch,
    TrayAutostart,
    TrayUpdate,
    TrayQuit,
    InvalidAddress,
    ChooseWorkspaceFirst,
    CouldNotStartLogin,
    UpdateReadyTitle,
    UpToDateTitle,
    UpToDateBody,
    NewMessage,
    NewWindow,
    Search,
    Reload,
    MenuFile,
    MenuEdit,
    MenuView,
    MenuWindow,
    Settings,
    Reply,
    MenuHelp,
    WhatsNew,
}

pub fn t(text: Text) -> &'static str {
    use Lang::*;
    use Text::*;
    match (text, lang()) {
        (MenuHelp, Nl) => "Help",
        (MenuHelp, En) => "Help",
        (WhatsNew, Nl) => "Wat is er nieuw",
        (WhatsNew, En) => "What's new",
        (Reply, Nl) => "Antwoorden",
        (Reply, En) => "Reply",
        (TrayOpen, Nl) => "1plek openen",
        (TrayOpen, En) => "Open 1plek",
        (TraySwitch, Nl) => "Werkruimte wisselen…",
        (TraySwitch, En) => "Switch workspace…",
        (TrayAutostart, Nl) => "Starten bij inloggen",
        (TrayAutostart, En) => "Open at login",
        (TrayUpdate, Nl) => "Zoeken naar updates",
        (TrayUpdate, En) => "Check for updates",
        (TrayQuit, Nl) => "1plek afsluiten",
        (TrayQuit, En) => "Quit 1plek",
        (InvalidAddress, Nl) => "Dit is geen geldig adres.",
        (InvalidAddress, En) => "That isn't a valid address.",
        (ChooseWorkspaceFirst, Nl) => "Kies eerst een werkruimte.",
        (ChooseWorkspaceFirst, En) => "Choose a workspace first.",
        (CouldNotStartLogin, Nl) => "Inloggen kon niet beginnen.",
        (CouldNotStartLogin, En) => "Couldn't start signing in.",
        (UpdateReadyTitle, Nl) => "Nieuwe versie van 1plek",
        (UpdateReadyTitle, En) => "New version of 1plek",
        (UpToDateTitle, Nl) => "1plek is bijgewerkt",
        (UpToDateTitle, En) => "1plek is up to date",
        (UpToDateBody, Nl) => "Je hebt de nieuwste versie.",
        (UpToDateBody, En) => "You have the latest version.",
        (NewMessage, Nl) => "Nieuw bericht",
        (NewMessage, En) => "New message",
        (NewWindow, Nl) => "Nieuw venster",
        (NewWindow, En) => "New window",
        (Search, Nl) => "Zoeken",
        (Search, En) => "Search",
        (Reload, Nl) => "Opnieuw laden",
        (Reload, En) => "Reload",
        (MenuFile, Nl) => "Archief",
        (MenuFile, En) => "File",
        (MenuEdit, Nl) => "Wijzig",
        (MenuEdit, En) => "Edit",
        (MenuView, Nl) => "Weergave",
        (MenuView, En) => "View",
        (MenuWindow, Nl) => "Venster",
        (MenuWindow, En) => "Window",
        (Settings, Nl) => "Instellingen…",
        (Settings, En) => "Settings…",
    }
}

/// Tray tooltip with the number of things waiting.
pub fn waiting(count: u32) -> String {
    match lang() {
        Lang::Nl => format!("1plek · {count} wacht op je"),
        Lang::En => format!("1plek · {count} waiting for you"),
    }
}

/// Body of the "new version installed" notification.
pub fn update_ready(version: &str) -> String {
    match lang() {
        Lang::Nl => format!("Versie {version} staat klaar en wordt actief als je 1plek opnieuw start."),
        Lang::En => format!("Version {version} is ready and takes effect the next time you open 1plek."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_dutch_only_for_dutch() {
        assert_eq!(lang_from_locale(Some("nl-NL")), Lang::Nl);
        assert_eq!(lang_from_locale(Some("nl_BE")), Lang::Nl);
        assert_eq!(lang_from_locale(Some("NL")), Lang::Nl);
        assert_eq!(lang_from_locale(Some("en-GB")), Lang::En);
        assert_eq!(lang_from_locale(Some("de-DE")), Lang::En);
        assert_eq!(lang_from_locale(None), Lang::En);
    }
}
