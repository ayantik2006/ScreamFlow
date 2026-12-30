//! What the user is dictating into, derived from the foreground window when recording starts.
//!
//! Only the derived classification (kind, product name, file extension) ever reaches the LLM.
//! The raw window title is used locally to classify and then dropped: titles can hold email
//! subjects, chat names or document names.
use crate::insert;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Unknown,
    Chat,
    Email,
    Social,
    /// Prompt box of an AI assistant.
    Prompt,
    Document,
    Code,
    Terminal,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Context {
    /// Lower-cased process name, e.g. "code.exe".
    pub exe: String,
    pub kind: Kind,
    /// Product name when recognised, e.g. "WhatsApp".
    pub service: Option<&'static str>,
    /// Source file extension when an editor title exposes one, e.g. "rs".
    pub file_ext: Option<&'static str>,
}

use Kind::*;

/// Native apps recognised by process name.
const APPS: &[(&str, Kind, &str)] = &[
    ("whatsapp.exe", Chat, "WhatsApp"),
    ("whatsapp.root.exe", Chat, "WhatsApp"),
    ("telegram.exe", Chat, "Telegram"),
    ("slack.exe", Chat, "Slack"),
    ("discord.exe", Chat, "Discord"),
    ("signal.exe", Chat, "Signal"),
    ("ms-teams.exe", Chat, "Teams"),
    ("teams.exe", Chat, "Teams"),
    ("messenger.exe", Chat, "Messenger"),
    ("viber.exe", Chat, "Viber"),
    ("outlook.exe", Email, "Outlook"),
    ("olk.exe", Email, "Outlook"),
    ("hxoutlook.exe", Email, "Mail"),
    ("thunderbird.exe", Email, "Thunderbird"),
    ("winword.exe", Document, "Word"),
    ("notion.exe", Document, "Notion"),
    ("obsidian.exe", Document, "Obsidian"),
    ("onenote.exe", Document, "OneNote"),
    ("code.exe", Code, "VS Code"),
    ("code - insiders.exe", Code, "VS Code"),
    ("cursor.exe", Code, "Cursor"),
    ("windsurf.exe", Code, "Windsurf"),
    ("zed.exe", Code, "Zed"),
    ("devenv.exe", Code, "Visual Studio"),
    ("idea64.exe", Code, "IntelliJ IDEA"),
    ("pycharm64.exe", Code, "PyCharm"),
    ("webstorm64.exe", Code, "WebStorm"),
    ("clion64.exe", Code, "CLion"),
    ("goland64.exe", Code, "GoLand"),
    ("rustrover64.exe", Code, "RustRover"),
    ("rider64.exe", Code, "Rider"),
    ("studio64.exe", Code, "Android Studio"),
    ("sublime_text.exe", Code, "Sublime Text"),
    ("notepad++.exe", Code, "Notepad++"),
    ("windowsterminal.exe", Terminal, "Terminal"),
    ("wt.exe", Terminal, "Terminal"),
    ("cmd.exe", Terminal, "Command Prompt"),
    ("powershell.exe", Terminal, "PowerShell"),
    ("pwsh.exe", Terminal, "PowerShell"),
    ("alacritty.exe", Terminal, "Terminal"),
    ("wezterm-gui.exe", Terminal, "Terminal"),
    ("mintty.exe", Terminal, "Terminal"),
    // macOS app names.
    ("whatsapp", Chat, "WhatsApp"),
    ("telegram", Chat, "Telegram"),
    ("slack", Chat, "Slack"),
    ("discord", Chat, "Discord"),
    ("signal", Chat, "Signal"),
    ("microsoft teams", Chat, "Teams"),
    ("messages", Chat, "Messages"),
    ("messenger", Chat, "Messenger"),
    ("microsoft outlook", Email, "Outlook"),
    ("mail", Email, "Mail"),
    ("thunderbird", Email, "Thunderbird"),
    ("microsoft word", Document, "Word"),
    ("pages", Document, "Pages"),
    ("notes", Document, "Notes"),
    ("notion", Document, "Notion"),
    ("obsidian", Document, "Obsidian"),
    ("microsoft onenote", Document, "OneNote"),
    ("code", Code, "VS Code"),
    ("code - insiders", Code, "VS Code"),
    ("cursor", Code, "Cursor"),
    ("windsurf", Code, "Windsurf"),
    ("zed", Code, "Zed"),
    ("xcode", Code, "Xcode"),
    ("intellij idea", Code, "IntelliJ IDEA"),
    ("pycharm", Code, "PyCharm"),
    ("webstorm", Code, "WebStorm"),
    ("android studio", Code, "Android Studio"),
    ("sublime text", Code, "Sublime Text"),
    ("terminal", Terminal, "Terminal"),
    ("iterm2", Terminal, "Terminal"),
    ("warp", Terminal, "Terminal"),
    ("alacritty", Terminal, "Terminal"),
    ("wezterm", Terminal, "Terminal"),
    ("ghostty", Terminal, "Terminal"),
    ("kitty", Terminal, "Terminal"),
];

