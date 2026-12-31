//! What the person picked, brought in: each on its own, in a transaction of its own, keyed in `brought_in`, so bringing it in
//! again finds it, and one that can't come in says why while the rest come in.

use std::collections::HashSet;
use std::path::Path;

use althar_domain::{AggregateType, BroughtKind, kinds};
use althar_kit::js::patterns;
use althar_record::json::Json;
use althar_record::{Cause, Fact, Writing, fields};
use althar_rt_place::agents::models::coordinator::suggested_coordinator;
use althar_rt_place::elsewhere::conversations::{Message, transcript_of};
use althar_rt_place::elsewhere::look::{Found, FoundConversation, FoundSetupItem, FoundWorktree};
use althar_rt_place::elsewhere::places::{tool_name, within};
use althar_rt_place::policy::conventions::rule_of;
use althar_rt_place::policy::names::NameKind;
use althar_rt_place::projects::setting::{SetRepository, SetupChange};
use althar_rt_place::worktrees::bring_back::KEPT;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, ReadError, content};

use super::making::{Folder, Kept, Made, Making, add_at, brings_history, keeps};
use super::words::{agent_name, aside_title, compacted, describe_worktree, task_title_of};
use super::{Bound, Elsewhere, Project, real};
use crate::plans::Proposal;

patterns! {
    COMMIT = new(r"^[0-9a-f]{40,64}$");
}

/// Said in the project's conversation where nothing picked from other tools came in.
const NOTHING_CAME: &str = "Nothing picked from other tools came in";
const UNREAD: &str = "It couldn’t be read, so it didn’t come in.";

/// What the person picked, by the keys the look gave.
#[derive(Clone, Debug, Default)]
pub struct Picked {
    pub project_id: String,
    pub worktrees: Vec<String>,
    pub setups: Vec<String>,
    pub conversations: Vec<String>,
    /// The lead and the reviewer the window chose, as a plan keeps its steps; with none, the lead the project's coordinator
    /// is on.
    pub steps: Vec<Json>,
}

/// One that didn't come in, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    pub key: String,
    pub why: String,
}

/// What came in.
#[derive(Clone, Debug, Default)]
pub struct BroughtIn {
    pub tasks: Vec<String>,
    pub asides: Vec<String>,
    pub setups: u32,
    pub histories: u32,
    pub failed: Vec<Missed>,
}

/// What is said of what didn't come in, with what another try could bring in.
struct Says {
    title: &'static str,
    /// Each by name, and why.
    missed: Vec<(String, String)>,
    worktrees: Vec<String>,
    setups: Vec<String>,
    conversations: Vec<String>,
}

/// One picking, as it is brought in.
struct Bringing<'a> {
    of: &'a Elsewhere,
    cause: &'a Cause,
    project: Project,
    bound: Vec<Bound>,
    steps: Vec<Json>,
    found: Found,
    /// What failed that another try could bring in: one that couldn't be read, or whose branch another task has.
    again: HashSet<String>,
    done: BroughtIn,
}

fn commit(said: Option<String>) -> Option<String> {
    said.filter(|said| COMMIT.test(said))
}

impl Elsewhere {
    /// Brings in what the person picked: each on its own, what came in before found, never made twice.
    pub async fn bring_in(&self, cause: &Cause, picked: Picked) -> Result<BroughtIn, ActError> {
        let brought = Box::pin(self.brings(cause, &picked)).await;
        if brought.is_err() {
            // Failed as a whole, after the window moved on: said where it stays, with all of it to try again.
            let says = Says {
                title: NOTHING_CAME,
                missed: Vec::new(),
                worktrees: picked.worktrees,
                setups: picked.setups,
                conversations: picked.conversations,
            };
            self.says_missed(&picked.project_id, says).await;
        }
        brought
    }

