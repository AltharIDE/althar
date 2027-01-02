//! Fetching from the code host, which only Althar reaches (packages/runtime/src/connections/codeHosts/fetches.ts; ADR-011,
//! ADR-066): a branch or a pull request, into the person's repository, with Althar's sign-in. Through the connection to the
//! repository's host where there is one, its header going to git through the environment, else through the remote as the
//! person's own git reaches it. A branch lands where `git fetch` would put it (`origin/<branch>`); a fork's pull request,
//! which has no branch here, at `refs/althar/pull/<n>`, from the host's own ref for it; a tag, which only a task's lead asks
//! for (`fetch_from_remote`), where it is one here. Nothing is pushed, no branch here moves, and no checkout changes: only
//! refs and objects.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_connectors::json::Num;
use althar_connectors::model::{ChangeQuery, ChangeRequest, CodeHost, ListedState, Repository};
use althar_connectors::products::{LinkRef, hosted, parse_link, parse_remote};
use althar_git::Git;
use althar_git::address::{host_name_of, redact_url};
use althar_git::forks::{Remote, Upstream, parent_remote};
use althar_git::remotes::{Head, Which};
use althar_git::sign_in::Target;
use althar_git::ssh_hosts::canonical_host;
use althar_kit::js::{self, patterns};
use althar_rt_store::reads::rows;
use althar_rt_store::{Instance, Lane, ReadError, Reads};
use althar_wire::generated::{OfferedPullRequest, OfferedRefs};
use futures_util::StreamExt as _;
use rusqlite::Connection;

use super::Connections;
use super::reaching::HostOf;

patterns! {
    /// The number a pull request is asked for by, where it isn't a link: 12, #12, !12.
    NUMBER = new(r"^[#!]?(\d+)$");
    LINK = any_case(r"^https?:\/\/");
}

/// What is asked for: a remote's branch or tag by name, or a pull request by its number or link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    Branch(String),
    Tag(String),
    PullRequest(String),
}

/// A pull request, as it was fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pull {
    pub number: i64,
    /// As its host writes it: PR #12, MR !12.
    pub name: String,
    /// Its title, where its host says it.
    pub title: Option<String>,
}

/// What was fetched: the commit, and what it is, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub commit: String,
    /// The ref here it is at now: refs/remotes/origin/feature/x, refs/tags/v1, refs/althar/pull/12.
    pub at: String,
    /// The remote it came from, by its name here, or a fork's parent by its path where it is none of them.
    pub remote: String,
    /// Its branch, where it has one: a pull request's, even a fork's.
    pub branch: Option<String>,
    pub pull_request: Option<Pull>,
    /// What it is, at a glance: feature/x, PR #12 · feature/x.
    pub label: String,
}

/// Why Althar couldn't fetch what was asked, in words for the person or an agent.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct FetchRefused(pub String);

fn refused<T>(words: impl Into<String>) -> Result<T, FetchRefused> {
    Err(FetchRefused(words.into()))
}

/// A connected host, and the repository a remote is there.
struct Signed {
    host: Arc<dyn CodeHost>,
    repository: Repository,
}

/// A remote, and where to fetch it from: signed in through its host first, where Althar is connected to it, then as the
/// person's git does.
struct Reach {
    remote: String,
    url: String,
    signed: Option<Signed>,
    sources: Vec<Target>,
}

/// A refspec, and the ref here it goes into.
struct Spec {
    from: String,
    into: String,
    /// Whether what is there goes, as `git fetch` moves a remote's branch; not a tag's, which stays as it is where it differs.
    forced: bool,
}

/// How many open pull requests a listing reads, newest first.
const LISTED: usize = 50;
/// How many of a project's repositories are asked at once.
const AT_ONCE: usize = 4;

/// Branches it would be like the person meant, for a name a remote doesn't have: those sharing a word with it.
fn alike(name: &str, branches: &[Head]) -> Vec<String> {
    let name = name.to_lowercase();
    let words = name.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()));
    let words: Vec<&str> = words.filter(|word| word.len() > 2).collect();
    let like = |head: &&Head| {
        let branch = head.name.to_lowercase();
        words.iter().any(|word| branch.contains(word))
    };
    let named = branches.iter().filter(like).map(|head| head.name.clone());
    named.take(5).collect()
}

