//! A fork, as its host says, else as its clone's remotes say (packages/runtime/src/kit/git/forks.ts, DEV-171). Its own
//! remote is `origin`. With a host connected there, Althar asks it whether that repository is a fork and which repository
//! it was forked from, and finds that one among the clone's remotes by its address, whatever it is called: `upstream`,
//! `base`, `parent`, its owner's name. Where none has it, the fork is still one, its parent not among the remotes, which the
//! repository's settings offer to add. Without an answer from a host, the convention git hosts teach stays: an `upstream`
//! beside `origin`, on the same host, naming another repository. Remotes are only read here, never renamed or removed.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::address::{RemoteRef, parse_remote};
use crate::js;
use crate::runner::Git;

/// How long a host's answer stands before it is asked again: a fork's parent hardly ever changes.
pub const PARENT_KEPT: Duration = Duration::from_secs(60 * 60);

/// A remote of the clone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    /// Its name.
    pub name: String,
    /// Its URL.
    pub url: String,
}

/// The fork's own remote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// Its address.
    pub url: String,
    /// Its path on its host (you/meridian-web).
    pub path: Vec<String>,
    /// Its name in the clone: `origin`.
    pub remote: String,
}

/// The repository a fork was forked from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    /// Its address; the one to add it by, in the form `origin`'s is written, where no remote has it.
    pub url: String,
    /// Its path on its host.
    pub path: Vec<String>,
    /// The remote of the clone that has it, by whatever name; none where none does.
    pub remote: Option<String>,
}

/// Who said a repository is a fork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Its host.
    Host,
    /// Its remotes' names alone.
    Names,
}

/// A fork: its own remote, and the repository it was forked from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fork {
    /// The fork's remote.
    pub fork: Own,
    /// The repository it was forked from.
    pub upstream: Upstream,
    /// Who said it is a fork.
    pub by: By,
}

/// A repository a host named: its path there, and the addresses it gives to clone it by, where it gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// Its path there.
    pub path: Vec<String>,
    /// The addresses the host gives for it.
    pub addresses: Vec<String>,
}

/// The repository a host said another was forked from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parent {
    /// Its place.
    pub named: Named,
    /// For a fork of a fork, the one at the root of its forks (GitHub's `source`), where the host says one.
    pub source: Option<Named>,
}

/// Where a host's paths for repositories sit in its addresses, as its answer for `origin` told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// What the server puts in front of them in `origin`'s address: nothing on GitHub, a server's own path where it is
    /// under one.
    pub context: Vec<String>,
    /// Whether the host's HTTPS addresses have `scm/` in front of what its SSH ones have, as Bitbucket Data Center's do.
    pub scm: bool,
}

/// What a host said of a repository, and when, by the clock, in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// When it said so.
    pub at: i64,
    /// The one it was forked from; none for no fork.
    pub parent: Option<Parent>,
    /// What the server puts in front of a repository's path in the address it was asked by.
    pub place: Place,
}

/// A repository's place, the same however its address is written: host and path, in lower case.
fn key_of(place: &RemoteRef) -> String {
    format!("{}/{}", place.host, place.path.join("/")).to_lowercase()
}

fn same_path(a: &[String], b: &[String]) -> bool {
    a.join("/").to_lowercase() == b.join("/").to_lowercase()
}

/// Whether a remote's path is a host's path for a repository, with exactly what the server puts in front of a repository's
/// path there, so `archive/group/repo` is never `group/repo`; on Bitbucket Data Center, with its `scm/` or without, as its
/// HTTPS and SSH addresses differ, and on no other host, where `scm/group/repo` is a repository of its own.
fn path_is(remote: &[String], host: &[String], place: &Place) -> bool {
    let after = |before: &[String]| same_path(remote, &[before, host].concat());
    if !place.scm {
        return after(&place.context);
    }
    let bare = match place.context.split_last() {
        Some((last, rest)) if last.to_lowercase() == "scm" => rest,
        _ => &place.context,
    };
    after(bare) || after(&[bare, &["scm".to_owned()]].concat())
}

