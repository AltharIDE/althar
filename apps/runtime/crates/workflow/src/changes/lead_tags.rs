//! A lead's own tag, pushed (`tagHere`, `pushTagOnWord` and `pushTag`, packages/runtime/src/workflow/changes/changeHost.ts): one it
//! made in its task's worktree goes to the remote the repository's work goes to, with the person's own git, as they would from a
//! terminal, never forced, so a tag the remote has stays as it is there. Agents have no sign-in to the code host, so Althar pushes
//! for them: on the person's word in the lead's thread, which the errands check, or once its command is allowed as the lead's own
//! `git push` of it would be. A tag often starts a release, so the rules hold it for the person (ADR-013), short of a project that
//! allows everything or never this.
//!
//! What goes up is the very tag object that was read, never the name again: one moved while the person was asked isn't what they
//! allowed.

use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::Product;
use althar_domain::kinds;
use althar_git::redact::redacted;
use althar_git::remotes::PUSH_ALONE;
use althar_git::{Git, GitFailed};
use althar_kit::background::Loop;
use althar_kit::errors::PushRefusal;
use althar_kit::js::{patterns, slice_to, trim};
use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_store::ReadError;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::rows;
use althar_tools::access::Access;
use althar_tools::takes::{How, Takes as Reads};
use futures_util::future::BoxFuture;
use tokio::sync::oneshot;

use super::heard::line;
use super::lead::{Leave, Told};
use super::turns::Listening;
use super::{Changes, Says};
use crate::errands::taking::{Answer, Fresh, NotTaken, Now, Sending, Takes};
use crate::failed::{Failed, PushRefused};
use crate::pull_requests::releases::Wanted;

/// How long a call to push a tag waits for the person before the lead is told once they answer: no longer than an agent waits for a
/// tool.
const ANSWERED_WITHIN: Duration = Duration::from_secs(30);

/// How long a remote may take.
const WITHIN: Duration = Duration::from_secs(60);

patterns! {
    /// The remote has a tag of that name already.
    TAKEN = any_case(r"! \[rejected\].*\(already exists\)");
}

/// What a tag of the lead's own is asked for with, as the TypeScript reads it (`TagAsked`, changeHost.ts).
static OWN: LazyLock<Reads> = LazyLock::new(|| {
    let takes = r#"{"type":"object","fields":[["tag",{"type":"string"}],["repository",{"type":"one","of":[{"type":"one","of":[{"type":"string"},{"type":"null"}]},{"type":"undefined"}]},true]]}"#;
    serde_json::from_str(takes).expect("what a tag takes")
});

fn refused<T>(words: impl Into<String>) -> Result<T, Failed> {
    Err(Failed::Refused(words.into().into()))
}

/// What a tool that reads its input itself was given, read by `takes`, or refused with what is wrong with it.
pub(crate) fn read_by(takes: &Reads, given: &Json) -> Result<(), Failed> {
    let given = serde_json::from_str(&given.text())
        .map_err(|error| ReadError::unreadable("what a tool was given", error))?;
    match takes.read(&given, How::default()) {
        Ok(_) => Ok(()),
        Err(issues) => refused(format!("Althar couldn't read that: {}", issues.written())),
    }
}

/// A repository of the task's, where its lead may have made a tag.
#[derive(Clone, Debug)]
struct Repository {
    slug: String,
    base: String,
    root: PathBuf,
    worktree: PathBuf,
    project_id: String,
}

/// The tag a lead names, in its task's repository.
struct Here {
    tag: String,
    repository: Repository,
    /// What it is here: the tag's own object, which is what goes up, and the commit it is on, peeled from that same object; none
    /// where the lead made none.
    made: Option<Made>,
}

#[derive(Clone, Debug)]
struct Made {
    object: String,
    commit: String,
}