/// A name as it was asked for, in words.
fn asked_as(name: &str) -> String {
    match name {
        "" => "That".to_owned(),
        name => format!("“{name}”"),
    }
}

fn number_of(which: &str) -> Option<i64> {
    let [_, number] = NUMBER.exec::<2>(which)?;
    number?.parse().ok()
}

fn same_repository(a: &[String], b: &[String]) -> bool {
    a.join("/").to_lowercase() == b.join("/").to_lowercase()
}

fn change_named(signed: Option<&Signed>, number: i64) -> String {
    match signed {
        None => format!("PR #{number}"),
        Some(signed) => {
            let words = signed.host.words();
            format!("{} {}{number}", words.short, words.prefix)
        }
    }
}

/// Why a fork's pull requests can't be read where its parent is none of its remotes and no connection reaches it.
fn parent_unreached(path: &[String]) -> String {
    format!(
        "Its pull requests open on {}, the repository it was forked from, which none of its remotes is and no connection reaches. Add it as a remote in the repository's settings, or connect its host in Settings.",
        path.join("/")
    )
}

fn unreachable(reach: &Reach, what: &str) -> FetchRefused {
    let why = if reach.signed.is_none() {
        ": this computer may be offline, or git here has no sign-in for it. Connect its host in Settings, and Althar fetches with that."
    } else {
        ". This computer may be offline."
    };
    let (remote, url) = (&reach.remote, redact_url(&reach.url));
    FetchRefused(format!(
        "Althar couldn't reach {remote} ({url}) to fetch {what}{why}"
    ))
}

/// The refs a host keeps a pull request's head at, which a fork's has too: Bitbucket Cloud keeps none to fetch. On a host
/// Althar can't ask, GitHub's and GitLab's are each tried.
fn change_refs(signed: Option<&Signed>, number: i64) -> Vec<String> {
    match signed {
        None => vec![
            format!("refs/pull/{number}/head"),
            format!("refs/merge-requests/{number}/head"),
        ],
        Some(signed) => (signed.host.hosting().change_ref)(as_num(number))
            .into_iter()
            .collect(),
    }
}

/// A change's number, as the connectors have it: far below where a double stops counting by ones.
fn as_num(number: i64) -> Num {
    #[allow(clippy::cast_precision_loss)]
    Num(number as f64)
}

/// A repository of a project's, on this computer.
struct Here {
    name: String,
    base: Option<String>,
    repository: PathBuf,
}

/// Fetches from the repositories' remotes, signed in as Althar. Cloning it shares it.
#[derive(Clone)]
pub struct Fetches {
    connections: Connections,
    git: Git,
    reads: Reads,
    device_id: Arc<str>,
}

/// What a pull request's fetch got.
struct Pulled {
    at: String,
    remote: String,
    pull_request: Pull,
    branch: Option<String>,
}

impl Fetches {
    /// Through `connections`, with `git`, for the repositories the record says are here.
    pub fn new(connections: Connections, git: Git, reads: Reads, instance: &Instance) -> Self {
        Self {
            connections,
            git,
            reads,
            device_id: instance.device_id.as_str().into(),
        }
    }

    async fn remotes(&self, repository: &Path) -> Vec<Remote> {
        let remotes = self.git.named_remotes(repository, Which::Fetch).await;
        remotes.unwrap_or_default()
    }

    /// How to reach a remote of the repository: none where it has none by that name.
    async fn reach_of(&self, repository: &Path, remote: &str) -> Option<Reach> {
        let remotes = self.remotes(repository).await;
        let named = remotes.into_iter().find(|one| one.name == remote)?;
        Some(self.reach_at(remote.to_owned(), named.url, true).await)
    }

