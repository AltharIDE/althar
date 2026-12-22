//! What this computer has that the workspace hasn't (`features/settings/agents/FromThisComputer.tsx`): a workspace is
//! another computer, often another account, so the MCP servers and skills the person's agents have here aren't there, and
//! a task on it went without what a task here has. At the head of its MCP servers and of its skills, a line names those
//! this computer has that it hasn't, and adds them there in one press: a server by the app, once the person says so in a
//! dialog of the system's ([`ToolsHere`]); a skill added here from GitHub, staged there at the commit approved here and
//! approved only where its files are the very ones approved here. Added, the workspace's list has them and the line goes.
//! Nothing shows in this computer's own window, or where nothing's missing.

use std::collections::HashSet;
use std::rc::Rc;

use althar_client::elsewhere::model::{OwnSkill, ServerHere};
use althar_client::{Failed, Workspace};
use althar_contract::{StageSkillPayload, SyncedAgent, calls};
use althar_words::words;
use serde_json::json;

use super::agent_tools::{Tool, command};
use crate::host::ToolsHere;
use crate::model::{Scope, State};
use crate::shared::words::device;

/// The names a line shows before it counts the rest.
const SHOWN: usize = 8;

/// What this computer has that the workspace hasn't, by name.
pub fn missing_on<'a, A>(
    here: &'a [A],
    name: impl Fn(&A) -> &str,
    there: &HashSet<&str>,
) -> Vec<&'a A> {
    (here.iter())
        .filter(|one| !there.contains(name(one)))
        .collect()
}

/// The workspace's agents a server is added to: those signed in there, where they'll run it. Where none is yet,
/// OpenCode's, whose settings Althar writes without its program: every role gets a server from any one agent's settings.
pub fn added_to(signed_in: Vec<SyncedAgent>) -> Vec<SyncedAgent> {
    if signed_in.is_empty() {
        vec![SyncedAgent::Opencode]
    } else {
        signed_in
    }
}

enum Here {
    Servers(Vec<ServerHere>),
    Skills(Vec<OwnSkill>),
}

impl Here {
    fn missing(&self, there: &HashSet<&str>) -> Vec<String> {
        match self {
            Here::Servers(all) => missing_on(all, |one| &one.name, there)
                .into_iter()
                .map(|one| one.name.clone())
                .collect(),
            Here::Skills(all) => missing_on(all, |one| &one.name, there)
                .into_iter()
                .map(|one| one.name.clone())
                .collect(),
        }
    }
}

#[derive(Default)]
struct Inner {
    /// What this computer has; none before it has said.
    here: Option<Rc<Here>>,
    adding: Vec<String>,
    /// Held out for as long as the section is open: once the workspace's list has one, it isn't missing anyway.
    added: HashSet<String>,
    failed: Option<String>,
}

/// The line, as it is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// What it is about, whatever it is doing: its label.
    pub label: String,
    /// What it says now: that, or that it is adding them.
    pub title: String,
    pub names: Vec<String>,
    /// How many more, in words.
    pub more: Option<String>,
    pub note: Option<String>,
    /// The note says what went wrong.
    pub failed: bool,
    /// The press that adds them, in words; none while it does, or with none left.
    pub add: Option<String>,
}

pub struct FromThisComputer {
    workspace: Rc<Workspace>,
    host: Rc<dyn ToolsHere>,
    /// The workspace, by name.
    home: String,
    inner: State<Inner>,
}

impl FromThisComputer {
    pub fn new(
        kind: Tool,
        workspace: Rc<Workspace>,
        host: Rc<dyn ToolsHere>,
        home: String,
        scope: &Scope,
    ) -> Rc<FromThisComputer> {
        let inner = State::new(Inner::default(), scope);
        let (read, reads) = (inner.clone(), host.clone());
        scope.detach(async move {
            let here = match kind {
                Tool::Server => Here::Servers(reads.servers().await),
                Tool::Skill => Here::Skills(reads.skills().await),
            };
            read.update(|inner| inner.here = Some(Rc::new(here)));
        });
        Rc::new(FromThisComputer {
            workspace,
            host,
            home,
            inner,
        })
    }

    fn offered(&self, there: &HashSet<&str>) -> Vec<String> {
        self.inner.read(|inner| {
            let mut missing = (inner.here.as_ref())
                .map(|here| here.missing(there))
                .unwrap_or_default();
            missing.retain(|name| !inner.added.contains(name));
            missing
        })
    }

