//! Interface languages.
//!
//! Catalogs are YAML files compiled into the binary (`include_str!`) and parsed
//! once at startup. Adding a language means adding one file and one line to
//! [`CATALOGS`] — no Rust code, no external asset to ship.
//!
//! Three rules keep this cheap:
//!
//! * **English is the reference.** A key missing from another catalog falls back
//!   to English (and logs once), so a partial translation is still usable.
//! * **Values are leaked once.** [`t`] returns `&'static str`, which is what lets
//!   `Tab::title()`, `SettingField::label()` and friends keep their signatures.
//! * **Tests run in English.** [`set_lang`] is only called by the application, so
//!   every existing assertion keeps seeing English.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// The language used when nothing else decides.
pub const DEFAULT: &str = "en";

/// Language tag and the name to show in the settings list, in menu order.
pub const CATALOGS: &[(&str, &str)] = &[("en", "English"), ("zh-CN", "简体中文"), ("ja", "日本語")];

/// Just the tags, for the settings row that picks a language.
pub const TAGS: &[&str] = &["en", "zh-CN", "ja"];

/// The name to show for a tag; an unknown tag shows itself.
pub fn display_name(tag: &str) -> &'static str {
    let wanted = canonical(tag).unwrap_or(DEFAULT);
    CATALOGS
        .iter()
        .find(|(candidate, _)| *candidate == wanted)
        .map(|(_, name)| *name)
        .unwrap_or(tag_display(wanted))
}

fn tag_display(tag: &str) -> &'static str {
    match tag {
        "zh-CN" => "简体中文",
        "ja" => "日本語",
        _ => "English",
    }
}

/// `(language tag, YAML source)`. The trailing comment keeps the include paths
/// next to the tags they belong to.
const SOURCES: &[(&str, &str)] = &[
    ("en", include_str!("en.yaml")),
    ("zh-CN", include_str!("zh-CN.yaml")),
    ("ja", include_str!("ja.yaml")),
];

struct Catalog {
    tag: &'static str,
    /// Leaked so lookups can hand out `&'static str`.
    strings: HashMap<&'static str, &'static str>,
}

struct Registry {
    catalogs: Vec<Catalog>,
    /// Only read outside `cfg(test)`; tests keep the choice in a thread-local.
    #[cfg_attr(test, allow(dead_code))]
    current: RwLock<usize>,
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut catalogs = Vec::with_capacity(SOURCES.len());
        for (tag, source) in SOURCES {
            catalogs.push(Catalog {
                tag,
                strings: parse(source, tag),
            });
        }
        Registry {
            catalogs,
            current: RwLock::new(0),
        }
    })
}

/// Parse one catalog into leaked strings.
///
/// A malformed file would be a build defect, not a user error: the fallback
/// keeps the interface usable and the test suite (`every_catalog_parses`) is
/// what actually catches it.
fn parse(source: &str, tag: &str) -> HashMap<&'static str, &'static str> {
    let parsed: HashMap<String, String> = match serde_yaml_ng::from_str(source) {
        Ok(parsed) => parsed,
        Err(err) => {
            tracing::error!(catalog = tag, error = %err, "cannot parse the language catalog");
            return HashMap::new();
        }
    };
    parsed
        .into_iter()
        .map(|(key, value)| {
            let key: &'static str = Box::leak(key.into_boxed_str());
            let value: &'static str = Box::leak(value.into_boxed_str());
            (key, value)
        })
        .collect()
}

fn index_of(tag: &str) -> Option<usize> {
    let wanted = canonical(tag)?;
    registry()
        .catalogs
        .iter()
        .position(|catalog| catalog.tag == wanted)
}

fn english() -> usize {
    index_of(DEFAULT).unwrap_or(0)
}

#[cfg(test)]
thread_local! {
    /// The choice is per test thread: the suite runs in parallel, and a test that
    /// switches the language must not change what another test renders.
    static TEST_LANG: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn current_index() -> usize {
    #[cfg(test)]
    {
        TEST_LANG.with(|cell| cell.get())
    }
    #[cfg(not(test))]
    {
        registry()
            .current
            .read()
            .map(|index| *index)
            .unwrap_or_else(|_| english())
    }
}

/// The active language tag (`en`, `zh-CN`, `ja`).
pub fn lang() -> &'static str {
    registry().catalogs[current_index()].tag
}

/// `(tag, display name)` for every compiled language, for the settings list.
pub fn available() -> &'static [(&'static str, &'static str)] {
    CATALOGS
}

/// Switch the interface language. Returns whether the tag is known.
pub fn set_lang(tag: &str) -> bool {
    let Some(index) = index_of(tag) else {
        return false;
    };
    #[cfg(test)]
    {
        TEST_LANG.with(|cell| cell.set(index));
    }
    #[cfg(not(test))]
    {
        let registry = registry();
        if let Ok(mut current) = registry.current.write() {
            *current = index;
        }
    }
    true
}

