//! The language Althar's words are in (apps/desktop/src/main/preferences/language.ts): the person's setting, else the
//! first of the system's languages there is a locale for. Chosen as the app starts, before anything says a word, so the
//! setting is read from desktop.json at once.
//!
//! A build with the tests' hooks also takes `ALTHAR_LOCALE` over the setting, and offers the pseudo-locale where
//! `ALTHAR_OFFER_PSEUDO` is set, so a test chooses a second language as a person would; a release does neither.

use std::path::Path;

use serde_json::Value;

use super::file;

/// The setting as desktop.json keeps it, read at once; `system` where it says nothing.
pub fn saved_language(profile: &Path) -> String {
    match file::read(profile).value("language") {
        Value::String(language) => language,
        _ => "system".to_owned(),
    }
}

/// The languages the person can choose in Settings: each locale there is.
pub fn languages_offered() -> Vec<&'static str> {
    let locales = althar_words::Locale::ALL.iter().map(|locale| locale.tag());
    locales.chain(offers_pseudo().then_some(PSEUDO)).collect()
}

/// The pseudo-locale's tag, in a setting.
const PSEUDO: &str = "pseudo";

/// Whether the pseudo-locale is offered beside the others.
fn offers_pseudo() -> bool {
    cfg!(feature = "test-hooks")
        && std::env::var("ALTHAR_OFFER_PSEUDO").is_ok_and(|asked| asked == "1")
}

/// The locale a build with the tests' hooks is told to use, whatever the setting.
fn forced() -> Option<String> {
    let asked = cfg!(feature = "test-hooks").then(|| std::env::var("ALTHAR_LOCALE").ok());
    asked.flatten().filter(|asked| !asked.is_empty())
}

/// Puts the words of a setting in use, with the system's languages, most preferred first, and says which locale that is.
pub fn put_language_in_use(setting: &str, system: &[&str]) -> &'static str {
    match forced() {
        Some(forced) => althar_words::set_locale(&forced),
        None if setting == PSEUDO && offers_pseudo() => althar_words::set_locale(PSEUDO),
        None => althar_words::set_locale(althar_words::choose_locale(setting, system).tag()),
    }
    althar_words::locale().tag()
}

/// The languages the system prefers, most preferred first, as `LANGUAGE` and the locale's variables say them on Linux
/// and macOS from a terminal. A Mac's own list and
/// Windows' are read by the app.
pub fn system_languages(env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut languages = Vec::new();
    if let Some(listed) = env("LANGUAGE") {
        languages.extend(
            listed
                .split(':')
                .filter(|one| !one.is_empty())
                .map(str::to_owned),
        );
    }
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(one) = env(name).filter(|one| !one.is_empty()) {
            languages.push(one);
        }
    }
    languages
        .into_iter()
        .map(|one| {
            one.split(['.', '@'])
                .next()
                .unwrap_or_default()
                .replace('_', "-")
        })
        .filter(|one| !one.is_empty() && one != "C" && one != "POSIX")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_read_from_the_profile_at_once_and_follows_the_system_where_it_says_nothing_it_can_read() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(saved_language(dir.path()), "system");
        std::fs::write(dir.path().join("desktop.json"), r#"{"language":"en"}"#).unwrap();
        assert_eq!(saved_language(dir.path()), "en");
        std::fs::write(dir.path().join("desktop.json"), r#"{"language":3}"#).unwrap();
        assert_eq!(saved_language(dir.path()), "system");
    }

    #[test]
    fn is_put_in_use_from_the_setting_and_the_systems_languages() {
        assert_eq!(put_language_in_use("system", &["fr-FR", "en-GB"]), "en");
        assert_eq!(put_language_in_use("en", &[]), "en");
        assert_eq!(languages_offered(), vec!["en"]);
        let env = |name: &str| match name {
            "LANGUAGE" => Some("fr_FR:en_GB".to_owned()),
            "LANG" => Some("de_DE.UTF-8".to_owned()),
            "LC_ALL" => Some("C".to_owned()),
            _ => None,
        };
        assert_eq!(system_languages(&env), vec!["fr-FR", "en-GB", "de-DE"]);
    }
}
