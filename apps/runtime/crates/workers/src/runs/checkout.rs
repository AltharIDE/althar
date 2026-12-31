//! What the workspace sends a worker of a task's repository, and what of it may be sent (packages/worker-protocol/src/agentRuns/
//! agentCheckout.ts): a git bundle at a commit, with where the worker fetches the rest itself.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use althar_rt_reach::encoded::is_hex;
use bytes::Bytes;
use futures_util::stream::BoxStream;

use crate::protocol::wire;

/// The most a worker that keeps no history takes in one send: its whole bundle.
pub const MOST_BUNDLE: u64 = 128 * 1024 * 1024;
/// All of a repository set's sends together, to a worker that keeps no history.
pub const MOST_SET: u64 = 2 * MOST_BUNDLE;
/// The most a worker that keeps each project's history takes in one send, as the protocol's 32-bit size allows. Only its first
/// send for a project carries the history; later ones carry what its copy lacks.
pub const MOST_HISTORY: u64 = u32::MAX as u64;
/// The most commits a workspace names as holding as it asks for a checkpoint (apps/worker's `MOST_HELD`).
pub const MOST_HELD: usize = 64;
/// The most commits a workspace names it has of a kept folder's work (apps/worker's `KNOWN_MOST`).
pub const KNOWN_MOST: usize = 16;
/// The most a task's folder says it has set aside, for each of its repositories (apps/worker's `SET_ASIDE_MOST`).
pub const SET_ASIDE_MOST: usize = 16;
/// The most commits a send names as what it builds on.
const MOST_REMOTE_HAVE: usize = 64;
/// The most repositories a set has.
pub const MOST_REPOSITORIES: usize = 8;
/// How long a worker may take to fetch a repository from its code host before it takes its send in: a minute more than it gives a
/// repository's whole fetch (apps/worker's agent_remote.rs), so a large project's first fetch never times its start out.
const REMOTE_FETCH: Duration = Duration::from_mins(61);

/// A git object's id.
pub fn is_object_id(text: &str) -> bool {
    is_hex(text, 40) || is_hex(text, 64)
}

/// A size for the person: 12 KB, 3.4 MB, 81 MB, 1.2 GB.
pub fn size_words(bytes: u64) -> String {
    let units = [(1_u32 << 30, "GB"), (1 << 20, "MB"), (1 << 10, "KB")];
    let Some((size, unit)) = units
        .into_iter()
        .find(|(size, _)| bytes >= u64::from(*size))
    else {
        return format!("{bytes} bytes");
    };
    #[allow(clippy::cast_precision_loss, reason = "a size to read")]
    let value = bytes as f64 / f64::from(size);
    if value < 10.0 {
        // Half up, as JavaScript rounds; one decimal, but none where it would be 0.
        let tenths = (value * 10.0).round() / 10.0;
        return format!("{tenths} {unit}");
    }
    format!("{} {unit}", (value + 0.5).floor())
}

/// A send's bytes, read as they go: each asking reads them from the start.
pub type Contents = Arc<dyn Fn() -> BoxStream<'static, io::Result<Bytes>> + Send + Sync>;

/// A repository's code host, as a worker fetches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub url: String,
    /// The commits of it the bundle builds on, each one the host has.
    pub have: Vec<String>,
    /// The sign-in the workspace lends for this fetch alone, as git sends it (`http.extraHeader`). None where it has none to
    /// lend: the worker fetches with its own.
    pub header: Option<String>,
}

/// A send of a task's repository.
#[derive(Clone)]
pub struct Checkout {
    pub size: u64,
    pub sha256: [u8; 32],
    pub head: String,
    /// The commit of the files it carries, which the worker keeps in its copy of the history as it takes it in.
    pub basis: Option<String>,
    /// The commit, in the bundle, whose tree is what the workspace has staged: staged on the worker too.
    pub staged: Option<String>,
    /// Where the worker fetches the repository from first. With it, a send of nothing is the checkout at `head`.
    pub remote: Option<Remote>,
    /// For a task's folder its worker keeps: the commits the workspace has of what it may be at there. A kept folder at none of
    /// them has what it holds set aside before it is brought to the send, never overwritten.
    pub known: Option<Vec<String>>,
    pub contents: Contents,
}

impl std::fmt::Debug for Checkout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checkout")
            .field("size", &self.size)
            .field("head", &self.head)
            .finish_non_exhaustive()
    }
}

/// A repository of a set, sent to its folder there.
#[derive(Clone, Debug)]
pub struct Repository {
    pub folder_id: String,
    pub directory: String,
    pub checkout: Checkout,
}

