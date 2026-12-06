//! Native Windows Toast dispatcher (XML-escaped WinRT via PowerShell) and persistent dedupe store.

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
};

const MAX_NOTIFIED_IDS: usize = 2000;
const MAX_TOAST_TITLE_CHARS: usize = 256;
const MAX_TOAST_BODY_CHARS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastEvent {
    pub key: String,
    pub title: String,
    pub body: String,
}

pub trait ToastDispatcher: Send + Sync {
    fn send(&self, event: ToastEvent);
}

/// Production Windows Toast dispatcher using PowerShell WinRT `ToastNotificationManager`.
/// No-op on non-Windows platforms.
#[derive(Default)]
pub struct WindowsToastDispatcher;

impl ToastDispatcher for WindowsToastDispatcher {
    fn send(&self, event: ToastEvent) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use std::process::{Command, Stdio};

            let title = escape_xml(&truncate_chars(&event.title, MAX_TOAST_TITLE_CHARS));
            let body = escape_xml(&truncate_chars(&event.body, MAX_TOAST_BODY_CHARS));
            // Pass title/body via env vars to avoid PowerShell string interpolation injection.
            let script = r#"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$($env:GW_TOAST_TITLE)</text><text>$($env:GW_TOAST_BODY)</text></binding></visual></toast>")
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
$appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
"#;
            let _ = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
                .env("GW_TOAST_TITLE", title)
                .env("GW_TOAST_BODY", body)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000)
                .spawn();
        }
        #[cfg(not(windows))]
        {
            let _ = event;
        }
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Escapes XML special characters and strips invalid XML 1.0 control chars for WinRT Toast XML payloads.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Bounded persistent set of already-notified Toast event keys (AC-10).
pub struct NotifiedStore {
    path: PathBuf,
    ids: VecDeque<String>,
}

impl NotifiedStore {
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        home.join(".gemini")
            .join("config")
            .join("plugins")
            .join("git-widget")
            .join("notified_ids.json")
    }

    pub fn load_from(path: PathBuf) -> Self {
        let ids: VecDeque<String> = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        Self { path, ids }
    }

    /// Returns `true` if `key` was not yet recorded and inserts it.
    pub fn mark_if_new(&mut self, key: &str) -> bool {
        if self.ids.iter().any(|k| k == key) {
            return false;
        }
        self.ids.push_back(key.to_string());
        while self.ids.len() > MAX_NOTIFIED_IDS {
            self.ids.pop_front();
        }
        true
    }

    pub fn save(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.ids) {
            let _ = fs::write(&self.path, json);
        }
    }
}
