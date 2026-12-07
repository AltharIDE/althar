//! Which other tasks a piece of work runs into, before it becomes a merge conflict. A plan names the repositories and
//! paths it expects to touch; a running task has the files it changed. Two outlines overlap where they share a file, a
//! folder one of them names, or a folder near the top of a repository; knowing only the repository is the weakest kind.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::js;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touch {
    /// The project's repository binding.
    pub repository: String,
    /// Files changed, or files and folders a plan names (a folder ends in `/`). Empty: somewhere in the repository.
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub task: String,
    pub owner: String,
    pub touches: Vec<Touch>,
}

/// How strongly two outlines meet, strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    SameFiles,
    SameFolder,
    SameRepository,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Overlap {
    pub task: String,
    pub owner: String,
    pub repository: String,
    pub strength: Strength,
    /// The paths, from both sides, that meet.
    pub paths: Vec<String>,
}

/// A path without a leading `./` or `/`.
fn clean(path: &str) -> &str {
    let after_dot = path
        .strip_prefix('.')
        .filter(|rest| rest.starts_with('/'))
        .unwrap_or(path);
    if after_dot.starts_with('/') {
        after_dot.trim_start_matches('/')
    } else {
        path
    }
}

/// A path names the other, or a folder holding it.
fn meets(a: &str, b: &str) -> bool {
    let (x, y) = (clean(a), clean(b));
    x == y || (x.ends_with('/') && y.starts_with(x)) || (y.ends_with('/') && x.starts_with(y))
}

fn folder_of(path: &str, depth: usize) -> Option<String> {
    let path = clean(path);
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    // A file directly in a folder of that depth or shallower has no folder at that depth to share.
    let folders = if path.ends_with('/') {
        &parts[..]
    } else {
        &parts[..parts.len().saturating_sub(1)]
    };
    (folders.len() >= depth).then(|| folders[..depth].join("/"))
}

fn sorted(set: HashSet<String>) -> Vec<String> {
    let mut paths: Vec<String> = set.into_iter().collect();
    paths.sort_by(|a, b| js::order(a, b));
    paths
}

fn strongest(mine: &Touch, theirs: &Touch, depth: usize) -> (Strength, Vec<String>) {
    if mine.paths.is_empty() || theirs.paths.is_empty() {
        return (Strength::SameRepository, Vec::new());
    }
    let mut files = HashSet::new();
    for a in &mine.paths {
        for b in &theirs.paths {
            if meets(a, b) {
                files.insert(clean(a).to_owned());
                files.insert(clean(b).to_owned());
            }
        }
    }
    if !files.is_empty() {
        return (Strength::SameFiles, sorted(files));
    }
    let their_folders: HashSet<String> = theirs
        .paths
        .iter()
        .filter_map(|path| folder_of(path, depth))
        .collect();
    let folders: HashSet<String> = mine
        .paths
        .iter()
        .filter_map(|path| folder_of(path, depth))
        .filter(|folder| their_folders.contains(folder))
        .map(|folder| format!("{folder}/"))
        .collect();
    if !folders.is_empty() {
        return (Strength::SameFolder, sorted(folders));
    }
    (Strength::SameRepository, Vec::new())
}

/// How deep a folder two outlines share counts as near: `src/cart/` at two.
pub const FOLDER_DEPTH: usize = 2;