/// Of the commits a workspace holds, those it names as it asks a worker for a checkpoint against `base_head`: the worker leaves
/// them and their history out of the commits it sends.
pub fn held_for(holds: &[String], base_head: &str) -> Vec<String> {
    let mut held: Vec<String> = Vec::new();
    for commit in holds {
        let is_its = is_object_id(commit) && commit.len() == base_head.len();
        if is_its && !held.contains(commit) {
            held.push(commit.clone());
        }
        if held.len() == MOST_HELD {
            break;
        }
    }
    held
}

/// Whether a checkpoint's commits agree with its head: none where its head is its base's, and some where it's new, but where the
/// workspace named commits it holds, one of which the head may be, or be in the history of.
pub(crate) fn commits_agree(head: &str, base_head: &str, commits: u32, holds: bool) -> bool {
    if head == base_head {
        commits == 0
    } else {
        commits > 0 || holds
    }
}

/// A header the workspace lends a worker's git: one line, `Name: value`, no longer than any host's token needs.
pub fn is_remote_header(header: &str) -> bool {
    let name = |name: &str| {
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    header.encode_utf16().count() <= 8192
        && !header.contains(['\r', '\n', '\0'])
        && header
            .split_once(':')
            .is_some_and(|(before, _)| name(before))
}

/// An address a worker may fetch from: HTTPS or SSH (or a folder of its own, `file://`, as tests use), never a credential in it, a
/// line break or an option.
pub fn is_remote_url(url: &str) -> bool {
    let after = |scheme: &str| url.strip_prefix(scheme);
    // A host, and a path after it.
    let has_path = |rest: &str| rest.find('/').is_some_and(|at| at > 0);
    let https = after("https://").is_some_and(|rest| {
        has_path(rest) && !rest.split('/').next().unwrap_or_default().contains('@')
    });
    let scp = || {
        let Some((user, rest)) = url.split_once('@') else {
            return false;
        };
        let Some((host, path)) = rest.split_once(':') else {
            return false;
        };
        let plain = |text: &str, also: &[u8]| {
            !text.is_empty()
                && text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || also.contains(&b))
        };
        plain(user, b"._-") && plain(host, b".-") && !path.is_empty() && !path.starts_with('/')
    };
    !url.is_empty()
        && url.encode_utf16().count() <= 2048
        && !url.contains(|c: char| althar_kit::js::is_space(c) || c == '\0')
        && !url.starts_with('-')
        && (https || url.starts_with("file:///") || after("ssh://").is_some_and(has_path) || scp())
}

