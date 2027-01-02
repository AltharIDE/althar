//! Where a request reads and writes: the task's own places, what is outside them, where the person keeps secrets, and the
//! folders a line's `cd`s lead to.

mod folders;
mod secrets;
mod start;
mod wildcard;

pub use folders::cd_target;
pub(crate) use folders::{Folder, Following, walk_folders};
pub use secrets::{SECRET_PLACES, sandbox_secrets, secret_command_reason};
pub(crate) use secrets::{
    command_reason, credential_reason, env_file, env_kept, secret_of, secret_reason,
};
pub(crate) use start::{HOME_WORD, paths_in_word};

use crate::context::{Kept, RuleContext, RuleId};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};
use crate::paths::{Paths, normalize_posix};
use crate::system::{Asked, System};
use start::{HERE_WORD, KNOWN_WORDS, TEMP_WORD};

patterns! {
    /// A part of a word a shell works out only when it runs.
    WORKED_OUT = new(r"[$`]|%\w+%");
    /// What a shell may make of a word besides `*`, `?` and `[…]`, where the rules don't read what it names: braces
    /// (`{a,b}.txt`), escapes, zsh's and extglob's patterns (`(a|b)`, `<1-9>`, `^../../*.ts`, `a#`, `*~x`, `=ls`).
    EXPANDED = new(r"[{}()<>|^#\\]|.~|^=");
}

/// The real path of a place that may not exist yet: its nearest existing folder, with symlinks followed, and the rest.
fn real_from(paths: &Paths, path: &str, follow: impl Fn(&str) -> Option<String>) -> String {
    let mut existing = path;
    let mut rest: Vec<&str> = Vec::new();
    loop {
        if let Some(real) = follow(existing) {
            let parts: Vec<&str> = std::iter::once(real.as_str())
                .chain(rest.into_iter().rev())
                .collect();
            return paths.resolve(&parts);
        }
        let parent = paths.dirname(existing);
        if parent == existing {
            return path.to_owned();
        }
        let name = js::from(existing, parent.len());
        rest.push(name.strip_prefix(['/', '\\']).unwrap_or(name));
        existing = parent;
    }
}

/// Whether a path is a folder or in it.
pub(crate) fn within(paths: &Paths, root: &str, path: &str) -> bool {
    let inner = paths.relative(root, path);
    inner.is_empty() || (!climbs(paths, &inner) && !paths.is_absolute(&inner))
}

/// Whether a relative path leaves the folder it is from.
fn climbs(paths: &Paths, inner: &str) -> bool {
    inner
        .strip_prefix("..")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(paths.separator()))
}

/// Whether a word is worked out only when the command runs, whatever temp folder the agent has: `$DIR`, `"$(git
/// rev-parse --show-toplevel)/dist"`, `%APP%`.
fn is_worked_out(word: &str) -> bool {
    WORKED_OUT.test(&KNOWN_WORDS.without(&HOME_WORD.without(word)))
}

/// Whether a path that starts with the temp folder's name climbs out of it: `$TMPDIR/../notes.md`.
fn leaves_temp(word: &str) -> bool {
    let Some(start) = TEMP_WORD.start_of(word) else {
        return false;
    };
    let rest = js::from(word, start.length).replace('\\', "/");
    let inner = normalize_posix(&format!(".{rest}"));
    inner == ".." || inner.starts_with("../")
}

/// Whether a word is worked out only when the command runs, or, as no temp folder is known, climbs out of the temp folder.
pub(crate) fn unsettled_anywhere(word: &str) -> bool {
    leaves_temp(word) || is_worked_out(word)
}

/// The task's own places, as they are when a request is made.
pub(crate) struct Places<'a> {
    pub asked: &'a Asked<'a>,
    pub system: System,
    pub worktrees: Vec<String>,
    /// The person's own checkouts among them (`RuleContext`'s `shared`).
    pub shared: Vec<String>,
    pub scratch: Vec<String>,
    /// The folder `$TMPDIR` names in the agent's commands, where the rules know it (`RuleContext`'s `temp`).
    pub temp: Option<String>,
}

