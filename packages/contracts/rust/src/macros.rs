//! What the generated code writes its enums with, so each is a few lines there and its reading is written once here.
//! Each reads and writes the contract's JSON form exactly: a literal as its text, a union's member as its struct.

/// Literals of a closed set: text that's none of them doesn't read.
macro_rules! literals {
    ($(#[$meta:meta])* pub enum $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            /// Every literal, in the contract's order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            const TEXT: &'static [&'static str] = &[$($text),+];

            /// The literal, as the wire says it.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text),+
                }
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                match $crate::wire::literal_index(deserializer, Self::TEXT)? {
                    Ok(at) => Ok(Self::ALL[at]),
                    Err(other) => Err(::serde::de::Error::unknown_variant(&other, Self::TEXT)),
                }
            }
        }
    };
}

/// Literals a newer workspace may add to: text that's none of them reads as `$unknown`, holding it, and is sent back
/// as it came.
macro_rules! open_literals {
    ($(#[$meta:meta])* pub enum $name:ident / $unknown:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name {
            $($variant,)+
            $unknown(String),
        }

        impl $name {
            /// Every literal this client knows, in the contract's order.
            pub const KNOWN: &'static [$name] = &[$($name::$variant),+];
            const TEXT: &'static [&'static str] = &[$($text),+];

            /// The literal, as the wire says it.
            pub fn as_str(&self) -> &str {
                match self {
                    $($name::$variant => $text,)+
                    $name::$unknown(text) => text,
                }
            }

            /// Whether it's one this client knows.
            pub fn is_known(&self) -> bool {
                !matches!(self, $name::$unknown(_))
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Ok(match $crate::wire::literal_index(deserializer, Self::TEXT)? {
                    Ok(at) => Self::KNOWN[at].clone(),
                    Err(other) => $name::$unknown(other),
                })
            }
        }
    };
}

/// Structs told apart by the text of one field. `closed`: a member it doesn't know doesn't read. `open X`: it reads as
/// `X`, whole. `lenient X`: so does a member it knows that doesn't read as that member.
macro_rules! tagged_union {
    (
        $(#[$meta:meta])* pub enum $name:ident by $key:literal, closed {
            $($variant:ident($ty:ty) = $($tag:literal)|+),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name {
            $($variant($ty)),+
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match self {
                    $($name::$variant(member) => member.serialize(serializer)),+
                }
            }
        }

        impl $name {
            /// The text it says for the field that tells members apart.
            pub fn tag_text(&self) -> Option<String> {
                let value = ::serde_json::to_value(self).ok()?;
                value.get($key)?.as_str().map(str::to_owned)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <::serde_json::Value as ::serde::Deserialize>::deserialize(deserializer)?;
                let read: Option<fn(::serde_json::Value) -> Result<$name, ::serde_json::Error>> =
                    match $crate::wire::tag_of(&value, $key) {
                        $(Some($($tag)|+) => Some(|value| <$ty as ::serde::Deserialize>::deserialize(value).map($name::$variant)),)+
                        _ => None,
                    };
                match read {
                    Some(read) => read(value).map_err(::serde::de::Error::custom),
                    None => Err(::serde::de::Error::custom(concat!(
                        "no member of ", stringify!($name), " has that ", $key
                    ))),
                }
            }
        }
    };
    (
        $(#[$meta:meta])* pub enum $name:ident by $key:literal, open $unknown:ident {
            $($variant:ident($ty:ty) = $($tag:literal)|+),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name {
            $($variant($ty),)+
            $unknown(::serde_json::Value),
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match self {
                    $($name::$variant(member) => member.serialize(serializer),)+
                    $name::$unknown(value) => value.serialize(serializer),
                }
            }
        }

        impl $name {
            /// The text it says for the field that tells members apart.
            pub fn tag_text(&self) -> Option<String> {
                let value = ::serde_json::to_value(self).ok()?;
                value.get($key)?.as_str().map(str::to_owned)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <::serde_json::Value as ::serde::Deserialize>::deserialize(deserializer)?;
                let read: Option<fn(::serde_json::Value) -> Result<$name, ::serde_json::Error>> =
                    match $crate::wire::tag_of(&value, $key) {
                        $(Some($($tag)|+) => Some(|value| <$ty as ::serde::Deserialize>::deserialize(value).map($name::$variant)),)+
                        _ => None,
                    };
                match read {
                    Some(read) => read(value).map_err(::serde::de::Error::custom),
                    None => Ok($name::$unknown(value)),
                }
            }
        }
    };
    (
        $(#[$meta:meta])* pub enum $name:ident by $key:literal, lenient $unknown:ident {
            $($variant:ident($ty:ty) = $($tag:literal)|+),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name {
            $($variant($ty),)+
            $unknown(::serde_json::Value),
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match self {
                    $($name::$variant(member) => member.serialize(serializer),)+
                    $name::$unknown(value) => value.serialize(serializer),
                }
            }
        }

        impl $name {
            /// The text it says for the field that tells members apart.
            pub fn tag_text(&self) -> Option<String> {
                let value = ::serde_json::to_value(self).ok()?;
                value.get($key)?.as_str().map(str::to_owned)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <::serde_json::Value as ::serde::Deserialize>::deserialize(deserializer)?;
                let read: Option<fn(&::serde_json::Value) -> Result<$name, ::serde_json::Error>> =
                    match $crate::wire::tag_of(&value, $key) {
                        $(Some($($tag)|+) => Some(|value| <$ty as ::serde::Deserialize>::deserialize(value).map($name::$variant)),)+
                        _ => None,
                    };
                Ok(read.and_then(|read| read(&value).ok()).unwrap_or($name::$unknown(value)))
            }
        }
    };
}

/// Members no field tells apart, tried in order, as Effect's union tries them: the first that reads is it.
macro_rules! untagged_union {
    ($(#[$meta:meta])* pub enum $name:ident { $($variant:ident($ty:ty)),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name {
            $($variant($ty)),+
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match self {
                    $($name::$variant(member) => member.serialize(serializer)),+
                }
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <::serde_json::Value as ::serde::Deserialize>::deserialize(deserializer)?;
                $(
                    if let Ok(member) = <$ty as ::serde::Deserialize>::deserialize(&value) {
                        return Ok($name::$variant(member));
                    }
                )+
                Err(::serde::de::Error::custom(concat!("no member of ", stringify!($name), " reads it")))
            }
        }
    };
}
