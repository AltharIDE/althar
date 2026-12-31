//! A reader of DER, the encoding certificates and Android's key attestation are written in (packages/runtime/src/kit/
//! encoding/der.ts; X.690): an element's tag, its length and its body, and the few kinds of value they hold. A tag and a
//! length only in DER's one way of saying them, never indefinite, and nothing after the element read.

use std::fmt::Write as _;

/// What doesn't read, and why, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Unread(pub &'static str);

pub type Read<T> = Result<T, Unread>;

/// A tag's class: universal, or named by what holds it. The two others are read, and are never what is looked for.
const UNIVERSAL: u8 = 0;
pub const CONTEXT: u8 = 2;

pub const BOOLEAN: u32 = 0x01;
pub const INTEGER: u32 = 0x02;
pub const BIT_STRING: u32 = 0x03;
pub const OCTET_STRING: u32 = 0x04;
pub const NULL: u32 = 0x05;
pub const OBJECT_IDENTIFIER: u32 = 0x06;
pub const ENUMERATED: u32 = 0x0a;
pub const SEQUENCE: u32 = 0x10;
pub const SET: u32 = 0x11;
pub const UTC_TIME: u32 = 0x17;
pub const GENERALIZED_TIME: u32 = 0x18;

/// The largest whole number JavaScript holds exactly.
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// One element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Der<'a> {
    pub class: u8,
    pub constructed: bool,
    pub tag: u32,
    /// The whole of it, its tag and length included: what a signature over it covers.
    pub bytes: &'a [u8],
    pub body: &'a [u8],
}

/// Takes the next byte off what is left.
fn next(left: &mut &[u8], missing: &'static str) -> Read<u8> {
    let (first, rest) = left.split_first().ok_or(Unread(missing))?;
    *left = rest;
    Ok(*first)
}

/// The element `bytes` begin with, and what comes after it.
fn element(bytes: &[u8]) -> Read<(Der<'_>, &[u8])> {
    let mut left = bytes;
    let first = next(&mut left, "No element")?;
    let mut tag = u32::from(first & 0x1f);
    if tag == 0x1f {
        // A tag of 31 or more, in base 128, most significant first: Android's authorization lists number theirs past 700.
        tag = 0;
        loop {
            let byte = next(&mut left, "A tag runs past the end")?;
            if tag == 0 && byte == 0x80 {
                return Err(Unread("A tag is not in its shortest form"));
            }
            tag = tag * 128 + u32::from(byte & 0x7f);
            if tag > 0x1f_ffff {
                return Err(Unread("A tag is too large"));
            }
            if byte & 0x80 == 0 {
                break;
            }
        }
        if tag < 0x1f {
            return Err(Unread("A tag is not in its shortest form"));
        }
    }
    let lead = next(&mut left, "No length")?;
    let length = match lead {
        0x80 => return Err(Unread("An indefinite length")),
        0..0x80 => usize::from(lead),
        _ => {
            let count = u32::from(lead & 0x7f);
            if count > 4 {
                return Err(Unread("A length is too large"));
            }
            let mut length = 0_u64;
            for _ in 0..count {
                length = length * 256 + u64::from(next(&mut left, "A length runs past the end")?);
            }
            if length < 0x80 || (count > 1 && length < 256_u64.pow(count - 1)) {
                return Err(Unread("A length is not in its shortest form"));
            }
            usize::try_from(length).map_err(|_| Unread("A length is too large"))?
        }
    };
    let past = Unread("An element runs past the end");
    let (body, after) = left.split_at_checked(length).ok_or(past)?;
    let whole = bytes.len() - after.len();
    let read = Der {
        class: first >> 6,
        constructed: first & 0x20 != 0,
        tag,
        bytes: &bytes[..whole],
        body,
    };
    Ok((read, after))
}

/// The one element `bytes` hold, with nothing after it.
pub fn read(bytes: &[u8]) -> Read<Der<'_>> {
    match element(bytes)? {
        (read, []) => Ok(read),
        _ => Err(Unread("Bytes after the element")),
    }
}