const BROWSERS: &[&str] = &["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "arc.exe", "zen.exe", "safari", "google chrome", "microsoft edge", "firefox", "brave browser", "arc", "opera", "vivaldi", "zen"];
const BROWSER_WORDS: &[&str] = &["chrome", "edge", "firefox", "brave", "opera", "vivaldi", "zen browser"];

/// Web apps recognised by the site name in the tab title (matched on the title's own segments, not
/// anywhere in the text, so an article that merely mentions "slack" is not mistaken for Slack).
const WEB: &[(&str, Kind, &str)] = &[
    ("whatsapp", Chat, "WhatsApp"),
    ("telegram", Chat, "Telegram"),
    ("telegram web", Chat, "Telegram"),
    ("microsoft teams", Chat, "Teams"),
    ("messenger", Chat, "Messenger"),
    ("slack", Chat, "Slack"),
    ("discord", Chat, "Discord"),
    ("gmail", Email, "Gmail"),
    ("outlook", Email, "Outlook"),
    ("proton mail", Email, "Proton Mail"),
    ("yahoo mail", Email, "Yahoo Mail"),
    ("linkedin", Social, "LinkedIn"),
    ("facebook", Social, "Facebook"),
    ("instagram", Social, "Instagram"),
    ("reddit", Social, "Reddit"),
    ("twitter", Social, "X"),
    ("chatgpt", Prompt, "ChatGPT"),
    ("claude", Prompt, "Claude"),
    ("gemini", Prompt, "Gemini"),
    ("google docs", Document, "Google Docs"),
    ("notion", Document, "Notion"),
];

const CODE_EXTS: &[&str] = &[
    "rs", "py", "pyi", "ts", "tsx", "js", "jsx", "mjs", "cjs", "go", "java", "kt", "kts", "c", "h", "cc", "cpp", "hpp", "cs", "rb", "php",
    "swift", "scala", "sql", "sh", "bash", "ps1", "bat", "lua", "dart", "r", "vue", "svelte", "css", "scss", "html", "json", "yaml", "yml",
    "toml", "xml", "ini",
];
const PROSE_EXTS: &[&str] = &["md", "txt", "rst", "tex"];

/// Classify the window the user is about to dictate into.
pub fn capture() -> Context {
    let (exe, title) = insert::foreground_window();
    classify(&exe, &title)
}

/// Pure classifier (unit-tested): process name + window title -> context.
pub fn classify(exe: &str, title: &str) -> Context {
    let exe = exe.to_lowercase();
    let mut ctx = Context { exe: exe.clone(), ..Context::default() };

    if let Some(&(_, kind, service)) = APPS.iter().find(|(e, _, _)| *e == exe) {
        ctx.kind = kind;
        ctx.service = Some(service);
        if kind == Code {
            if let Some(ext) = file_ext(title) {
                if PROSE_EXTS.contains(&ext) {
                    ctx.kind = Document;
                } else {
                    ctx.file_ext = Some(ext);
                }
            }
        }
        return ctx;
    }

    if BROWSERS.contains(&exe.as_str()) {
        if let Some(&(_, kind, service)) = web_service(title) {
            ctx.kind = kind;
            ctx.service = Some(service);
        }
    }
    ctx
}

/// Title segments with the trailing browser name (and anything after it) removed.
fn segments(title: &str) -> Vec<String> {
    let lower = title.to_lowercase().replace('\u{a0}', " ");
    let mut segs: Vec<String> = lower
        .split(" - ")
        .flat_map(|s| s.split(" – "))
        .flat_map(|s| s.split(" — "))
        .flat_map(|s| s.split(" | "))
        .flat_map(|s| s.split(" · "))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if let Some(i) = segs.iter().rposition(|s| BROWSER_WORDS.iter().any(|b| s.contains(b))) {
        segs.truncate(i);
    }
    segs
}

fn web_service(title: &str) -> Option<&'static (&'static str, Kind, &'static str)> {
    let segs = segments(title);
    // The site name sits at the start ("WhatsApp") or end ("Inbox - Gmail") of a tab title.
    let mut cands: Vec<&String> = segs.first().into_iter().collect();
    cands.extend(segs.iter().rev().take(2));
    for c in cands {
        // "(3) WhatsApp" -> "whatsapp"; X titles look like "Home / X".
        let c = c.trim_start_matches(|ch: char| ch == '(' || ch == ')' || ch.is_ascii_digit() || ch == ' ');
        if c == "x" || c.ends_with("/ x") || c.ends_with("/ twitter") {
            return WEB.iter().find(|(n, _, _)| *n == "twitter");
        }
        if let Some(hit) = WEB.iter().find(|(n, _, _)| c == *n) {
            return Some(hit);
        }
    }
    None
}

