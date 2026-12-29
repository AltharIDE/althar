//! What a project and its repositories are called and drawn in (packages/runtime/src/workspace/projects/projects.ts;
//! packages/contracts/src/projects/inks.ts).

use std::sync::LazyLock;

use althar_kit::js::{self, Pattern};
use althar_wire::generated::{ProjectInk, RepositoryRole};
use unicode_normalization::UnicodeNormalization as _;

/// The most a slug has.
const SLUG: usize = 48;

/// A letter's marks, which decomposing it leaves beside it (`\p{M}`).
static MARKS: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"\p{M}"));

/// A slug from a name: lowercase letters, digits and dashes.
pub fn slugify(name: &str, fallback: &str) -> String {
    let plain: String = name.nfkd().collect();
    let plain = MARKS.replace_all(&plain, "").to_lowercase();
    let mut slug = String::with_capacity(plain.len());
    for character in plain.chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    // Every character of it is one byte.
    slug.truncate(slug.trim_end_matches('-').len().min(SLUG));
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { fallback } else { slug }.to_owned()
}

/// The first of `slug`, `slug-2`, `slug-3`… that isn't taken.
pub fn free_slug(slug: &str, taken: &[String]) -> String {
    let is_taken = |slug: &str| taken.iter().any(|one| one == slug);
    if !is_taken(slug) {
        return slug.to_owned();
    }
    let mut n = 2;
    loop {
        let next = format!("{slug}-{n}");
        if !is_taken(&next) {
            return next;
        }
        n += 1;
    }
}

/// What each role is called by, in the order they are looked for.
const ROLES: [(RepositoryRole, &[&str]); 5] = [
    (
        RepositoryRole::Docs,
        &["docs", "doc", "documentation", "handbook", "guide"],
    ),
    (
        RepositoryRole::Infrastructure,
        &[
            "infra",
            "infrastructure",
            "terraform",
            "deploy",
            "ops",
            "devops",
            "k8s",
            "helm",
            "ansible",
        ],
    ),
    (
        RepositoryRole::Frontend,
        &[
            "web",
            "frontend",
            "ui",
            "app",
            "client",
            "www",
            "site",
            "dashboard",
        ],
    ),
    (
        RepositoryRole::Library,
        &[
            "lib", "library", "sdk", "core", "shared", "common", "utils", "kit",
        ],
    ),
    (
        RepositoryRole::Service,
        &["api", "service", "server", "backend", "worker", "svc"],
    ),
];

/// The role a repository plays, as its name suggests it, for the person to change: `meridian-web` a frontend, `infra`
/// infrastructure. Anything the name doesn't say is other.
pub fn role_for(name: &str) -> RepositoryRole {
    let name = name.to_lowercase();
    let words: Vec<&str> = name
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .collect();
    let says = |some: &[&str]| words.iter().any(|word| some.contains(word));
    let found = ROLES.iter().find(|(_, some)| says(some));
    found.map_or(RepositoryRole::Other, |(role, _)| *role)
}

/// A new project's ink: the first, from where the seed (the project's id) points, that no other project has, while one is
/// free. It is chosen once, when the project is made, and kept until the person picks another.
pub fn ink_for(seed: &str, taken: &[String]) -> ProjectInk {
    // FNV-1a: the same seed always starts at the same ink.
    let hash = seed.encode_utf16().fold(0x811c_9dc5_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    });
    let inks = ProjectInk::ALL;
    let start = hash as usize % inks.len();
    let mut from = inks.iter().cycle().skip(start).take(inks.len()).copied();
    let free = from.find(|ink| !taken.iter().any(|one| one == ink.as_str()));
    free.unwrap_or(inks[start])
}

/// Whether a name has parts (two words or more, by their case, `_` or `-`).
pub(super) fn has_parts(name: &str) -> bool {
    static PARTS: LazyLock<Pattern> =
        LazyLock::new(|| Pattern::new(r"[a-z][A-Z]|[A-Za-z0-9][_-][A-Za-z0-9]"));
    PARTS.test(name)
}

/// A name as the person gave it, without the space around it; none for one that says nothing.
pub(super) fn given(name: Option<&str>) -> Option<&str> {
    name.map(js::trim).filter(|name| !name.is_empty())
}
