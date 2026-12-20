//! Every identity has its own kind of id: a short prefix, an underscore, and a UUIDv7 as 32 lowercase hex digits
//! (`task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b`). Ids sort by creation time, say what they identify in a log, and can't be
//! passed where another kind is expected: `Id<K>` is typed by its kind, `TaskId` is `Id<kinds::Task>`. The kinds and
//! their prefixes are generated from `@althar/domain`'s `Ids` (`generated/ids.rs`), through `id_kinds!`.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt::{self, Debug, Display};
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::str::FromStr;

use crate::IdKind;
use crate::uuid::{OsRandom, Random, RandomUnavailable, UuidV7};

/// A kind of id, as a type, so an id of one kind can't be passed where another is expected.
pub trait Kind: 'static {
    /// Which kind it is.
    const KIND: IdKind;
}

/// An id of the kind `K`: its prefix, an underscore and 32 lowercase hex digits, kept as the 16 bytes they spell. Ids of
/// one kind sort as their text sorts.
pub struct Id<K> {
    digits: [u8; 16],
    kind: PhantomData<fn() -> K>,
}

impl<K: Kind> Id<K> {
    /// The id whose 32 hex digits spell `digits`.
    pub const fn from_bytes(digits: [u8; 16]) -> Self {
        Self {
            digits,
            kind: PhantomData,
        }
    }

    /// The 16 bytes its 32 hex digits spell: a UUIDv7, for an id Althar made.
    pub const fn bytes(self) -> [u8; 16] {
        self.digits
    }

    /// Its kind.
    pub const fn kind(self) -> IdKind {
        K::KIND
    }

    /// The id `text` is, where it is one of this kind: its prefix, an underscore and 32 lowercase hex digits, as
    /// `@althar/domain`'s pattern `^prefix_[0-9a-f]{32}$` reads it.
    pub fn parse(text: &str) -> Result<Self, InvalidId> {
        digits_of(K::KIND, text)
            .map(Self::from_bytes)
            .ok_or_else(|| InvalidId {
                kind: K::KIND,
                text: text.to_owned(),
            })
    }
}

/// The 16 bytes the hex digits of an id of `kind` spell, where `text` is one.
fn digits_of(kind: IdKind, text: &str) -> Option<[u8; 16]> {
    let hex = text
        .strip_prefix(kind.prefix())?
        .strip_prefix('_')?
        .as_bytes();
    if hex.len() != 32 {
        return None;
    }
    let mut digits = [0; 16];
    for (byte, [high, low]) in digits.iter_mut().zip(hex.as_chunks::<2>().0) {
        *byte = (nibble(*high)? << 4) | nibble(*low)?;
    }
    Some(digits)
}

/// A lowercase hex digit's value.
fn nibble(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

impl IdKind {
    /// Whether `text` is an id of this kind.
    pub fn matches(self, text: &str) -> bool {
        digits_of(self, text).is_some()
    }

    /// The kind of id `text` is, where it is an id of any kind.
    pub fn of(text: &str) -> Option<Self> {
        let (prefix, _) = text.split_once('_')?;
        Self::from_prefix(prefix).filter(|kind| kind.matches(text))
    }
}

/// Text that isn't an id of the kind it was read as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidId {
    /// The kind it was read as.
    pub kind: IdKind,
    /// What was read.
    pub text: String,
}