/// First token in an editor title that looks like a file name with a known extension.
fn file_ext(title: &str) -> Option<&'static str> {
    title
        .split(|c: char| c.is_whitespace() || c == '●' || c == '•' || c == '*')
        .filter_map(|tok| Path::new(tok.trim_matches(|c: char| !c.is_alphanumeric() && c != '.' && c != '_' && c != '-')).extension())
        .filter_map(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .find_map(|e| CODE_EXTS.iter().chain(PROSE_EXTS).find(|k| **k == e).copied())
}

impl Context {
    /// Tone this context implies on its own; the user's per-app and global choices win over it.
    pub fn default_tone(&self) -> Option<&'static str> {
        match (self.kind, self.service) {
            (Chat, _) => Some("casual"),
            (Email, _) => Some("professional"),
            (Social, Some("LinkedIn")) => Some("professional"),
            _ => None,
        }
    }

    /// Whether a Ctrl+C probe can safely tell "text is selected" from "nothing selected".
    /// Terminals treat Ctrl+C as an interrupt when nothing is selected, and code editors copy the whole
    /// current line, which would be mistaken for a selection and then overwritten.
    pub fn supports_selection_probe(&self) -> bool {
        !matches!(self.kind, Terminal | Code)
    }

    /// Writing-convention hint for the cleanup prompt. Built only from whitelisted values.
    pub fn prompt_hint(&self) -> String {
        let at = self.service.map(|s| format!(" ({s})")).unwrap_or_default();
        match self.kind {
            Chat => format!("Target: a chat message{at}. Write it the way people text: short natural sentences, no greeting or sign-off unless spoken, no markdown, no emoji unless spoken. Keep it as one message.\n"),
            Email => format!("Target: an email{at}. Use complete sentences and paragraph breaks. Do not add a greeting, subject line or sign-off that was not spoken.\n"),
            Social => format!("Target: a social media post or comment{at}. Keep it clear and polished with short paragraphs. Do not add hashtags, emoji or mentions that were not spoken.\n"),
            Prompt => format!("Target: the prompt box of an AI assistant{at}. Keep every detail and instruction exactly as the speaker meant it; do not shorten, summarize or answer it.\n"),
            Document => format!("Target: a document{at}. Use complete sentences and paragraphs; use lists only when the speaker enumerates items.\n"),
            Code => {
                let file = self.file_ext.map(|e| format!(" The open file looks like a .{e} file.")).unwrap_or_default();
                format!("Target: a code editor{at}.{file} The text is most likely a comment, docstring, commit message or note about code. Keep identifiers, symbols and casing exactly as spoken. Do not use markdown or code fences.\n")
            }
            Terminal => "Target: a terminal. Output only what was said, as it would be typed: do not capitalize, add sentence punctuation or explain. Keep commands, flags and paths exactly as spoken.\n".to_string(),
            Unknown => {
                let exe: String = self.exe.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | ' ')).collect();
                if exe.is_empty() { String::new() } else { format!("The text will be inserted into the application: {exe}.\n") }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn web(title: &str) -> Context {
        classify("chrome.exe", title)
    }

    #[test]
    fn native_chat_and_email_apps() {
        let c = classify("whatsapp.exe", "WhatsApp");
        assert_eq!((c.kind, c.service), (Chat, Some("WhatsApp")));
        assert_eq!(classify("OUTLOOK.EXE", "Inbox").kind, Email);
        assert_eq!(classify("telegram.exe", "Telegram").kind, Chat);
    }

    #[test]
    fn web_apps_are_found_by_site_name_in_the_tab_title() {
        assert_eq!(web("(3) WhatsApp - Google Chrome").service, Some("WhatsApp"));
        let g = web("Inbox (2) - me@example.com - Gmail - Google Chrome");
        assert_eq!((g.kind, g.service), (Email, Some("Gmail")));
        let l = classify("msedge.exe", "Feed | LinkedIn - Personal - Microsoft Edge");
        assert_eq!((l.kind, l.service), (Social, Some("LinkedIn")));
        assert_eq!(web("Home / X - Google Chrome").service, Some("X"));
        assert_eq!(web("ChatGPT - Google Chrome").kind, Prompt);
        assert_eq!(web("Telegram Web - Google Chrome").service, Some("Telegram"));
    }

    #[test]
    fn mentioning_a_site_in_an_article_title_does_not_match() {
        assert_eq!(web("Why we left slack for good - Blog - Google Chrome").kind, Unknown);
        assert_eq!(web("How to cook rice - Google Chrome").kind, Unknown);
    }

    #[test]
    fn non_browsers_are_not_title_matched() {
        assert_eq!(classify("foo.exe", "WhatsApp").kind, Unknown);
    }

    #[test]
    fn editor_file_extension_is_read_from_the_title() {
        let c = classify("code.exe", "● main.rs - voxflow - Visual Studio Code");
        assert_eq!((c.kind, c.file_ext), (Code, Some("rs")));
        assert_eq!(classify("code.exe", "App.tsx - web - Visual Studio Code").file_ext, Some("tsx"));
    }

    #[test]
    fn markdown_in_an_editor_is_prose_not_code() {
        assert_eq!(classify("code.exe", "README.md - voxflow - Visual Studio Code").kind, Document);
    }

    /// Needs an interactive Windows desktop: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_foreground_window_is_readable() {
        let (exe, title) = insert::foreground_window();
        println!("exe={exe:?} title={title:?} -> {:?}", classify(&exe, &title));
        assert!(!exe.is_empty());
    }

    #[test]
    fn mac_app_names_are_recognised() {
        assert_eq!(classify("Slack", "").kind, Chat);
        assert_eq!(classify("Terminal", "").kind, Terminal);
        assert_eq!(classify("Code", "main.rs — voxflow").file_ext, Some("rs"));
        assert_eq!(classify("Google Chrome", "Inbox - me@example.com - Gmail").service, Some("Gmail"));
        assert_eq!(classify("Safari", "WhatsApp").kind, Chat);
    }

    #[test]
    fn terminals_are_detected() {
        assert_eq!(classify("windowsterminal.exe", "PowerShell").kind, Terminal);
    }

    #[test]
    fn selection_probe_skips_terminals_and_code_editors() {
        assert!(!classify("windowsterminal.exe", "").supports_selection_probe());
        assert!(!classify("code.exe", "main.rs - VS Code").supports_selection_probe());
        assert!(classify("slack.exe", "").supports_selection_probe());
        assert!(classify("foo.exe", "").supports_selection_probe());
    }

    #[test]
    fn default_tone_follows_context() {
        assert_eq!(classify("slack.exe", "").default_tone(), Some("casual"));
        assert_eq!(classify("outlook.exe", "").default_tone(), Some("professional"));
        assert_eq!(web("Feed | LinkedIn - Google Chrome").default_tone(), Some("professional"));
        assert_eq!(classify("code.exe", "").default_tone(), None);
    }

    #[test]
    fn prompt_hint_never_contains_the_window_title() {
        let c = classify("chrome.exe", "Re: salary offer for Priya - me@example.com - Gmail - Google Chrome");
        let hint = c.prompt_hint();
        assert!(hint.contains("email") && hint.contains("Gmail"));
        assert!(!hint.to_lowercase().contains("salary") && !hint.contains("Priya"));
    }
}