    async fn brings(&self, cause: &Cause, picked: &Picked) -> Result<BroughtIn, ActError> {
        let (project, bound) = self.repositories(&picked.project_id).await?;
        let mut steps = picked.steps.clone();
        if steps.is_empty() {
            let suggested = suggested_coordinator(&self.parts.limits, &project.id).await;
            let suggested = suggested.ok().flatten();
            // Planned on the lead the project's coordinator is on, which its plan card changes.
            steps.extend(suggested.map(|lead| {
                fields! {
                    "key" => "implement",
                    "agentId" => lead.agent_id,
                    "model" => lead.model,
                    "effort" => lead.effort,
                    "skipped" => false,
                }
            }));
        }
        // Read again now: what was listed may have moved on, and only what is there now comes in.
        let found = self.found_in(&bound).await?;
        let mut bringing = Bringing {
            of: self,
            cause,
            project,
            bound,
            steps,
            found,
            again: HashSet::new(),
            done: BroughtIn::default(),
        };
        // Setups first, so a worktree brought in beside them is a task of a repository that knows how to set up the next.
        let mut set = HashSet::new();
        for key in &picked.setups {
            bringing.setup(key, &mut set).await;
        }
        for key in &picked.worktrees {
            bringing.worktree(key).await?;
        }
        bringing.conversations(&picked.conversations).await?;
        let says = bringing.missed(picked);
        let Bringing { project, done, .. } = bringing;
        if let Some(says) = says {
            self.says_missed(&project.id, says).await;
        }
        Ok(done)
    }

    /// What was picked and didn't come in, said in the project's conversation, where it stays: each by name and why, with Try
    /// again where another try could bring it in.
    async fn says_missed(&self, project_id: &str, says: Says) {
        let project = project_id.to_owned();
        let write = move |writing: &Writing<'_>| {
            let thread: Option<String> = writing.read(|connection| {
                let thread =
                    "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' LIMIT 1";
                first(connection, thread, [&project], |row| row.get(0)).map_err(ActError::from)
            })?;
            let Some(thread) = thread else {
                return Ok(());
            };
            let lines: Vec<String> = (says.missed.iter())
                .map(|(name, why)| format!("{name}: {why}"))
                .collect();
            let description = (!lines.is_empty()).then(|| lines.join("\n"));
            let missed = says.missed.iter().map(|(name, why)| {
                fields! { "name" => name.as_str(), "why" => why.as_str() }
            });
            let offer = fields! {
                "kind" => "bring_in",
                "projectId" => project.as_str(),
                "title" => says.title,
                "missed" => Json::List(missed.collect()),
                "worktrees" => says.worktrees,
                "setups" => says.setups,
                "conversations" => says.conversations,
            };
            let notice = content!(Notice;
                "source" => "runtime",
                "severity" => "warning",
                "title" => says.title,
                "description" => description,
                "offer" => offer,
            );
            add_item(writing, &At::of(&project, &thread), &notice).map(drop)
        };
        if let Err(error) = self.parts.ledger.write(None, write).await {
            tracing::warn!(%error, "Could not say what didn’t come in from other tools");
        }
    }

    /// The task a thing became, where it was brought in before.
    async fn brought(&self, project_id: &str, key: &str) -> Result<Option<String>, ReadError> {
        let of = [project_id.to_owned(), key.to_owned()];
        let read = self.read(move |connection| {
            let task = "SELECT task_id FROM brought_in WHERE project_id = ?1 AND key = ?2";
            first(connection, task, of, |row| row.get(0))
        });
        Ok(read.await?.flatten())
    }

    /// A conversation's messages as they come in: read whole, the agent's replies in a turn joined.
    async fn messages(&self, of: &FoundConversation) -> Result<Vec<Message>, ActError> {
        let (agent, file) = (of.said.agent, of.said.file.clone());
        let read = on_disk(move || transcript_of(agent, &file)).await;
        let read =
            read.ok_or_else(|| ReadError::unreadable("a conversation", "it was cut short"))?;
        let read = read.map_err(|error| ReadError::unreadable("a conversation", error))?;
        Ok(compacted(read))
    }
}

