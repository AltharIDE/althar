//! What is said where a worktree's link to its repository is repaired, or can't be (packages/runtime/src/workspace/
//! worktrees/repair.ts): a fact and a way out, in the person's words, with no secret a folder or a branch is named with.

use std::path::Path;

use althar_git::said::{git_line, home_shortened, redacted};
use althar_git::worktree_links::Taken;

/// A worktree's folder, or the copy its reviews read, as its words name it.
#[derive(Clone, Copy, Debug)]
pub struct Linked<'a> {
    pub folder: &'a Path,
    /// Whether it is the copy its reviews read.
    pub copy: bool,
    /// The main checkout of its repository.
    pub root: &'a Path,
    /// The branch its work is on, or will be once it is made.
    pub branch: Option<&'a str>,
    /// The person's home folder, which a path is shortened by.
    pub home: &'a str,
}

/// What a task's thread says of a folder that wasn't repaired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unrepaired {
    pub title: String,
    pub description: String,
}

/// The line across a task's thread when its folders' links are repaired: its folder's, the copy its reviews read's, or
/// both, once.
pub fn repaired_words(folder: bool, copy: bool) -> &'static str {
    match (folder, copy) {
        (true, true) => "Folder link repaired, and its review copy’s",
        (false, true) => "Review copy’s folder link repaired",
        _ => "Folder link repaired",
    }
}

fn stop(text: &str) -> String {
    if text.ends_with(['.', '!', '?', '…']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

impl Linked<'_> {
    /// A path or name as the thread shows it: the home folder shortened, and no secret in it, as a branch or folder may be
    /// named with one.
    pub(super) fn shown(&self, text: &str) -> String {
        redacted(&home_shortened(text, self.home))
    }

    fn way_out(&self) -> String {
        let folder = self.shown(&self.folder.to_string_lossy());
        if self.copy {
            // Nothing of the work is in it, and the next review makes it again.
            return format!(
                "Nothing of the task’s work is in it: remove the folder, {folder}, and Althar makes it again at the next review."
            );
        }
        // Its work is on its branch, the folder left as it is.
        let root = self.shown(&self.root.to_string_lossy());
        match self.branch.map(|branch| self.shown(branch)) {
            None => format!(
                "Its commits are safe in the repository, and the folder is left as it is, uncommitted changes and all. To work in it again, move the folder aside and add it back with git worktree add {folder} in {root}."
            ),
            Some(branch) => format!(
                "Its commits are safe on its branch, {branch}, and the folder is left as it is, uncommitted changes and all. To work in it again, move the folder aside and add it back with git worktree add {folder} {branch} in {root}."
            ),
        }
    }

    /// What the thread says where git couldn't repair a folder's link: the fact, the way out, then what git said.
    pub fn unrepaired(&self, stderr: &str) -> Unrepaired {
        let title = if self.copy {
            "The copy this task’s reviews read lost its link to the repository, and Althar couldn’t restore it."
        } else {
            "This task’s folder lost its link to the repository, and Althar couldn’t restore it."
        };
        let said = stop(&redacted(&git_line(stderr, Some(self.home))));
        Unrepaired {
            title: title.to_owned(),
            description: format!("{} Git said: {said}", self.way_out()),
        }
    }

    /// What it says where the repair would take another's record, so nothing was changed.
    pub fn taken(&self, taken: &Taken) -> Unrepaired {
        let which = if self.copy {
            "The copy this task’s reviews read"
        } else {
            "This task’s folder"
        };
        match taken {
            Taken::Folder(other) => {
                let other = self.shown(&other.to_string_lossy());
                Unrepaired {
                    title: format!(
                        "{which} is linked to another copy, at {other}, so Althar left both as they are."
                    ),
                    description:
                        "If that copy is from an old profile, remove it and restart Althar."
                            .to_owned(),
                }
            }
            Taken::Branch(other) => Unrepaired {
                title: format!(
                    "{which} is linked to another branch in the repository, {}, so Althar left it as it is.",
                    self.shown(other)
                ),
                description: self.way_out(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked<'a>(copy: bool, folder: &'a str, branch: Option<&'a str>) -> Linked<'a> {
        Linked {
            folder: Path::new(folder),
            copy,
            root: Path::new("/r/main"),
            branch,
            home: "/home/me",
        }
    }

    #[test]
    fn gives_a_way_out_with_or_without_a_branch_and_ends_gits_line_once() {
        let said = linked(false, "/home/me/w/task", None).unrepaired("fatal: no.\n");
        assert_eq!(
            said.description,
            "Its commits are safe in the repository, and the folder is left as it is, uncommitted changes and all. To work in it again, move the folder aside and add it back with git worktree add ~/w/task in /r/main. Git said: no."
        );
        let said = linked(true, "/w/.review/task/repo", None).unrepaired("fatal: no\n");
        assert_eq!(
            said,
            Unrepaired {
                title: "The copy this task’s reviews read lost its link to the repository, and Althar couldn’t restore it.".to_owned(),
                description: "Nothing of the task’s work is in it: remove the folder, /w/.review/task/repo, and Althar makes it again at the next review. Git said: no.".to_owned(),
            }
        );
        let copy = linked(true, "/w/.review/task/repo", None);
        let said = copy.taken(&Taken::Branch("althar/other".to_owned()));
        assert_eq!(
            said.title,
            "The copy this task’s reviews read is linked to another branch in the repository, althar/other, so Althar left it as it is."
        );
        assert!(said.description.starts_with("Nothing of the task’s work"));
    }

    #[test]
    fn says_no_secret_a_folder_a_repository_or_a_branch_is_named_with() {
        let token = ["ghp", "abcdefghijklmnopqrstuvwxyz0123456789"].join("_");
        let (folder, branch) = (format!("/work/{token}/app"), format!("althar/{token}"));
        let root = format!("/repos/{token}");
        let one = |copy| Linked {
            root: Path::new(&root),
            ..linked(copy, &folder, Some(&branch))
        };
        let stderr = format!("fatal: not a git repository: {folder}/.git");
        for words in [
            one(false).unrepaired(&stderr),
            one(true).unrepaired("fatal: nope"),
            one(false).taken(&Taken::Folder(format!("/old/{token}/app").into())),
            one(false).taken(&Taken::Branch(format!("other/{token}"))),
        ] {
            let text = format!("{} {}", words.title, words.description);
            assert!(!text.contains(&token), "{text}");
            assert!(text.contains("[redacted]"), "{text}");
        }
    }
}