    /// How to reach a repository at an address, said as `remote`: through its host where a connection reaches it, then, for a
    /// remote of the clone (`named`), as the person's git does; a fork's parent that is none of them, only through its host.
    async fn reach_at(&self, remote: String, url: String, named: bool) -> Reach {
        let signed = self.signed_at(&url).await;
        let (signed, source) = signed.map_or((None, None), |(signed, source)| {
            (Some(signed), Some(source))
        });
        let theirs = named.then(|| Target::unsigned(remote.as_str()));
        Reach {
            sources: source.into_iter().chain(theirs).collect(),
            remote,
            url,
            signed,
        }
    }

    async fn signed_at(&self, url: &str) -> Option<(Signed, Target)> {
        let how = HostOf { from_cli: true };
        let found = self.connections.host_of(&[url.to_owned()], how).await;
        let found = found.ok()??;
        let repository = found.host.repository(&found.path).await.ok()?;
        let source = found.host.push_target(&repository).await.ok()?;
        let source = Target {
            url: source.url,
            header: source.header.map(|header| header.told().to_owned()),
        };
        let host = found.host;
        Some((Signed { host, repository }, source))
    }

    /// A fork's parent where it is none of the clone's remotes, its pull requests reached at its address.
    fn parent_away(&self, remotes: &[Remote]) -> Option<Upstream> {
        let fork = self.git.forks().fork_of(remotes)?;
        let upstream = fork.upstream;
        upstream.remote.is_none().then_some(upstream)
    }

    /// Its remote's branches, from the first way to it that answers; none where none does.
    async fn heads_of(&self, repository: &Path, reach: &Reach) -> Option<Vec<Head>> {
        for source in &reach.sources {
            if let Some(heads) = self.git.remote_heads(repository, source).await {
                return Some(heads);
            }
        }
        None
    }

    /// Fetches the first refspec that any way to the remote gives: the ref it went into.
    async fn fetch_first(
        &self,
        repository: &Path,
        reach: &Reach,
        specs: Vec<Spec>,
    ) -> Option<String> {
        for Spec { from, into, forced } in specs {
            let force = if forced { "+" } else { "" };
            let spec = [format!("{force}{from}:{into}")];
            for source in &reach.sources {
                if self.git.fetch_specs(repository, source, &spec).await {
                    return Some(into);
                }
            }
        }
        None
    }

    /// Whether a name is one git takes for a branch (`heads`) or a tag (`tags`), never read as an option.
    async fn is_name_of(&self, repository: &Path, kind: &str, name: &str) -> bool {
        if name.is_empty() || name.starts_with('-') || name.starts_with("refs/") {
            return false;
        }
        let named = format!("refs/{kind}/{name}");
        let checked = self.git.outcome(repository, ["check-ref-format", &named]);
        checked.await.code == 0
    }

    async fn fetch_branch(
        &self,
        repository: &Path,
        name: &str,
    ) -> Result<(String, String), FetchRefused> {
        if !self.is_name_of(repository, "heads", name).await {
            return refused(format!("{} isn't a branch's name.", asked_as(name)));
        }
        let remotes = self.remotes(repository).await;
        // A fork's branches are its own, and the ones it was forked from upstream's: origin first.
        let rest = remotes.into_iter().map(|one| one.name);
        let rest = rest.filter(|one| one != "origin");
        let mut first: Option<(Reach, Option<Vec<Head>>)> = None;
        for remote in std::iter::once("origin".to_owned()).chain(rest) {
            let Some(reach) = self.reach_of(repository, &remote).await else {
                continue;
            };
            let heads = self.heads_of(repository, &reach).await;
            if !heads.iter().flatten().any(|head| head.name == name) {
                first.get_or_insert((reach, heads));
                continue;
            }
            let into = format!("refs/remotes/{remote}/{name}");
            let from = format!("refs/heads/{name}");
            let spec = Spec {
                from,
                into,
                forced: true,
            };
            let got = self.fetch_first(repository, &reach, vec![spec]).await;
            let got = got.ok_or_else(|| unreachable(&reach, name))?;
            return Ok((got, reach.remote));
        }
        let Some((reach, heads)) = first else {
            return refused("The repository has no remote to fetch from.");
        };
        let Some(heads) = heads else {
            return Err(unreachable(&reach, name));
        };
        let like = alike(name, &heads);
        let like = if like.is_empty() {
            String::new()
        } else {
            format!(" Branches like it: {}.", like.join(", "))
        };
        refused(format!(
            "{} has no branch called {name}.{like}",
            reach.remote
        ))
    }

