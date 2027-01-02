//! Every word the native app shows. They are @althar/words' (packages/words), generated into Rust by
//! apps/native/scripts/words.ts, so the window says what the web app says, key for key: never written here.
//!
//! The words are read as the web app reads them, by the same path: `words.kit.thread.stuck.kicker` there is
//! `words().kit.thread.stuck.kicker` here, a `&'static str`; a sentence, `words.kit.thread.you.view(name)` there, is a
//! method of the same name, `words().kit.thread.you.view(name)`, that gives back a `String`. A key is in snake case
//! (`newAside` is `new_aside`), a Rust keyword raw (`r#move`). A locale is a static of the same structs, English's
//! filled with its words and with its sentences as functions, so another locale is another static and switching is
//! picking which one `words()` gives (`set_locale`).
//!
//! Where an element sits inside a sentence, the sentence gives back its `Part`s with the element where it falls. What a
//! sentence takes as an object is a struct of `args`; where it gives back a table of words, that table is a struct of
//! `types`, its sentences closures over what made it.

pub mod clock;
pub mod dates;
mod formats;
#[rustfmt::skip]
mod generated;
mod js;
mod manual;
mod parts;
mod pseudo;

use std::sync::atomic::{AtomicU8, Ordering};

pub use formats::{EN_GB, Formats, ListType, Plural};
pub use generated::{Words, args};
pub(crate) use parts::Slots;
pub use parts::{Dict, NumOrStr, Part, Slot};

/// The type of every table of words, by its name: what each of `Words`' fields, and theirs, is.
pub mod types {
    pub use crate::generated::*;
    pub use crate::manual::{Cut, Instructed};
}

/// A locale there are words for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Locale {
    En,
    /// English, marked ([`pseudo`]): no choice of a person's, so not among [`Locale::ALL`].
    #[cfg(feature = "pseudo")]
    Pseudo,
}

impl Locale {
    /// Every locale, as a person can choose between them: the setting shows once there are two.
    pub const ALL: &'static [Locale] = &[Locale::En];

    /// Its tag, as a setting names it.
    pub fn tag(self) -> &'static str {
        match self {
            Locale::En => "en",
            #[cfg(feature = "pseudo")]
            Locale::Pseudo => "pseudo",
        }
    }

    /// Its words.
    pub fn words(self) -> &'static Words {
        match self {
            Locale::En => &generated::EN,
            #[cfg(feature = "pseudo")]
            Locale::Pseudo => &pseudo::WORDS,
        }
    }

    /// The locale a tag names, where there is one.
    pub fn of(tag: &str) -> Option<Locale> {
        Locale::ALL
            .iter()
            .copied()
            .find(|locale| locale.tag() == tag)
    }
}

static IN_USE: AtomicU8 = AtomicU8::new(Locale::En as u8);

/// The words in use: English until the app says otherwise (`set_locale`), which it does as it starts.
pub fn words() -> &'static Words {
    locale().words()
}

/// The locale in use.
pub fn locale() -> Locale {
    let in_use = IN_USE.load(Ordering::Relaxed);
    #[cfg(feature = "pseudo")]
    if in_use == Locale::Pseudo as u8 {
        return Locale::Pseudo;
    }
    Locale::ALL
        .iter()
        .copied()
        .find(|locale| *locale as u8 == in_use)
        .unwrap_or(Locale::En)
}

/// The locale dates and times are written in: none, the system's own, while the words are English, so its regional
/// formats hold; else the words' locale.
pub fn dates_in() -> Option<&'static str> {
    match locale() {
        Locale::En => None,
        #[cfg(feature = "pseudo")]
        Locale::Pseudo => None,
    }
}

/// Puts a locale's words in use; a tag there are none for is English. Changing the language in Settings opens the
/// windows again, so nothing holds words of the one before.
pub fn set_locale(tag: &str) {
    #[cfg(feature = "pseudo")]
    if tag == Locale::Pseudo.tag() {
        return IN_USE.store(Locale::Pseudo as u8, Ordering::Relaxed);
    }
    IN_USE.store(
        Locale::of(tag).unwrap_or(Locale::En) as u8,
        Ordering::Relaxed,
    );
}

/// The words of one locale, whatever is in use: for what is compared with words another process said in English.
pub fn words_in(tag: &str) -> &'static Words {
    Locale::of(tag).unwrap_or(Locale::En).words()
}

/// The locale a setting (`system`, or a locale's tag) and the system's languages give, most preferred first: the one
/// the setting names, else the first of the system's there are words for, else English. A system's tag matches a
/// locale written the same way (en-GB is en); its script, where it names one, must be the locale's too. A locale whose
/// script a region implies (zh-TW isn't zh-CN) needs the likely scripts Intl.Locale's `maximize` reads, once there is one.
pub fn choose_locale(setting: &str, system: &[&str]) -> Locale {
    if let Some(locale) = Locale::of(setting) {
        return locale;
    }
    let parts = |tag: &str| -> (String, Option<String>) {
        let mut subtags = tag.split(['-', '_']);
        let language = subtags.next().unwrap_or("").to_ascii_lowercase();
        let script = subtags
            .find(|subtag| subtag.len() == 4 && subtag.chars().all(|c| c.is_ascii_alphabetic()));
        (language, script.map(|script| script.to_ascii_lowercase()))
    };
    for tag in system {
        if let Some(locale) = Locale::ALL
            .iter()
            .find(|locale| locale.tag().eq_ignore_ascii_case(tag))
        {
            return *locale;
        }
        let (language, script) = parts(tag);
        let same = Locale::ALL.iter().find(|locale| {
            let (theirs, their_script) = parts(locale.tag());
            theirs == language
                && (script.is_none() || their_script.is_none() || script == their_script)
        });
        if let Some(locale) = same {
            return *locale;
        }
    }
    Locale::En
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_is_chosen_as_the_web_app_chooses_it() {
        assert_eq!(choose_locale("system", &["en-GB"]), Locale::En);
        assert_eq!(choose_locale("en", &[]), Locale::En);
        assert_eq!(choose_locale("system", &["fr-FR"]), Locale::En);
        set_locale("xx");
        assert_eq!(locale(), Locale::En);
        assert_eq!(words().tag, "en-GB");
        assert_eq!(dates_in(), None);
    }
}