impl<'a> Places<'a> {
    pub fn of(context: &RuleContext, asked: &'a Asked<'a>) -> Self {
        let system = asked
            .machine
            .system(context.platform, context.home.as_deref());
        let mut places = Self {
            asked,
            system,
            worktrees: Vec::new(),
            shared: Vec::new(),
            scratch: Vec::new(),
            temp: None,
        };
        // On Windows the null device too, as Git Bash names it, where agents' commands run: `2>/dev/null` writes nothing.
        let scratch = context.scratch.clone().unwrap_or_else(|| {
            let others: &[&str] = if places.system.windows {
                &["/dev/null"]
            } else {
                &["/tmp", "/dev/null", "/dev/stdout", "/dev/stderr"]
            };
            std::iter::once(asked.machine.temp.as_str())
                .chain(others.iter().copied())
                .map(str::to_owned)
                .collect()
        });
        let real = |path: &String| places.real(path);
        let scratch: Vec<String> = scratch.iter().map(real).collect();
        let temp = context.temp.as_ref().map(real);
        let worktrees = context
            .worktrees
            .as_deref()
            .unwrap_or(std::slice::from_ref(&context.worktree));
        let worktrees: Vec<String> = worktrees
            .iter()
            .map(real)
            .chain(places.canvases(context.canvases.as_deref()))
            .collect();
        let shared = context.shared.iter().map(real).collect();
        places.scratch = scratch.into_iter().chain(temp.clone()).collect();
        places.temp = temp;
        places.worktrees = worktrees;
        places.shared = shared;
        places
    }

    /// The task's canvases' folder as one of its own, where it is where it says: a link at `.althar` or
    /// `.althar/canvases` that leads elsewhere would make wherever it leads the task's own, so the folder is then read as
    /// outside, as any is. Read at each request, as a link may come after the session starts; and it is the very path
    /// read that it takes, real already, not one read again, which a link made in between could send elsewhere.
    fn canvases(&self, canvases: Option<&str>) -> Option<String> {
        let canvases = canvases?;
        let paths = &self.system.paths;
        let holder = paths.dirname(paths.dirname(canvases));
        let found = self.real(canvases);
        let inner = paths.relative(holder, canvases);
        (found == paths.join(&[&self.real(holder), &inner])).then_some(found)
    }

    /// A path of the task's with its links followed, where something is there.
    pub fn followed(&self, path: &str) -> Option<String> {
        self.asked.disk(path)?.task_path(path)
    }

    /// The real path of a place that may not exist yet.
    pub fn real(&self, path: &str) -> String {
        real_from(&self.system.paths, path, |path| self.followed(path))
    }

    /// Whether something is at a path.
    pub fn exists(&self, path: &str) -> bool {
        self.followed(path).is_some()
    }

    /// Whether a path is a folder that's there.
    pub fn is_folder(&self, path: &str) -> bool {
        self.followed(path)
            .is_some_and(|real| self.asked.machine.disk.is_folder(&real))
    }

    /// The names in a folder that's there; none where it isn't.
    fn names(&self, path: &str) -> Vec<String> {
        self.followed(path)
            .map_or_else(Vec::new, |real| self.asked.machine.disk.names(&real))
    }

    /// The root of the disk the person's home folder is on: the worst a place the rules can't tell could be.
    pub fn root(&self) -> &str {
        self.system.paths.root(&self.system.home)
    }

    /// Where a path a command names really is, from the folder the command runs in: with the home folder, the temp folder
    /// and `$PWD` written out, so `cp $TMPDIR/x ./y` reads as `cp /…/x ./y`. Where the rules don't know the agent's temp
    /// folder, a path in it is read as in Althar's: what is in any temp folder is the task's own, whichever it is; one
    /// that climbs out of it is worked out only when the command runs (`unsettled`).
    pub fn locate(&self, cwd: &str, path: &str) -> String {
        let written = HERE_WORD.replaced(&HOME_WORD.replaced(path, &self.system.home), cwd);
        let written = match (
            TEMP_WORD.start_of(&written),
            self.temp.as_ref().or(self.scratch.first()),
        ) {
            (Some(start), Some(temp)) => format!("{temp}{}", js::from(&written, start.length)),
            _ => written,
        };
        self.real(&self.system.paths.resolve(&[cwd, &written]))
    }

