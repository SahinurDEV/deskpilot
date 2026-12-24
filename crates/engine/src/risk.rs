//! Decides which steps need the user's approval, from what is really on the
//! screen. The model's own description plays no part. This is a heuristic: it
//! can miss things and it can ask too often.

use dp_core::keys::{Chord, Key};

/// The element a step acts on, as far as known.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub role: String,
    pub name: String,
    pub is_password: bool,
}

/// Where a step takes place.
#[derive(Debug, Clone, Default)]
pub struct Place {
    pub app: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub enum Action<'a> {
    /// Any kind of click. `None`: nothing is known about the target.
    Click(Option<&'a Target>),
    Drag,
    /// Text for the element that has the focus.
    Type {
        text: &'a str,
        into: Option<&'a Target>,
    },
    Keys {
        chord: &'a Chord,
        focus: Option<&'a Target>,
    },
    OpenApp(&'a str),
}

/// Programs that run whatever is typed into them.
const TERMINALS: &[&str] = &[
    "alacritty",
    "bash",
    "cmd",
    "conhost",
    "git-bash",
    "hyper",
    "mintty",
    "openconsole",
    "powershell",
    "powershell_ise",
    "putty",
    "pwsh",
    "tabby",
    "ubuntu",
    "warp",
    "wezterm-gui",
    "windowsterminal",
    "wmux-desktop",
    "wsl",
];
const SYSTEM_TOOLS: &[&str] = &[
    "control",
    "credentialuibroker",
    "mmc",
    "msconfig",
    "msiexec",
    "perfmon",
    "regedit",
    "securityhealthui",
    "services",
    "systemsettings",
    "taskmgr",
    "useraccountcontrolsettings",
];
const BROWSERS: &[&str] = &[
    "arc", "brave", "chrome", "chromium", "firefox", "msedge", "opera", "vivaldi",
];
const MESSENGERS: &[&str] = &[
    "discord",
    "messenger",
    "ms-teams",
    "olk",
    "outlook",
    "signal",
    "skype",
    "slack",
    "teams",
    "telegram",
    "thunderbird",
    "viber",
    "whatsapp",
    "whatsapp.root",
    "zoom",
];
const PROGRAM_FILES: &[&str] = &[
    ".appx", ".bat", ".cmd", ".com", ".exe", ".jar", ".js", ".lnk", ".msi", ".msix", ".ps1",
    ".reg", ".scr", ".vbs",
];

/// Whole words on a control, and what pressing it probably does.
const RISKY_WORDS: &[(&str, &[&str])] = &[
    (
        "deletes or discards something",
        &[
            "clear all",
            "clear browsing",
            "clear data",
            "clear history",
            "delete",
            "discard",
            "don't save",
            "don’t save",
            "erase",
            "format",
            "move to bin",
            "overwrite",
            "recycle",
            "remove",
            "replace",
            "reset",
            "trash",
            "uninstall",
            "wipe",
            "ডিলিট",
            "মুছুন",
            "মুছে ফেলুন",
        ],
    ),
    (
        "sends or publishes something",
        &[
            "comment",
            "invite",
            "post",
            "publish",
            "send",
            "share",
            "submit",
            "tweet",
            "upload",
            "জমা দিন",
            "পাঠান",
            "পোস্ট",
            "শেয়ার",
        ],
    ),
    (
        "pays, orders or agrees to something",
        &[
            "agree",
            "bid",
            "book now",
            "buy",
            "checkout",
            "check out",
            "donate",
            "order",
            "pay",
            "place order",
            "purchase",
            "subscribe",
            "transfer",
            "withdraw",
            "অর্ডার",
            "কিনুন",
            "পেমেন্ট",
        ],
    ),
    (
        "installs or runs software",
        &["execute", "install", "run", "run anyway", "setup", "ইনস্টল"],
    ),
    (
        "changes access or security",
        &[
            "allow",
            "authorize",
            "disable",
            "enable",
            "grant",
            "log out",
            "restart",
            "revoke",
            "shut down",
            "sign out",
            "trust",
            "turn off",
            "turn on",
            "unblock",
        ],
    ),
    (
        "submits your sign-in details",
        &["log in", "login", "sign in", "signin", "unlock", "লগইন"],
    ),
    (
        "confirms something that cannot be judged here",
        &["confirm", "proceed", "yes", "হ্যাঁ"],
    ),
];

fn is_word_char(c: char) -> bool {
    // Bengali vowel signs are not alphanumeric, but belong to words.
    c.is_alphanumeric() || ('\u{980}'..='\u{9ff}').contains(&c)
}

/// Finds `phrase` in `text` where it is not part of a longer word.
fn has_phrase(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + phrase.len()..].chars().next();
        !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
    })
}

