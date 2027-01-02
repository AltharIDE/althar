//! The skills in Althar's own store (`features/settings/agents/useSkills.ts`): finding those of a repository, reading one's
//! card before it is added, and a newer version of one from GitHub, looked for quietly as the skills open.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace};
use althar_contract::{
    Call, FindSkillsPayload, Lane, NoPayload, SkillList, SkillReviewCard, SkillSource, SkillUpdate,
    SkillsFound, StageSkillPayload, calls,
};
use althar_words::words;
use futures_lite::future::BoxedLocal;
use serde_json::json;

use super::agent_tools::command;
use crate::model::{Scope, State};

#[derive(Default)]
struct Inner {
    found: Option<Rc<SkillsFound>>,
    card: Option<Rc<SkillReviewCard>>,
    updates: Vec<Rc<SkillReviewCard>>,
    /// The ids of those with a newer version, each beside its card in `updates`.
    ready: Vec<String>,
    busy: bool,
    error: Option<String>,
    adding: bool,
}

pub struct SkillsModel {
    workspace: Rc<Workspace>,
    watch: Watch<SkillList>,
    inner: State<Inner>,
    checked: Cell<bool>,
}

/// How a card stands to what is installed: from the same folder of the same repository, approving it updates it; from
/// anywhere else it replaces the one of the same name, and says where that one is from.
pub fn installs_over(card: &SkillReviewCard) -> (bool, Option<String>) {
    let Some(installed) = &card.installed else {
        return (false, None);
    };
    let github = installed.source == SkillSource::Github;
    let update = github
        && installed.repo.as_ref() == Some(&card.source.repo)
        && installed.subpath.as_ref() == Some(&card.source.subpath);
    if update {
        return (true, None);
    }
    let from = if github {
        installed.repo.clone().unwrap_or_else(|| "GitHub".into())
    } else {
        words().app.settings.setting.skills_from_folder.to_owned()
    };
    (false, Some(from))
}

