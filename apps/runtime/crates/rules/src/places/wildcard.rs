//! What a shell's wildcard in a file's name matches.

use std::collections::HashSet;

use crate::effort::Effort;
use crate::js;

/// Whether a name has a wildcard's characters: `../../*.log`, `../../b-?.png`, `[ab].txt`.
pub(super) fn is_wild(name: &str) -> bool {
    name.contains(['*', '?', '['])
}

/// A part of a wildcard, by the UTF-16 unit, as JavaScript's pattern for it reads a name.
enum Part {
    /// `*`: any run of characters.
    Any,
    /// `?`: one.
    One,
    /// `[…]`: one listed or in a range; `[!…]` or `[^…]`: one not.
    Listed {
        ranges: Vec<(u16, u16)>,
        /// The same, each as the `i` flag compares it.
        caseless: HashSet<u16>,
        negated: bool,
    },
    /// The unit itself.
    Unit(u16),
}

/// A name with wildcards. A name matches where it does as written or with case ignored, as a shell may (`nocaseglob`):
/// ignoring case alone narrows a class left out, `[!A-Z]` then missing `l`. Matching more than the shell would only reads
/// more as there.
pub(super) struct Wildcard(Vec<Part>);

/// A unit as the `i` flag compares it.
fn canonical(unit: u16) -> u16 {
    char::from_u32(u32::from(unit)).map_or(unit, |c| {
        let mut units = [0; 2];
        js::canonical(c)
            .encode_utf16(&mut units)
            .first()
            .copied()
            .unwrap_or(unit)
    })
}

/// What `.` doesn't match.
fn ends_line(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(js::ends_line)
}

const STAR: u16 = b'*' as u16;
const ONE: u16 = b'?' as u16;
const OPEN: u16 = b'[' as u16;
const CLOSE: u16 = b']' as u16;
const NOT: u16 = b'!' as u16;
const CARET: u16 = b'^' as u16;
const ESCAPE: u16 = b'\\' as u16;
const TO: u16 = b'-' as u16;

impl Wildcard {
    /// Reads one; none where it can't read it as the shell would, such as a class (`[[:digit:]]`), an equivalence
    /// (`[[=a=]]`), an unclosed `[`, one that starts `[]`, or a range out of order (`[z-a]`).
    pub fn read(name: &str, effort: &Effort) -> Option<Self> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut parts = Vec::with_capacity(units.len());
        let mut at = 0;
        while let Some(unit) = units.get(at).copied() {
            at += 1;
            match unit {
                STAR => parts.push(Part::Any),
                ONE => parts.push(Part::One),
                OPEN => {
                    let negated = matches!(units.get(at), Some(&(NOT | CARET)));
                    at += usize::from(negated);
                    let rest = units.get(at..)?;
                    let listed = rest.get(..rest.iter().position(|unit| *unit == CLOSE)?)?;
                    // `[]a]` and `[!]a]` list `]` itself, not read; with `[` or `\` in it, it is a class, an equivalence or an escape.
                    if listed.is_empty() || listed.contains(&OPEN) || listed.contains(&ESCAPE) {
                        return None;
                    }
                    at += listed.len() + 1;
                    parts.push(Self::listed(listed, negated, effort)?);
                }
                unit => parts.push(Part::Unit(unit)),
            }
        }
        Some(Self(parts))
    }

    fn listed(listed: &[u16], negated: bool, effort: &Effort) -> Option<Part> {
        let mut ranges = Vec::new();
        let mut rest = listed;
        while let [first, after @ ..] = rest {
            match after {
                [TO, last, after @ ..] => {
                    if first > last {
                        return None;
                    }
                    ranges.push((*first, *last));
                    rest = after;
                }
                after => {
                    ranges.push((*first, *first));
                    rest = after;
                }
            }
        }
        let mut caseless = HashSet::new();
        for (first, last) in &ranges {
            if !effort.spend(usize::from(last - first) + 1) {
                return None;
            }
            caseless.extend((*first..=*last).map(canonical));
        }
        Some(Part::Listed {
            ranges,
            caseless,
            negated,
        })
    }

    /// Whether a name is one it matches.
    pub fn matches(&self, name: &str, effort: &Effort) -> bool {
        let units: Vec<u16> = name.encode_utf16().collect();
        if !effort.spend((units.len() + 1).saturating_mul(self.0.len() + 1)) {
            return false;
        }
        self.matches_as(&units, false) || self.matches_as(&units, true)
    }

    fn matches_as(&self, units: &[u16], any_case: bool) -> bool {
        // The places in the name the parts so far could end at.
        let mut ends = vec![false; units.len() + 1];
        if let Some(start) = ends.first_mut() {
            *start = true;
        }
        for part in &self.0 {
            let mut next = vec![false; units.len() + 1];
            let mut reached = false;
            for (at, end) in ends.iter().enumerate() {
                if let Part::Any = part {
                    reached |= end;
                    if let Some(next) = next.get_mut(at) {
                        *next = reached;
                    }
                    reached &= units.get(at).is_some_and(|unit| !ends_line(*unit));
                } else if let (true, Some(unit)) = (*end, units.get(at))
                    && part.takes(*unit, any_case)
                    && let Some(next) = next.get_mut(at + 1)
                {
                    *next = true;
                }
            }
            ends = next;
        }
        ends.last().copied().unwrap_or(false)
    }
}

impl Part {
    /// Whether it takes a unit as its one.
    fn takes(&self, unit: u16, any_case: bool) -> bool {
        match self {
            Part::Any | Part::One => !ends_line(unit),
            Part::Unit(wanted) => {
                *wanted == unit || (any_case && canonical(*wanted) == canonical(unit))
            }
            Part::Listed {
                ranges,
                caseless,
                negated,
            } => {
                let listed = if any_case {
                    caseless.contains(&canonical(unit))
                } else {
                    ranges
                        .iter()
                        .any(|(first, last)| (first..=last).contains(&&unit))
                };
                listed != *negated
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, name: &str) -> Option<bool> {
        let effort = Effort::default();
        Wildcard::read(pattern, &effort).map(|read| read.matches(name, &effort))
    }

    #[test]
    fn matches_as_a_shell_does() {
        assert_eq!(matches("*.log", "a.LOG"), Some(true));
        assert_eq!(matches("*.log", "a.txt"), Some(false));
        assert_eq!(matches("b-?.png", "b-1.png"), Some(true));
        assert_eq!(matches("[!A-Z]", "l"), Some(true));
        assert_eq!(matches("[^a]", "b"), Some(true));
        assert_eq!(matches("[a-c-e]", "d"), Some(false));
        assert_eq!(matches("[a-c-e]", "-"), Some(true));
        assert_eq!(matches("[[:digit:]]", "1"), None);
        assert_eq!(matches("[z-a]", "b"), None);
        assert_eq!(matches("[ab", "a"), None);
        assert_eq!(matches("[]a]", "a"), None);
    }

    #[test]
    fn reads_a_name_by_the_utf_16_unit() {
        assert_eq!(matches("?", "😀"), Some(false));
        assert_eq!(matches("??", "😀"), Some(true));
        assert_eq!(matches("*", "a\nb"), Some(false));
        // The class may take the line's end, which neither wildcard does.
        assert_eq!(matches("*[!x]*b", "a\nb"), Some(true));
    }
}