fn in_list(app: &str, list: &[&str]) -> bool {
    list.contains(&app)
}

/// Every kind of risk, by the name used in the settings.
pub const KINDS: [&str; 10] = [
    "delete",
    "send",
    "pay",
    "run",
    "system",
    "terminal",
    "unsaved",
    "credentials",
    "files",
    "unsure",
];

/// The kind of risk a reason from `reason` belongs to.
pub fn kind(why: &str) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| why.contains(w));
    if has(&["delete", "discard"]) {
        "delete"
    } else if has(&["unsaved"]) {
        "unsaved"
    } else if has(&["password", "sign-in"]) {
        "credentials"
    } else if has(&["runs commands", "runs a command"]) {
        "terminal"
    } else if has(&["pays"]) {
        "pay"
    } else if has(&["installs", "run a program", "powerful system program"]) {
        "run"
    } else if has(&["setting", "security"]) {
        "system"
    } else if has(&["send", "submit", "publish"]) {
        "send"
    } else if has(&["move files"]) {
        "files"
    } else {
        "unsure"
    }
}

/// Why the step needs approval, or `None` if it may simply run.
/// `ask_when_unsure` covers clicks on things that cannot be identified.
pub fn reason(action: &Action, place: &Place, ask_when_unsure: bool) -> Option<String> {
    let app = place.app.as_str();
    match action {
        Action::Click(None) => {
            ask_when_unsure.then(|| "it is not clear what this click does".to_owned())
        }
        Action::Click(Some(target)) => click(target, place, ask_when_unsure),
        Action::Drag => (app == "explorer").then(|| "may move files".to_owned()),
        Action::Type { text, into } => typing(text, *into, place),
        Action::Keys { chord, focus } => keys(chord, *focus, place),
        Action::OpenApp(name) => {
            let name = name.to_lowercase();
            let tool = ["command prompt", "powershell", "registry", "terminal"]
                .iter()
                .any(|t| has_phrase(&name, t))
                || in_list(&name, TERMINALS)
                || in_list(&name, SYSTEM_TOOLS);
            let installer = ["install", "installer", "setup", "uninstall"]
                .iter()
                .any(|t| has_phrase(&name, t));
            (tool || installer).then(|| "opens a powerful system program".to_owned())
        }
    }
}

fn runs_commands(place: &Place, target: Option<&Target>) -> bool {
    in_list(&place.app, TERMINALS)
        // The Run dialog, and terminals inside editors.
        || (place.app == "explorer" && place.title == "Run")
        || target.is_some_and(|t| has_phrase(&t.name.to_lowercase(), "terminal"))
}

fn has_unsaved_work(title: &str) -> bool {
    let title = title.trim().to_lowercase();
    title.starts_with(['*', '●', '•']) || title.contains("unsaved") || title.contains("not saved")
}

fn click(target: &Target, place: &Place, ask_when_unsure: bool) -> Option<String> {
    let name = target.name.trim().to_lowercase();
    if name == "close" && has_unsaved_work(&place.title) {
        return Some("closes a window with unsaved work".into());
    }
    // Text areas and documents carry their content as a name or value; what
    // it says does not make placing the cursor there risky.
    let harmless = matches!(target.role.as_str(), "edit" | "document" | "text" | "tab");
    // A long link or list entry is a title, not a command.
    let is_title = matches!(target.role.as_str(), "link" | "item" | "treeitem")
        && name.split_whitespace().count() > 4;
    if !harmless && !is_title {
        for (why, words) in RISKY_WORDS {
            if words.iter().any(|w| has_phrase(&name, w)) {
                return Some((*why).into());
            }
        }
    }
    let changes = matches!(
        target.role.as_str(),
        "button" | "check" | "combo" | "radio" | "slider" | "spinner" | "splitbutton"
    );
    let navigation = [
        "back",
        "close",
        "maximize",
        "minimize",
        "restore",
        "navigation",
        "search",
    ];
    if in_list(&place.app, SYSTEM_TOOLS)
        && changes
        && !navigation.iter().any(|n| has_phrase(&name, n))
    {
        return Some("changes a system setting".into());
    }
    if target.role == "item" && PROGRAM_FILES.iter().any(|ext| name.ends_with(ext)) {
        return Some("may run a program".into());
    }
    let unknown = name.is_empty() && !harmless && !matches!(target.role.as_str(), "scrollbar");
    (unknown && ask_when_unsure).then(|| "it is not clear what this click does".into())
}