impl SkillsModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<SkillsModel> {
        let told = scope.clone();
        Rc::new(SkillsModel {
            watch: workspace
                .reads()
                .watch(&keys::skills(), true, move || told.changed()),
            workspace,
            inner: State::new(Inner::default(), scope),
            checked: Cell::new(false),
        })
    }

    pub fn list(&self) -> Option<Rc<SkillList>> {
        self.watch.data()
    }

    pub fn unread(&self) -> Option<String> {
        self.watch.failed().map(|failed| failed.words())
    }

    pub fn reload(&self) {
        reread(&self.workspace);
    }

    pub fn found(&self) -> Option<Rc<SkillsFound>> {
        self.inner.get().found.clone()
    }

    pub fn card(&self) -> Option<Rc<SkillReviewCard>> {
        self.inner.get().card.clone()
    }

    /// Whether a skill has a newer version to review.
    pub fn available(&self, id: &str) -> bool {
        self.inner.get().ready.iter().any(|one| one == id)
    }

    pub fn busy(&self) -> bool {
        self.inner.get().busy
    }

    pub fn error(&self) -> Option<String> {
        self.inner.get().error.clone()
    }

    /// Finding one to add, or reviewing a newer version: its dialog is open.
    pub fn reviewing(&self) -> bool {
        self.inner
            .read(|inner| inner.adding || inner.card.is_some())
    }

    pub fn start_adding(&self) {
        // What went wrong of another on the page isn't this one's.
        self.inner.update(|inner| {
            inner.adding = true;
            inner.error = None;
        });
    }

    /// From the review back to the folders found.
    pub fn back(&self) {
        self.inner.update(|inner| {
            inner.card = None;
            inner.error = None;
        });
    }

    /// The dialog shuts.
    pub fn close(&self) {
        self.inner.update(|inner| {
            inner.card = None;
            inner.error = None;
            inner.adding = false;
        });
    }

    /// Looks quietly for newer versions, once, where any is from GitHub: nothing says where it couldn't be asked.
    pub fn look(&self) {
        let from_github = self.list().is_some_and(|list| {
            list.skills
                .iter()
                .any(|skill| skill.source == SkillSource::Github)
        });
        if !from_github || self.checked.replace(true) {
            return;
        }
        let checking = self
            .workspace
            .calls()
            .call::<calls::CheckSkillUpdates>(NoPayload);
        let inner = self.inner.clone();
        self.inner.scope().detach(async move {
            let Ok(updates) = checking.await else { return };
            inner.update(|inner| {
                for update in updates {
                    if let SkillUpdate::Available(update) = update {
                        inner.ready.push(update.id);
                        inner.updates.push(Rc::new(update.card));
                    }
                }
            });
        });
    }

    fn run<A: 'static>(
        &self,
        work: BoxedLocal<Result<A, Failed>>,
        then: impl FnOnce(&mut Inner, A) + 'static,
    ) {
        self.inner.update(|inner| {
            inner.busy = true;
            inner.error = None;
        });
        let inner = self.inner.clone();
        self.inner.scope().detach(async move {
            let done = work.await;
            inner.update(|inner| {
                inner.busy = false;
                match done {
                    Ok(value) => then(inner, value),
                    Err(failed) => inner.error = Some(failed.words()),
                }
            });
        });
    }

    pub fn find(&self, source: &str) {
        let finding = self
            .workspace
            .calls()
            .call::<calls::FindSkills>(FindSkillsPayload {
                source: source.to_owned(),
                ..Default::default()
            });
        self.run(finding, |inner, found| {
            inner.found = Some(Rc::new(found));
            inner.card = None;
        });
    }

    pub fn review(&self, subpath: &str) {
        let Some(found) = self.found() else { return };
        let staging = self
            .workspace
            .calls()
            .call::<calls::StageSkill>(StageSkillPayload {
                repo: found.repo.clone(),
                r#ref: found.r#ref.clone(),
                subpath: subpath.to_owned(),
                extra: Default::default(),
            });
        self.run(staging, |inner, card| inner.card = Some(Rc::new(card)));
    }

    pub fn review_update(&self, id: &str) {
        self.inner.update(|inner| {
            let at = inner.ready.iter().position(|one| one == id);
            if let Some(at) = at {
                inner.error = None;
                inner.card = Some(inner.updates[at].clone());
            }
        });
    }

    /// Adds the skill whose card is open; `replace` says the person let it take another's place.
    pub fn install(&self, replace: bool) {
        let Some(card) = self.card() else { return };
        let source = &card.source;
        let approving = command::<calls::ApproveSkill>(
            &self.workspace,
            json!({
                "id": card.id, "repo": source.repo, "ref": source.r#ref, "sha": source.sha,
                "subpath": source.subpath, "treeHash": card.tree_hash, "replace": replace,
            }),
        );
        let (workspace, id) = (self.workspace.clone(), card.id.clone());
        self.run(approving, move |inner, _| {
            inner.card = None;
            inner.found = None;
            inner.adding = false;
            if let Some(at) = inner.ready.iter().position(|one| *one == id) {
                inner.ready.remove(at);
                inner.updates.remove(at);
            }
            reread(&workspace);
        });
    }

    /// Its links come out of each agent's folder; the store is read again once it is gone.
    pub fn remove(&self, id: &str) {
        let removing = command::<calls::UninstallSkill>(&self.workspace, json!({ "id": id }));
        let workspace = self.workspace.clone();
        self.run(removing, move |_, ()| reread(&workspace));
    }

    pub fn can<C: Call>(&self) -> bool {
        self.workspace.calls().can_call(C::RULES.tag)
    }
}

/// The store, and each agent's own folder, read again.
fn reread(workspace: &Workspace) {
    let reads = workspace.reads();
    reads.refetch(&keys::skills().key, Lane::Immediate);
    reads.refetch(&keys::agent_tools().key, Lane::Immediate);
}