/// A tag the lead made, to go up.
#[derive(Clone)]
struct OwnTag {
    git: Git,
    says: Says,
    tag: String,
    repository: Repository,
    made: Made,
    remote: String,
}

/// Where the remote has the tag, where it pushes.
enum There {
    Absent,
    /// On the lead's commit, wherever it pushes.
    Same,
    /// On another.
    Elsewhere(String),
}

/// Git's own last word on what failed.
fn last_word(failed: &GitFailed) -> String {
    redacted(trim(&failed.stderr).rsplit('\n').next().unwrap_or_default())
}

impl OwnTag {
    fn at(&self) -> String {
        slice_to(&self.made.commit, 8)
    }

    fn pushed(&self) -> String {
        format!("Pushed {}, on {}, to {}.", self.tag, self.at(), self.remote)
    }

    /// Where the remote's pushes go, which its `pushurl` may make another place than where it fetches from, has the tag: each of
    /// them.
    async fn there(&self) -> Result<There, GitFailed> {
        let (git, root) = (&self.git, self.repository.root.as_path());
        let asked = ["remote", "get-url", "--push", "--all", &self.remote];
        let urls = git.git_within(WITHIN, root, asked).await?;
        let urls = urls.split('\n').map(trim).filter(|url| !url.is_empty());
        let named = format!("refs/tags/{}", self.tag);
        // An annotated tag is named twice: the tag, and the commit it is on (`^{}`), which is what is compared.
        let peeled = format!("{named}^{{}}");
        let mut ons = Vec::new();
        for url in urls {
            let asked = ["ls-remote", "--tags", url, &named, &peeled];
            let said = git.git_within(WITHIN, root, asked).await?;
            let refs: Vec<(&str, &str)> = said
                .split('\n')
                .filter_map(|line| line.split_once('\t'))
                .collect();
            let of = |name: &str| refs.iter().find(|(_, its)| *its == name);
            let on = of(&peeled).or_else(|| of(&named));
            ons.push(on.map(|(commit, _)| (*commit).to_owned()));
        }
        let ours = Some(&self.made.commit);
        if let Some(other) = ons.iter().flatten().find(|on| Some(*on) != ours) {
            return Ok(There::Elsewhere(other.clone()));
        }
        Ok(match !ons.is_empty() && ons.iter().all(Option::is_some) {
            true => There::Same,
            false => There::Absent,
        })
    }

    async fn push(&self) -> Result<(), GitFailed> {
        let spec = format!("{}:refs/tags/{}", self.made.object, self.tag);
        let args = ["push"]
            .into_iter()
            .chain(PUSH_ALONE)
            .chain(["--", &self.remote, &spec]);
        let root = self.repository.root.as_path();
        self.git.git_within(WITHIN, root, args).await?;
        Ok(())
    }

    /// What is said where the remote didn't answer in time and can't be read either.
    fn not_known(&self) -> String {
        let (remote, tag) = (&self.remote, &self.tag);
        format!(
            "Althar couldn't tell whether {tag} went up: {remote} didn't answer in time. Look for it there before you push it again."
        )
    }

    /// Why the remote turned it down, for the lead.
    fn why_not(&self, failed: &GitFailed) -> String {
        let (remote, tag) = (&self.remote, &self.tag);
        if TAKEN.test(&failed.stderr) {
            return format!(
                "{remote} has a tag {tag} already, on another commit, so {tag} wasn't pushed. Althar doesn't move it."
            );
        }
        let refused = PushRefused::of(remote.clone(), failed, None);
        match refused.why {
            PushRefusal::Denied => format!(
                "{remote} didn't take the person's sign-in, so {tag} wasn't pushed. Tell the person."
            ),
            PushRefusal::Refused => {
                let said = refused.said.filter(|said| !said.is_empty());
                let said = said.map_or_else(String::new, |said| format!(": {said}"));
                format!("{remote} refused {tag}{said}. Tell the person.")
            }
            PushRefusal::Failed => format!("Pushing {tag} failed: {}", last_word(failed)),
            _ => {
                let why = (self.says)(refused.into());
                format!("{tag} wasn't pushed. {why} Tell the person.")
            }
        }
    }

