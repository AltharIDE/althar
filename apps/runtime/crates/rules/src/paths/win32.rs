//! Node's `path.win32`.

use super::normalized;
use crate::js;

/// The names Windows keeps for devices, whatever comes after a colon.
const RESERVED: [&str; 28] = [
    "CON",
    "PRN",
    "AUX",
    "NUL",
    "COM1",
    "COM2",
    "COM3",
    "COM4",
    "COM5",
    "COM6",
    "COM7",
    "COM8",
    "COM9",
    "LPT1",
    "LPT2",
    "LPT3",
    "LPT4",
    "LPT5",
    "LPT6",
    "LPT7",
    "LPT8",
    "LPT9",
    "COM\u{b9}",
    "COM\u{b2}",
    "COM\u{b3}",
    "LPT\u{b9}",
    "LPT\u{b2}",
    "LPT\u{b3}",
];

fn is_separator(c: char) -> bool {
    c == '/' || c == '\\'
}

fn separates(path: &str, at: usize) -> bool {
    matches!(js::byte(path, at), Some(b'/' | b'\\'))
}

/// Whether what comes before a colon is a device's name. Node takes the place of a colon that isn't there as -1, and so
/// all of the path but its last character.
fn is_reserved(path: &str, colon: Option<usize>) -> bool {
    let named = match colon {
        Some(at) => js::slice(path, 0, at),
        None => {
            let mut chars = path.chars();
            // One UTF-16 unit less: a character outside the BMP leaves half of itself, which no reserved name ends with.
            if chars.next_back().is_some_and(|last| last.len_utf16() > 1) {
                return false;
            }
            chars.as_str()
        }
    };
    named.len() <= 8 && RESERVED.contains(&named.to_uppercase().as_str())
}

/// `C:` at a path's start.
fn has_drive(path: &str) -> bool {
    js::byte(path, 0).is_some_and(|c| c.is_ascii_alphabetic()) && js::byte(path, 1) == Some(b':')
}

/// A share's root, `\\server\share`, or a device's, `\\.\`: its first part, and where its second starts and ends.
fn share(path: &str) -> Option<(&str, usize, usize)> {
    if !separates(path, 0) || !separates(path, 1) {
        return None;
    }
    let past = |from: usize, separators: bool| {
        js::from(path, from)
            .find(|c| is_separator(c) != separators)
            .map_or(path.len(), |at| from + at)
    };
    let first = past(2, false);
    if first == 2 || first == path.len() {
        return None;
    }
    let second = past(first, true);
    if second == path.len() {
        return None;
    }
    Some((js::slice(path, 2, first), second, past(second, false)))
}

/// A path's root, as `path.resolve` reads it: the device it names, where the rest starts, and whether it is absolute.
fn rooted(path: &str) -> (String, usize, bool) {
    if separates(path, 0) {
        if path.len() > 1
            && let Some((first, from, to)) = share(path)
        {
            return if first == "." || first == "?" {
                (format!("\\\\{first}"), 4, true)
            } else {
                (
                    format!("\\\\{first}\\{}", js::slice(path, from, to)),
                    to,
                    true,
                )
            };
        }
        // Two separators and no share is a root with no parts yet: Node leaves them for the tail, which drops them.
        let two = path.len() > 1 && separates(path, 1);
        return (String::new(), usize::from(!two), true);
    }
    if path.len() > 1 && has_drive(path) {
        let absolute = separates(path, 2);
        return (
            js::slice(path, 0, 2).to_owned(),
            if absolute { 3 } else { 2 },
            absolute,
        );
    }
    (String::new(), 0, false)
}

pub fn resolve(parts: &[&str], cwd: &str, drives: &[(String, String)]) -> String {
    let mut device = String::new();
    let mut tail = String::new();
    let mut absolute = false;
    for part in parts.iter().rev().map(Some).chain([None]) {
        let path = match part {
            Some(&"") => continue,
            Some(part) => (*part).to_owned(),
            None if device.is_empty() => {
                if parts.is_empty() || (matches!(parts, ["" | "."]) && separates(cwd, 0)) {
                    // Node gives the process's own folder as it is, its separators Windows's.
                    return cwd.replace('/', "\\");
                }
                cwd.to_owned()
            }
            // The drive's own folder, or its root where that one isn't on it.
            None => {
                let own = drives
                    .iter()
                    .find(|(drive, _)| *drive == device)
                    .map_or(cwd, |(_, folder)| folder.as_str());
                if js::slice(own, 0, 2).to_lowercase() != device.to_lowercase()
                    && js::byte(own, 2) == Some(b'\\')
                {
                    format!("{device}\\")
                } else {
                    own.to_owned()
                }
            }
        };
        let (named, root, is_absolute) = rooted(&path);
        if !named.is_empty() {
            if device.is_empty() {
                device = named;
            } else if named.to_lowercase() != device.to_lowercase() {
                // It is on another device.
                continue;
            }
        }
        if absolute {
            if !device.is_empty() {
                break;
            }
        } else {
            tail = format!("{}\\{tail}", js::from(&path, root));
            absolute = is_absolute;
            if is_absolute && !device.is_empty() {
                break;
            }
        }
    }
    let tail = normalized(&tail, !absolute, "\\", is_separator);
    if absolute {
        format!("{device}\\{tail}")
    } else if device.is_empty() && tail.is_empty() {
        ".".to_owned()
    } else {
        format!("{device}{tail}")
    }
}

pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    if js::len(path) == 1 {
        return if path == "/" { "\\" } else { path }.to_owned();
    }
    let colon = path.find(':');
    let mut device: Option<String> = None;
    let mut root = 0;
    let mut absolute = false;
    if separates(path, 0) {
        absolute = true;
        if !separates(path, 1) {
            root = 1;
        } else if let Some((first, from, to)) = share(path) {
            if first == "." || first == "?" {
                device = Some(format!("\\\\{first}"));
                root = 4;
                let named = js::slice(path, 4, colon.map_or(0, |at| at + 1));
                let before = named.chars().count().checked_sub(1);
                if before.is_some_and(|_| is_reserved(named, named.len().checked_sub(1))) {
                    device = Some(format!("\\\\?\\{named}"));
                    root = 4 + named.len();
                }
            } else if to == path.len() {
                return format!("\\\\{first}\\{}\\", js::from(path, from));
            } else {
                device = Some(format!("\\\\{first}\\{}", js::slice(path, from, to)));
                root = to;
            }
        }
    } else if let Some(at) = colon.filter(|at| *at > 0) {
        if at == 1 && has_drive(path) {
            device = Some(js::slice(path, 0, 2).to_owned());
            root = 2;
            if separates(path, 2) {
                absolute = true;
                root = 3;
            }
        } else if is_reserved(path, colon) {
            device = Some(js::slice(path, 0, at + 1).to_owned());
            root = at + 1;
        }
    }
    let mut tail = normalized(js::from(path, root), !absolute, "\\", is_separator);
    if tail.is_empty() && !absolute {
        tail = ".".to_owned();
    }
    if !tail.is_empty() && path.ends_with(is_separator) {
        tail.push('\\');
    }
    if !absolute && device.is_none() && colon.is_some() {
        // What Windows could take for a drive or a stream once it is worked out stays a file of this folder's.
        let streams = path
            .match_indices(':')
            .any(|(at, _)| at + 1 == path.len() || separates(path, at + 1));
        if has_drive(&tail) || streams {
            return format!(".\\{tail}");
        }
    }
    let device = device.unwrap_or_default();
    if is_reserved(path, colon) {
        return format!(".\\{device}{tail}");
    }
    if absolute {
        format!("{device}\\{tail}")
    } else {
        format!("{device}{tail}")
    }
}

pub fn join(parts: &[&str]) -> String {
    let given: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    let Some(first) = given.first() else {
        return ".".to_owned();
    };
    let mut joined = given.join("\\");
    // Two separators at the start are a share's only where the first part says so.
    let is_share =
        separates(first, 0) && separates(first, 1) && first.len() > 2 && !separates(first, 2);
    if !is_share {
        let inner = joined.trim_start_matches(is_separator);
        if joined.len() - inner.len() >= 2 {
            joined = format!("\\{inner}");
        }
    }
    let reserved = joined
        .split('\\')
        .any(|part| part.contains(':') && is_reserved(part, part.find(':')));
    if reserved {
        return joined.replace('/', "\\");
    }
    normalize(&joined)
}

pub fn relative(from: &str, to: &str, cwd: &str, drives: &[(String, String)]) -> String {
    if from == to {
        return String::new();
    }
    let from_whole = resolve(&[from], cwd, drives);
    let to_whole = resolve(&[to], cwd, drives);
    if from_whole == to_whole || from_whole.to_lowercase() == to_whole.to_lowercase() {
        return String::new();
    }
    // Node walks the two by the character, in lower case; what they share is whole parts either way. A path's lower case
    // may be longer than it, where Node splits both into parts as here, but counts an empty first part: a share's.
    let longer = js::len(&from_whole) != js::len(&from_whole.to_lowercase())
        || js::len(&to_whole) != js::len(&to_whole.to_lowercase());
    if longer {
        return relative_by_parts(&from_whole, &to_whole);
    }
    relative_by_units(&from_whole, &to_whole)
}