/// Whether an address is SSH's, `git@host:path` or `ssh://`, which never has a server's own path or Data Center's `scm/` in
/// it.
fn is_ssh(url: &str) -> bool {
    js::after_any_case(js::trim(url), "ssh://").is_some() || !url.contains("://")
}

/// Whether a remote of the clone is a repository a host named: at one of the addresses the host gave for it, or, on
/// `origin`'s host, at its path as the host's addresses are written there (`place`); an SSH remote at its path alone, as SSH
/// addresses have nothing in front of it, though `origin`'s HTTPS one has the server's own path.
fn is_at(remote: &Remote, named: &Named, host: &str, place: &Place) -> bool {
    let Some(at) = parse_remote(&remote.url) else {
        return false;
    };
    let key = key_of(&at);
    let given = |address: &String| parse_remote(address).is_some_and(|place| key_of(&place) == key);
    named.addresses.iter().any(given)
        || at.host == host
            && (path_is(&at.path, &named.path, place)
                || is_ssh(&remote.url) && same_path(&at.path, &named.path))
}

/// What a host's answer says of a fork, to tell whether a later one says otherwise: its parent, and its root.
fn saying(parent: Option<&Parent>) -> Option<String> {
    let parent = parent?;
    let source = parent.source.as_ref().map(|source| source.path.join("/"));
    let said = format!(
        "{} {}",
        parent.named.path.join("/"),
        source.unwrap_or_default()
    );
    Some(said.to_lowercase())
}

/// What hosts last said of each repository they were asked about, by its place, and when: kept for the whole of this run
/// of Althar, so a fork is known as one in every place that reads its remotes, connected or not at that moment, and the
/// host is asked again only after `PARENT_KEPT`. A runtime has one, its git's, where every reader of remotes reaches it.
#[derive(Default)]
pub struct Forks(Mutex<HashMap<String, Told>>);

impl Forks {
    fn told(&self) -> MutexGuard<'_, HashMap<String, Told>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a host said of the repository at a remote's address, and when; none where none was asked, or none answered.
    pub fn told_of(&self, url: &str) -> Option<Told> {
        self.told().get(&key_of(&parse_remote(url)?)).cloned()
    }

    /// Keeps what a host said of the repository at an address: the one it was forked from, or that it is no fork; `place`,
    /// where its paths sit in that address.
    pub fn tell(&self, url: &str, parent: Option<Parent>, at: i64, place: Place) {
        if let Some(named) = parse_remote(url) {
            self.told()
                .insert(key_of(&named), Told { at, parent, place });
        }
    }

    /// Keeps what a host said of a repository it read, at `path` there, where it said whether it is a fork, as said of the
    /// remote at `url`: only where that remote is that repository, as a read of another (the one a fork came from) says
    /// nothing of it. `scm` is whether the host's HTTPS addresses have `scm/` in front (its adapter says). Whether it says
    /// otherwise than before.
    pub fn tell_of(
        &self,
        url: &str,
        path: &[String],
        parent: Option<Option<Parent>>,
        at: i64,
        scm: bool,
    ) -> bool {
        let (Some(parent), Some(named)) = (parent, parse_remote(url)) else {
            return false;
        };
        // How `origin`'s address is matched to what its own host says of it, which tells what the server puts in front of
        // a repository's path there (its own path, Bitbucket Data Center's `scm/`).
        let Some((context, ends)) = named
            .path
            .len()
            .checked_sub(path.len())
            .and_then(|before| named.path.split_at_checked(before))
        else {
            return false;
        };
        if !same_path(ends, path) {
            return false;
        }
        let now = saying(parent.as_ref());
        let place = Place {
            context: context.to_vec(),
            scm,
        };
        let was = self
            .told()
            .insert(key_of(&named), Told { at, parent, place });
        was.is_none_or(|was| saying(was.parent.as_ref()) != now)
    }