    async fn fetch_tag(&self, repository: &Path, name: &str) -> Result<String, FetchRefused> {
        if !self.is_name_of(repository, "tags", name).await {
            return refused(format!("{} isn't a tag's name.", asked_as(name)));
        }
        let Some(reach) = self.reach_of(repository, "origin").await else {
            return refused("The repository has no remote called origin to fetch from.");
        };
        let at = format!("refs/tags/{name}");
        let spec = Spec {
            from: at.clone(),
            into: at,
            forced: false,
        };
        let got = self.fetch_first(repository, &reach, vec![spec]).await;
        got.ok_or_else(|| {
            FetchRefused(format!(
                "Althar couldn't fetch the tag {name} from origin: it has no such tag, a tag of that name here differs, or it couldn't be reached."
            ))
        })
    }

    /// The pull request's number, where a link to one is given: refused where it is to another repository's.
    async fn number_in(&self, link: &str, reach: &Reach) -> Result<i64, FetchRefused> {
        let resolved = self.connections.resolve(link).await.ok().flatten();
        let resolved = resolved.map(|linked| linked.reference);
        let Some(LinkRef::Change {
            host, path, number, ..
        }) = resolved.or_else(|| parse_link(link, &hosted()))
        else {
            return refused("That link isn’t to a pull request.");
        };
        // Its host and its repository both the remote's: a link elsewhere with the same number is another change.
        let reached = self.connections.reached(&reach.url).await;
        let here = parse_remote(&reached.unwrap_or_else(|_| reach.url.clone()));
        let Some(here) = here else {
            let remote = &reach.remote;
            return refused(format!(
                "That link is to {host}, and {remote} isn't on a code host Althar can tell. Give the pull request's number."
            ));
        };
        if canonical_host(&here.host) != canonical_host(&host)
            || !same_repository(&here.path, &path)
        {
            return refused(format!(
                "That pull request is on {host}/{}, not {}/{}.",
                path.join("/"),
                here.host,
                here.path.join("/")
            ));
        }
        #[allow(clippy::cast_possible_truncation)]
        let number = number.0 as i64;
        Ok(number)
    }

