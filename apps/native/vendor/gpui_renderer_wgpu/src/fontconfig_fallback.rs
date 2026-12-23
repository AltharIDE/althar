//! The family a character falls back to where its own font lacks it, found as Chromium finds it on Linux: the generic
//! family a stack ends in (`sans-serif`, `monospace`), then the browser's standard font, then the first fontconfig has
//! for the page's language, whatever font the character stands among.

use std::{
    collections::HashMap,
    ffi::{CStr, CString},
    ptr,
    sync::{Arc, Mutex, OnceLock},
};

use cosmic_text::{Fallback, PlatformFallback, WordFallback};
use fontconfig_sys::{
    self as fc, FcChar8, FcCharSet, FcFontSet, FcPattern,
    constants::{FC_CHARSET, FC_FAMILY, FC_LANG, FC_SCALABLE},
};
use unicode_script::Script;

/// What [`PlatformFallback`] gives, after the family fontconfig has for each character.
#[derive(Clone)]
pub(crate) struct FontconfigFallback(Arc<Asked>);

struct Asked {
    language: String,
    order: OnceLock<Order>,
    /// The family found for a character, `None` where no font has it.
    found: Mutex<HashMap<(char, bool), Option<WordFallback>>>,
}

/// A family, and the characters it has.
type Face = (&'static str, *const FcCharSet);

/// Every font fontconfig has, the ones it prefers for the language first.
struct Order {
    /// Chromium's `sans-serif`, `monospace` and standard font, where the system has them or one cut to stand in.
    sans: Option<Face>,
    mono: Option<Face>,
    standard: Option<Face>,
    faces: Vec<Face>,
}

// SAFETY: the character sets are only read once they are made, and fontconfig's readers take no lock of ours.
unsafe impl Send for Order {}
// SAFETY: as above.
unsafe impl Sync for Order {}

impl FontconfigFallback {
    /// Asked for a page in `language`. The fonts are read on a thread of its own, as reading them takes a while.
    pub(crate) fn new(language: &str) -> Self {
        let asked = Arc::new(Asked {
            language: language.to_owned(),
            order: OnceLock::new(),
            found: Mutex::default(),
        });
        let read = asked.clone();
        let reading = std::thread::Builder::new().name("fallback fonts".into());
        if let Err(error) = reading.spawn(move || {
            read.order();
        }) {
            log::debug!("the fallback fonts are read as they are first wanted: {error}");
        }
        Self(asked)
    }
}

impl Asked {
    fn order(&self) -> &Order {
        self.order.get_or_init(|| sorted(&self.language))
    }

    fn family_of(&self, letter: char, monospaced: bool) -> Option<WordFallback> {
        let mut found = (self.found.lock()).unwrap_or_else(|held| held.into_inner());
        *found.entry((letter, monospaced)).or_insert_with(|| {
            let order = self.order();
            let generic = if monospaced { &order.mono } else { &order.sans };
            // SAFETY: the character sets live as long as the order does.
            let has = |face: &&Face| unsafe { fc::FcCharSetHasChar(face.1, letter.into()) != 0 };
            // By its name a family is asked for at the words' weight, by a character it isn't: it is thickened.
            let named = generic.iter().chain(&order.standard).find(has);
            let regular = named.is_none();
            let (family, _) = *named.or_else(|| order.faces.iter().find(has))?;
            Some(WordFallback { family, regular })
        })
    }
}

/// A question to fontconfig, let go of once it is answered.
struct Question(*mut FcPattern);

impl Question {
    fn new(add: impl FnOnce(*mut FcPattern)) -> Option<Self> {
        // SAFETY: the pattern is checked before it is used, and only this holds it.
        unsafe {
            let pattern = fc::FcPatternCreate();
            if pattern.is_null() {
                return None;
            }
            add(pattern);
            fc::FcConfigSubstitute(ptr::null_mut(), pattern, fc::FcMatchPattern);
            fc::FcDefaultSubstitute(pattern);
            Some(Self(pattern))
        }
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and dropped once.
        unsafe { fc::FcPatternDestroy(self.0) }
    }
}

/// The family and the characters of a font fontconfig gave, `None` where it isn't scalable.
///
/// # Safety
///
/// `pattern` is a font's, and is never let go of: its characters are read for as long as the program runs.
unsafe fn face(pattern: *mut FcPattern) -> Option<Face> {
    let (mut family, mut set, mut scalable) = (ptr::null_mut(), ptr::null_mut(), 0);
    // SAFETY: each is read only where fontconfig says it is there.
    let name = unsafe {
        let there = [
            fc::FcPatternGetString(pattern, FC_FAMILY.as_ptr(), 0, &mut family),
            fc::FcPatternGetCharSet(pattern, FC_CHARSET.as_ptr(), 0, &mut set),
            fc::FcPatternGetBool(pattern, FC_SCALABLE.as_ptr(), 0, &mut scalable),
        ];
        if there != [fc::FcResultMatch; 3] || scalable == 0 {
            return None;
        }
        CStr::from_ptr(family.cast()).to_string_lossy()
    };
    // Kept as long as the program, as cosmic-text keeps its own lists.
    Some((Box::leak(name.into_owned().into_boxed_str()), set))
}

/// The font fontconfig has for `family`, or `None` where it has neither one of `stands_in`, those that may take its
/// place: Chromium takes no other for a family by its name. With none named, any will do.
fn named(family: &CStr, stands_in: &[&str]) -> Option<Face> {
    // SAFETY: fontconfig's calls as it documents them. What it finds is kept, as `face` asks.
    let found = unsafe {
        let question = Question::new(|pattern| {
            fc::FcPatternAddString(
                pattern,
                FC_FAMILY.as_ptr(),
                family.as_ptr().cast::<FcChar8>(),
            );
            fc::FcPatternAddBool(pattern, FC_SCALABLE.as_ptr(), 1);
        })?;
        let mut result = 0;
        let found = fc::FcFontMatch(ptr::null_mut(), question.0, &mut result);
        if found.is_null() {
            return None;
        }
        face(found)?
    };
    (stands_in.is_empty() || stands_in.contains(&found.0)).then_some(found)
}

/// The scalable fonts in fontconfig's order for `language`: Chromium's own question.
fn sorted(language: &str) -> Order {
    let language = CString::new(language).unwrap_or_default();
    // SAFETY: fontconfig's calls as it documents them.
    let question = Question::new(|pattern| unsafe {
        fc::FcPatternAddString(
            pattern,
            FC_LANG.as_ptr(),
            language.as_ptr().cast::<FcChar8>(),
        );
        fc::FcPatternAddBool(pattern, FC_SCALABLE.as_ptr(), 1);
    });
    let mut faces = Vec::new();
    if let Some(question) = question {
        let mut result = 0;
        // SAFETY: the set is null, or holds `nfont` fonts, and is never let go of.
        unsafe {
            let fonts: *mut FcFontSet =
                fc::FcFontSort(ptr::null_mut(), question.0, 0, ptr::null_mut(), &mut result);
            if let Some(set) = fonts.as_ref()
                && !set.fonts.is_null()
            {
                for at in 0..usize::try_from(set.nfont).unwrap_or(0) {
                    faces.extend(face(*set.fonts.add(at)));
                }
            }
        }
    }
    Order {
        sans: named(c"Arial", &["Arial", "Arimo", "Liberation Sans"]),
        mono: named(c"Monospace", &[]),
        standard: named(
            c"Times New Roman",
            &["Times New Roman", "Tinos", "Liberation Serif"],
        ),
        faces,
    }
}

impl Fallback for FontconfigFallback {
    fn common_fallback(&self) -> &[&'static str] {
        PlatformFallback.common_fallback()
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        PlatformFallback.script_fallback(script, locale)
    }

    fn word_fallback(&self, word: &str, monospaced: bool) -> Vec<WordFallback> {
        let mut families = Vec::new();
        let found = |letter| self.0.family_of(letter, monospaced);
        for family in word.chars().filter_map(found) {
            if !families.contains(&family) {
                families.push(family);
            }
        }
        families
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use cosmic_text::Fallback as _;

    use super::FontconfigFallback;

    /// Each family `fc-match` lists for `asked`, with the characters it has.
    fn listed(asked: &[&str]) -> Vec<(String, Vec<(u32, u32)>)> {
        let mut command = Command::new("fc-match");
        let Ok(said) = command
            .args(["-f", "%{family[0]}|%{charset}\n"])
            .args(asked)
            .output()
        else {
            return Vec::new();
        };
        let at = |end: &str| u32::from_str_radix(end, 16).unwrap_or(u32::MAX);
        let range = |range: &str| {
            let (from, to) = range.split_once('-').unwrap_or((range, range));
            (at(from), at(to))
        };
        String::from_utf8_lossy(&said.stdout)
            .lines()
            .filter_map(|line| line.split_once('|'))
            .map(|(family, set)| (family.to_owned(), set.split(' ').map(range).collect()))
            .collect()
    }

    /// The generic family, the standard font, then the first in fontconfig's own order for the language, whichever has
    /// the character first.
    #[test]
    fn a_character_falls_back_to_the_family_chromium_has_for_it() {
        let stands_in = |family: &str| {
            let known = ["Arial", "Arimo", "Liberation Sans"].contains(&family);
            known || ["Times New Roman", "Tinos", "Liberation Serif"].contains(&family)
        };
        let named = |family| {
            let mut found = listed(&[family]);
            found.retain(|(name, _)| family == "Monospace" || stands_in(name));
            found
        };
        let sorted = listed(&["-s", ":lang=en:scalable=true"]);
        let fallback = FontconfigFallback::new("en");
        for (monospaced, generic) in [(false, "Arial"), (true, "Monospace")] {
            let mut order = named(generic);
            order.extend(named("Times New Roman"));
            order.extend(sorted.iter().cloned());
            for letter in ['ש', 'م', 'に', '漢', '한', 'ก', 'न', '↵', '€'] {
                let has = |(_, set): &&(String, Vec<(u32, u32)>)| {
                    (set.iter()).any(|(from, to)| (*from..=*to).contains(&letter.into()))
                };
                let wanted = order.iter().find(has).map(|(family, _)| family.as_str());
                let found = fallback.word_fallback(&letter.to_string(), monospaced);
                let found = found.first().map(|found| found.family);
                assert_eq!(found, wanted, "{letter} {monospaced}");
            }
        }
    }
}
