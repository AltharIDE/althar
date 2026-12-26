//! A project's settings' view model (the renderer's `features/projectSettings/useProjectSettings.ts`): its name and ink,
//! changed in place, its rules, the notes its coordinator keeps, and removing it. A new name or ink shows at once, and
//! goes to the runtime one change after another; the projects are read again at once too, so it shows everywhere before
//! the feed is heard. One that didn't hold goes back, and says why. So do the switches, each a rule saved as the rules
//! screen saves one, and a note dropped or said in other words. Removing it from Althar is asked in a dialog first.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    AfterMergeRule, DropProjectNotePayload, EditProjectNotePayload, Lane, LookForConflictsPayload,
    ProjectInk, ProjectList, ProjectNote, ProjectPulse, ProjectRulesView, ProjectSummary,
    RemoveProjectPayload, RenameProjectPayload, SetProjectInkPayload, SetProjectRulesPayload,
    TrustedBot, WorksIn, calls,
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::data::in_turn::InTurn;
use crate::model::{Scope, State};
use crate::shared::unsent::Unsent;

/// One of the three permissions for skill and OpenSpec files in its repositories, as the rule names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepositoryFile {
    Skills,
    Openspec,
    Push,
}

/// Something the person chose, and which change it was, in the order they were made.
#[derive(Clone, Debug)]
struct Chosen<T> {
    value: T,
    change: u64,
}

/// A rule the person switched, held over what is read: which change it was, and the revision its reply kept it as, once
/// it came.
#[derive(Clone, Debug)]
struct Held {
    value: Value,
    change: u64,
    revision: Option<f64>,
}

/// Why a change didn't hold: a rule's, by its name in the contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleFailed {
    pub rule: &'static str,
    pub message: String,
}

/// Since it was last asked to look for conflicts: looking, or why it couldn't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Looked {
    Asked,
    Failed(String),
}

#[derive(Default)]
struct Inner {
    name: Option<Chosen<String>>,
    ink: Option<Chosen<ProjectInk>>,
    /// A failure is said until a later change holds.
    failed: Option<Chosen<String>>,
    switched: BTreeMap<&'static str, Held>,
    rule_failed: Option<RuleFailed>,
    looked: Option<Looked>,
    note_failed: Option<String>,
    /// What the person said of notes that didn't hold, by id, there again to say.
    notes_unsent: Vec<(String, String)>,
    /// What was last said of each note, so only the last comes back.
    notes_said: HashMap<String, String>,
    removing: bool,
    busy: bool,
    error: Option<String>,
}

pub struct ProjectSettingsModel {
    project_id: String,
    workspace: Rc<Workspace>,
    scope: Scope,
    projects: Watch<ProjectList>,
    rules: Watch<ProjectRulesView>,
    notes: Watch<Vec<ProjectNote>>,
    pulse: Watch<ProjectPulse>,
    inner: State<Inner>,
    /// The name the person gave it, where that didn't hold.
    unsent: Unsent,
    /// One change after another, so the last one chosen is the one kept.
    queue: InTurn,
    made: Rc<Cell<u64>>,
}

/// `rules` with one of them as the person switched it.
fn with_rule(rules: &ProjectRulesView, rule: &str, value: &Value) -> ProjectRulesView {
    let mut all = serde_json::to_value(rules).unwrap_or_default();
    if let Some(all) = all.as_object_mut() {
        all.insert(rule.to_owned(), value.clone());
    }
    serde_json::from_value(all).unwrap_or_else(|_| rules.clone())
}

