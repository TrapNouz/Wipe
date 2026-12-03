//! Comparing folder and key names with app and publisher names.
//!
//! Names are compared in "compact" form: lowercase letters and digits only, so
//! `Acme Editor`, `acme-editor` and `AcmeEditor` are the same name.

use crate::apps::merge::{normalize, normalize_publisher};

/// Lowercase letters and digits only.
pub fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Words that describe a build, not the app: `(x64)`, `64-bit`, `1.2.3`, `v2`.
fn is_noise_word(w: &str) -> bool {
    matches!(
        w,
        "x64"
            | "x86"
            | "amd64"
            | "arm64"
            | "win64"
            | "win32"
            | "64bit"
            | "32bit"
            | "bit"
            | "version"
            | "edition"
            | "setup"
    ) || w
        .trim_start_matches('v')
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.')
}

/// The app's name without version numbers, architecture and bracketed notes:
/// `Acme Editor 2.4 (x64)` -> `acme editor`.
fn core_words(name: &str) -> Vec<String> {
    let mut depth = 0i32;
    let unbracketed: String = name
        .chars()
        .filter(|c| {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                _ => return depth <= 0,
            }
            false
        })
        .collect();
    normalize(&unbracketed.replace("64-bit", " ").replace("32-bit", " "))
        .split(' ')
        .filter(|w| !w.is_empty() && !is_noise_word(w))
        .map(str::to_string)
        .collect()
}

/// True when `typed` could mean the installed app `installed`: the same name, one the
/// start of the other (`Chrome` / `Google Chrome` both ways), or a run of its words
/// (`Code` and `Studio Code` in `Microsoft Visual Studio Code`). Used to refuse a search
/// by name that would offer an installed app's live files.
pub fn may_name(typed: &str, installed: &str) -> bool {
    let t = compact(typed);
    if t.is_empty() {
        return false;
    }
    let words = core_words(installed);
    let runs = (0..words.len()).any(|i| (i + 1..=words.len()).any(|j| words[i..j].concat() == t));
    runs || AppNames::new(typed, None).matches(installed).is_some()
        || AppNames::new(installed, None).matches(typed).is_some()
}

/// Folder names too generic to belong to one app, even when an app has that name.
const GENERIC: &[&str] = &[
    "app",
    "apps",
    "bin",
    "cache",
    "caches",
    "common",
    "commonfiles",
    "config",
    "data",
    "download",
    "downloads",
    "installer",
    "installers",
    "logs",
    "packages",
    "plugins",
    "programs",
    "settings",
    "setup",
    "shared",
    "temp",
    "tmp",
    "tools",
    "update",
    "updater",
    "updates",
    "user",
    "users",
];

/// Names that belong to Windows itself. Never matched, whatever the app is called.
pub fn is_system_name(compact_name: &str) -> bool {
    compact_name.starts_with("microsoft")
        || compact_name.starts_with("windows")
        || matches!(
            compact_name,
            "classes"
                | "policies"
                | "clients"
                | "registeredapplications"
                | "wow6432node"
                | "internetexplorer"
                | "commonfiles"
                | "msbuild"
                | "referenceassemblies"
        )
}

/// What one app may be called on disk and in the registry.
#[derive(Debug, Clone)]
pub struct AppNames {
    /// Compact full name and compact core name (without version or architecture).
    pub exact: Vec<String>,
    /// Compact core name, used for partial matches. Empty when too short or generic.
    pub partial: Option<String>,
    /// Compact publisher name without company suffixes.
    pub publisher: Option<String>,
    /// Compact names of the other installed apps. A name that is the start of one of
    /// them is shared (a vendor or product family), so it is no partial match.
    others: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// The folder or key has exactly the app's name.
    Exact,
    /// One name starts with the other (`AcmeEditorHelper`, `Acme`).
    Partial,
}

/// Shortest compact name used for partial matches; shorter ones match too much.
const MIN_PARTIAL: usize = 5;

impl AppNames {
    pub fn new(name: &str, publisher: Option<&str>) -> Self {
        let full = compact(name);
        let core: String = core_words(name).concat();
        let mut exact = Vec::new();
        for n in [full, core.clone()] {
            if n.len() >= 2 && !is_system_name(&n) && !exact.contains(&n) {
                exact.push(n);
            }
        }
        let partial = (core.chars().count() >= MIN_PARTIAL
            && !GENERIC.contains(&core.as_str())
            && !is_system_name(&core))
        .then_some(core);
        let publisher = publisher
            .map(|p| compact(&normalize_publisher(p)))
            .filter(|p| p.len() >= 2 && !is_system_name(p) && !GENERIC.contains(&p.as_str()));
        Self {
            exact,
            partial,
            publisher,
            others: Vec::new(),
        }
    }

    /// The same names, compared knowing which other apps are installed.
    pub fn besides(mut self, others: Vec<String>) -> Self {
        self.others = others;
        self
    }

    /// How a folder or key name relates to the app's name, if at all.
    pub fn matches(&self, other: &str) -> Option<Match> {
        let c = compact(other);
        if c.len() < 2 || is_system_name(&c) || GENERIC.contains(&c.as_str()) {
            return None;
        }
        if self.exact.contains(&c) {
            return Some(Match::Exact);
        }
        let partial = self.partial.as_ref()?;
        let long_enough = c.chars().count() >= MIN_PARTIAL;
        let similar = c.starts_with(partial.as_str()) || partial.starts_with(&c);
        let shared = self.others.iter().any(|o| o.starts_with(&c));
        (long_enough && similar && !shared).then_some(Match::Partial)
    }

    /// True when `other` is the publisher's name (and not also the app's name).
    pub fn is_publisher(&self, other: &str) -> bool {
        let c = compact(other);
        self.publisher.as_deref() == Some(c.as_str()) && !self.exact.contains(&c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_versions_and_architecture() {
        let n = AppNames::new("Acme Editor 2.4.1 (x64)", Some("Acme Software, Inc."));
        assert!(n.exact.contains(&"acmeeditor".to_string()));
        assert_eq!(n.partial.as_deref(), Some("acmeeditor"));
        assert_eq!(n.publisher.as_deref(), Some("acmesoftware"));
    }

    #[test]
    fn matches_exact_and_partial_names() {
        let n = AppNames::new("Acme Editor 2.4", Some("Acme"));
        assert_eq!(n.matches("Acme Editor"), Some(Match::Exact));
        assert_eq!(n.matches("acme-editor"), Some(Match::Exact));
        assert_eq!(n.matches("AcmeEditorHelper"), Some(Match::Partial));
        assert_eq!(n.matches("Acme"), None, "short names never match partially");
        assert_eq!(n.matches("Other"), None);
        assert!(n.is_publisher("ACME"));
    }

    #[test]
    fn a_prefix_shared_with_another_app_is_no_partial_match() {
        let n = AppNames::new("Elgato Wave Link", None);
        assert_eq!(n.matches("Elgato"), Some(Match::Partial));
        let n = n.besides(vec!["elgatostreamdeck".into()]);
        assert_eq!(n.matches("Elgato"), None);
        assert_eq!(n.matches("Elgato Wave Link Data"), Some(Match::Partial));
    }

    #[test]
    fn never_matches_system_or_generic_names() {
        let n = AppNames::new("Update", Some("Microsoft Corporation"));
        assert_eq!(n.matches("Update"), None);
        assert_eq!(n.publisher, None);
        let n = AppNames::new("Windows Terminal", None);
        assert_eq!(n.matches("Windows Terminal"), None);
        assert!(n.exact.is_empty());
    }
}