fn relative_by_parts(from: &str, to: &str) -> String {
    let parts = |path: &str| -> Vec<String> {
        let mut parts: Vec<String> = path.split('\\').map(str::to_owned).collect();
        if parts.last().is_some_and(String::is_empty) {
            parts.pop();
        }
        parts
    };
    let (from, to_parts) = (parts(from), parts(to));
    let shorter = from.len().min(to_parts.len());
    let shared = from
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a.to_lowercase() == b.to_lowercase())
        .count();
    if shared == 0 {
        return to.to_owned();
    }
    if shared == shorter {
        if to_parts.len() > shorter {
            return js::rest(&to_parts, shared).join("\\");
        }
        if from.len() > shorter {
            return format!("{}..", "..\\".repeat(from.len() - 1 - shared));
        }
        return String::new();
    }
    format!(
        "{}{}",
        "..\\".repeat(from.len() - shared),
        js::rest(&to_parts, shared).join("\\")
    )
}

/// Node's own walk, over UTF-16 units: a place in the lower case of a path is the same place in the path.
fn relative_by_units(from_whole: &str, to_whole: &str) -> String {
    const BACK: u16 = b'\\' as u16;
    let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };
    let from = units(&from_whole.to_lowercase());
    let to = units(&to_whole.to_lowercase());
    let whole = units(to_whole);
    let bounds = |path: &[u16]| {
        let start = path.iter().take_while(|c| **c == BACK).count();
        let mut end = path.len();
        while end > start + 1 && path.get(end - 1) == Some(&BACK) {
            end -= 1;
        }
        (start, end)
    };
    let (from_start, from_end) = bounds(&from);
    let (mut to_start, to_end) = bounds(&to);
    let (from_len, to_len) = (from_end - from_start, to_end - to_start);
    let length = from_len.min(to_len);
    let of = |path: &[u16], at: usize| path.get(at).copied();
    let slice = |from: usize, to: usize| {
        String::from_utf16_lossy(whole.get(from..to.min(whole.len())).unwrap_or(&[]))
    };
    let mut common: Option<usize> = None;
    let mut at = 0;
    while at < length {
        let here = of(&from, from_start + at);
        if here != of(&to, to_start + at) {
            break;
        }
        if here == Some(BACK) {
            common = Some(at);
        }
        at += 1;
    }
    if at != length {
        if common.is_none() {
            return to_whole.to_owned();
        }
    } else {
        if to_len > length {
            if of(&to, to_start + at) == Some(BACK) {
                return slice(to_start + at + 1, whole.len());
            }
            if at == 2 {
                return slice(to_start + at, whole.len());
            }
        }
        if from_len > length {
            if of(&from, from_start + at) == Some(BACK) {
                common = Some(at);
            } else if at == 2 {
                common = Some(3);
            }
        }
    }
    let common = common.unwrap_or(0);
    let mut out = String::new();
    for i in (from_start + common + 1)..=from_end {
        if i == from_end || of(&from, i) == Some(BACK) {
            out.push_str(if out.is_empty() { ".." } else { "\\.." });
        }
    }
    to_start += common;
    if !out.is_empty() {
        out.push_str(&slice(to_start, to_end));
        return out;
    }
    if whole.get(to_start) == Some(&BACK) {
        to_start += 1;
    }
    slice(to_start, to_end)
}

pub fn is_absolute(path: &str) -> bool {
    separates(path, 0) || (has_drive(path) && separates(path, 2))
}

/// Where a path's root ends, as `dirname` and `parse` read it: none where it has none.
fn root_end(path: &str) -> Option<usize> {
    if separates(path, 0) {
        return Some(match share(path) {
            Some((_, _, to)) if to == path.len() => to,
            Some((_, _, to)) => to + 1,
            None => 1,
        });
    }
    has_drive(path).then(|| if separates(path, 2) { 3 } else { 2 })
}

pub fn dirname(path: &str) -> &str {
    if path.is_empty() {
        return ".";
    }
    if js::len(path) == 1 {
        return if separates(path, 0) { path } else { "." };
    }
    let root = root_end(path);
    if root == Some(path.len()) && share(path).is_some() {
        return path;
    }
    let offset = root.unwrap_or(0);
    let inner = js::from(path, offset).trim_end_matches(is_separator);
    match (inner.rfind(is_separator), root) {
        (Some(at), _) => js::slice(path, 0, offset + at),
        (None, None) => ".",
        (None, Some(root)) => js::slice(path, 0, root),
    }
}

pub fn basename(path: &str) -> &str {
    let inner = if has_drive(path) {
        js::from(path, 2)
    } else {
        path
    };
    js::after_last_slash(inner.trim_end_matches(is_separator))
}

pub fn root(path: &str) -> &str {
    js::slice(path, 0, root_end(path).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn a_reserved_name_is_one_whole() {
        // Node takes one UTF-16 unit off a path with no colon before it looks: `CONx`, and not `CON` and an emoji.
        assert_eq!(join(&["CONx"]), ".\\CONx");
        assert_eq!(join(&["CON\u{1F600}"]), "CON\u{1F600}");
    }
}