/// The text for `key` in the active language, falling back to English and then
/// to the key itself (which is visibly wrong, on purpose: a missing key shows up
/// in a screenshot instead of rendering an empty row).
pub fn t(key: &str) -> &'static str {
    let registry = registry();
    let current = current_index();
    if let Some(text) = registry.catalogs[current].strings.get(key) {
        return text;
    }
    if let Some(text) = registry.catalogs[english()].strings.get(key) {
        if current != english() {
            warn_missing(key, registry.catalogs[current].tag);
        }
        return text;
    }
    warn_missing(key, "en");
    Box::leak(key.to_string().into_boxed_str())
}

/// [`t`] with named placeholders: `t_args("toast.updated", &[("name", &name)])`.
pub fn t_args(key: &str, args: &[(&str, &str)]) -> String {
    let mut text = t(key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// [`t`] with a count: picks `one` or `other` and fills `{n}`.
///
/// Two forms cover English, Chinese and Japanese. A language that needs
/// `few`/`many` (Russian, Polish) can add those keys later without changing this
/// signature: the lookup already prefers a more specific form when it exists.
pub fn t_count(key: &str, count: usize) -> String {
    let form = plural_form(count);
    let specific = format!("{key}.{form}");
    let text = if registry().catalogs[current_index()]
        .strings
        .contains_key(specific.as_str())
        || registry().catalogs[english()]
            .strings
            .contains_key(specific.as_str())
    {
        t(&specific)
    } else {
        t(&format!("{key}.other"))
    };
    text.replace("{n}", &count.to_string())
}

fn plural_form(count: usize) -> &'static str {
    if count == 1 { "one" } else { "other" }
}

fn warn_missing(key: &str, tag: &str) {
    static WARNED: OnceLock<std::sync::Mutex<std::collections::HashSet<&'static str>>> =
        OnceLock::new();
    let warned = WARNED.get_or_init(Default::default);
    if let Ok(mut warned) = warned.lock() {
        let key = Box::leak(key.to_string().into_boxed_str());
        if warned.insert(key) {
            tracing::warn!(key, language = tag, "missing translation");
        }
    }
}

/// The shipped tag a raw locale string names, or `None` when we do not have it.
///
/// `zh_CN.UTF-8` → `zh-CN`, `ja_JP` → `ja`, `de_DE` → `None`. Traditional
/// Chinese is deliberately not mapped to simplified: an interface that is only
/// half the right script reads worse than English.
pub fn canonical(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    let without_encoding = trimmed.split(['.', '@']).next().unwrap_or(trimmed);
    let lowered = without_encoding.to_ascii_lowercase().replace('_', "-");
    let (language, region) = match lowered.split_once('-') {
        Some((language, region)) => (language, Some(region)),
        None => (lowered.as_str(), None),
    };
    match (language, region) {
        ("zh", None | Some("cn" | "hans" | "sg")) => Some("zh-CN"),
        ("ja", _) => Some("ja"),
        ("en", _) => Some("en"),
        _ => None,
    }
}

/// Turn a locale-ish string into one of our tags, falling back to English.
///
/// This is the lenient form used for *resolving* a startup language, where a
/// German system should simply come up in English.
pub fn normalize(raw: &str) -> String {
    canonical(raw).unwrap_or(DEFAULT).to_string()
}

/// Which language the interface should start in.
///
/// `flag` is `--lang`, `saved` is `settings.yaml`'s `language`. A flag beats
/// everything; the saved choice beats the ambient environment (otherwise a user
/// with `LANG=zh_CN` could never pick English); the environment comes last so a
/// one-off `LANG=ja mihomo-tui` still works on a fresh install.
pub fn resolve(flag: Option<&str>, saved: Option<&str>) -> &'static str {
    let environment = std::env::var("MIHOMO_TUI_LANG").ok();
    let system = system_lang();
    let candidates = [flag, environment.as_deref(), saved, system.as_deref()];
    for candidate in candidates.into_iter().flatten() {
        let tag = normalize(candidate);
        if let Some(index) = index_of(&tag) {
            return registry().catalogs[index].tag;
        }
    }
    DEFAULT
}

/// The operating system's preferred language, if it says anything useful.
fn system_lang() -> Option<String> {
    if cfg!(windows) {
        return windows_lang();
    }
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(name)
            && !value.trim().is_empty()
        {
            return Some(value);
        }
    }
    None
}

#[cfg(windows)]
fn windows_lang() -> Option<String> {
    // `GetUserDefaultUILanguage` returns an LCID; only the languages we ship (and
    // their common region variants) need a mapping.
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    let lcid = unsafe { GetUserDefaultUILanguage() };
    let tag = match lcid {
        0x0804 | 0x0004 | 0x1004 => "zh-CN",
        0x0411 => "ja",
        _ => "en",
    };
    Some(tag.to_string())
}