    /// Pushes it, once. One that failed is looked for where it was to go: the remote may have taken it before its answer was lost.
    async fn goes(&self) -> Result<(), ConnectorFailed> {
        let Err(failed) = self.push().await else {
            return Ok(());
        };
        let there = self.there().await;
        if matches!(there, Ok(There::Same)) {
            return Ok(());
        }
        // Neither what git said nor its remote says whether it went.
        let why = PushRefused::of("", &failed, None).why;
        let is_unsaid = matches!(
            why,
            PushRefusal::Failed | PushRefusal::Unreachable | PushRefusal::Unanswered
        ) && !TAKEN.test(&failed.stderr);
        let (reason, said) = match there {
            Err(_) if is_unsaid => {
                let said = match why {
                    PushRefusal::Unanswered => self.not_known(),
                    _ => self.why_not(&failed),
                };
                (Reason::Unreachable, said)
            }
            _ => (Reason::Rejected, self.why_not(&failed)),
        };
        // Its product is nobody's to read: git's own remote may be on any host, or none.
        Err(ConnectorFailed::new(Product::GitHub, reason, said))
    }

    async fn look(&self) -> Result<Fresh, Failed> {
        let (remote, tag) = (&self.remote, &self.tag);
        let there = match self.there().await {
            Ok(there) => there,
            Err(failed) => {
                return refused(format!(
                    "Althar couldn't read {remote}'s tags, so {tag} wasn't pushed: {}",
                    last_word(&failed)
                ));
            }
        };
        let (now, answer) = match there {
            There::Elsewhere(other) => {
                return refused(format!(
                    "{remote} has a tag {tag} already, on {}, not {}, so {tag} wasn't pushed. Althar doesn't move it.",
                    slice_to(&other, 8),
                    self.at()
                ));
            }
            There::Same => {
                let said = format!("{remote} has {tag} on {} already.", self.at());
                (Now::Done, Some(said))
            }
            There::Absent => (Now::Absent, None),
        };
        Ok(Fresh {
            now,
            head: Some(self.made.commit.clone()),
            branch: None,
            pushed_by: None,
            reason: None,
            answer,
        })
    }
}

/// The lead's own tag, pushed on the person's word.
struct OnWord {
    tag: OwnTag,
    changes: Changes,
}

impl Takes for OnWord {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(self.tag.look())
    }

    fn act<'a>(
        &'a mut self,
        _: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async {
            let going = async {
                self.tag.goes().await?;
                Ok(Answer::Done(self.tag.pushed()))
            };
            let taken = sending.send(Box::new(|_| Ok(())), going).await;
            if taken.is_ok() {
                self.changes.host_moved(&self.tag.repository.project_id);
            }
            taken
        })
    }
}

impl Changes {
    /// The lead's own tag, to push on the person's word: none where it made none of that name, or its task has no repository here by
    /// the name it gives, and Althar makes the tag on the host.
    pub(crate) async fn own_tag_on_word(
        &self,
        task_id: &str,
        given: &Json,
    ) -> Result<Option<Wanted>, Failed> {
        let listening = &self.0.listening;
        let Some(here) = listening.tag_here(task_id, given, true).await? else {
            return Ok(None);
        };
        if here.made.is_none() {
            return Ok(None);
        }
        let tag = listening.to_go(here).await?;
        Ok(Some(Wanted {
            target: format!("{} tag {}", tag.repository.slug, tag.tag),
            branch: None,
            request: fields! { "tag" => tag.tag.as_str(), "commit" => tag.made.commit.as_str() },
            recurs: true,
            by: Box::new(OnWord {
                tag,
                changes: self.clone(),
            }),
        }))
    }