fn typing(text: &str, into: Option<&Target>, place: &Place) -> Option<String> {
    if runs_commands(place, into) {
        return Some("types into a program that runs commands".into());
    }
    if into.is_some_and(|t| t.is_password) {
        return Some("fills in a password field".into());
    }
    if text.contains('\n') {
        return enter(into, place);
    }
    None
}

/// Enter submits forms and sends messages, but in an editor it is just text.
fn enter(focus: Option<&Target>, place: &Place) -> Option<String> {
    if runs_commands(place, focus) {
        return Some("runs a command".into());
    }
    if in_list(&place.app, MESSENGERS) {
        return Some("may send a message".into());
    }
    let role = focus.map_or("", |t| t.role.as_str());
    let name = focus.map(|t| t.name.to_lowercase()).unwrap_or_default();
    if focus.is_some_and(|t| t.is_password) {
        return Some("submits your sign-in details".into());
    }
    if in_list(&place.app, BROWSERS) && role != "document" {
        let search = ["address", "search", "url", "অনুসন্ধান", "সার্চ"];
        if !search.iter().any(|s| name.contains(s)) {
            return Some("may submit a form".into());
        }
        return None;
    }
    if matches!(
        role,
        "button" | "splitbutton" | "menuitem" | "item" | "link" | "check"
    ) {
        return focus.and_then(|t| click(t, place, true));
    }
    None
}

