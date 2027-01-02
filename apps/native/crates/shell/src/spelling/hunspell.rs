//! The Hunspell dictionaries a Linux has installed, which Chromium's own checker reads too: `<language>.aff` with
//! `<language>.dic`, where distributions, Flatpak's runtime and Nix put them.

use std::{
    fs,
    path::{Path, PathBuf},
};

use spellbook::Dictionary;
use unicode_script::{Script, UnicodeScript as _};

use super::is_right;

/// Where dictionaries are looked for, first where Hunspell's own variable says (`DICPATH`).
pub fn places(env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let listed = |name: &str| -> Vec<PathBuf> {
        let said = env(name).filter(|said| !said.is_empty());
        said.map(|said| std::env::split_paths(&said).collect())
            .unwrap_or_default()
    };
    let mut places = listed("DICPATH");
    let mut shares = listed("XDG_DATA_HOME");
    if shares.is_empty()
        && let Some(home) = env("HOME").filter(|home| !home.is_empty())
    {
        shares.push(Path::new(&home).join(".local/share"));
    }
    shares.extend(listed("XDG_DATA_DIRS"));
    shares.extend(["/usr/local/share", "/usr/share"].map(PathBuf::from));
    for share in shares {
        for name in ["hunspell", "myspell", "myspell/dicts"] {
            places.push(share.join(name));
        }
    }
    places
}

/// What tells a word spelled right in any of `languages` that a dictionary is installed for, or none where none is. A
/// word in letters none of them is written in is right, as Chromium leaves it.
pub fn checker(languages: &[String], places: &[PathBuf]) -> Option<impl Fn(&str) -> bool + use<>> {
    let mut read: Vec<PathBuf> = Vec::new();
    let mut known = Vec::new();
    for language in languages {
        let Some(path) = found(language, places).filter(|path| !read.contains(path)) else {
            continue;
        };
        known.extend(opened(&path));
        read.push(path);
    }
    (!known.is_empty()).then_some({
        move |word: &str| {
            let mut asked = (known.iter())
                .filter(|(_, script)| written_in(word, *script))
                .peekable();
            asked.peek().is_none()
                || asked.any(|(dictionary, _)| is_right(word, |part| dictionary.check(part)))
        }
    })
}

/// The dictionary for `language` (`en-GB`), without its ending: its own, else its language's (`en`), else another
/// place's of that language, `en_US` before the rest.
fn found(language: &str, places: &[PathBuf]) -> Option<PathBuf> {
    let whole = language.replace('-', "_");
    let base = whole.split('_').next().unwrap_or_default().to_owned();
    if base.is_empty() || !whole.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let there = |name: &str| {
        (places.iter())
            .map(|place| place.join(name))
            .find(|path| ending(path, "aff").is_file() && ending(path, "dic").is_file())
    };
    there(&whole)
        .or_else(|| there(&whole.replace('_', "-")))
        .or_else(|| there(&base))
        .or_else(|| there(&format!("{base}_{}", base.to_uppercase())))
        .or_else(|| there("en_US").filter(|_| base == "en"))
        .or_else(|| {
            let mut others: Vec<String> = (places.iter())
                .filter_map(|place| fs::read_dir(place).ok())
                .flatten()
                .flatten()
                .filter_map(|file| file.file_name().into_string().ok())
                .filter_map(|name| name.strip_suffix(".dic").map(str::to_owned))
                .filter(|name| name.starts_with(&format!("{base}_")))
                .collect();
            others.sort();
            others.iter().find_map(|name| there(name))
        })
}

/// `path` with an ending more, whatever dots its name has.
fn ending(path: &Path, ending: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(".");
    path.push(ending);
    path.into()
}

/// The dictionary at `path`, with the script its words are written in; none where it can't be read.
fn opened(path: &Path) -> Option<(Dictionary, Script)> {
    let (aff, dic) = (
        fs::read(ending(path, "aff")).ok()?,
        fs::read(ending(path, "dic")).ok()?,
    );
    let encoding = encoding(&aff);
    let (aff, _, _) = encoding.decode(&aff);
    let (dic, _, _) = encoding.decode(&dic);
    let script = script(&dic);
    let dictionary = Dictionary::new(&aff, &dic).ok()?;
    Some((dictionary, script))
}

