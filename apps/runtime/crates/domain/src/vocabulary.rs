//! What a vocabulary is in Rust: an enum of its words, each written as its exact word, in the order the TypeScript lists
//! them. The vocabularies themselves are generated from `@althar/domain` (`generated/vocabulary.rs`), through
//! `vocabulary!`, so a word can't change on one side only.

use std::error::Error;
use std::fmt::{self, Debug, Display};
use std::hash::Hash;
use std::str::FromStr;

/// A vocabulary of `@althar/domain`: every word one kind of state or kind may be, and nothing else.
pub trait Vocabulary:
    Copy + Eq + Hash + Debug + Display + FromStr<Err = UnknownWord> + 'static
{
    /// Its name, as `@althar/domain` exports it: `TaskState`.
    const NAME: &'static str;
    /// Every word, in the order the TypeScript lists them.
    const ALL: &'static [Self];
    /// The word as the store and the wire write it.
    fn as_str(self) -> &'static str;
    /// The word written so, or `None` where the vocabulary has no such word.
    fn from_word(word: &str) -> Option<Self>;
}

/// A word a vocabulary doesn't have: one misspelled, or one a newer release wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownWord {
    /// The vocabulary it was read as.
    pub vocabulary: &'static str,
    /// What was read.
    pub word: String,
}

impl Display for UnknownWord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` isn't a word of {}", self.word, self.vocabulary)
    }
}

impl Error for UnknownWord {}

/// Reads a word of `V` from serde, refusing anything else: a word it doesn't know, or anything but a string.
#[doc(hidden)]
pub fn deserialize_word<'de, V, D>(
    deserializer: D,
    words: &'static [&'static str],
) -> Result<V, D::Error>
where
    V: Vocabulary,
    D: serde::Deserializer<'de>,
{
    struct Visitor<V>(&'static [&'static str], std::marker::PhantomData<V>);

    impl<V: Vocabulary> serde::de::Visitor<'_> for Visitor<V> {
        type Value = V;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a word of {}", V::NAME)
        }

        fn visit_str<E: serde::de::Error>(self, word: &str) -> Result<V, E> {
            V::from_word(word).ok_or_else(|| E::unknown_variant(word, self.0))
        }
    }

    deserializer.deserialize_str(Visitor(words, std::marker::PhantomData))
}

/// Writes a vocabulary as an enum: each word a variant, written as its word on the store and the wire, with `ALL` in
/// the order given, `as_str`, `from_word`, `FromStr` and `TryFrom<&str>` refusing a word it doesn't know, `Display` as
/// the word, and serde as the word.
macro_rules! vocabulary {
    (
        $(#[$doc:meta])*
        $name:ident {
            $(
                $(#[$word_doc:meta])*
                $variant:ident = $word:literal,
            )+
        }
    ) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $(
                #[doc = concat!("`", $word, "`.")]
                #[doc = ""]
                $(#[$word_doc])*
                $variant,
            )+
        }

        impl $name {
            /// Every word, in the order the TypeScript lists them.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// Every word as it is written, in the same order.
            pub const WORDS: &'static [&'static str] = &[$($word,)+];

            /// The word as the store and the wire write it.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }

            /// The word written so, or `None` where the vocabulary has no such word.
            pub fn from_word(word: &str) -> Option<Self> {
                match word {
                    $($word => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl $crate::vocabulary::Vocabulary for $name {
            const NAME: &'static str = stringify!($name);
            const ALL: &'static [Self] = $name::ALL;

            fn as_str(self) -> &'static str {
                $name::as_str(self)
            }

            fn from_word(word: &str) -> Option<Self> {
                $name::from_word(word)
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = $crate::vocabulary::UnknownWord;

            // The error named, not `Self::Err`: a vocabulary may have a word written so.
            fn from_str(word: &str) -> Result<Self, $crate::vocabulary::UnknownWord> {
                Self::from_word(word).ok_or_else(|| $crate::vocabulary::UnknownWord {
                    vocabulary: stringify!($name),
                    word: word.to_owned(),
                })
            }
        }

        impl ::std::convert::TryFrom<&str> for $name {
            type Error = $crate::vocabulary::UnknownWord;

            // The error named, not `Self::Error`: `AccountStatusSource` has a word written so.
            fn try_from(word: &str) -> Result<Self, $crate::vocabulary::UnknownWord> {
                word.parse()
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.pad(self.as_str())
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                $crate::vocabulary::deserialize_word(deserializer, Self::WORDS)
            }
        }
    };
}

pub(crate) use vocabulary;
