//! A reader of CBOR, as Apple's App Attest writes its attestation object (packages/runtime/src/kit/encoding/cbor.ts; RFC
//! 8949): integers, byte and text strings, arrays, maps and the simple values, each of a length said before it. Nothing else
//! is read: no indefinite lengths, tags or floats, and nothing after the value read.

use super::der::{Read, Unread};

/// How deep values may nest, and how many an array or a map may hold: far past what an attestation needs.
const DEPTH: usize = 16;
const MOST: u64 = 1024;
/// The largest whole number JavaScript holds exactly.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// A value read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cbor<'a> {
    Number(i64),
    Bytes(&'a [u8]),
    Text(&'a str),
    List(Vec<Cbor<'a>>),
    /// Its keys are integers and texts, none twice.
    Map(Vec<(Cbor<'a>, Cbor<'a>)>),
    Boolean(bool),
    Null,
    Undefined,
}

impl<'a> Cbor<'a> {
    /// What a map holds by a name; that it is no map, where it isn't one.
    pub fn at(&self, name: &str) -> Read<Option<&Cbor<'a>>> {
        let Self::Map(entries) = self else {
            return Err(Unread("Not a map"));
        };
        let named =
            |(key, _): &&(Cbor<'a>, Cbor<'a>)| matches!(key, Self::Text(key) if *key == name);
        Ok(entries.iter().find(named).map(|(_, value)| value))
    }
}

/// The bytes a value is.
pub fn bytes<'a>(value: Option<&Cbor<'a>>) -> Read<&'a [u8]> {
    match value {
        Some(Cbor::Bytes(bytes)) => Ok(bytes),
        _ => Err(Unread("Not bytes where bytes are")),
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Read<u8> {
        let past = Unread("The value runs past the end");
        let (first, rest) = self.0.split_first().ok_or(past)?;
        self.0 = rest;
        Ok(*first)
    }

    fn argument(&mut self, info: u8) -> Read<u64> {
        let count = match info {
            0..24 => return Ok(info.into()),
            24..=27 => 1 << (info - 24),
            _ => return Err(Unread("An indefinite length, or none")),
        };
        let mut value = 0_u64;
        for _ in 0..count {
            value = (value << 8) | u64::from(self.byte()?);
        }
        if value > MAX_SAFE_INTEGER {
            return Err(Unread("A number is too large"));
        }
        Ok(value)
    }

    fn take(&mut self, length: u64) -> Read<&'a [u8]> {
        let past = Unread("A string runs past the end");
        let length = usize::try_from(length).map_err(|_| past)?;
        let (taken, rest) = self.0.split_at_checked(length).ok_or(past)?;
        self.0 = rest;
        Ok(taken)
    }

    fn value(&mut self, depth: usize) -> Read<Cbor<'a>> {
        if depth > DEPTH {
            return Err(Unread("Values nest too deep"));
        }
        let first = self.byte()?;
        let info = first & 0x1f;
        Ok(match first >> 5 {
            0 => Cbor::Number(self.argument(info)? as i64),
            1 => Cbor::Number(-1 - self.argument(info)? as i64),
            2 => {
                let length = self.argument(info)?;
                Cbor::Bytes(self.take(length)?)
            }
            3 => {
                let length = self.argument(info)?;
                let text = std::str::from_utf8(self.take(length)?);
                Cbor::Text(text.map_err(|_| Unread("Not UTF-8"))?)
            }
            4 => {
                let length = self.argument(info)?;
                if length > MOST {
                    return Err(Unread("An array is too long"));
                }
                let each = (0..length).map(|_| self.value(depth + 1));
                Cbor::List(each.collect::<Read<_>>()?)
            }
            5 => {
                let length = self.argument(info)?;
                if length > MOST {
                    return Err(Unread("A map is too long"));
                }
                let mut entries: Vec<(Cbor<'a>, Cbor<'a>)> = Vec::new();
                for _ in 0..length {
                    let key = self.value(depth + 1)?;
                    if !matches!(key, Cbor::Number(_) | Cbor::Text(_)) {
                        return Err(Unread("A map key is not an integer or a text"));
                    }
                    if entries.iter().any(|(there, _)| *there == key) {
                        return Err(Unread("A map key comes twice"));
                    }
                    let value = self.value(depth + 1)?;
                    entries.push((key, value));
                }
                Cbor::Map(entries)
            }
            7 => match info {
                20 => Cbor::Boolean(false),
                21 => Cbor::Boolean(true),
                22 => Cbor::Null,
                23 => Cbor::Undefined,
                _ => return Err(Unread("A float or another simple value")),
            },
            _ => return Err(Unread("A tag")),
        })
    }
}

/// The one value `bytes` hold, with nothing after it.
pub fn read(bytes: &[u8]) -> Read<Cbor<'_>> {
    let mut reader = Reader(bytes);
    let value = reader.value(0)?;
    if !reader.0.is_empty() {
        return Err(Unread("Bytes after the value"));
    }
    Ok(value)
}