    /// Pushes the lead's own tag once the person allows its command, or the rules do. Answered soon, the call says what came of it;
    /// else the lead is told once it is.
    pub(crate) async fn push_tag_asking(
        &self,
        task_id: &str,
        given: &Json,
        access: &Access,
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let none = "This task has no repository of its own to push a tag from.";
        let Some(here) = listening.tag_here(task_id, given, false).await? else {
            return refused(none);
        };
        if here.made.is_none() {
            let tag = &here.tag;
            return refused(format!(
                "There's no tag {tag} here. Make it first, with `git tag {tag}` on the commit it's for, then call push_tag."
            ));
        }
        let tag = listening.to_go(here).await?;
        let thread_id = access.thread_id.clone();
        if !listening.lead.running(&thread_id) {
            return refused("Only a running lead can push a tag.");
        }
        let asked = format!(
            "Asked the person to allow pushing {} to {}. Nothing goes up until they do; you'll be told when it's pushed, or if it isn't.",
            tag.tag, tag.remote
        );
        let (says, mut said) = oneshot::channel();
        let inner = self.0.clone();
        let pushing = async move |looping: Loop| {
            let listening = &inner.listening;
            let round = async {
                let pushes = listening.asks_and_pushes(&tag, &thread_id, &looping);
                let words = pushes.await;
                // Nobody waits for it any more: the lead reads it in its thread.
                if let Err(words) = says.send(words)
                    && listening.lead.running(&thread_id)
                    && let Err(error) = listening.tell_of_tag(&tag, &thread_id, words).await
                {
                    tracing::warn!(error = %error, "Could not tell a lead what came of its tag");
                }
            };
            looping.round(round).await;
        };
        (listening.background).run("Changes.pushTag", &listening.scope, pushing);
        let soon = tokio::select! {
            biased;
            soon = &mut said => soon.ok(),
            () = listening.clock.sleep(ANSWERED_WITHIN) => {
                // Said as the wait ended, it is this call's to say all the same.
                said.close();
                said.try_recv().ok()
            }
        };
        Ok(soon.unwrap_or(asked))
    }
}

impl Listening {
    /// The tag a lead names, in its task's repository. Where the task has none here, none at all or none by the name given, it is
    /// refused, or is none for one Althar may make on the host.
    async fn tag_here(
        &self,
        task_id: &str,
        given: &Json,
        or_on_host: bool,
    ) -> Result<Option<Here>, Failed> {
        read_by(&OWN, given)?;
        let tag = trim(given.text_of("tag").unwrap_or_default());
        let tag = tag.strip_prefix("refs/tags/").unwrap_or(tag);
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let repositories: Vec<Repository> = self
            .read(move |connection| {
                rows(
                    connection,
                    "SELECT b.slug, coalesce(w.toward, b.default_base_ref, w.base_ref, '') AS base, l.path AS root, w.path AS worktree, w.project_id
                        FROM folders w
                        JOIN repository_bindings b ON b.id = w.binding_id
                        JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
                        WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write'
                        ORDER BY b.created_at, b.rowid",
                    [task, device],
                    |row| {
                        Ok(Repository {
                            slug: row.get(0)?,
                            base: row.get(1)?,
                            root: row.get::<_, String>(2)?.into(),
                            worktree: row.get::<_, String>(3)?.into(),
                            project_id: row.get(4)?,
                        })
                    },
                )
            })
            .await?;
        let named = given.text_of("repository").map(trim);
        let mut its = (repositories.iter()).filter(|one| named.is_none_or(|slug| one.slug == slug));
        let repository = match (its.next(), its.next()) {
            (Some(one), None) => one.clone(),
            (None, _) if or_on_host => return Ok(None),
            _ if repositories.is_empty() => {
                return refused("This task has no repository of its own to push a tag from.");
            }
            _ => {
                let slugs: Vec<&str> = repositories.iter().map(|one| one.slug.as_str()).collect();
                return refused(format!(
                    "Say which repository with repository, as one of: {}.",
                    slugs.join(", ")
                ));
            }
        };
        // A name git takes for a tag, and never one read as an option.
        let name = format!("refs/tags/{tag}");
        let valid = self
            .git
            .outcome(&repository.root, ["check-ref-format", &name]);
        if tag.is_empty() || tag.starts_with('-') || !valid.await.is_ok() {
            return refused(format!("`{tag}` isn't a name git takes for a tag."));
        }
        let worktree = repository.worktree.as_path();
        let read = ["rev-parse", "--verify", "--quiet", &name];
        let object = self.git.outcome(worktree, read).await.stdout;
        let object = trim(&object).to_owned();
        let commit = match object.is_empty() {
            true => None,
            false => {
                let commits = self.git.commits_of(worktree, &[&object]).await;
                commits.into_iter().next().flatten()
            }
        };
        Ok(Some(Here {
            tag: tag.to_owned(),
            repository,
            made: commit.map(|commit| Made { object, commit }),
        }))
    }