    /// The fork a repository's remotes make it, or none, by what its host last said of it here.
    pub fn fork_of(&self, remotes: &[Remote]) -> Option<Fork> {
        let kept = origin_of(remotes).and_then(|origin| self.told_of(&origin.url));
        match kept {
            Some(told) => fork_said(remotes, told.parent.as_ref(), &told.place),
            None => fork_said(remotes, None, &Place::default()),
        }
    }
}

impl Git {
    /// What hosts said of the repositories this runtime works on: which are forks, and of which.
    pub fn forks(&self) -> &Forks {
        &self.shared.forks
    }
}

fn origin_of(remotes: &[Remote]) -> Option<&Remote> {
    remotes.iter().find(|remote| remote.name == "origin")
}

/// An address for a repository on the same host, written as `like` is (SSH or HTTPS, with `.git` or not): `like`'s
/// repository, `own`, its path less what the server puts in front of it (`context`), swapped for `path`, so what is in front
/// stays (Bitbucket Data Center's `scm/`, a server's own path), however deep either repository's namespace.
pub fn address_like(
    like: &str,
    path: &[String],
    own: &[String],
    context: &[String],
) -> Option<String> {
    let written = own.get(context.len()..).unwrap_or_default().join("/");
    let lower = like.to_lowercase();
    let at = lower.rfind(&written.to_lowercase())?;
    if written.is_empty() {
        return None;
    }
    let at = js::length(lower.get(..at)?);
    Some(format!(
        "{}{}{}",
        js::slice_to(like, at),
        path.join("/"),
        js::slice_from(like, at + js::length(&written))
    ))
}

/// The fork a repository's remotes make it, or none, by what its host said of `origin`'s repository: its parent; none where
/// no host said, or it said it is no fork. A host's parent is found among the remotes by address, `upstream` first where
/// several have it; where none has it, the root of its forks, where the host said one (a fork of a fork, whose `upstream` is
/// often the root). Where none has either and the host can't say the root (GitLab, Bitbucket), an `upstream` on the same
/// host naming another repository is the parent as the names say, as it always was: the root of a fork of a fork, or the
/// repository a mirror its fork was made from mirrors. Where the host said the root (GitHub), one that is neither isn't. A
/// host saying it is no fork leaves the remotes' names to say too, so a clone with an `upstream` is read as it always was.
/// `place` is where the host's paths sit in its addresses, as its answer told it, else as on GitHub.
pub fn fork_said(remotes: &[Remote], parent: Option<&Parent>, place: &Place) -> Option<Fork> {
    let origin = origin_of(remotes)?;
    let own = parse_remote(&origin.url)?;
    let named = by_names(remotes, origin, &own);
    let bare = own.path.get(place.context.len()..).unwrap_or_default();
    let Some(parent) = parent.filter(|parent| !same_path(&parent.named.path, bare)) else {
        return named;
    };
    let by_host = |url: String, path: &[String], remote: Option<String>| {
        Some(Fork {
            fork: own_remote(origin, &own),
            upstream: Upstream {
                url,
                path: path.to_vec(),
                remote,
            },
            by: By::Host,
        })
    };
    let having = |repository: &Named| {
        let at: Vec<&Remote> = remotes
            .iter()
            .filter(|remote| remote.name != "origin" && is_at(remote, repository, &own.host, place))
            .collect();
        at.iter()
            .find(|remote| remote.name == "upstream")
            .or(at.first())
            .copied()
    };
    for repository in std::iter::once(&parent.named).chain(&parent.source) {
        if let Some(there) = having(repository) {
            return by_host(
                there.url.clone(),
                &repository.path,
                Some(there.name.clone()),
            );
        }
    }
    // Where the host can't say the root of its forks, an `upstream` that is neither may be it: the names say, as they
    // always did.
    if named.is_some() && parent.source.is_none() {
        return named;
    }
    // Its addresses as the host gives them, the one written as origin's is (SSH or HTTPS) first, else one made like
    // origin's.
    let given = &parent.named.addresses;
    let url = given
        .iter()
        .find(|address| is_ssh(address) == is_ssh(&origin.url))
        .cloned()
        .or_else(|| address_like(&origin.url, &parent.named.path, &own.path, &place.context))
        .or_else(|| given.first().cloned())
        .unwrap_or_else(|| {
            let path = [&place.context[..], &parent.named.path].concat();
            format!("https://{}/{}.git", own.host, path.join("/"))
        });
    by_host(url, &parent.named.path, None)
}