/// The element there, or that there is none.
pub fn there<'a>(found: Option<&Der<'a>>) -> Read<Der<'a>> {
    found.copied().ok_or(Unread("Not the element expected"))
}

impl<'a> Der<'a> {
    /// The elements a constructed one holds, in order.
    pub fn children(&self) -> Read<Vec<Der<'a>>> {
        if !self.constructed {
            return Err(Unread("Not a constructed element"));
        }
        let (mut children, mut left) = (Vec::new(), self.body);
        while !left.is_empty() {
            let (child, after) = element(left)?;
            children.push(child);
            left = after;
        }
        Ok(children)
    }

    /// This element, as long as it is the universal one of that tag.
    pub fn expect(&self, tag: u32) -> Read<Der<'a>> {
        if self.class != UNIVERSAL || self.tag != tag {
            return Err(Unread("Not the element expected"));
        }
        if self.constructed != matches!(tag, SEQUENCE | SET) {
            return Err(Unread(
                "An element constructed where it is primitive, or not",
            ));
        }
        Ok(*self)
    }

    pub fn sequence(&self) -> Read<Vec<Der<'a>>> {
        self.expect(SEQUENCE)?.children()
    }

    pub fn set(&self) -> Read<Vec<Der<'a>>> {
        self.expect(SET)?.children()
    }

    /// An INTEGER's bytes, two's complement. Not held to its shortest form: some phones' certificates write one longer, and
    /// what it says is the same.
    fn number(&self, tag: u32) -> Read<&'a [u8]> {
        let body = self.expect(tag)?.body;
        if body.is_empty() {
            return Err(Unread("An empty integer"));
        }
        Ok(body)
    }

    /// An INTEGER, or an ENUMERATED, that JavaScript holds exactly.
    pub fn integer(&self, tag: u32) -> Read<i64> {
        let large = Unread("An integer is too large");
        let body = self.number(tag)?;
        let negative = body[0] & 0x80 != 0;
        // The bytes past eight say nothing where each is the sign over again.
        let filler = if negative { 0xff } else { 0 };
        let (over, last) = body.split_at(body.len().saturating_sub(8));
        if over.iter().any(|byte| *byte != filler) {
            return Err(large);
        }
        let start = if negative { -1_i64 } else { 0 };
        let value = last
            .iter()
            .fold(start, |value, byte| (value << 8) | i64::from(*byte));
        // Eight bytes that read as the other sign were a number past what is held.
        if (value < 0) != negative || !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&value) {
            return Err(large);
        }
        Ok(value)
    }

    /// An INTEGER of any size in hexadecimal, in lower case, with no zero before it: how Google's revocation list keys a serial.
    pub fn hexadecimal(&self) -> Read<String> {
        let body = self.number(INTEGER)?;
        let negative = body[0] & 0x80 != 0;
        let mut magnitude = body.to_vec();
        if negative {
            let mut carries = true;
            for byte in magnitude.iter_mut().rev() {
                let (turned, carried) = (!*byte).overflowing_add(u8::from(carries));
                (*byte, carries) = (turned, carried);
            }
        }
        let mut digits = String::with_capacity(magnitude.len() * 2);
        for byte in magnitude {
            // Writing to text never fails.
            let _ = write!(digits, "{byte:02x}");
        }
        let digits = digits.trim_start_matches('0');
        let sign = if negative { "-" } else { "" };
        Ok(format!(
            "{sign}{}",
            if digits.is_empty() { "0" } else { digits }
        ))
    }

    pub fn boolean(&self) -> Read<bool> {
        // Some keystores write true as 0x01 rather than DER's 0xff: either is true, as Google's own verifier reads it.
        match self.expect(BOOLEAN)?.body {
            [said] => Ok(*said != 0),
            _ => Err(Unread("A boolean is not one byte")),
        }
    }

    pub fn octets(&self) -> Read<&'a [u8]> {
        Ok(self.expect(OCTET_STRING)?.body)
    }

    /// A BIT STRING's bytes, whole bytes only, as a key or a signature is.
    pub fn bits(&self) -> Read<&'a [u8]> {
        match self.expect(BIT_STRING)?.body {
            [0, bits @ ..] => Ok(bits),
            _ => Err(Unread("A bit string with unused bits")),
        }
    }

    /// An OBJECT IDENTIFIER in its dotted form.
    pub fn identifier(&self) -> Read<String> {
        let body = self.expect(OBJECT_IDENTIFIER)?.body;
        let last = body.last().ok_or(Unread("An empty object identifier"))?;
        let (mut said, mut value) = (String::new(), 0_i64);
        for byte in body {
            if value == 0 && *byte == 0x80 {
                return Err(Unread("An object identifier is not in its shortest form"));
            }
            value = value * 128 + i64::from(byte & 0x7f);
            if value > MAX_SAFE_INTEGER / 128 {
                return Err(Unread("An object identifier is too large"));
            }
            if byte & 0x80 != 0 {
                continue;
            }
            // Writing to text never fails.
            let _ = match (said.is_empty(), value) {
                (true, 0..80) => write!(said, "{}.{}", value / 40, value % 40),
                (true, _) => write!(said, "2.{}", value - 80),
                (false, _) => write!(said, ".{value}"),
            };
            value = 0;
        }
        if last & 0x80 != 0 {
            return Err(Unread("An object identifier runs past its end"));
        }
        Ok(said)
    }

    /// A UTCTime or GeneralizedTime, in UTC, as milliseconds since the epoch: what a certificate's validity says.
    pub fn time(&self) -> Read<i64> {
        if self.class != UNIVERSAL || self.constructed {
            return Err(Unread("Not a time"));
        }
        let of_year = match self.tag {
            UTC_TIME => 2,
            GENERALIZED_TIME => 4,
            _ => return Err(Unread("Not a time in UTC")),
        };
        let digits = match self.body {
            [digits @ .., b'Z']
                if digits.len() == of_year + 10 && digits.iter().all(u8::is_ascii_digit) =>
            {
                digits
            }
            _ => return Err(Unread("Not a time in UTC")),
        };
        let (year, rest) = digits.split_at(of_year);
        let number = |digits: &[u8]| {
            digits
                .iter()
                .fold(0_i16, |number, digit| number * 10 + i16::from(digit - b'0'))
        };
        let part = |at: usize| number(&rest[at * 2..at * 2 + 2]) as u8;
        // UTCTime's two digits are 1950 to 2049 (RFC 5280, 4.1.2.5.1); JavaScript reads a year before 100 as one of the 1900s.
        let year = match (of_year, number(year)) {
            (2, year @ 0..50) => 2000 + year,
            (_, year @ 0..100) => 1900 + year,
            (_, year) => year,
        };
        // Up to the end of 9999, the date a certificate that never ends says.
        let day = time::Month::try_from(part(0))
            .and_then(|month| time::Date::from_calendar_date(year.into(), month, part(1)));
        let at = day.and_then(|day| day.with_hms(part(2), part(3), part(4)));
        at.map(|at| at.assume_utc().unix_timestamp() * 1000)
            .map_err(|_| Unread("Not a real time"))
    }

    /// An explicitly tagged element's inner one: `[tag] EXPLICIT`, as context-specific.
    pub fn explicit(&self, tag: u32) -> Read<Der<'a>> {
        if self.class != CONTEXT || self.tag != tag || !self.constructed {
            return Err(Unread("Not the tagged element expected"));
        }
        self.only()
    }

    /// The one element this holds.
    pub fn only(&self) -> Read<Der<'a>> {
        match self.children()?.as_slice() {
            [inner] => Ok(*inner),
            _ => Err(Unread("A tagged element holds other than one element")),
        }
    }
}