    /// What it says of those named: the variables the workspace needs set too, where a server reads one; and of skills,
    /// that each goes as it was approved here.
    fn about(&self, names: &[String]) -> String {
        let t = &words().app.settings.from_this_computer;
        match self.inner.get().here.as_deref() {
            Some(Here::Servers(all)) => (all.iter())
                .filter(|one| !one.reads.is_empty() && names.contains(&one.name))
                .map(|one| {
                    let reads: Vec<&str> = one.reads.iter().map(String::as_str).collect();
                    t.reads(&one.name, &reads, &self.home)
                })
                .collect::<Vec<_>>()
                .join(" "),
            Some(Here::Skills(_)) => t.skills.to_owned(),
            None => String::new(),
        }
    }

    /// The line; none where nothing of this computer's is missing there. `there` names the workspace's own.
    pub fn line(&self, there: &HashSet<&str>) -> Option<Line> {
        let t = &words().app.settings.from_this_computer;
        let offered = self.offered(there);
        let (adding, failed) = self
            .inner
            .read(|inner| (inner.adding.clone(), inner.failed.clone()));
        if offered.is_empty() && adding.is_empty() && failed.is_none() {
            return None;
        }
        let at_it = !adding.is_empty();
        let add = (!offered.is_empty() && !at_it).then(|| t.add(&self.home));
        let mut names = if at_it { adding } else { offered };
        let count = names.len() as f64;
        let label = match self.inner.get().here.as_deref() {
            Some(Here::Skills(_)) => t.missing.skills(count, device().this, &self.home),
            _ => t.missing.servers(count, device().this, &self.home),
        };
        let note = failed.clone().unwrap_or_else(|| self.about(&names));
        let more = (names.len() > SHOWN).then(|| names.split_off(SHOWN - 1).len());
        Some(Line {
            title: match at_it {
                true => t.adding(&self.home),
                false => label.clone(),
            },
            label,
            names,
            more: more.map(|more| t.more(more as f64)),
            note: (!note.is_empty()).then_some(note),
            failed: failed.is_some(),
            add,
        })
    }

    /// Adds those the line names, said at once as it goes; `reload` reads the workspace's own again once it has.
    pub fn add(
        &self,
        there: &HashSet<&str>,
        agents: Vec<SyncedAgent>,
        reload: impl Fn() + 'static,
    ) {
        let names = self.offered(there);
        let Some(here) = self.inner.get().here.clone().filter(|_| !names.is_empty()) else {
            return;
        };
        self.inner.update(|inner| {
            inner.failed = None;
            inner.adding = names.clone();
        });
        let (inner, host, workspace) = (
            self.inner.clone(),
            self.host.clone(),
            self.workspace.clone(),
        );
        self.inner.scope().detach(async move {
            let (added, failed) = match &*here {
                Here::Servers(_) => {
                    let so = host.add_servers(names.clone(), added_to(agents)).await;
                    match so.cancelled || !so.failed.is_empty() {
                        true => (Vec::new(), so.failed),
                        false => (names, Vec::new()),
                    }
                }
                Here::Skills(all) => {
                    let (mut added, mut failed) = (Vec::new(), Vec::new());
                    // Each in turn, as each writes the workspace's store.
                    for skill in all.iter().filter(|one| names.contains(&one.name)) {
                        match add_skill(&workspace, skill).await {
                            Ok(()) => added.push(skill.name.clone()),
                            Err(why) => failed.push(why),
                        }
                    }
                    (added, failed)
                }
            };
            reload();
            inner.update(|inner| {
                inner.added.extend(added);
                inner.adding.clear();
                inner.failed = (!failed.is_empty()).then(|| failed.join(" "));
            });
        });
    }
}

/// Adds a skill at the commit approved here: its files on the workspace's card must be the very ones approved here before
/// it is approved there. Why it wasn't, in words.
async fn add_skill(workspace: &Workspace, skill: &OwnSkill) -> Result<(), String> {
    let said = |failed: Failed| failed.words();
    let staging = workspace
        .calls()
        .call::<calls::StageSkill>(StageSkillPayload {
            repo: skill.repo.clone(),
            r#ref: skill.sha.clone(),
            subpath: skill.subpath.clone(),
            extra: Default::default(),
        });
    let card = staging.await.map_err(said)?;
    let source = &card.source;
    if source.sha != skill.sha || card.tree_hash != skill.tree_hash || !card.installable {
        return Err((words().app.settings.from_this_computer).changed(&skill.name));
    }
    let approving = command::<calls::ApproveSkill>(
        workspace,
        json!({
            "id": card.id, "repo": source.repo, "ref": source.r#ref, "sha": source.sha,
            "subpath": source.subpath, "treeHash": card.tree_hash, "replace": false,
        }),
    );
    approving.await.map(|_| ()).map_err(said)
}