impl ProjectSettingsModel {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        scope: &Scope,
    ) -> Rc<ProjectSettingsModel> {
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        Rc::new(ProjectSettingsModel {
            project_id: project_id.to_owned(),
            projects: reads.watch(&keys::projects(), true, told()),
            rules: reads.watch(&keys::rules(project_id), true, told()),
            notes: reads.watch(&keys::notes(project_id), true, told()),
            pulse: reads.watch(&keys::pulse(project_id), true, told()),
            inner: State::new(Inner::default(), scope),
            unsent: Unsent::new(scope),
            queue: InTurn::new(scope),
            made: Rc::default(),
            scope: scope.clone(),
            workspace,
        })
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    /// It shows, or is kept hidden.
    pub fn set_shown(&self, shown: bool) {
        self.projects.set_shown(shown);
        self.rules.set_shown(shown);
        self.notes.set_shown(shown);
        self.pulse.set_shown(shown);
    }

    pub fn project(&self) -> Option<ProjectSummary> {
        let list = self.projects.data()?;
        list.projects
            .iter()
            .find(|one| one.id == self.project_id)
            .cloned()
    }

    /// Its name as the person last chose it, before the runtime has said so.
    pub fn name(&self) -> Option<String> {
        self.inner
            .read(|inner| inner.name.as_ref().map(|chosen| chosen.value.clone()))
            .or_else(|| self.project().map(|project| project.name))
    }

    pub fn ink(&self) -> Option<ProjectInk> {
        self.inner
            .read(|inner| inner.ink.as_ref().map(|chosen| chosen.value))
            .or_else(|| self.project().map(|project| project.ink))
    }

    /// The other projects' names, by the ink each has: the first to take each.
    pub fn taken(&self) -> Vec<(ProjectInk, String)> {
        let mut taken: Vec<(ProjectInk, String)> = Vec::new();
        for other in self
            .projects
            .data()
            .iter()
            .flat_map(|list| &list.projects)
            .filter(|one| one.id != self.project_id)
        {
            if !taken.iter().any(|(ink, _)| *ink == other.ink) {
                taken.push((other.ink, other.name.clone()));
            }
        }
        taken
    }

    /// Why the last new name or ink didn't hold.
    pub fn failed(&self) -> Option<String> {
        self.inner
            .read(|inner| inner.failed.as_ref().map(|failed| failed.value.clone()))
    }

    /// Its merged work by day; none until it is read, or where it couldn't be.
    pub fn pulse(&self) -> Option<Rc<ProjectPulse>> {
        self.pulse.data()
    }

    fn next(&self) -> u64 {
        self.made.set(self.made.get() + 1);
        self.made.get()
    }

    /// Sends a choice shown already, in its turn, and reads the projects again; then only this change's own choice goes,
    /// to the runtime's word or back: a later one of the same thing stays shown.
    fn choose<W>(
        &self,
        mine: u64,
        send: impl FnOnce() -> W + 'static,
        settle: impl Fn(&mut Inner, u64) + 'static,
    ) where
        W: Future<Output = Result<(), Failed>> + 'static,
    {
        let (inner, workspace) = (self.inner.clone(), self.workspace.clone());
        self.queue.then(move || async move {
            let failure = send().await.err();
            if failure.is_none() {
                let read = keys::projects();
                let _ = workspace.reads().fetch_since(&read, Lane::Immediate).await;
            }
            inner.update(|inner| {
                settle(inner, mine);
                match failure {
                    Some(failure) => {
                        inner.failed = Some(Chosen {
                            value: failure.words(),
                            change: mine,
                        });
                    }
                    None => {
                        inner.failed.take_if(|failed| failed.change < mine);
                    }
                }
            });
        });
    }

    /// The name that didn't go through, there to send again.
    pub fn name_unsent(&self) -> Option<String> {
        self.unsent.of("name")
    }

    pub fn rename(&self, name: &str) {
        let mine = self.next();
        let sending = self.unsent.say("name", name);
        self.inner.update(|inner| {
            inner.name = Some(Chosen {
                value: name.to_owned(),
                change: mine,
            });
        });
        let (workspace, project_id, name) = (
            self.workspace.clone(),
            self.project_id.clone(),
            name.to_owned(),
        );
        self.choose(
            mine,
            move || async move {
                let renamed = workspace
                    .calls()
                    .call::<calls::RenameProject>(RenameProjectPayload {
                        command_id: command_id(),
                        project_id,
                        name,
                        ..Default::default()
                    })
                    .await;
                sending.went(renamed.is_ok());
                renamed
            },
            |inner, mine| {
                inner.name.take_if(|chosen| chosen.change == mine);
            },
        );
    }

    pub fn set_ink(&self, ink: ProjectInk) {
        let mine = self.next();
        self.inner.update(|inner| {
            inner.ink = Some(Chosen {
                value: ink,
                change: mine,
            });
        });
        let (workspace, project_id) = (self.workspace.clone(), self.project_id.clone());
        self.choose(
            mine,
            move || {
                workspace
                    .calls()
                    .call::<calls::SetProjectInk>(SetProjectInkPayload {
                        command_id: command_id(),
                        project_id,
                        ink,
                        extra: Default::default(),
                    })
            },
            |inner, mine| {
                inner.ink.take_if(|chosen| chosen.change == mine);
            },
        );
    }

    /// Its rules, with each one switched held over what is read until a read has it; none until they are read.
    pub fn rules(&self) -> Option<ProjectRulesView> {
        let read = self.rules.data()?;
        let inner = self.inner.get();
        Some(
            inner
                .switched
                .iter()
                // A read that has a switch's own revision says it from here.
                .filter(|(_, held)| held.revision.is_none_or(|kept| read.revision.0 < kept))
                .fold((*read).clone(), |rules, (rule, held)| {
                    with_rule(&rules, rule, &held.value)
                }),
        )
    }

    /// Switches a rule: shown at once; the rules as kept once saved, or as they were, with why, when it isn't. One switched
    /// a moment after another never flicks back as the first's reply, or a read from between them, lands.
    fn set_rule(&self, rule: &'static str, value: &impl Serialize) {
        let value = serde_json::to_value(value).unwrap_or_default();
        let shown = value.clone();
        self.save_rule(rule, value.clone(), move |rules| {
            with_rule(rules, rule, &shown)
        });
    }

    /// Saves `rule` as `asked`, shown meanwhile as `shows` has the rules.
    fn save_rule(
        &self,
        rule: &'static str,
        asked: Value,
        shows: impl Fn(&ProjectRulesView) -> ProjectRulesView + 'static,
    ) {
        let mine = self.next();
        let read = keys::rules(&self.project_id);
        let shown = self.rules.data().map(|rules| shows(&rules));
        let Some(value) = shown
            .and_then(|rules| serde_json::to_value(rules).ok())
            .and_then(|rules| rules.get(rule).cloned())
        else {
            return;
        };
        self.inner.update(|inner| {
            inner.rule_failed = None;
            inner.switched.insert(
                rule,
                Held {
                    value,
                    change: mine,
                    revision: None,
                },
            );
        });
        let payload = json!({
            "commandId": command_id(), "projectId": self.project_id, rule: asked,
        });
        let Ok(payload) = serde_json::from_value::<SetProjectRulesPayload>(payload) else {
            return;
        };
        let (inner, workspace, made) = (
            self.inner.clone(),
            self.workspace.clone(),
            self.made.clone(),
        );
        self.queue.then(move || async move {
            let kept = workspace
                .calls()
                .call::<calls::SetProjectRules>(payload)
                .await;
            match kept {
                Ok(kept) => {
                    // Held until a read has this revision; the reply is that read only where no switch was made since,
                    // whose own is newer.
                    inner.update(|inner| {
                        if let Some(held) = inner
                            .switched
                            .get_mut(rule)
                            .filter(|held| held.change == mine)
                        {
                            held.revision = Some(kept.revision.0);
                        }
                    });
                    if made.get() == mine {
                        workspace
                            .reads()
                            .set::<ProjectRulesView>(&read.key, |_| Some(kept));
                    }
                }
                Err(failure) => {
                    inner.update(|inner| {
                        if inner
                            .switched
                            .get(rule)
                            .is_some_and(|held| held.change == mine)
                        {
                            inner.switched.remove(rule);
                        }
                        inner.rule_failed = Some(RuleFailed {
                            rule,
                            message: failure.words(),
                        });
                    });
                    workspace
                        .reads()
                        .invalidate(&read.key, Again::Shown, Lane::Immediate);
                }
            }
        });
    }

    /// Which rule didn't hold, and why.
    pub fn rule_failed(&self) -> Option<RuleFailed> {
        self.inner.get().rule_failed.clone()
    }

    /// Its leads resolve conflicts on their own (ADR-030), or not.
    pub fn set_resolve_conflicts(&self, on: bool) {
        self.set_rule("resolveConflicts", &on);
    }

    /// Its leads' commits go up on their own as each turn ends (ADR-072), or not.
    pub fn set_push_commits(&self, on: bool) {
        self.set_rule("pushCommits", &on);
    }

    /// A task's screenshots go up to its pull request on their own (ADR-077), or not.
    pub fn set_post_screenshots(&self, on: bool) {
        self.set_rule("postScreenshots", &on);
    }

    /// Moves a task's issue along with it, or not.
    pub fn set_move_issues(&self, on: bool) {
        self.set_rule("moveIssues", &on);
    }

    /// Links a task's pull request on its issue as it opens, or not.
    pub fn set_link_issues(&self, on: bool) {
        self.set_rule("linkIssues", &on);
    }

    /// Where new tasks start: in the person's checkout, or a worktree of their own (ADR-091).
    pub fn set_works_in(&self, works_in: &WorksIn) {
        self.set_rule("worksIn", works_in);
    }

    /// What an explicitly requested review after merge brings back.
    pub fn set_after_merge_review(&self, rule: &AfterMergeRule) {
        self.set_rule("afterMergeReview", rule);
    }

    /// Allows or holds back skill or OpenSpec files in a task's commits, or pushing them. The three are one rule: each
    /// switch sends all three, the one switched as now chosen, the others as last shown.
    pub fn set_repository_file(&self, file: RepositoryFile, on: bool) {
        let Some(mut files) = self.rules().map(|rules| rules.repository_files) else {
            return;
        };
        match file {
            RepositoryFile::Skills => files.write_skills = on,
            RepositoryFile::Openspec => files.write_open_spec = on,
            RepositoryFile::Push => files.push_protected = on,
        }
        self.set_rule("repositoryFiles", &files);
    }

    /// Whether its leads hear a bot, by its account: trusted, or not. The list goes whole, as last shown with this bot
    /// switched; a bot untrusted stays suggested, to trust again.
    pub fn set_trusts_bot(&self, login: &str, on: bool) {
        let Some(now) = self.rules() else { return };
        let known = now
            .trusted_bots
            .iter()
            .chain(&now.suggested_bots)
            .find(|one| one.login == login)
            .cloned();
        let bot = known.unwrap_or_else(|| TrustedBot {
            login: login.to_owned(),
            name: login.to_owned(),
            ..Default::default()
        });
        let without = |all: &[TrustedBot]| -> Vec<TrustedBot> {
            all.iter()
                .filter(|one| one.login != login)
                .cloned()
                .collect()
        };
        let (mut trusted, mut suggested) =
            (without(&now.trusted_bots), without(&now.suggested_bots));
        if on {
            trusted.push(bot);
        } else {
            suggested.insert(0, bot);
        }
        // Those suggested aren't a rule the person sets: they show with the read, at once.
        self.workspace
            .reads()
            .set::<ProjectRulesView>(&keys::rules(&self.project_id).key, |was| {
                Some(ProjectRulesView {
                    suggested_bots: suggested,
                    ..was?.clone()
                })
            });
        let logins: Vec<&str> = trusted.iter().map(|one| one.login.as_str()).collect();
        let asked = json!(logins);
        self.save_rule("trustedBots", asked, move |rules| ProjectRulesView {
            trusted_bots: trusted.clone(),
            ..rules.clone()
        });
    }

    /// Looks at each open task now for a conflict with its default branch, under the project's rules (ADR-030).
    pub fn look_for_conflicts(&self) {
        let looking =
            self.workspace
                .calls()
                .call::<calls::LookForConflicts>(LookForConflictsPayload {
                    command_id: command_id(),
                    project_id: self.project_id.clone(),
                    ..Default::default()
                });
        self.inner
            .update(|inner| inner.looked = Some(Looked::Asked));
        let inner = self.inner.clone();
        self.scope.detach(async move {
            if let Err(failure) = looking.await {
                inner.update(|inner| inner.looked = Some(Looked::Failed(failure.words())));
            }
        });
    }

    pub fn looked(&self) -> Option<Looked> {
        self.inner.get().looked.clone()
    }

    /// The decisions its coordinator keeps, oldest first (ADR-031); none until they are read.
    pub fn notes(&self) -> Option<Rc<Vec<ProjectNote>>> {
        self.notes.data()
    }

    /// Why the last note dropped is still there, or the last one changed says what it did.
    pub fn note_failed(&self) -> Option<String> {
        self.inner.get().note_failed.clone()
    }

    /// Shows the notes as `next` has them, sends what makes them so, and reads them again either way.
    fn change_notes(
        &self,
        next: impl FnOnce(&[ProjectNote]) -> Vec<ProjectNote>,
        send: impl Future<Output = Result<(), Failed>> + 'static,
        said: Option<(String, String)>,
    ) {
        self.inner.update(|inner| {
            inner.note_failed = None;
            if let Some((note, body)) = &said {
                inner.notes_unsent.retain(|(id, _)| id != note);
                inner.notes_said.insert(note.clone(), body.clone());
            }
        });
        let read = keys::notes(&self.project_id);
        let hold = self.workspace.reads().hold(&read.key);
        self.workspace
            .reads()
            .set::<Vec<ProjectNote>>(&read.key, |was| was.map(|was| next(was)));
        let (inner, workspace) = (self.inner.clone(), self.workspace.clone());
        self.scope.detach(async move {
            if let Err(failure) = send.await {
                inner.update(|inner| {
                    inner.note_failed = Some(failure.words());
                    if let Some((note, body)) = said
                        && inner.notes_said.get(&note) == Some(&body)
                    {
                        inner.notes_unsent.retain(|(id, _)| *id != note);
                        inner.notes_unsent.push((note, body));
                    }
                });
            }
            drop(hold);
            workspace
                .reads()
                .invalidate(&read.key, Again::Shown, Lane::Immediate);
        });
    }

    pub fn drop_note(&self, note_id: &str) {
        let send = self
            .workspace
            .calls()
            .call::<calls::DropProjectNote>(DropProjectNotePayload {
                command_id: command_id(),
                project_id: self.project_id.clone(),
                note_id: note_id.to_owned(),
                ..Default::default()
            });
        self.change_notes(
            |was| {
                was.iter()
                    .filter(|note| note.id != note_id)
                    .cloned()
                    .collect()
            },
            send,
            None,
        );
    }

    /// What the person said of notes that didn't hold, by id: there again to say.
    pub fn notes_unsent(&self) -> Vec<(String, String)> {
        self.inner.get().notes_unsent.clone()
    }

    /// Lets go of what was said of one that didn't hold: it stays as it was.
    pub fn put_note_back(&self, note_id: &str) {
        self.inner
            .update(|inner| inner.notes_unsent.retain(|(id, _)| id != note_id));
    }

    /// Says a note in the person's words: shown at once, and back as it was, saying why, where that didn't hold, with
    /// what they said there to say again.
    pub fn edit_note(&self, note_id: &str, body: &str) {
        let send = self
            .workspace
            .calls()
            .call::<calls::EditProjectNote>(EditProjectNotePayload {
                command_id: command_id(),
                project_id: self.project_id.clone(),
                note_id: note_id.to_owned(),
                body: body.to_owned(),
                ..Default::default()
            });
        self.change_notes(
            |was| {
                let mut notes = was.to_vec();
                if let Some(note) = notes.iter_mut().find(|note| note.id == note_id) {
                    note.body = body.to_owned();
                }
                notes
            },
            send,
            Some((note_id.to_owned(), body.to_owned())),
        );
    }

    /// Asking whether to remove it from Althar.
    pub fn removing(&self) -> bool {
        self.inner.get().removing
    }

    /// The removal is on its way.
    pub fn busy(&self) -> bool {
        self.inner.get().busy
    }

    /// Why it couldn't be removed.
    pub fn error(&self) -> Option<String> {
        self.inner.get().error.clone()
    }

    pub fn ask_remove(&self, asking: bool) {
        self.inner.update(|inner| {
            inner.error = None;
            inner.removing = asking;
        });
    }

    /// Removes the project: a dialog the runtime answers stays open, busy, so a refusal lands in it. Read gone, the window
    /// goes on.
    pub fn remove(&self) {
        if self.busy() {
            return;
        }
        self.inner.update(|inner| {
            inner.busy = true;
            inner.error = None;
        });
        let send = self
            .workspace
            .calls()
            .call::<calls::RemoveProject>(RemoveProjectPayload {
                command_id: command_id(),
                project_id: self.project_id.clone(),
                ..Default::default()
            });
        let (inner, workspace) = (self.inner.clone(), self.workspace.clone());
        self.scope.detach(async move {
            let failure = send.await.err();
            if failure.is_none() {
                let read = keys::projects();
                let _ = workspace.reads().fetch_since(&read, Lane::Immediate).await;
            }
            inner.update(|inner| {
                inner.busy = false;
                inner.removing = failure.is_some();
                inner.error = failure.map(|failure| failure.words());
            });
        });
    }
}
