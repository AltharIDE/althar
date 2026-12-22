//! What Althar's page reads from the release notes and the roadmap (`features/news/notes.ts`), both the site's, generated
//! into `data.json` (`scripts/news.ts`): the release this Althar is, its lead from the site's highlights, the features the
//! app draws a tile for, what feels better, every release, and what's coming, with what the app draws for each.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use althar_words::words;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    New,
    Improved,
    Fixed,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Change {
    pub kind: ChangeKind,
    /// One line; `code` in backticks.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Release {
    pub version: String,
    /// The day it was published, or is planned for.
    pub date: String,
    pub title: String,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Highlight {
    pub title: String,
    pub why: String,
    pub picture: String,
    /// The release's changes it stands for, by their place in its list.
    pub covers: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Now,
    Next,
    Later,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Planned {
    pub stage: Stage,
    pub title: String,
    pub detail: String,
}

/// Where the page leads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Links {
    pub changelog: String,
    pub community: String,
    pub issues: String,
    pub linkedin: String,
    pub repository: String,
    pub x: String,
}

#[derive(Deserialize)]
struct Data {
    releases: Vec<Release>,
    highlights: BTreeMap<String, Vec<Highlight>>,
    roadmap: Vec<Planned>,
    links: Links,
}

static DATA: LazyLock<Data> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data.json")).expect("scripts/news.ts writes what this reads")
});

/// Every release, the newest first.
pub fn releases() -> &'static [Release] {
    &DATA.releases
}

pub fn links() -> &'static Links {
    &DATA.links
}

/// A line's name, before its first colon where that is near its start, and what it says past it.
pub fn named(text: &str) -> (Option<&str>, String) {
    match text.find(": ") {
        // Counted in UTF-16, as the web's is.
        Some(at) if at > 0 && text[..at].encode_utf16().count() <= 34 => {
            (Some(&text[..at]), upper_first(&text[at + 2..]))
        }
        _ => (None, text.to_owned()),
    }
}

fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A line's first sentence, past its name: what it is, in a line.
pub fn first_sentence(text: &str) -> String {
    let (_, mut rest) = named(text);
    if let Some(end) = rest.find(". ") {
        rest.truncate(end + 1);
    }
    rest
}

/// Orders two versions, 0.9.0 before 0.10.0. Parts that aren't numbers count as 0.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parts = |version: &str| -> Vec<u64> {
        let parts = version.split(['.', '+', '-']);
        let number = |part: &str| {
            let end = part.find(|c: char| !c.is_ascii_digit());
            part[..end.unwrap_or(part.len())].parse().unwrap_or(0)
        };
        parts.map(number).collect()
    };
    let (mut a, mut b) = (parts(a), parts(b));
    let most = a.len().max(b.len());
    a.resize(most, 0);
    b.resize(most, 0);
    a.cmp(&b)
}

/// The release this Althar is, and whether they are its own notes: where it has none (a build between releases), the
/// newest before it.
pub fn release_for(version: Option<&str>) -> (Option<&'static Release>, bool) {
    let all = releases();
    let Some(version) = version else {
        return (all.first(), false);
    };
    let at = |wanted: Ordering| {
        all.iter()
            .find(|release| compare_versions(&release.version, version) == wanted)
    };
    match at(Ordering::Equal) {
        Some(own) => (Some(own), true),
        None => (at(Ordering::Less).or(all.first()), false),
    }
}

/// A release's lead: what it's about, why it matters, the site's name for its picture, and the changes it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct Lead {
    pub title: String,
    pub why: String,
    pub picture: Option<String>,
    pub covers: Vec<usize>,
}

/// The site's first highlight for a release, or its title and first new line's first sentence.
pub fn lead_of(release: &Release) -> Lead {
    let highlights = DATA.highlights.get(&release.version);
    if let Some(first) = highlights.and_then(|all| all.first()) {
        return Lead {
            title: first.title.clone(),
            why: first.why.clone(),
            picture: Some(first.picture.clone()),
            covers: first.covers.clone(),
        };
    }
    let first = (release.changes.iter()).find(|change| change.kind == ChangeKind::New);
    Lead {
        title: release.title.clone(),
        why: first.map_or_else(String::new, |change| first_sentence(&change.text)),
        picture: None,
        covers: Vec::new(),
    }
}

/// A feature's small picture on its tile.
// kit: screens/FeatureArtKey once the kit is a dependency without GPUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    ComputerUse,
    Artifacts,
    Goals,
    Agents,
    Terminals,
    BringIn,
}

/// How the app draws a feature it knows, on its tile: matched by how its line in the notes starts.
struct Drawn {
    starts: &'static str,
    art: Art,
}

const DRAWN: [Drawn; 6] = [
    Drawn {
        starts: "Computer use:",
        art: Art::ComputerUse,
    },
    Drawn {
        starts: "Artifacts you talk to:",
        art: Art::Artifacts,
    },
    Drawn {
        starts: "Goals:",
        art: Art::Goals,
    },
    Drawn {
        starts: "More agents:",
        art: Art::Agents,
    },
    Drawn {
        starts: "Terminals in Althar:",
        art: Art::Terminals,
    },
    Drawn {
        starts: "Bring in work from",
        art: Art::BringIn,
    },
];