    /// Whether a real path is in none of the task's own places.
    pub fn outside(&self, path: &str) -> bool {
        let paths = &self.system.paths;
        !self
            .worktrees
            .iter()
            .chain(&self.scratch)
            .any(|root| within(paths, root, path))
    }

    /// Whether a path a command names is outside, from the folder it runs in.
    pub fn leads_outside(&self, cwd: &str, path: &str) -> bool {
        self.outside(&self.locate(cwd, path))
    }

    /// The git checkout an existing file outside the task is in: the person's own, another task's. What isn't committed
    /// there is nowhere else, so changing it could throw that away. None for a file that isn't there yet.
    pub fn checkout_of(&self, path: &str) -> Option<String> {
        let paths = &self.system.paths;
        if !self.exists(path) {
            return None;
        }
        // A folder of its own may be the checkout: copying a folder over `~/code/app`.
        let mut folder = if self.is_folder(path) {
            path
        } else {
            paths.dirname(path)
        };
        loop {
            if self.exists(&paths.join(&[folder, ".git"])) {
                return Some(folder.to_owned());
            }
            let parent = paths.dirname(folder);
            if parent == folder {
                return None;
            }
            folder = parent;
        }
    }

    /// Whether what a command names is surely not there now: it isn't, while its folder is; or, named relatively from a
    /// folder the rules guess the shell is in (`guessed`), nor is its folder, as where the shell is elsewhere (its folder
    /// holds from one command to the next) or a `cd` they followed leads nowhere. With a wildcard in its name, nothing in
    /// its folder matches it; with one before, the folder before it is named from there and isn't there. Never what the
    /// shell could expand otherwise (`EXPANDED`).
    pub fn missing(&self, word: &str, path: &str, guessed: bool) -> bool {
        if EXPANDED.test(&HOME_WORD.without(word)) {
            return false;
        }
        let paths = &self.system.paths;
        let relative = guessed && is_relative(paths, word);
        let folder = paths.dirname(path);
        if !wildcard::is_wild(path) {
            return !self.exists(path) && (relative || self.exists(folder));
        }
        if wildcard::is_wild(folder) {
            let before = path
                .split(['/', '\\'])
                .take_while(|part| !wildcard::is_wild(part))
                .collect::<Vec<_>>()
                .join(paths.separator());
            let before = if before.is_empty() {
                paths.separator()
            } else {
                &before
            };
            return relative && !self.exists(before);
        }
        if !self.exists(folder) {
            return relative;
        }
        wildcard::Wildcard::read(paths.basename(path), &self.asked.effort).is_some_and(|wild| {
            self.is_folder(folder)
                && !self
                    .names(folder)
                    .iter()
                    .any(|name| wild.matches(name, &self.asked.effort))
        })
    }

    /// Whether a word is worked out only when the command runs; and, where the rules don't know the agent's temp folder, a
    /// path climbing out of it.
    pub fn unsettled(&self, word: &str) -> bool {
        (self.temp.is_none() && leaves_temp(word)) || is_worked_out(word)
    }
}

/// Whether a path is read from the folder a command runs in: it names neither the home folder, the temp folder nor a root.
fn is_relative(paths: &Paths, word: &str) -> bool {
    !paths.is_absolute(&TEMP_WORD.replaced(&HOME_WORD.replaced(word, "/"), "/"))
}

pub(crate) fn changes_checkout(path: &str) -> Kept {
    Kept::new(
        format!(
            "Changing {path}, in another checkout, always asks: what isn't committed there is nowhere else."
        ),
        RuleId::Outside,
    )
    .lasting()
}

/// What `Effort` counts for one more folder a line could be in.
fn spend_folders(effort: &Effort, folders: usize) -> bool {
    effort.spend(folders.saturating_mul(64))
}