/// The overlaps of one outline with others, strongest first, one per task and repository. Two tasks in the same
/// repository that touch far apart folders don't overlap; two that only say the repository do, weakly.
pub fn overlaps(mine: &Outline, others: &[Outline], depth: usize) -> Vec<Overlap> {
    let mut best: Vec<Overlap> = Vec::new();
    let mut at: HashMap<(String, String), usize> = HashMap::new();
    for other in others.iter().filter(|other| other.task != mine.task) {
        for touch in &mine.touches {
            for theirs in other
                .touches
                .iter()
                .filter(|theirs| theirs.repository == touch.repository)
            {
                let (strength, paths) = strongest(touch, theirs, depth);
                let unknown = touch.paths.is_empty() || theirs.paths.is_empty();
                if strength == Strength::SameRepository && !unknown {
                    continue;
                }
                let found = Overlap {
                    task: other.task.clone(),
                    owner: other.owner.clone(),
                    repository: touch.repository.clone(),
                    strength,
                    paths,
                };
                // One entry per task and repository, its strongest, where it was first found.
                match at.get(&(found.task.clone(), found.repository.clone())) {
                    Some(&held) if best[held].strength <= found.strength => {}
                    Some(&held) => best[held] = found,
                    None => {
                        at.insert((found.task.clone(), found.repository.clone()), best.len());
                        best.push(found);
                    }
                }
            }
        }
    }
    best.sort_by(|a, b| {
        a.strength
            .cmp(&b.strength)
            .then_with(|| js::order(&a.task, &b.task))
    });
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(task: &str, owner: &str, touches: &[(&str, &[&str])]) -> Outline {
        Outline {
            task: task.into(),
            owner: owner.into(),
            touches: touches
                .iter()
                .map(|(repository, paths)| Touch {
                    repository: (*repository).into(),
                    paths: paths.iter().map(|p| (*p).into()).collect(),
                })
                .collect(),
        }
    }

    #[test]
    fn finds_a_shared_file_a_named_folder_a_nearby_folder_and_a_repository() {
        let mine = outline(
            "vat",
            "ana",
            &[("api", &["src/cart/schema.sql", "src/vat/"])],
        );
        let others = [
            outline("carts", "ben", &[("api", &["./src/cart/schema.sql"])]),
            outline("rates", "pam", &[("api", &["src/vat/rates.ts"])]),
            outline("cart-ui", "sofia", &[("api", &["src/cart/view.ts"])]),
            outline("docs", "gus", &[("api", &["README.md"])]),
            outline("web", "ana", &[("web", &["src/cart/schema.sql"])]),
            outline("unknown", "ben", &[("api", &[])]),
            outline("vat", "ana", &[("api", &["src/vat/"])]),
        ];
        let found: Vec<_> = overlaps(&mine, &others, FOLDER_DEPTH)
            .into_iter()
            .map(|o| (o.task, o.strength, o.paths))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "carts".into(),
                    Strength::SameFiles,
                    vec!["src/cart/schema.sql".to_owned()]
                ),
                (
                    "rates".into(),
                    Strength::SameFiles,
                    vec!["src/vat/".to_owned(), "src/vat/rates.ts".to_owned()]
                ),
                (
                    "cart-ui".into(),
                    Strength::SameFolder,
                    vec!["src/cart/".to_owned()]
                ),
                ("unknown".into(), Strength::SameRepository, vec![]),
            ]
        );
    }

    #[test]
    fn keeps_one_overlap_a_task_and_repository_its_strongest_where_it_was_first_found() {
        let mine = outline("vat", "ana", &[("api", &["src/cart/schema.sql"])]);
        // Carts says the repository once with no paths, then the file: the file is what counts.
        let others = [
            outline("first", "pam", &[("api", &["src/cart/view.ts"])]),
            outline(
                "carts",
                "ben",
                &[
                    ("api", &[]),
                    ("api", &["src/cart/schema.sql"]),
                    ("api", &[]),
                ],
            ),
        ];
        let found: Vec<_> = overlaps(&mine, &others, FOLDER_DEPTH)
            .into_iter()
            .map(|o| (o.task, o.strength))
            .collect();
        assert_eq!(
            found,
            [
                ("carts".into(), Strength::SameFiles),
                ("first".into(), Strength::SameFolder),
            ]
        );
    }

    #[test]
    fn cleans_only_a_leading_dot_slash_or_slashes() {
        assert_eq!(clean("./a"), "a");
        assert_eq!(clean("//a"), "a");
        assert_eq!(clean(".//a"), "a");
        assert_eq!(clean(".a"), ".a");
        assert_eq!(clean("../a"), "../a");
        assert_eq!(folder_of("a/b/c.ts", 2), Some("a/b".into()));
        assert_eq!(folder_of("a/b.ts", 2), None);
        assert_eq!(folder_of("a/b/", 2), Some("a/b".into()));
    }
}
