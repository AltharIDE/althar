//! What a target is as people say it, and a sentence's addresses as links (packages/runtime/src/connections/errands/
//! errandNotes.ts): #698, !12, DEV-145, so no long address stays in a line.

use althar_kit::js::{length, patterns, slice_to};
use serde::Serialize;

patterns! {
    ADDRESS = new(r"^https?:\/\/\S+");
    PULL = new(r"\/(?:pull|issues|pull-requests)\/(\d+)");
    REQUEST = new(r"\/merge_requests\/(\d+)");
    RELEASE = new(r"\/releases\/tag\/([^/?#\s]+)");
    KEY = new(r"\/(?:issue|browse)\/([A-Z][A-Z0-9]*-\d+)");
    WEB = new(r"^https?:\/\/");
    WEB_HOST = new(r"^https?:\/\/(?:www\.)?");
    // What follows an address is a space, a bracket or the end: it takes everything up to one.
    IN_PROSE = new(r"(\s*\()?(https?:\/\/[^\s)]+)(\)?)");
    QUERY = new(r"[?#].*$");
    SLASHES = new(r"\/+$");
}

/// A link's label, and where it goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NoteLink {
    pub label: String,
    pub url: String,
}

/// Percent-escapes read, as `decodeURIComponent` does; a text that doesn't read, as it is.
fn decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [byte, after @ ..] = rest {
        rest = after;
        if *byte != b'%' {
            bytes.push(*byte);
            continue;
        }
        let digit = |at: usize| {
            after
                .get(at)
                .and_then(|digit| char::from(*digit).to_digit(16))
        };
        let (Some(first), Some(second)) = (digit(0), digit(1)) else {
            return text.to_owned();
        };
        bytes.extend(u8::try_from(first * 16 + second));
        rest = after.get(2..).unwrap_or_default();
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

/// A change, issue or comment as people say it: #698, !12, DEV-145. None where the address doesn't say.
pub fn label_of(target: &str) -> Option<NoteLink> {
    let [url] = ADDRESS.exec::<1>(target)?;
    let url = url?;
    let group = |found: Option<[Option<&str>; 2]>| -> Option<String> {
        found.and_then(|[_, group]| group.map(str::to_owned))
    };
    let label = (group(PULL.exec(url)).map(|number| format!("#{number}")))
        .or_else(|| group(REQUEST.exec(url)).map(|number| format!("!{number}")))
        .or_else(|| group(RELEASE.exec(url)).map(|tag| decoded(&tag)))
        .or_else(|| group(KEY.exec(url)))?;
    Some(NoteLink {
        label,
        url: url.to_owned(),
    })
}

/// What a target is, short: its label where it has one, else its last part, else the target cut.
pub fn short_target(target: &str) -> String {
    if let Some(link) = label_of(target) {
        return link.label;
    }
    let rest = if WEB.test(target) {
        WEB_HOST.without_first(target)
    } else {
        target
            .split_once(':')
            .map_or(target, |(_, rest)| rest)
            .to_owned()
    };
    if length(&rest) <= 48 {
        return rest;
    }
    format!("{}…", slice_to(&rest, 47))
}

/// The target as a line names it: the part before " thread …" or " comment …", which the phrase says itself.
pub fn subject(target: &str) -> &str {
    let ends = [" thread ", " comment "]
        .into_iter()
        .filter_map(|word| target.find(word));
    ends.min().map_or(target, |at| &target[..at])
}

/// Adds a link where none has its label yet.
pub fn add(links: &mut Vec<NoteLink>, link: NoteLink) {
    if !links.iter().any(|one| one.label == link.label) {
        links.push(link);
    }
}

/// A sentence's addresses as linked labels: "Opened PR #7 (https://…/pull/7)" keeps its own "#7", linked, and loses the
/// address; any other address becomes its label, or its last part. Each label is a link.
pub fn link_prose(prose: &str) -> (String, Vec<NoteLink>) {
    let mut links = Vec::new();
    let mut said = String::with_capacity(prose.len());
    let mut rest = prose;
    while let Some((start, end)) = IN_PROSE.find(rest) {
        let Some([_, open, Some(address), close]) = IN_PROSE.exec::<4>(rest) else {
            break;
        };
        said.push_str(&rest[..start]);
        rest = &rest[end..];
        let open = open.unwrap_or_default();
        let bracket = close.unwrap_or_default();
        // The stops after an address are the sentence's, as long as something of the address is left before them.
        let web = address.find("//").map_or(0, |at| at + 2);
        let first = address[web..].chars().next().map_or(0, char::len_utf8);
        let kept = address[web + first..].trim_end_matches(['.', ',', ';', ':']);
        let (url, tail) = address.split_at(web + first + kept.len());
        let label = label_of(url);
        let wrapped = !open.is_empty() && !bracket.is_empty();
        if let Some(link) = &label
            && wrapped
            && prose.contains(&link.label)
        {
            add(&mut links, link.clone());
            said.push_str(tail);
            continue;
        }
        let chosen = label.unwrap_or_else(|| NoteLink {
            label: last_part(url),
            url: url.to_owned(),
        });
        said.push_str(open);
        said.push_str(&chosen.label);
        said.push_str(if wrapped { ")" } else { "" });
        said.push_str(tail);
        add(&mut links, chosen);
    }
    said.push_str(rest);
    (said, links)
}

/// An address with no label, by its last part, or its start where that is long.
fn last_part(url: &str) -> String {
    let path = SLASHES.without_first(&QUERY.without_first(url));
    let last = decoded(path.rsplit('/').next().unwrap_or(url));
    if !last.is_empty() && length(&last) <= 40 {
        return last;
    }
    slice_to(&WEB.without_first(url), 40)
}