#[cfg(not(windows))]
fn windows_lang() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_of(tag: &str) -> Vec<&'static str> {
        let index = index_of(tag).expect("the catalog exists");
        let mut keys: Vec<&'static str> =
            registry().catalogs[index].strings.keys().copied().collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn every_catalog_parses_and_covers_the_english_keys() {
        let reference = keys_of("en");
        assert!(reference.len() > 100, "{} keys", reference.len());
        for (tag, _) in CATALOGS {
            let keys = keys_of(tag);
            assert!(!keys.is_empty(), "{tag} did not parse");
            let missing: Vec<&&str> = reference.iter().filter(|key| !keys.contains(key)).collect();
            assert!(missing.is_empty(), "{tag} is missing {missing:?}");
            let extra: Vec<&&str> = keys.iter().filter(|key| !reference.contains(key)).collect();
            assert!(extra.is_empty(), "{tag} has unknown keys {extra:?}");
        }
    }

    #[test]
    fn no_catalog_has_blank_text() {
        for (tag, _) in CATALOGS {
            let index = index_of(tag).unwrap();
            for (key, value) in &registry().catalogs[index].strings {
                assert!(!value.trim().is_empty(), "{tag}: {key} is blank");
            }
        }
    }

    #[test]
    fn placeholders_match_across_catalogs() {
        // A translation that drops `{n}` silently loses information.
        for key in keys_of("en") {
            let expected = placeholders(t_in("en", key));
            for (tag, _) in CATALOGS {
                assert_eq!(
                    expected,
                    placeholders(t_in(tag, key)),
                    "{tag}: {key} changed its placeholders"
                );
            }
        }
    }

    fn placeholders(text: String) -> Vec<String> {
        let mut found = Vec::new();
        let mut rest = text.as_str();
        while let Some(start) = rest.find('{') {
            let tail = &rest[start..];
            let Some(end) = tail.find('}') else { break };
            found.push(tail[..=end].to_string());
            rest = &tail[end + 1..];
        }
        found.sort_unstable();
        found
    }

    fn t_in(tag: &str, key: &str) -> String {
        registry().catalogs[index_of(tag).unwrap()]
            .strings
            .get(key)
            .copied()
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn tags_are_normalised() {
        assert_eq!(canonical("zh_CN.UTF-8"), Some("zh-CN"));
        assert_eq!(canonical("zh-Hans"), Some("zh-CN"));
        assert_eq!(canonical("zh"), Some("zh-CN"));
        assert_eq!(canonical("ja_JP.UTF-8"), Some("ja"));
        assert_eq!(canonical("EN"), Some("en"));
        assert_eq!(canonical("de_DE"), None, "unknown locales have no tag");
        assert_eq!(canonical("zh_TW"), None, "traditional is not shipped");
        // Resolving a start-up language is lenient: unknown becomes English.
        assert_eq!(normalize("de_DE"), "en");
        assert_eq!(normalize("zh_TW"), "en");
        assert_eq!(normalize("zh_CN"), "zh-CN");
    }

    #[test]
    fn switching_language_changes_the_lookup_and_back() {
        assert!(set_lang("zh-CN"));
        assert_eq!(lang(), "zh-CN");
        assert_ne!(t("tab.home"), t_in("en", "tab.home"));
        assert!(!set_lang("de"), "an unknown tag is rejected");
        assert_eq!(lang(), "zh-CN", "and changes nothing");
        assert!(set_lang("en"));
        assert_eq!(lang(), "en");
    }

    #[test]
    fn a_missing_key_falls_back_to_english_then_to_the_key() {
        assert!(set_lang("en"));
        assert_eq!(t("no.such.key"), "no.such.key");
    }

    #[test]
    fn counts_pick_a_form_and_fill_the_number() {
        assert!(set_lang("en"));
        assert_eq!(t_count("count.node", 1), "1 node");
        assert_eq!(t_count("count.node", 2), "2 nodes");
        // Chinese has one form: the same key must still read correctly.
        assert!(set_lang("zh-CN"));
        assert_eq!(t_count("count.node", 2), "2 个节点");
        assert!(set_lang("en"));
    }

    #[test]
    fn arguments_are_named_not_positional() {
        assert!(set_lang("en"));
        assert_eq!(t_args("toast.updated", &[("name", "sub")]), "sub updated");
        assert!(set_lang("zh-CN"));
        assert_eq!(t_args("toast.updated", &[("name", "sub")]), "sub 已更新");
        assert!(set_lang("en"));
    }

    #[test]
    fn resolve_prefers_the_flag_then_the_environment_then_the_saved_value() {
        // The environment is not set for these calls, so the flag and the saved
        // value are the two that decide.
        assert_eq!(resolve(Some("zh-CN"), Some("ja")), "zh-CN");
        assert_eq!(resolve(None, Some("ja")), "ja");
        assert_eq!(resolve(Some("de"), None), DEFAULT, "unknown falls back");
    }
}