/// What the files are written in, as the `.aff` says (`SET ISO8859-1`): Latin-1 where it doesn't, as Hunspell reads it.
fn encoding(aff: &[u8]) -> &'static encoding_rs::Encoding {
    let said = aff.split(|byte| *byte == b'\n').find_map(|line| {
        let line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
        let said = std::str::from_utf8(line.strip_prefix(b"SET")?).ok()?;
        Some(said.trim().to_owned())
    });
    let said = said.unwrap_or_default();
    // Hunspell writes a standard's name without its hyphen, and Windows' code pages as Microsoft's.
    let label = said
        .replace("ISO8859", "ISO-8859")
        .replace("microsoft-cp", "windows-");
    encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

/// The script most of a dictionary's words are in, from some of them throughout it.
fn script(dic: &str) -> Script {
    let words = dic.lines().count();
    let mut found: Vec<(Script, usize)> = Vec::new();
    for word in dic.lines().skip(1).step_by((words / 200).max(1)) {
        let Some(script) = (word.chars())
            .map(|c| c.script())
            .find(|script| !matches!(script, Script::Common | Script::Inherited))
        else {
            continue;
        };
        match found.iter_mut().find(|(one, _)| *one == script) {
            Some((_, count)) => *count += 1,
            None => found.push((script, 1)),
        }
    }
    (found.into_iter().max_by_key(|(_, count)| *count)).map_or(Script::Latin, |(script, _)| script)
}

/// Whether every letter of `word` is of `script`.
fn written_in(word: &str, script: Script) -> bool {
    word.chars().all(|c| {
        let one = c.script();
        one == script || matches!(one, Script::Common | Script::Inherited)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFF: &str = "SET UTF-8\nWORDCHARS '\n\nSFX S Y 1\nSFX S 0 s [^s]\n";

    fn put(dir: &Path, name: &str, aff: &[u8], dic: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(format!("{name}.aff")), aff).unwrap();
        fs::write(dir.join(format!("{name}.dic")), dic).unwrap();
    }

    fn languages(all: &[&str]) -> Vec<String> {
        all.iter().map(|one| (*one).to_owned()).collect()
    }

    #[test]
    fn words_are_checked_in_the_systems_languages() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("hunspell");
        put(
            &place,
            "en_US",
            AFF.as_bytes(),
            "3\nhello\nword/S\ndon't\n".as_bytes(),
        );
        put(
            &place,
            "ru_RU",
            b"SET KOI8-R\n",
            &[b'1', b'\n', 0xd3, 0xcc, 0xcf, 0xd7, 0xcf, b'\n'],
        );
        let places = vec![dir.path().join("none"), place];
        let right = checker(&languages(&["en-GB", "ru", "de"]), &places).unwrap();
        for word in [
            "hello",
            "Hello",
            "words",
            "don't",
            "don’t",
            "hello'word",
            "слово",
        ] {
            assert!(right(word), "{word}");
        }
        for word in ["helo", "wordss", "слова", "hello'wrod"] {
            assert!(!right(word), "{word}");
        }
        // In letters neither is written in.
        assert!(right("שלום"));
    }

    #[test]
    fn nothing_is_checked_without_a_dictionary_for_a_language() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "en_US", AFF.as_bytes(), b"1\nhello\n");
        let places = [dir.path().to_owned()];
        assert!(checker(&languages(&["fr-FR", "../en_US"]), &places).is_none());
        assert!(checker(&[], &places).is_none());
    }

    #[test]
    fn a_languages_own_country_comes_first_then_any_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["en_AU", "en_US", "en_GB", "pt_BR", "de_AT", "de_DE"] {
            put(dir.path(), name, AFF.as_bytes(), b"1\nword\n");
        }
        let places = [dir.path().to_owned()];
        let name = |language| {
            found(language, &places)
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        };
        assert_eq!(name("en-GB").as_deref(), Some("en_GB"));
        assert_eq!(name("en").as_deref(), Some("en_US"));
        assert_eq!(name("de-CH").as_deref(), Some("de_DE"));
        assert_eq!(name("pt").as_deref(), Some("pt_BR"));
        assert_eq!(name("fr"), None);
    }

    #[test]
    fn dictionaries_are_looked_for_where_the_system_says() {
        let env = |name: &str| match name {
            "DICPATH" => Some("/own".to_owned()),
            "HOME" => Some("/home/me".to_owned()),
            "XDG_DATA_DIRS" => Some("/nix/share".to_owned()),
            _ => None,
        };
        let places = places(&env);
        let at = |path: &str| places.iter().position(|place| place == Path::new(path));
        let order = [
            "/own",
            "/home/me/.local/share/hunspell",
            "/nix/share/hunspell",
            "/usr/share/hunspell",
        ]
        .map(at);
        assert!(
            order.iter().all(Option::is_some) && order.is_sorted(),
            "{order:?}"
        );
        assert!(at("/usr/share/myspell/dicts").is_some());
    }
}