    async fn fetch_pull(&self, repository: &Path, which: &str) -> Result<Pulled, FetchRefused> {
        let remotes = self.remotes(repository).await;
        // A fork's pull requests open where it was forked from, by whatever name the clone has it; where none has it, at its
        // address through its host, never the fork's own instead.
        let away = self.parent_away(&remotes);
        let reach = match &away {
            Some(away) => {
                let reach = self.reach_at(away.path.join("/"), away.url.clone(), false);
                let reach = reach.await;
                if reach.signed.is_none() {
                    return refused(parent_unreached(&away.path));
                }
                reach
            }
            None => {
                let fork = self.git.forks().fork_of(&remotes);
                let remote = parent_remote(fork.as_ref()).unwrap_or("origin");
                match self.reach_of(repository, remote).await {
                    Some(reach) => reach,
                    None => {
                        return refused(format!(
                            "The repository has no remote called {remote} to fetch from."
                        ));
                    }
                }
            }
        };
        let which = js::trim(which);
        let number = match number_of(which) {
            Some(number) => number,
            None if LINK.test(which) => self.number_in(which, &reach).await?,
            None => return refused("Give the pull request’s number, as #12, or its link."),
        };
        let signed = reach.signed.as_ref();
        let name = change_named(signed, number);
        let change = match signed {
            None => None,
            Some(there) => {
                let asked = there.host.change(&there.repository, as_num(number), false);
                let Ok(change) = asked.await else {
                    return refused(format!(
                        "{name} isn’t on {}, or Althar’s sign-in can’t see it.",
                        there.repository.path.join("/")
                    ));
                };
                Some(change)
            }
        };
        // Its branch, where it is the repository's own; else, as for a fork's, the host's own ref for it.
        let into = format!("refs/althar/pull/{number}");
        let own = change.as_ref().filter(|change| is_own(change));
        let own = own.map(|change| Spec {
            from: format!("refs/heads/{}", change.source),
            // A parent that is no remote of the clone has no remote-tracking branches: its branch goes where the host's ref
            // would.
            into: match away {
                None => format!("refs/remotes/{}/{}", reach.remote, change.source),
                Some(_) => into.clone(),
            },
            forced: true,
        });
        let is_own = own.is_some();
        let kept = change_refs(signed, number).into_iter().map(|from| Spec {
            from,
            into: into.clone(),
            forced: true,
        });
        let specs: Vec<Spec> = own.into_iter().chain(kept).collect();
        let on_fork = || {
            refused(format!(
                "{name}’s branch is on a fork, and Althar can’t fetch a fork’s pull request from this host yet."
            ))
        };
        if specs.is_empty() {
            return on_fork();
        }
        let Some(at) = self.fetch_first(repository, &reach, specs).await else {
            // A fork's whose host may not keep its ref (Data Center's goes with a declined one, or is hidden) can't be
            // fetched here.
            if !is_own && signed.is_some_and(|there| !there.host.hosting().refs_kept) {
                return on_fork();
            }
            // Reached, with no connection to ask: it has no such pull request, as far as its refs say.
            if change.is_none() && self.heads_of(repository, &reach).await.is_some() {
                let remote = &reach.remote;
                return refused(format!(
                    "{remote} has no pull request #{number} Althar can fetch. Connect its host in Settings, and Althar fetches with that."
                ));
            }
            return Err(unreachable(&reach, &name));
        };
        let (title, branch) = change.map(|change| (change.title, change.source)).unzip();
        Ok(Pulled {
            at,
            remote: reach.remote,
            pull_request: Pull {
                number,
                name,
                title,
            },
            branch,
        })
    }

    /// Fetches what is asked for into the repository, signed in as Althar: what it got, or why not.
    pub async fn fetch(&self, repository: &Path, wanted: &Wanted) -> Result<Fetched, FetchRefused> {
        let ((at, remote), branch, pull_request, label) = match wanted {
            Wanted::PullRequest(which) => {
                let got = self.fetch_pull(repository, which).await?;
                let name = &got.pull_request.name;
                let label = match &got.branch {
                    None => name.clone(),
                    Some(branch) => format!("{name} · {branch}"),
                };
                let at = (got.at, got.remote);
                (at, got.branch, Some(got.pull_request), label)
            }
            Wanted::Tag(name) => {
                let name = js::trim(name).to_owned();
                let at = self.fetch_tag(repository, &name).await?;
                ((at, "origin".to_owned()), None, None, name)
            }
            Wanted::Branch(name) => {
                let name = js::trim(name).to_owned();
                let at = self.fetch_branch(repository, &name).await?;
                (at, Some(name.clone()), None, name)
            }
        };
        let Ok(commit) = self.git.commit_of(repository, &at).await else {
            return refused("Althar fetched it, but git can’t read the commit it got. Try again.");
        };
        Ok(Fetched {
            commit,
            at,
            remote,
            branch,
            pull_request,
            label,
        })
    }

    /// What each of the project's repositories here offers to run: its open pull requests and its branches, asked of its
    /// remote now. With words, only the open pull requests whose titles have them, searched on the host, for those past the
    /// first listing; no branches, which are all listed already.
    pub async fn offered(
        &self,
        project_id: &str,
        text: Option<&str>,
    ) -> Result<Vec<OfferedRefs>, ReadError> {
        let (device, project) = (self.device_id.clone(), project_id.to_owned());
        let read = move |connection: &Connection| {
            rows(
                connection,
                "SELECT b.display_name, b.default_base_ref, l.path FROM repository_bindings b
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
                (&*device, project),
                |row| {
                    Ok(Here {
                        name: row.get(0)?,
                        base: row.get(1)?,
                        repository: row.get::<_, String>(2)?.into(),
                    })
                },
            )
        };
        let here = self.reads.run(Lane::Interactive, read).await?;
        let words = js::trim(text.unwrap_or_default());
        let asked = here.iter().map(|one| self.offered_by(one, words));
        // Boxed, so each repository's asking isn't carried whole in the one that asks them all.
        let asked: Vec<_> = asked.map(Box::pin).collect();
        let offered = futures_util::stream::iter(asked).buffered(AT_ONCE);
        Ok(offered.collect().await)
    }