impl Bringing<'_> {
    fn fails(&mut self, key: &str, why: impl Into<String>) {
        self.done.failed.push(Missed {
            key: key.to_owned(),
            why: why.into(),
        });
    }

    /// What came of one: one that fails says so and is logged; the rest come in all the same (ADR-047).
    fn kept<A>(&mut self, key: &str, came: Result<A, ActError>) -> Option<A> {
        came.inspect_err(|error| {
            tracing::warn!(%error, key, "Could not bring in from another tool");
            self.fails(key, UNREAD);
            self.again.insert(key.to_owned());
        })
        .ok()
    }

    async fn setup(&mut self, key: &str, set: &mut HashSet<String>) {
        let Some(setup) = self.found.setups.iter().find(|one| one.key == key).cloned() else {
            return self.fails(key, "It isn’t in the repository any more.");
        };
        if !set.insert(setup.binding_id.clone()) {
            let why = format!("Another tool’s setup was picked for {}.", setup.repository);
            return self.fails(key, why);
        }
        let came = self.sets_up(&setup).await;
        if self.kept(key, came).is_some() {
            self.done.setups += 1;
        }
    }

    async fn sets_up(&self, found: &FoundSetupItem) -> Result<(), ActError> {
        let (parts, project_id) = (&self.of.parts, self.project.id.clone());
        let setup = &found.setup;
        let change = SetRepository {
            // The tool's setup in place of the one kept, so no teardown of that one's is left to run after it.
            setup: Some(Some(SetupChange {
                copy: setup.copy.clone(),
                commands: setup.commands.clone(),
                teardown: Some(Vec::new()),
            })),
            ..SetRepository::default()
        };
        let (projects, binding_id) = (&parts.projects, &found.binding_id);
        let set = projects.set_repository(self.cause, None, &project_id, binding_id, change);
        set.await?;
        let (key, binding, tool) = (found.key.clone(), found.binding_id.clone(), setup.tool);
        let write = move |writing: &Writing<'_>| {
            let kept: Option<i64> = writing.read(|connection| {
                let kept = "SELECT 1 FROM brought_in WHERE project_id = ?1 AND key = ?2";
                first(connection, kept, [&project_id, &key], |row| row.get(0))
                    .map_err(ActError::from)
            })?;
            if kept.is_some() {
                return Ok(());
            }
            let setup = Kept {
                key: &key,
                kind: BroughtKind::Setup,
                tool,
                task_id: None,
                binding_id: Some(&binding),
            };
            keeps(writing, &project_id, &setup)
        };
        parts.ledger.write(None, write).await
    }

    /// A worktree, a task in place, with the conversations that ran in it as its history.
    async fn worktree(&mut self, key: &str) -> Result<(), ActError> {
        let worktree = self
            .found
            .worktrees
            .iter()
            .find(|one| one.key == key)
            .cloned();
        let Some(worktree) = worktree else {
            self.fails(
                key,
                "Its folder isn’t a worktree of the project’s any more.",
            );
            return Ok(());
        };
        if self.of.brought(&self.project.id, key).await?.is_some() {
            return Ok(());
        }
        let bound = self.bound.iter().find(|one| one.id == worktree.binding_id);
        let Some(bound) = bound.cloned() else {
            return Ok(());
        };
        // Its branch a task of Althar's has already: that task is its work, not a second.
        if let Some(title) = self.holder(&bound, &worktree).await? {
            self.fails(key, format!("Its branch is “{title}”’s already."));
            self.again.insert(key.to_owned());
            return Ok(());
        }
        let came = Box::pin(self.makes_worktree(&bound, &worktree)).await;
        let Some(made) = self.kept(key, came) else {
            return Ok(());
        };
        self.done.tasks.push(made.task_id.clone());
        // What ran in it comes with it, oldest first, picked or not.
        let mut said: Vec<FoundConversation> = (self.found.conversations.iter())
            .filter(|one| one.worktree.as_deref() == Some(key))
            .cloned()
            .collect();
        said.sort_by(|a, b| a.said.started_at.cmp(&b.said.started_at));
        for conversation in said {
            self.history(&conversation, &made).await;
        }
        Ok(())
    }

    async fn holder(
        &self,
        bound: &Bound,
        worktree: &FoundWorktree,
    ) -> Result<Option<String>, ReadError> {
        let Some(branch) = &worktree.branch else {
            return Ok(None);
        };
        let on = [bound.id.clone(), branch.clone()];
        let read = self.of.read(move |connection| {
            let holder = "SELECT k.title FROM folders w JOIN tasks k ON k.id = w.task_id
                    WHERE w.binding_id = ?1 AND w.branch = ?2 AND w.branched_at IS NOT NULL
                      AND k.state IN ('draft', 'open') LIMIT 1";
            first(connection, holder, on, |row| row.get(0))
        });
        read.await
    }

    async fn history(&mut self, conversation: &FoundConversation, made: &Made) {
        let came = async {
            let messages = self.of.messages(conversation).await?;
            self.keeps_history(conversation, made, messages).await
        };
        let came = came.await;
        if self.kept(&conversation.key, came).is_some() {
            self.done.histories += 1;
        }
    }

    async fn keeps_history(
        &self,
        conversation: &FoundConversation,
        made: &Made,
        messages: Vec<Message>,
    ) -> Result<(), ActError> {
        let (project_id, actor_id) = (self.project.id.clone(), self.cause.actor_id.clone());
        let (conversation, made) = (conversation.clone(), made.clone());
        let write = move |writing: &Writing<'_>| {
            let from = (conversation.key.as_str(), &conversation.said);
            brings_history(writing, (&project_id, &made), from, &actor_id, &messages)
        };
        self.of.parts.ledger.write(None, write).await
    }

    async fn makes_worktree(
        &self,
        bound: &Bound,
        worktree: &FoundWorktree,
    ) -> Result<Made, ActError> {
        let parts = &self.of.parts;
        let (git, path) = (&parts.git, Path::new(&worktree.path));
        let base = bound.base.as_deref().unwrap_or("main");
        let there = format!("origin/{base}");
        let mut base_commit = git.git(path, ["merge-base", "HEAD", &there]).await.ok();
        if base_commit.is_none() {
            base_commit = git.git(path, ["merge-base", "HEAD", base]).await.ok();
        }
        let project_id = self.project.id.clone();
        let rule = self.of.read(move |connection| {
            let rule = "SELECT json_extract(rules, '$.branchPattern') AS pattern FROM policies WHERE project_id = ?1
                  ORDER BY revision DESC LIMIT 1";
            first(connection, rule, [project_id], |row| row.get::<_, Option<String>>(0))
        });
        let rule = rule.await?.flatten();
        let folder_id = (parts.ledger)
            .write(None, |writing| {
                Ok::<_, ActError>(writing.id::<kinds::Folder>()?)
            })
            .await?;
        // Detached, its work is only its folder's HEAD, which its tool may remove: kept under a ref of Althar's own, as a
        // removed folder's last commit is, so it comes back from there, never from where it branched off.
        if worktree.branch.is_none() && COMMIT.test(&worktree.head) {
            let kept = format!("{KEPT}{folder_id}");
            let keeping = ["update-ref", &kept, &worktree.head];
            git.git(Path::new(&bound.path), keeping).await?;
        }
        let home = parts.places.home.clone();
        let home = on_disk(move || real(&home)).await.unwrap_or_default();
        let making = Making {
            project: self.project.clone(),
            binding: bound.clone(),
            title: task_title_of(worktree),
            description: describe_worktree(worktree),
            request: worktree.asked.clone(),
            actor_id: self.cause.actor_id.clone(),
            device_id: parts.instance.device_id.clone(),
            folder: Folder::Theirs {
                id: folder_id,
                path: worktree.path.clone(),
                branch: worktree.branch.clone(),
                tool: worktree.tool,
                rule: rule_of(NameKind::Branch, rule.as_deref()).map(str::to_owned),
            },
            base_commit: commit(base_commit),
        };
        let its = worktree.clone();
        let made = (parts.ledger)
            .write(None, move |writing| {
                let made = making.write(writing)?;
                comes_in(writing, &making, &made, &its, &home)?;
                index_task(writing, &made.task_id)?;
                Ok::<_, ActError>(made)
            })
            .await?;
        // Planned on the person's lead and reviewer, held: it waits Up next until they start it.
        if !self.steps.is_empty() {
            let of = (self.project.id.as_str(), made.task_id.as_str());
            let proposal = Proposal {
                project_id: self.project.id.clone(),
                task_id: made.task_id.clone(),
                steps: self.steps.clone(),
                actor_id: self.cause.actor_id.clone(),
                held: true,
                end: parts.changes.end_for(of, false).await?,
                here: worktree.branch.is_none(),
                ..Proposal::default()
            };
            parts.plans.propose(proposal).await?;
        }
        Ok(made)
    }

    /// Conversations picked on their own: into the task their worktree became, else each an aside.
    async fn conversations(&mut self, picked: &[String]) -> Result<(), ActError> {
        let find = |key: &String| {
            let found = self.found.conversations.iter().find(|one| one.key == *key);
            (key.clone(), found.cloned())
        };
        let mut asked: Vec<(String, Option<FoundConversation>)> = picked.iter().map(find).collect();
        asked.sort_by(|(_, a), (_, b)| {
            let begun = |one: &Option<FoundConversation>| {
                one.as_ref()
                    .and_then(|one| one.said.started_at.clone())
                    .unwrap_or_default()
            };
            begun(a).cmp(&begun(b))
        });
        for (key, conversation) in asked {
            let Some(conversation) = conversation else {
                self.fails(&key, "It isn’t on this computer any more.");
                continue;
            };
            if self.of.brought(&self.project.id, &key).await?.is_some() {
                continue;
            }
            let owner = match &conversation.worktree {
                Some(worktree) => self.of.brought(&self.project.id, worktree).await?,
                None => None,
            };
            if let Some(task_id) = owner {
                let task = task_id.clone();
                let thread = self.of.read(move |connection| {
                    let thread =
                        "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task' LIMIT 1";
                    first(connection, thread, [task], |row| row.get(0))
                });
                if let Some(thread_id) = thread.await? {
                    let made = Made { task_id, thread_id };
                    self.history(&conversation, &made).await;
                }
                continue;
            }
            self.aside(&conversation).await;
        }
        Ok(())
    }

    async fn aside(&mut self, conversation: &FoundConversation) {
        let key = conversation.key.as_str();
        let paths: Vec<_> = self.bound.iter().map(|one| one.path.clone()).collect();
        let cwd = conversation.said.cwd.clone();
        let at = on_disk(move || {
            let here = |path: &String| cwd == *path || within(&cwd, &real(Path::new(path)));
            paths.iter().position(here)
        });
        let at = at.await.flatten().unwrap_or_default();
        let Some(bound) = self.bound.get(at).cloned() else {
            return;
        };
        // Nothing said in it, as a session left at its first prompt's tool call: no aside of nothing.
        let said = self.of.messages(conversation).await;
        let Some(said) = self.kept(key, said) else {
            return;
        };
        if said.is_empty() {
            return self.fails(key, "Nothing was said in it.");
        }
        let came = self.makes_aside(&bound, conversation, said).await;
        if let Some(made) = self.kept(key, came) {
            self.done.asides.push(made.task_id);
        }
    }

    /// The chat and its history in one transaction: one whose history can't go in isn't made at all, so trying again finds
    /// nothing of it and makes it once.
    async fn makes_aside(
        &self,
        bound: &Bound,
        conversation: &FoundConversation,
        said: Vec<Message>,
    ) -> Result<Made, ActError> {
        let parts = &self.of.parts;
        let (git, path) = (&parts.git, Path::new(&bound.path));
        let base = bound.base.as_deref().unwrap_or("main");
        let of = |at: String| ["rev-parse".to_owned(), "--verify".to_owned(), at];
        let there = of(format!("origin/{base}^{{commit}}"));
        let mut base_commit = git.git(path, there).await.ok();
        if base_commit.is_none() {
            let here = of(format!("{base}^{{commit}}"));
            base_commit = git.git(path, here).await.ok();
        }
        let from = conversation.said.clone();
        let making = Making {
            project: self.project.clone(),
            binding: bound.clone(),
            title: aside_title(&from.title),
            description: format!(
                "A conversation brought in from {}, had in {}.",
                agent_name(from.agent),
                from.cwd
            ),
            request: None,
            actor_id: self.cause.actor_id.clone(),
            device_id: parts.instance.device_id.clone(),
            folder: Folder::Copy(parts.worktree_root.clone()),
            base_commit: commit(base_commit),
        };
        let key = conversation.key.clone();
        let write = move |writing: &Writing<'_>| {
            let made = making.write(writing)?;
            let payload = fields! { "agent" => from.agent.as_str(), "id" => from.id.as_str() };
            brought_in(writing, &making, &made, payload)?;
            index_task(writing, &made.task_id)?;
            let (into, actor) = ((making.project.id.as_str(), &made), &making.actor_id);
            brings_history(writing, into, (&key, &from), actor, &said)?;
            Ok::<_, ActError>(made)
        };
        parts.ledger.write(None, write).await
    }

    /// What is said of what didn't come in; nothing where all of it did.
    fn missed(&self, picked: &Picked) -> Option<Says> {
        let done = &self.done;
        if done.failed.is_empty() {
            return None;
        }
        let nothing = done.tasks.is_empty()
            && done.asides.is_empty()
            && done.setups == 0
            && done.histories == 0;
        let retried = |keys: &[String]| {
            let again = keys.iter().filter(|key| self.again.contains(*key));
            again.cloned().collect::<Vec<_>>()
        };
        let mut missed = Vec::new();
        // A worktree's own conversation that didn't come with it is tried again on its own, into its task.
        let mut conversations: Vec<String> = Vec::new();
        for Missed { key, why } in &done.failed {
            missed.push((self.name_of(key), why.clone()));
            if self.again.contains(key)
                && !picked.worktrees.contains(key)
                && !picked.setups.contains(key)
                && !conversations.contains(key)
            {
                conversations.push(key.clone());
            }
        }
        Some(Says {
            title: match nothing {
                true => NOTHING_CAME,
                false => "Not everything picked from other tools came in",
            },
            missed,
            worktrees: retried(&picked.worktrees),
            setups: retried(&picked.setups),
            conversations,
        })
    }

    fn name_of(&self, key: &str) -> String {
        let found = &self.found;
        if let Some(worktree) = found.worktrees.iter().find(|one| one.key == key) {
            return worktree.name.clone();
        }
        if let Some(setup) = found.setups.iter().find(|one| one.key == key) {
            let tool = tool_name(setup.setup.tool);
            return format!("{tool}’s setup for {}", setup.repository);
        }
        match found.conversations.iter().find(|one| one.key == key) {
            Some(conversation) => format!("“{}”", conversation.said.title),
            None => "Something picked".to_owned(),
        }
    }
}

