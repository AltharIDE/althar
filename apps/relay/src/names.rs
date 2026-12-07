//! The names a client or a home puts in TLS's server name (PROTOCOL.md §1): `link.<region>.<domain>` for a home's
//! link, `h-<home>.<region>.<domain>` for one home's API and `w-<home>.<region>.<domain>` for its workers. Names are
//! read case-insensitively, with or without the trailing dot; anything else is not a name this relay serves.

use std::fmt;

use crate::keys;

/// A home's id: 16 bytes, written `home_` and 32 lower-case hex digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeId([u8; 16]);

impl HomeId {
    /// Reads `home_<32 hex>` exactly.
    pub fn from_id(text: &str) -> Option<Self> {
        Self::from_hex(text.strip_prefix("home_")?)
    }

    /// Reads 32 lower-case hex digits exactly.
    pub fn from_hex(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 32 {
            return None;
        }
        let mut id = [0u8; 16];
        for (index, [high, low]) in bytes.as_chunks::<2>().0.iter().enumerate() {
            id[index] = (nibble(*high)? << 4) | nibble(*low)?;
        }
        Some(Self(id))
    }

    /// The 32 hex digits, as the home's name carries them.
    pub fn hex(&self) -> String {
        keys::hex(&self.0)
    }
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

impl fmt::Display for HomeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "home_{}", self.hex())
    }
}

/// Whether `region` is a region's name: 2 to 8 lower-case letters.
pub fn valid_region(region: &str) -> bool {
    (2..=8).contains(&region.len()) && region.bytes().all(|byte| byte.is_ascii_lowercase())
}

/// Whether `domain` can be the relay's zone: lower-case DNS labels, at least two, short enough that every home's
/// name under it fits in a DNS name's 253 characters.
pub fn valid_domain(domain: &str) -> bool {
    // `h-` or `w-` + 32 hex + `.` + an 8-letter region + `.` leaves 253 - 44 for the domain.
    domain.len() <= 209 && domain.split('.').count() >= 2 && domain.split('.').all(valid_label)
}

/// Whether `label` is one lower-case DNS label: letters, digits and inner hyphens, 1 to 63 of them.
pub fn valid_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    (1..=63).contains(&bytes.len())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && bytes.first() != Some(&b'-')
        && bytes.last() != Some(&b'-')
}

/// Which of a home's two doors a name is for. The relay carries both alike, to the same link, and passes on only the
/// name; the home decides what each door serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Door {
    /// `h-`: the home's API, for phones and windows.
    Api,
    /// `w-`: the home's workers.
    Workers,
}

impl Door {
    /// The prefix of the home's name for this door.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Api => "h-",
            Self::Workers => "w-",
        }
    }
}

/// What a server name asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Name {
    /// `link.<region>.<domain>`: a home's link, which the relay terminates.
    Link {
        /// The region named.
        region: String,
    },
    /// `h-<home>.<region>.<domain>` or `w-<home>.<region>.<domain>`: a client for one home, passed through.
    Home {
        /// The home named.
        home: HomeId,
        /// The door the client asked for.
        door: Door,
        /// The region named.
        region: String,
    },
}

impl Name {
    /// The region the name is in.
    pub fn region(&self) -> &str {
        match self {
            Self::Link { region } | Self::Home { region, .. } => region,
        }
    }
}

/// The relay's zone, and the names under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    suffix: String,
}

impl Names {
    /// The names under `domain`, which must be a valid zone (lower case, no trailing dot).
    pub fn new(domain: &str) -> Option<Self> {
        valid_domain(domain).then(|| Self {
            suffix: format!(".{domain}"),
        })
    }

    /// Reads a server name as TLS carries it: bytes, any case, with or without a trailing dot.
    pub fn parse(&self, server_name: &[u8]) -> Option<Name> {
        if server_name.is_empty() || server_name.len() > 254 || !server_name.is_ascii() {
            return None;
        }
        let lower = server_name.to_ascii_lowercase();
        let name = std::str::from_utf8(&lower).ok()?;
        let name = name.strip_suffix('.').unwrap_or(name);
        let (first, region) = name.strip_suffix(self.suffix.as_str())?.split_once('.')?;
        if !valid_region(region) {
            return None;
        }
        let region = region.to_owned();
        if first == "link" {
            return Some(Name::Link { region });
        }
        let (door, hex) = match first.split_at_checked(2)? {
            ("h-", hex) => (Door::Api, hex),
            ("w-", hex) => (Door::Workers, hex),
            _ => return None,
        };
        let home = HomeId::from_hex(hex)?;
        Some(Name::Home { home, door, region })
    }

    /// The name of `home`'s `door` in `region`.
    pub fn home(&self, home: &HomeId, door: Door, region: &str) -> String {
        format!("{}{}.{region}{}", door.prefix(), home.hex(), self.suffix)
    }

    /// The name a home's link uses in `region`.
    pub fn link(&self, region: &str) -> String {
        format!("link.{region}{}", self.suffix)
    }