    async fn offered_by(&self, here: &Here, words: &str) -> OfferedRefs {
        let (name, repository) = (&here.name, here.repository.as_path());
        let remotes = self.remotes(repository).await;
        let origin = self.reach_of(repository, "origin").await;
        let heads = match &origin {
            None => None,
            Some(_) if !words.is_empty() => Some(Vec::new()),
            Some(origin) => self.heads_of(repository, origin).await,
        };
        let unread = heads.is_none();
        let base = here.base.as_deref().unwrap_or("main");
        let heads = heads.unwrap_or_default().into_iter();
        let mut branches: Vec<String> = heads.map(|head| head.name).collect();
        branches.sort_by(|a, b| {
            let first = (b == base).cmp(&(a == base));
            first.then_with(|| js::by_language(a, b))
        });
        // A fork's pull requests are where it was forked from: at its address through its host, where none of its remotes is
        // it.
        let away = self.parent_away(&remotes);
        let fork = self.git.forks().fork_of(&remotes);
        let upstream = match (&away, parent_remote(fork.as_ref())) {
            (Some(away), _) => {
                let reach = self.reach_at(away.path.join("/"), away.url.clone(), false);
                Some(reach.await)
            }
            (None, Some(parent)) => self.reach_of(repository, parent).await,
            (None, None) => None,
        };
        let elsewhere = away.is_some() || parent_remote(fork.as_ref()).is_some();
        let toward = if elsewhere { &upstream } else { &origin };
        let signed = toward.as_ref().and_then(|reach| reach.signed.as_ref());
        let listed = match signed {
            None => None,
            Some(there) => {
                let query = ChangeQuery {
                    state: ListedState::Open,
                    author: None,
                    text: (!words.is_empty()).then(|| words.to_owned()),
                    review_requested: None,
                    draft: None,
                    updated_until: None,
                    limit: LISTED,
                };
                there
                    .host
                    .list_changes(&there.repository, &query)
                    .await
                    .ok()
            }
        };
        // A host Althar has no connection to is named, to connect; a listing that failed on a connected one is only said.
        let unconnected = origin
            .as_ref()
            .filter(|origin| origin.signed.is_none() && signed.is_none())
            .and_then(|origin| host_name_of(&origin.url));
        let note = if unread {
            Some(format!(
                "Althar couldn't reach {name}'s remote: this computer may be offline, or its host isn't connected."
            ))
        } else if let (Some(away), None) = (&away, signed) {
            Some(format!("{name}: {}", parent_unreached(&away.path)))
        } else if listed.is_none() && unconnected.is_none() {
            Some(format!(
                "{name}'s pull requests couldn't be listed just now."
            ))
        } else {
            None
        };
        let more = listed.as_ref().is_some_and(|listed| listed.more);
        let changes = listed.map(|listed| listed.changes).unwrap_or_default();
        let pull_requests = changes.into_iter().map(|listed| {
            let change = listed.change;
            let fork =
                listed.fork_owner.is_some() || matches!(&change.head_repository, Some(Some(_)));
            #[allow(clippy::cast_possible_truncation)]
            let number = change.number.0 as i64;
            OfferedPullRequest {
                name: change_named(signed, number),
                number: change.number.0.into(),
                title: change.title,
                branch: change.source,
                author: change.author.map(|author| author.login),
                draft: change.draft,
                fork,
                extra: Default::default(),
            }
        });
        OfferedRefs {
            repository: name.clone(),
            pull_requests: pull_requests.collect(),
            branches,
            note,
            unconnected,
            more,
            extra: Default::default(),
        }
    }
}

/// Whether a change's branch is the repository's own (`headRepository === null`), not a fork's, or one nobody could tell.
fn is_own(change: &ChangeRequest) -> bool {
    matches!(change.head_repository, Some(None))
}