/// A release with no feature the app draws shows its first named ones, as many as a page holds; with fewer than a row of
/// them, its lines.
const PLAIN_FEATURES: usize = 6;
const PLAIN_ROW: usize = 3;

/// What feels better: the release's first few improvements.
const BETTER: usize = 4;

/// A new feature, on its tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub name: String,
    /// What it is, in a line.
    pub line: String,
    /// All its line in the notes says, past its name.
    pub whole: String,
    /// Its small picture, and with it its icon.
    pub art: Option<Art>,
    /// Where it is set up in the app: the way's words, and Settings' section.
    pub way: Option<(String, &'static str)>,
}

fn feature_of(text: &str, drawn: Option<&Drawn>) -> Feature {
    let notes = &words().app.projects.release_notes;
    let (name, rest) = named(text);
    // Its line's own name is too long to be one.
    let brings = drawn.is_some_and(|drawn| drawn.art == Art::BringIn);
    let whole = match text.find(": ") {
        Some(at) if brings => upper_first(&text[at + 2..]),
        None if brings => text.to_owned(),
        _ => rest,
    };
    Feature {
        name: match brings {
            true => notes.bring_in.to_owned(),
            false => name.unwrap_or_default().to_owned(),
        },
        line: first_sentence(&whole),
        whole,
        art: drawn.map(|drawn| drawn.art),
        way: drawn
            .filter(|drawn| drawn.art == Art::Agents)
            .map(|_| (notes.add_agent.to_owned(), "agents")),
    }
}

fn new_lines<'a>(release: &'a Release, covers: &'a [usize]) -> impl Iterator<Item = &'a str> {
    (release.changes.iter().enumerate())
        .filter(|(i, change)| change.kind == ChangeKind::New && !covers.contains(i))
        .map(|(_, change)| change.text.as_str())
}

/// The rest of what's new, as tiles: the features the app draws, in the notes' order; where it draws none, the first
/// named ones, a row of them at least.
pub fn features_of(release: &Release, covers: &[usize]) -> Vec<Feature> {
    let drawn: Vec<Feature> = new_lines(release, covers)
        .filter_map(|text| {
            let how = DRAWN.iter().find(|one| text.starts_with(one.starts))?;
            Some(feature_of(text, Some(how)))
        })
        .collect();
    if !drawn.is_empty() {
        return drawn;
    }
    let plain: Vec<&str> = new_lines(release, covers)
        .filter(|text| named(text).0.is_some())
        .collect();
    if plain.len() < PLAIN_ROW {
        return Vec::new();
    }
    let first = plain.into_iter().take(PLAIN_FEATURES);
    first.map(|text| feature_of(text, None)).collect()
}

/// Where no feature is drawn or named, the rest of what's new, a line each: the first few, past what the lead covers.
pub fn also_of(release: &Release, covers: &[usize]) -> Vec<String> {
    new_lines(release, covers)
        .take(PLAIN_FEATURES)
        .map(|text| match named(text).0 {
            Some(name) => format!("{name}: {}", first_sentence(text)),
            None => first_sentence(text),
        })
        .collect()
}

/// What feels better, a line each.
pub fn better_of(release: &Release) -> Vec<String> {
    (release.changes.iter())
        .filter(|change| change.kind == ChangeKind::Improved)
        .take(BETTER)
        .map(|change| first_sentence(&change.text))
        .collect()
}

/// A thing on the roadmap, as Coming next has it.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadmapItem {
    pub stage: Stage,
    pub title: String,
    pub detail: String,
    /// Where to say what you'd need from it.
    pub say: String,
    /// What the kit draws for it (`RoadmapPictureKey`).
    pub picture: Option<&'static str>,
}

/// Where to say what you'd need from a thing on the roadmap: a new issue, its name filled in.
pub fn say_for(title: &str) -> String {
    let mut encoded = String::new();
    for byte in format!("{title}: ").bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => encoded.push(char::from(byte)),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                encoded.push(char::from(byte));
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    format!("{}/new?title={encoded}", links().issues)
}

/// What's coming, as the site plans it.
pub fn roadmap() -> Vec<RoadmapItem> {
    roadmap_of(&DATA.roadmap)
}

/// What's being built first, then next, then later, each with its picture where the kit has one.
pub fn roadmap_of(planned: &[Planned]) -> Vec<RoadmapItem> {
    let mut items: Vec<RoadmapItem> = (planned.iter())
        .map(|one| RoadmapItem {
            stage: one.stage,
            title: one.title.clone(),
            detail: one.detail.clone(),
            say: say_for(&one.title),
            picture: match one.title.as_str() {
                "Mobile app" => Some("phone"),
                "Event-based automations" => Some("trigger"),
                "Integrated simulators" => Some("simulator"),
                "Project knowledge store" => Some("knowledge"),
                "Windows signing" => Some("installer"),
                "Teams, in the cloud" => Some("team"),
                _ => None,
            },
        })
        .collect();
    items.sort_by_key(|one| one.stage);
    items
}