    /// The zone itself.
    pub fn domain(&self) -> &str {
        &self.suffix[1..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn reads_the_vectors_names() {
        let vectors: Value =
            serde_json::from_str(include_str!("../testdata/vectors.json")).unwrap_or(Value::Null);
        let cases = &vectors["names"];
        let names = Names::new(cases["domain"].as_str().unwrap_or_default());
        let Some(names) = names else {
            panic!("the vectors' domain is a valid zone");
        };
        let valid = cases["valid"].as_array().cloned().unwrap_or_default();
        assert_eq!(valid.len(), 4);
        for case in valid {
            let text = case["name"].as_str().unwrap_or_default();
            let region = case["region"].as_str().unwrap_or_default().to_owned();
            let expected = match case["kind"].as_str() {
                Some("home") => {
                    HomeId::from_id(case["home"].as_str().unwrap_or_default()).map(|home| {
                        Name::Home {
                            home,
                            door: Door::Api,
                            region,
                        }
                    })
                }
                Some("link") => Some(Name::Link { region }),
                _ => None,
            };
            assert!(expected.is_some(), "{case}");
            assert_eq!(names.parse(text.as_bytes()), expected, "{text}");
        }
        let invalid = cases["invalid"].as_array().cloned().unwrap_or_default();
        assert_eq!(invalid.len(), 11);
        for case in invalid {
            let text = case.as_str().unwrap_or("not a string");
            assert_eq!(names.parse(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn writes_names_that_read_back() {
        let Some(names) = Names::new("relay.example.org") else {
            panic!("a valid zone");
        };
        let Some(home) = HomeId::from_id("home_0f3a9c2e5b7d4e8a9c217d4e5f6a8b90") else {
            panic!("a valid id");
        };
        let name = names.home(&home, Door::Api, "na");
        assert_eq!(
            name,
            "h-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.na.relay.example.org"
        );
        assert_eq!(
            names.parse(name.as_bytes()),
            Some(Name::Home {
                home,
                door: Door::Api,
                region: "na".into()
            })
        );
        let name = names.home(&home, Door::Workers, "eu");
        assert_eq!(
            name,
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.relay.example.org"
        );
        assert_eq!(
            names.parse(name.as_bytes()),
            Some(Name::Home {
                home,
                door: Door::Workers,
                region: "eu".into()
            })
        );
        assert_eq!(names.link("eu"), "link.eu.relay.example.org");
        assert_eq!(names.domain(), "relay.example.org");
        assert_eq!(home.to_string(), "home_0f3a9c2e5b7d4e8a9c217d4e5f6a8b90");
    }

    #[test]
    fn refuses_names_that_only_look_close() {
        let Some(names) = Names::new("althar-relay.net") else {
            panic!("a valid zone");
        };
        for text in [
            "link.eu.althar-relay.net..",
            "link.eu.xalthar-relay.net",
            "link.eu.althar-relay.net.evil",
            "link..althar-relay.net",
            "link.eu1.althar-relay.net",
            ".eu.althar-relay.net",
            "h-.eu.althar-relay.net",
            "h--0f3a9c2e5b7d4e8a9c217d4e5f6a8b9.eu.althar-relay.net",
            "LINK.EU.ALTHAR-RELAY.NET\0",
        ] {
            assert_eq!(names.parse(text.as_bytes()), None, "{text}");
        }
        assert_eq!(names.parse(b"link.eu.alth\xe4r-relay.net"), None);
        assert_eq!(names.parse(&[b'a'; 300]), None);
    }

    #[test]
    fn reads_a_homes_name_for_its_workers() {
        let Some(names) = Names::new("althar-relay.net") else {
            panic!("a valid zone");
        };
        let Some(home) = HomeId::from_id("home_0f3a9c2e5b7d4e8a9c217d4e5f6a8b90") else {
            panic!("a valid id");
        };
        for (text, region) in [
            (
                "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
                "eu",
            ),
            (
                "W-0F3A9C2E5B7D4E8A9C217D4E5F6A8B90.NA.ALTHAR-RELAY.NET",
                "na",
            ),
            (
                "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net.",
                "eu",
            ),
        ] {
            assert_eq!(
                names.parse(text.as_bytes()),
                Some(Name::Home {
                    home,
                    door: Door::Workers,
                    region: region.into()
                }),
                "{text}"
            );
        }
        for text in [
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b9.eu.althar-relay.net",
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b900.eu.althar-relay.net",
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8bzz.eu.althar-relay.net",
            "w--0f3a9c2e5b7d4e8a9c217d4e5f6a8b9.eu.althar-relay.net",
            "w-.eu.althar-relay.net",
            "w.eu.althar-relay.net",
            "w0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
            "w_0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
            "wh-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
            "hw-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
            "x-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.althar-relay.net",
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu1.althar-relay.net",
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar.ai",
            "x.w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
            "w-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net..",
        ] {
            assert_eq!(names.parse(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn checks_zones_regions_and_ids() {
        for domain in ["althar-relay.net", "a.b", "relay-1.example.co.uk"] {
            assert!(valid_domain(domain), "{domain}");
        }
        for domain in [
            "",
            "net",
            "Althar-relay.net",
            "althar-relay.net.",
            "-a.net",
            "a..net",
            "a_b.net",
        ] {
            assert!(!valid_domain(domain), "{domain}");
        }
        assert!(!valid_domain(&format!("{}.net", "a.".repeat(110))));
        assert!(valid_region("eu") && valid_region("europeab"));
        assert!(
            !valid_region("e")
                && !valid_region("europeabc")
                && !valid_region("EU")
                && !valid_region("e1")
        );
        assert_eq!(
            HomeId::from_id("home_0F3A9C2E5B7D4E8A9C217D4E5F6A8B90"),
            None
        );
        assert_eq!(HomeId::from_hex("0f3a9c2e5b7d4e8a9c217d4e5f6a8b9"), None);
        assert!(!valid_label(&"a".repeat(64)) && valid_label(&"a".repeat(63)));
    }
}