    /// A tag that is here, with the remote it goes to.
    async fn to_go(&self, here: Here) -> Result<OwnTag, Failed> {
        let Here {
            tag,
            repository,
            made,
        } = here;
        let remote = self.git.remote_of(&repository.root, &repository.base).await;
        let (Some(remote), Some(made)) = (remote, made) else {
            return refused(format!(
                "{} has no remote to push {tag} to.",
                repository.slug
            ));
        };
        Ok(OwnTag {
            git: self.git.clone(),
            says: self.says.clone(),
            tag,
            repository,
            made,
            remote,
        })
    }

    /// What became of a tag whose command the person, or the rules, were asked to allow: pushed, or why not.
    async fn asks_and_pushes(&self, tag: &OwnTag, thread_id: &str, looping: &Loop) -> String {
        let (name, remote) = (&tag.tag, &tag.remote);
        let call = match self.ledger.making().id::<kinds::PermissionRequest>() {
            Ok(id) => format!("push_tag:{id}"),
            Err(error) => {
                tracing::error!(error = %error, "Could not ask leave to push a tag");
                return format!("{name} wasn't pushed: Althar couldn't ask the person.");
            }
        };
        let command = format!("git push {remote} refs/tags/{name}");
        let leave = self.lead.asks_leave(thread_id.to_owned(), call, command);
        // However long the person takes, nothing of the runtime's is under way meanwhile.
        match looping.outside(leave).await {
            Leave::Given => {}
            Leave::Refused(why) => {
                let why = why.unwrap_or_else(|| "the person didn't allow it".to_owned());
                return format!("{name} wasn't pushed: {why}. Don't push it another way.");
            }
            Leave::Gone => {
                return format!("{name} wasn't pushed: the session that asked has ended.");
            }
        }
        if let Err(failed) = tag.goes().await {
            return failed.message;
        }
        self.lead.host_moved(&tag.repository.project_id);
        let at = At::of(&tag.repository.project_id, thread_id);
        let shown = line(format!("Pushed tag {name} to {remote}."));
        let showing = move |writing: &Writing<'_>| add_item(writing, &at, &shown);
        if let Err(error) = self.ledger.write(None, showing).await {
            tracing::warn!(error = %error, "Could not say in its thread that a tag was pushed");
        }
        tag.pushed()
    }

    async fn tell_of_tag(
        &self,
        tag: &OwnTag,
        thread_id: &str,
        words: String,
    ) -> Result<(), Failed> {
        let command_id = self.ledger.making().id::<kinds::Command>()?;
        let told = Told {
            command_id: command_id.to_string(),
            actor_id: None,
            thread_id: thread_id.to_owned(),
            about: ("tag", tag.tag.clone()),
            attempt: None,
            body: words,
            note: false,
        };
        self.lead.tell(told).await?;
        Ok(())
    }
}
