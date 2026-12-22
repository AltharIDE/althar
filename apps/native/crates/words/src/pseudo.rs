//! The pseudo-locale (packages/words/src/pseudo.ts): English with every word marked and its vowels accented, so what still
//! reads plain on screen comes from no locale file, or was copied out of one before the language was chosen. Not a locale
//! a person can choose: it is in a build with the tests' hooks alone (`pseudo`), which takes it from ALTHAR_LOCALE, or
//! offers it where ALTHAR_OFFER_PSEUDO asks. In any other build nothing here does anything.
//!
//! A word is marked as the locale is made; a sentence as its method gives it back (`js::Whole`, and `table` for one that
//! gives back a table of words), since its function is English's own.

#[cfg(feature = "pseudo")]
pub(crate) use marking::{Marked, WORDS, marked};

/// A sentence's words, marked where the pseudo-locale is in use.
#[cfg(feature = "pseudo")]
pub(crate) fn said(text: String) -> String {
    match crate::locale() {
        crate::Locale::Pseudo => marking::mark(&text),
        _ => text,
    }
}

#[cfg(not(feature = "pseudo"))]
pub(crate) fn said(text: String) -> String {
    text
}

/// A table of words a sentence gave back, marked where the pseudo-locale is in use.
#[cfg(feature = "pseudo")]
pub(crate) fn table<T: Marked>(table: T) -> T {
    match crate::locale() {
        crate::Locale::Pseudo => table.marked(),
        _ => table,
    }
}

#[cfg(not(feature = "pseudo"))]
pub(crate) fn table<T>(table: T) -> T {
    table
}

#[cfg(feature = "pseudo")]
mod marking {
    use std::sync::LazyLock;

    use crate::{Dict, Words, generated::EN};

    /// The pseudo-locale's words, kept while the app runs.
    pub(crate) static WORDS: LazyLock<Words> = LazyLock::new(|| EN.marked());

    /// Some words between their marks, the vowels accented; blank ones as they are.
    pub(super) fn mark(text: &str) -> String {
        if text.trim().is_empty() {
            return text.to_owned();
        }
        let accented = |letter| match letter {
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ó',
            'u' => 'ú',
            'A' => 'Á',
            'E' => 'É',
            'I' => 'Í',
            'O' => 'Ó',
            'U' => 'Ú',
            other => other,
        };
        format!("⟦{}⟧", text.chars().map(accented).collect::<String>())
    }

    /// Words, marked; and what holds some, each of them.
    pub(crate) trait Marked {
        fn marked(&self) -> Self;
    }

    impl Marked for &'static str {
        fn marked(&self) -> Self {
            mark(self).leak()
        }
    }

    impl Marked for String {
        fn marked(&self) -> Self {
            mark(self)
        }
    }

    impl<T: Marked> Marked for Option<T> {
        fn marked(&self) -> Self {
            self.as_ref().map(Marked::marked)
        }
    }

    impl<T: Marked> Marked for Vec<T> {
        fn marked(&self) -> Self {
            self.iter().map(Marked::marked).collect()
        }
    }

    impl<T: Marked> Marked for &'static [T] {
        fn marked(&self) -> Self {
            self.iter().map(Marked::marked).collect::<Vec<_>>().leak()
        }
    }

    impl<T: Marked, const N: usize> Marked for [T; N] {
        fn marked(&self) -> Self {
            self.each_ref().map(|one| one.marked())
        }
    }

    impl<V: Marked> Marked for Dict<V> {
        fn marked(&self) -> Self {
            let entries: Vec<_> = (self.0.iter())
                .map(|(key, value)| (*key, value.marked()))
                .collect();
            Dict(entries.leak())
        }
    }

    /// A table's words marked, by their fields, and its sentences as they are.
    macro_rules! marked {
        ($table:ident: $($field:ident)*) => {
            impl crate::pseudo::Marked for $table {
                fn marked(&self) -> Self {
                    $table { $($field: self.$field.marked(),)* ..self.clone() }
                }
            }
        };
    }
    pub(crate) use marked;
}
