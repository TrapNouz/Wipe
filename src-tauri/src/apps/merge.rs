//! Merge entries that describe the same app (64-bit and 32-bit keys, machine and user
//! keys, a visible bootstrapper plus its hidden MSI, a Store app also registered as desktop).

use super::model::{AppSource, InstalledApp};

/// Lowercase words of letters and digits, joined by single spaces.
pub fn normalize(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Company suffixes ignored when comparing publishers.
const COMPANY_SUFFIXES: &[&str] = &[
    "inc",
    "llc",
    "ltd",
    "corp",
    "corporation",
    "co",
    "gmbh",
    "sa",
    "ag",
    "bv",
    "limited",
];

pub fn normalize_publisher(s: &str) -> String {
    let words: Vec<String> = normalize(s)
        .split(' ')
        .filter(|w| !COMPANY_SUFFIXES.contains(w))
        .map(str::to_string)
        .collect();
    words.join(" ")
}

fn compatible(a: Option<&str>, b: Option<&str>, norm: fn(&str) -> String) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => norm(x) == norm(y),
        _ => true,
    }
}

pub fn same_app(a: &InstalledApp, b: &InstalledApp) -> bool {
    if let (Some(x), Some(y)) = (&a.product_code, &b.product_code)
        && x.eq_ignore_ascii_case(y)
    {
        return true;
    }
    if a.source == AppSource::Portable || b.source == AppSource::Portable {
        return false;
    }
    let name_a = normalize(&a.name);
    !name_a.is_empty()
        && name_a == normalize(&b.name)
        && compatible(
            a.publisher.as_deref(),
            b.publisher.as_deref(),
            normalize_publisher,
        )
        && compatible(a.version.as_deref(), b.version.as_deref(), normalize)
}

/// Fill `into`'s missing fields from `from` and keep every registry key.
fn absorb(into: &mut InstalledApp, from: InstalledApp) {
    // A visible entry wins over a hidden one; take its identity if `into` was hidden.
    if into.is_system && !from.is_system {
        into.id = from.id.clone();
        into.name = from.name.clone();
    }
    into.is_system &= from.is_system;
    into.publisher = into.publisher.take().or(from.publisher);
    into.version = into.version.take().or(from.version);
    into.install_date = match (into.install_date, from.install_date) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    into.size_bytes = match (into.size_bytes, from.size_bytes) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    if into.install_location.is_none()
        || (into.location_inferred && !from.location_inferred && from.install_location.is_some())
    {
        into.location_inferred = from.location_inferred;
        into.install_location = from.install_location;
    }
    into.uninstall_string = into.uninstall_string.take().or(from.uninstall_string);
    into.quiet_uninstall_string = into
        .quiet_uninstall_string
        .take()
        .or(from.quiet_uninstall_string);
    into.product_code = into.product_code.take().or(from.product_code);
    into.package_full_name = into.package_full_name.take().or(from.package_full_name);
    into.package_family_name = into.package_family_name.take().or(from.package_family_name);
    into.icon_source = into.icon_source.take().or(from.icon_source);
    for key in from.registry_keys {
        if !into
            .registry_keys
            .iter()
            .any(|k| k.eq_ignore_ascii_case(&key))
        {
            into.registry_keys.push(key);
        }
    }
}

/// Merge duplicates. Earlier entries win ties, so pass registry apps first.
pub fn merge(apps: Vec<InstalledApp>) -> Vec<InstalledApp> {
    let mut out: Vec<InstalledApp> = Vec::with_capacity(apps.len());
    for app in apps {
        match out.iter_mut().find(|existing| same_app(existing, &app)) {
            Some(existing) => absorb(existing, app),
            None => out.push(app),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn app(id: &str, name: &str, publisher: Option<&str>, version: Option<&str>) -> InstalledApp {
        InstalledApp {
            id: id.into(),
            name: name.into(),
            publisher: publisher.map(Into::into),
            version: version.map(Into::into),
            install_date: None,
            size_bytes: None,
            install_location: None,
            location_inferred: false,
            source: AppSource::Desktop,
            is_system: false,
            uninstall_string: None,
            quiet_uninstall_string: None,
            product_code: None,
            registry_keys: vec![format!(r"HKLM\{id}")],
            package_full_name: None,
            package_family_name: None,
            icon_source: None,
        }
    }

    #[test]
    fn normalizes_names() {
        assert_eq!(normalize("  Foo-Bar  (x64) "), "foo bar x64");
        assert_eq!(
            normalize_publisher("Example Software, Inc."),
            "example software"
        );
    }

    #[test]
    fn merges_duplicate_registry_entries() {
        let mut a = app("reg:hklm64:Foo", "Foo", Some("Foo Inc."), Some("1.0"));
        a.size_bytes = Some(10);
        let mut b = app("reg:hklm32:Foo", "Foo", Some("Foo Inc"), Some("1.0"));
        b.install_location = Some(PathBuf::from(r"C:\Foo"));
        b.size_bytes = Some(30);
        let merged = merge(vec![a, b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, "reg:hklm64:Foo");
        assert_eq!(merged[0].registry_keys.len(), 2);
        assert_eq!(merged[0].install_location, Some(PathBuf::from(r"C:\Foo")));
        assert_eq!(merged[0].size_bytes, Some(30));
    }

    #[test]
    fn keeps_different_versions_and_publishers_apart() {
        let merged = merge(vec![
            app("a", "Python", Some("PSF"), Some("3.12.1")),
            app("b", "Python", Some("PSF"), Some("3.14.0")),
            app("c", "Python", Some("Someone Else"), Some("3.12.1")),
        ]);
        assert_eq!(merged.len(), 3);
    }

    #[test]
    fn merges_by_product_code_even_when_names_differ() {
        let mut a = app("a", "Foo", None, None);
        a.product_code = Some("{AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA}".into());
        let mut b = app("b", "Foo (MSI)", None, None);
        b.product_code = Some("{aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa}".into());
        assert_eq!(merge(vec![a, b]).len(), 1);
    }

    #[test]
    fn visible_entry_wins_over_hidden_component() {
        let mut hidden = app("reg:hklm64:{MSI}", "Foo", Some("Foo"), Some("2.0"));
        hidden.is_system = true;
        let visible = app("reg:hklm64:Foo", "Foo", Some("Foo"), Some("2.0"));
        let merged = merge(vec![hidden, visible]);
        assert_eq!(merged.len(), 1);
        assert!(!merged[0].is_system);
        assert_eq!(merged[0].id, "reg:hklm64:Foo");
    }

    #[test]
    fn portable_apps_never_merge_by_name() {
        let desktop = app("a", "Tool", None, None);
        let mut portable = app("b", "Tool", None, None);
        portable.source = AppSource::Portable;
        assert_eq!(merge(vec![desktop, portable]).len(), 2);
    }
}
