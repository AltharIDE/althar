//! Every reader of the crate on bytes at random, and on pieces of what it reads among them: whatever a git, a repository or
//! a person wrote, none panics. What each makes of such text is held to the TypeScript by the vectors.

use std::path::Path;

use althar_git::address::{host_name_of, parse_remote, redact_url};
use althar_git::checkouts::paths_of;
use althar_git::commits::{patch_ids, read_commit};
use althar_git::forks::{Forks, Place, Remote, address_like, fork_said, on_remote};
use althar_git::identity::{configured_in, read_ident};
use althar_git::kept::commits_in;
use althar_git::ref_stamps::{history_whole, ref_stamp};
use althar_git::remotes::{Which, branch_in, branches_after, head_branch, heads_of, remotes_in};
use althar_git::said::{git_line, home_shortened, redacted, subcommand_of};
use althar_git::ssh_hosts::{canonical_host, host_said};
use althar_git::worktree_links::{OnBranch, link_broke, link_of, taken_from};

use crate::support::{folder, write};

/// A small seeded generator (mulberry32): the same cases every run.
struct Seeded(u32);

impl Seeded {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        t ^ (t >> 14)
    }

    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }

    /// Bytes at random, with a piece of what the readers look for now and again.
    fn bytes(&mut self) -> Vec<u8> {
        let mut all = Vec::new();
        for _ in 0..self.below(24) {
            match self.below(3) {
                0 => all.extend_from_slice(PIECES[self.below(PIECES.len())].as_bytes()),
                1 => all.push(self.next().to_le_bytes()[0]),
                _ => {
                    let count = self.below(8);
                    all.extend((0..count).map(|_| self.next().to_le_bytes()[1]));
                }
            }
        }
        all
    }

    /// The same as the runner hands it on: what isn't UTF-8 replaced.
    fn text(&mut self) -> String {
        String::from_utf8_lossy(&self.bytes()).into_owned()
    }
}

const PIECES: [&str; 40] = [
    "\n",
    "\0",
    "\t",
    " ",
    "ref: refs/heads/",
    "refs/heads/main",
    "\tHEAD",
    "gitdir: ",
    "gitdir:",
    "../..",
    "/",
    "tree ",
    "author A <a@b> 1 +0000",
    "committer ",
    "> 1 -0100",
    " <",
    "gpgsig ",
    "\n\n",
    "(fetch)",
    "(push)",
    "origin",
    "https://",
    "ssh://",
    "me:x@",
    "[::1]",
    "%c3",
    ":22/",
    ".git",
    "fatal: ",
    "error: not a git repository: ",
    "Authorization: Basic ",
    "ghp_",
    "eyJ",
    "file:",
    "user.name ",
    "hostname ",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "é",
    "\u{2028}",
    "😀",
];

#[test]
fn no_text_makes_a_reader_panic() {
    let mut random = Seeded(20_261_230);
    let known = Forks::default();
    for _ in 0..20_000 {
        let (text, other) = (random.text(), random.text());
        let words: Vec<String> = other.split(' ').map(str::to_owned).collect();
        let named: Vec<&str> = words.iter().map(String::as_str).collect();
        let _ = (
            host_name_of(&text),
            redact_url(&text),
            canonical_host(&text),
        );
        let _ = (paths_of(&text), patch_ids(&text), read_commit(&text));
        let _ = (heads_of(&text), head_branch(&text));
        let _ = (branch_in(&text, &other), branches_after(&other, &text));
        let _ = (git_line(&text, Some(&other)), home_shortened(&text, &other));
        let _ = (redacted(&text), subcommand_of(&named), link_broke(&text));
        let _ = (
            host_said(&text),
            read_ident(&text),
            on_remote(&text, &named),
        );
        let _ = configured_in(Path::new(&other), &text);
        let _ = commits_in(&named, &named, &text);
        let mut remotes = remotes_in(&text, Which::Fetch);
        remotes.extend(remotes_in(&text, Which::Push));
        remotes.push(Remote {
            name: "origin".to_owned(),
            url: text.clone(),
        });
        let place = Place {
            context: words.clone(),
            scm: true,
        };
        let _ = known.tell_of(&text, &words, Some(None), 1, true);
        let _ = (known.fork_of(&remotes), fork_said(&remotes, None, &place));
        let _ = address_like(&text, &words, &words, &words);
        let _ = parse_remote(&text);
    }
}

#[test]
fn no_file_of_a_repositorys_makes_a_reader_panic() {
    let mut random = Seeded(20_261_231);
    let place = folder();
    let (task, main) = (place.join("task"), place.join("main"));
    for _ in 0..300 {
        for (path, start) in [
            ("task/.git", "gitdir: ../store/worktrees/task\n"),
            ("main/.git", "gitdir: ../store\n"),
            ("store/HEAD", ""),
            ("store/commondir", ""),
            ("store/packed-refs", ""),
            ("store/shallow", ""),
            ("store/worktrees/task/HEAD", ""),
            ("store/worktrees/task/gitdir", ""),
            ("store/worktrees/task/commondir", "../..\n"),
        ] {
            let mut said = random.bytes();
            if random.below(3) > 0 {
                said.splice(0..0, start.bytes());
            }
            write(&place.join(path), said);
        }
        let name = random.text();
        let _ = taken_from(&task, &link_of(&task), &main, &OnBranch::Never);
        for cwd in [&task, &main] {
            let _ = ref_stamp(cwd, &["HEAD", "main", &name]);
            let _ = history_whole(cwd);
        }
    }
}