/// A branch a worker pushes a task to: a name git takes as one, and no option.
pub fn is_branch_name(branch: &str) -> bool {
    !branch.is_empty()
        && branch.encode_utf16().count() <= 255
        && !branch.starts_with(['-', '/', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.ends_with(".lock")
        && !["..", "//", "@{", "/."]
            .iter()
            .any(|within| branch.contains(within))
        && !branch.contains(|c: char| {
            c <= ' ' || matches!(c, '\u{7f}' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        })
}

/// What one send to a worker may be: whole and small for one that keeps no history, up to 4 GiB for one that does.
pub fn send_limit(keeps_history: bool) -> u64 {
    if keeps_history {
        MOST_HISTORY
    } else {
        MOST_BUNDLE
    }
}

/// How much longer a send of `bytes` may take than a small one: as at 256 KiB a second, a slow link's pace.
pub(crate) fn transfer_time(bytes: u64) -> Duration {
    Duration::from_secs(bytes.div_ceil(256 * 1024))
}

/// How long the fetches of a start's repositories may take, one after another: none where none fetches.
pub(crate) fn fetch_time<'a>(checkouts: impl IntoIterator<Item = &'a Checkout>) -> Duration {
    let fetches = checkouts.into_iter().filter(|one| one.remote.is_some());
    REMOTE_FETCH.saturating_mul(u32::try_from(fetches.count()).unwrap_or(u32::MAX))
}

impl Checkout {
    /// Whether it may go to a worker that takes at most `most` in one send.
    pub(crate) fn is_whole(&self, most: u64) -> bool {
        let remote = self.remote.as_ref();
        // Nothing to send only where the worker fetches it all from the host.
        (self.size > 0 || remote.is_some())
            && remote.is_none_or(Remote::is_whole)
            && self.size <= most
            && is_object_id(&self.head)
            && self.known.as_ref().is_none_or(|known| {
                known.len() <= KNOWN_MOST && known.iter().all(|one| is_object_id(one))
            })
    }

    /// As the message of its start says it.
    pub(crate) fn source(&self) -> wire::AgentWorkspaceSource {
        wire::AgentWorkspaceSource {
            size: u32::try_from(self.size).unwrap_or(u32::MAX),
            sha256: self.sha256.to_vec(),
            head: self.head.clone(),
            index: self.staged.clone().unwrap_or_default(),
            remote: self
                .remote
                .as_ref()
                .map(|remote| wire::AgentRepositoryRemote {
                    url: remote.url.clone(),
                    have: remote.have.clone(),
                    header: remote.header.clone().unwrap_or_default(),
                }),
            known: self.known.clone().unwrap_or_default(),
        }
    }
}

impl Remote {
    fn is_whole(&self) -> bool {
        is_remote_url(&self.url)
            && self.have.len() <= MOST_REMOTE_HAVE
            && self.have.iter().all(|commit| is_object_id(commit))
            && self.header.as_deref().is_none_or(is_remote_header)
    }
}

/// A repository's folder in a set's.
pub fn is_repository_folder(name: &str) -> bool {
    let starts = name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
    let is_of = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b);
    starts && name.len() <= 64 && name.bytes().all(is_of)
}

/// Whether a set of repositories may go together, `primary` its task's own folder.
pub(crate) fn is_whole_set(entries: &[Repository], primary: &str, keeps_history: bool) -> bool {
    let distinct = |of: fn(&Repository) -> &str| {
        let all: std::collections::HashSet<_> = entries.iter().map(of).collect();
        all.len() == entries.len()
    };
    let together: u64 = entries.iter().map(|one| one.checkout.size).sum();
    (2..=MOST_REPOSITORIES).contains(&entries.len())
        && entries.iter().any(|one| one.folder_id == primary)
        && distinct(|one| &one.folder_id)
        && distinct(|one| &one.directory)
        && entries.iter().all(|one| {
            crate::is_protocol_id(&one.folder_id, "ws_")
                && is_repository_folder(&one.directory)
                && one.checkout.is_whole(send_limit(keeps_history))
        })
        && (keeps_history || together <= MOST_SET)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_said_as_a_person_reads_it() {
        for (bytes, said) in [
            (0, "0 bytes"),
            (1023, "1023 bytes"),
            (1024, "1 KB"),
            (12_300, "12 KB"),
            (3_565_158, "3.4 MB"),
            (84_934_656, "81 MB"),
            (1_288_490_189, "1.2 GB"),
            (10_736_344, "10 MB"),
        ] {
            assert_eq!(size_words(bytes), said, "{bytes}");
        }
    }

    #[test]
    fn a_worker_fetches_only_from_an_address_with_no_sign_in_in_it() {
        for url in [
            "https://github.com/a/b.git",
            "https://host:8443/a",
            "https://host/a@b",
            "ssh://git@host/a",
            "git@github.com:a/b.git",
            "file:///tmp/a",
        ] {
            assert!(is_remote_url(url), "{url}");
        }
        for url in [
            "",
            "https://me:it@host/a",
            "https://me@host/a",
            "https:///a",
            "https://host",
            "http://host/a",
            "git@host:/a",
            "git@host:",
            "--upload-pack=a",
            "https://host/a b",
            "https://host/a\nb",
            "file://host/a",
            "a b@host:c",
        ] {
            assert!(!is_remote_url(url), "{url}");
        }
        assert!(is_remote_header("Authorization: Basic made-up-for-a-test"));
        for header in [
            "",
            "Authorization",
            ": a",
            "A b: c",
            "A: b\r\nC: d",
            "A: \0",
        ] {
            assert!(!is_remote_header(header), "{header}");
        }
    }

    #[test]
    fn a_branch_is_a_name_git_takes_and_no_option() {
        assert!(is_branch_name("althar/a-task") && is_branch_name("ágak/egy"));
        for branch in [
            "", "-f", "/a", ".a", "a/", "a.", "a.lock", "a..b", "a//b", "a@{b", "a/.b", "a b",
            "a~", "a^", "a:b", "a?", "a*", "a[", "a\\b", "a\u{7f}",
        ] {
            assert!(!is_branch_name(branch), "{branch}");
        }
    }

    #[test]
    fn the_commits_held_are_named_once_of_the_bases_kind_and_only_so_many() {
        let base = "a".repeat(40);
        let mut holds = vec![base.clone(), base.clone(), "b".repeat(64), "no".to_owned()];
        assert_eq!(held_for(&holds, &base), std::slice::from_ref(&base));
        holds.extend((0..100).map(|one| format!("{one:040x}")));
        assert_eq!(held_for(&holds, &base).len(), MOST_HELD);
        let other = "b".repeat(40);
        assert!(commits_agree(&base, &base, 0, true) && !commits_agree(&base, &base, 1, true));
        assert!(commits_agree(&other, &base, 1, false) && commits_agree(&other, &base, 0, true));
        assert!(!commits_agree(&other, &base, 0, false));
    }
}