/// The fact that a task was brought in, with what it is of.
fn brought_in(
    writing: &Writing<'_>,
    making: &Making,
    made: &Made,
    payload: Json,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(&making.project.id),
        aggregate_type: AggregateType::Task,
        aggregate_id: &made.task_id,
        revision: 1,
        kind: "task.brought_in",
        payload,
        actor_id: &making.actor_id,
        command_id: None,
    })?;
    Ok(())
}

/// A worktree's task, kept as brought in, with the line in its thread that says where it came from.
fn comes_in(
    writing: &Writing<'_>,
    making: &Making,
    made: &Made,
    worktree: &FoundWorktree,
    home: &str,
) -> Result<(), ActError> {
    let kept = Kept {
        key: &worktree.key,
        kind: BroughtKind::Worktree,
        tool: worktree.tool,
        task_id: Some(&made.task_id),
        binding_id: Some(&making.binding.id),
    };
    keeps(writing, &making.project.id, &kept)?;
    // A folder as the person knows the place: under their home, from ~.
    let mut at = match worktree.path.get(home.len()..) {
        Some(rest) if within(&worktree.path, home) => format!("~{rest}"),
        _ => worktree.path.clone(),
    };
    if let Some(branch) = &worktree.branch {
        at = format!("{at} · {branch}");
    }
    let title = match worktree.tool {
        althar_domain::OtherTool::Hand => "Brought in: a worktree made by hand".to_owned(),
        tool => format!("Brought in from {}", tool_name(tool)),
    };
    let (tool, path) = (worktree.tool.as_str(), worktree.path.as_str());
    let notice = content!(Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => title,
        "description" => at,
        "role" => "brought",
        "brought" => fields! { "tool" => tool, "path" => path },
    );
    let place = At::of(&making.project.id, &made.thread_id);
    add_at(writing, &place, &notice, &writing.timestamp()?, None)?;
    let payload = fields! { "tool" => tool, "path" => path, "branch" => worktree.branch.clone() };
    brought_in(writing, making, made, payload)
}