fn keys(chord: &Chord, focus: Option<&Target>, place: &Place) -> Option<String> {
    let role = focus.map_or("", |t| t.role.as_str());
    let in_text = matches!(role, "edit" | "document");
    let command = chord.has(Key::Ctrl) || chord.has(Key::Alt) || chord.has(Key::Win);
    match chord.key {
        Key::Enter if chord.has(Key::Ctrl) => Some("may send or submit something".into()),
        Key::Enter => enter(focus, place),
        Key::Space if role == "button" => focus.and_then(|t| click(t, place, true)),
        Key::Delete if !in_text => Some("may delete what is selected".into()),
        Key::Backspace if in_list(&place.app, MESSENGERS) && !in_text => {
            Some("may delete what is selected".into())
        }
        Key::F(4) if chord.has(Key::Alt) && has_unsaved_work(&place.title) => {
            Some("closes a window with unsaved work".into())
        }
        Key::Char('w' | 'q') if chord.has(Key::Ctrl) && has_unsaved_work(&place.title) => {
            Some("closes a document with unsaved work".into())
        }
        Key::Char(_) | Key::Tab | Key::Up if runs_commands(place, focus) && !command => {
            Some("types into a program that runs commands".into())
        }
        Key::Char('v') if chord.has(Key::Ctrl) && runs_commands(place, focus) => {
            Some("pastes into a program that runs commands".into())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(role: &str, name: &str) -> Target {
        Target {
            role: role.into(),
            name: name.into(),
            is_password: false,
        }
    }

    fn place(app: &str) -> Place {
        Place {
            app: app.into(),
            title: String::new(),
        }
    }

    fn asks_click(app: &str, role: &str, name: &str) -> bool {
        reason(&Action::Click(Some(&target(role, name))), &place(app), true).is_some()
    }

    fn asks_keys(app: &str, keys: &str, focus: Option<Target>) -> bool {
        let chord = Chord::parse(keys).unwrap();
        let action = Action::Keys {
            chord: &chord,
            focus: focus.as_ref(),
        };
        reason(&action, &place(app), true).is_some()
    }

    fn asks_type(app: &str, text: &str, into: Target) -> bool {
        let into = Some(&into);
        reason(&Action::Type { text, into }, &place(app), true).is_some()
    }

    #[test]
    fn risky_buttons_ask() {
        for name in [
            "Delete",
            "Don't save",
            "Send",
            "Send (Ctrl+Enter)",
            "Place order",
            "Install now",
            "Sign in",
            "Turn off",
            "Yes",
            "পাঠান",
        ] {
            assert!(asks_click("chrome", "button", name), "{name}");
        }
        assert!(asks_click("explorer", "menuitem", "Delete"));
        assert!(asks_click("explorer", "item", "setup.exe"));
    }

    #[test]
    fn words_inside_other_words_do_not_ask() {
        for name in [
            "Display",
            "Sender name",
            "Postpone",
            "Save",
            "Border",
            "Running",
            "Payload",
            "New tab",
        ] {
            assert!(!asks_click("chrome", "button", name), "{name}");
        }
        assert!(!asks_click(
            "chrome",
            "link",
            "How to delete a branch in git"
        ));
        assert!(asks_click("chrome", "link", "Delete account"));
        assert!(!asks_click("notepad", "document", "delete everything"));
    }

    #[test]
    fn unknown_targets_ask_only_if_configured() {
        assert!(asks_click("game", "pane", ""));
        let action = Action::Click(None);
        assert!(reason(&action, &place("game"), true).is_some());
        assert!(reason(&action, &place("game"), false).is_none());
    }

    #[test]
    fn system_settings_allow_looking_around_only() {
        assert!(!asks_click("systemsettings", "item", "Network & internet"));
        assert!(!asks_click("systemsettings", "button", "Back"));
        assert!(asks_click("systemsettings", "button", "Wi-Fi"));
    }

    #[test]
    fn terminals_always_ask() {
        assert!(asks_type("windowsterminal", "dir", target("text", "")));
        assert!(asks_type("code", "ls", target("edit", "Terminal 1, bash")));
        assert!(asks_keys("cmd", "a", None));
        assert!(asks_keys("cmd", "enter", None));
        assert!(asks_keys("cmd", "ctrl+v", None));
        for app in ["Terminal", "Windows PowerShell", "cmd", "Registry Editor"] {
            assert!(reason(&Action::OpenApp(app), &place(""), true).is_some());
        }
        assert!(reason(&Action::OpenApp("Notepad"), &place(""), true).is_none());
    }

    #[test]
    fn enter_depends_on_where_it_goes() {
        assert!(!asks_keys("notepad", "enter", Some(target("document", ""))));
        let address = target("edit", "Address and search bar");
        assert!(!asks_keys("chrome", "enter", Some(address)));
        assert!(asks_keys("chrome", "enter", Some(target("edit", "Email"))));
        assert!(asks_keys("slack", "enter", Some(target("edit", "Message"))));
        assert!(asks_keys(
            "notepad",
            "enter",
            Some(target("button", "Delete"))
        ));
        assert!(!asks_type("notepad", "a\nb", target("document", "")));
        assert!(asks_type("slack", "a\nb", target("edit", "Message")));
        assert!(!asks_type("slack", "draft", target("edit", "Message")));
    }

    #[test]
    fn deleting_and_closing_ask_when_something_is_at_stake() {
        assert!(asks_keys(
            "explorer",
            "delete",
            Some(target("item", "list"))
        ));
        assert!(!asks_keys(
            "notepad",
            "delete",
            Some(target("document", ""))
        ));
        let chord = Chord::parse("alt+f4").unwrap();
        let action = Action::Keys {
            chord: &chord,
            focus: None,
        };
        let mut notepad = place("notepad");
        notepad.title = "*list.txt - Notepad".into();
        assert!(reason(&action, &notepad, true).is_some());
        notepad.title = "list.txt - Notepad".into();
        assert!(reason(&action, &notepad, true).is_none());
    }

    #[test]
    fn password_fields_ask() {
        let mut field = target("edit", "Password");
        field.is_password = true;
        assert!(asks_type("chrome", "secret", field));
    }

    #[test]
    fn every_reason_has_its_kind() {
        for (why, expected) in [
            ("deletes or discards something", "delete"),
            ("may delete what is selected", "delete"),
            ("sends or publishes something", "send"),
            ("may send a message", "send"),
            ("may send or submit something", "send"),
            ("may submit a form", "send"),
            ("pays, orders or agrees to something", "pay"),
            ("installs or runs software", "run"),
            ("may run a program", "run"),
            ("opens a powerful system program", "run"),
            ("changes access or security", "system"),
            ("changes a system setting", "system"),
            ("types into a program that runs commands", "terminal"),
            ("pastes into a program that runs commands", "terminal"),
            ("runs a command", "terminal"),
            ("closes a window with unsaved work", "unsaved"),
            ("closes a document with unsaved work", "unsaved"),
            ("fills in a password field", "credentials"),
            ("submits your sign-in details", "credentials"),
            ("may move files", "files"),
            ("confirms something that cannot be judged here", "unsure"),
            ("it is not clear what this click does", "unsure"),
        ] {
            assert_eq!(kind(why), expected, "{why}");
            assert!(KINDS.contains(&expected));
        }
        // Clearing a calculator or a search box is not a deletion.
        assert!(!asks_click("calculatorapp", "button", "Clear"));
        assert!(asks_click("chrome", "button", "Clear browsing data"));
    }
}