impl Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` isn't a {}: `{}_` and 32 lowercase hex digits",
            self.text,
            self.kind.brand(),
            self.kind.prefix()
        )
    }
}

impl Error for InvalidId {}

const HEX: &[u8; 16] = b"0123456789abcdef";

impl<K: Kind> Display for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefix = K::KIND.prefix();
        // Room for a prefix of up to seven letters, an underscore and 32 digits: the generator holds prefixes to five.
        let mut text = [0u8; 40];
        let length = prefix.len() + 1 + 32;
        let (head, digits) = text[..length].split_at_mut(prefix.len() + 1);
        head[..prefix.len()].copy_from_slice(prefix.as_bytes());
        head[prefix.len()] = b'_';
        for (pair, byte) in digits.as_chunks_mut::<2>().0.iter_mut().zip(self.digits) {
            pair[0] = HEX[usize::from(byte >> 4)];
            pair[1] = HEX[usize::from(byte & 0x0f)];
        }
        f.pad(std::str::from_utf8(&text[..length]).map_err(|_| fmt::Error)?)
    }
}

impl<K: Kind> Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({self})", K::KIND.brand())
    }
}

impl<K> Clone for Id<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> Copy for Id<K> {}

impl<K> PartialEq for Id<K> {
    fn eq(&self, other: &Self) -> bool {
        self.digits == other.digits
    }
}

impl<K> Eq for Id<K> {}

impl<K> PartialOrd for Id<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<K> Ord for Id<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.digits.cmp(&other.digits)
    }
}

impl<K> Hash for Id<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.digits.hash(state);
    }
}

impl<K: Kind> FromStr for Id<K> {
    type Err = InvalidId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl<K: Kind> TryFrom<&str> for Id<K> {
    type Error = InvalidId;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        Self::parse(text)
    }
}

impl<K: Kind> serde::Serialize for Id<K> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de, K: Kind> serde::Deserialize<'de> for Id<K> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<K>(PhantomData<K>);

        impl<K: Kind> serde::de::Visitor<'_> for Visitor<K> {
            type Value = Id<K>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a {}", K::KIND.brand())
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Id<K>, E> {
                Id::parse(text).map_err(E::custom)
            }
        }

        deserializer.deserialize_str(Visitor(PhantomData))
    }
}

/// Makes new ids, as `@althar/domain`'s `newId` does: a UUIDv7 of 16 random bytes drawn for each and the time the
/// caller reads from its clock, ordered by this generator alone, so the runtime has one and shares it (behind a lock)
/// for its ids to sort in the order they were made.
#[derive(Debug, Default)]
pub struct IdGenerator<R = OsRandom> {
    random: R,
    uuids: UuidV7,
}

impl IdGenerator<OsRandom> {
    /// Ids from the platform's secure randomness.
    pub fn os() -> Self {
        Self::new(OsRandom)
    }
}

impl<R: Random> IdGenerator<R> {
    /// Ids from `random`.
    pub fn new(random: R) -> Self {
        Self {
            random,
            uuids: UuidV7::new(),
        }
    }

    /// The next UUIDv7's bytes, at `now_millis`, from 16 new random bytes.
    pub fn uuid_v7(&mut self, now_millis: i64) -> Result<[u8; 16], RandomUnavailable> {
        let mut bytes = [0; 16];
        self.random.fill(&mut bytes)?;
        Ok(self.uuids.next(now_millis, bytes))
    }

    /// A new id of the kind `K`, at `now_millis`, the time in milliseconds since the epoch from the runtime's clock.
    pub fn new_id<K: Kind>(&mut self, now_millis: i64) -> Result<Id<K>, RandomUnavailable> {
        self.uuid_v7(now_millis).map(Id::from_bytes)
    }
}

/// Writes the kinds of id: `IdKind`, with each kind's prefix and brand; a type for each in `kinds`; and `Id` of it
/// under its brand, as `TaskId`.
macro_rules! id_kinds {
    ($($kind:ident = $prefix:literal, $brand:ident, $key:literal;)+) => {
        /// A kind of id, as `@althar/domain`'s `Ids` lists them.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum IdKind {
            $(
                #[doc = concat!("`Ids.", $key, "`: `", $prefix, "_` and 32 hex digits, a `", stringify!($brand), "`.")]
                $kind,
            )+
        }

        impl IdKind {
            /// Every kind, in the order `Ids` lists them.
            pub const ALL: &'static [Self] = &[$(Self::$kind,)+];

            /// What its ids start with, before the underscore.
            pub const fn prefix(self) -> &'static str {
                match self {
                    $(Self::$kind => $prefix,)+
                }
            }

            /// Its brand, the name of its ids' type.
            pub const fn brand(self) -> &'static str {
                match self {
                    $(Self::$kind => stringify!($brand),)+
                }
            }

            /// Its key in `Ids`.
            pub const fn key(self) -> &'static str {
                match self {
                    $(Self::$kind => $key,)+
                }
            }

            /// The kind whose ids start with `prefix`.
            pub fn from_prefix(prefix: &str) -> Option<Self> {
                match prefix {
                    $($prefix => Some(Self::$kind),)+
                    _ => None,
                }
            }
        }

        /// The kinds of id as types, for `Id`.
        pub mod kinds {
            $(
                #[doc = concat!("`Ids.", $key, "`, as a type: `Id<", stringify!($kind), ">` is a `", stringify!($brand), "`.")]
                #[derive(Debug)]
                pub enum $kind {}

                impl $crate::ids::Kind for $kind {
                    const KIND: super::IdKind = super::IdKind::$kind;
                }
            )+
        }

        $(
            #[doc = concat!("An id of `Ids.", $key, "`: `", $prefix, "_` and 32 hex digits.")]
            pub type $brand = $crate::ids::Id<kinds::$kind>;
        )+
    };
}

pub(crate) use id_kinds;