fn own_remote(origin: &Remote, own: &RemoteRef) -> Own {
    Own {
        url: origin.url.clone(),
        path: own.path.clone(),
        remote: "origin".to_owned(),
    }
}

/// The fork the remotes' names make: an `upstream` beside `origin`, on the same host, naming another repository.
fn by_names(remotes: &[Remote], origin: &Remote, own: &RemoteRef) -> Option<Fork> {
    let upstream = remotes.iter().find(|remote| remote.name == "upstream")?;
    let from = parse_remote(&upstream.url)?;
    if own.host != from.host || same_path(&own.path, &from.path) {
        return None;
    }
    Some(Fork {
        fork: own_remote(origin, own),
        upstream: Upstream {
            url: upstream.url.clone(),
            path: from.path,
            remote: Some("upstream".to_owned()),
        },
        by: By::Names,
    })
}

/// The remote of the clone a fork's parent is on, where it is among them: what fetching, starting from and merging from it
/// go by.
pub fn parent_remote(fork: Option<&Fork>) -> Option<&str> {
    fork?.upstream.remote.as_deref()
}

/// Where a repository's work goes, best first: its `origin` as its clone has it now, then the rest it was added with. `git
/// remote -v` lists remotes by name, so a clone whose remotes were renamed by hand, the repository it was forked from as
/// `origin` and the fork as `fork`, would otherwise have the fork first; it is no fork Althar can tell, and its work goes to
/// `origin`.
pub fn work_remotes(remotes: &[Remote], recorded: &[String]) -> Vec<String> {
    let Some(origin) = origin_of(remotes) else {
        return recorded.to_vec();
    };
    let rest = recorded.iter().filter(|url| **url != origin.url);
    std::iter::once(&origin.url).chain(rest).cloned().collect()
}

/// A branch on a remote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnRemote<'a> {
    /// The remote's name.
    pub remote: &'a str,
    /// The branch's name there.
    pub branch: &'a str,
}

/// The branch a ref names on one of the remotes given, as a task's base is written, `origin/main`, `base/release/0.8`;
/// `origin` and `upstream` always, as a clone's remotes had them when the task started, which a rename by hand since hasn't
/// changed. None for a ref on none of them.
pub fn on_remote<'a>(name: &'a str, remotes: &[&str]) -> Option<OnRemote<'a>> {
    ["origin", "upstream"]
        .iter()
        .chain(remotes)
        .find_map(|remote| {
            let branch = name.strip_prefix(remote)?.strip_prefix('/')?;
            let whole = !branch.is_empty() && js::line(branch) == branch;
            whole.then_some(OnRemote {
                remote: name.get(..remote.len())?,
                branch,
            })
        })
}

/// The branch a task's base names on the repository a fork was forked from: `upstream/main`'s, as the clone had it when the
/// task started, or that of the remote the clone has it under now, `base/main`'s; none for a base on another remote, or
/// none.
pub fn from_parent<'a>(base: Option<&'a str>, fork: &Fork) -> Option<&'a str> {
    let on = on_remote(base?, fork.upstream.remote.as_deref().as_slice())?;
    (on.remote != "origin").then_some(on.branch)
}

/// The branch a task's base names on the repository: `origin/…`, `upstream/…`, or another of its remotes', the remote's name
/// left off. A branch of the clone's own (`local`) called that stays as it is.
pub fn base_branch<'a>(base: &'a str, local: bool, remotes: &[&str]) -> &'a str {
    if local {
        return base;
    }
    on_remote(base, remotes).map_or(base, |on| on.branch)
}
