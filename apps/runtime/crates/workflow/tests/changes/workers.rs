//! A worker that keeps a task's folder, for tests of what comes back from it: a clone of the worktree, which sends its commits as a
//! worker does, and fails as a test says.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use althar_rt_place::workers::back::SendsWork;
use althar_rt_workers::execution::{At, BranchPush, Bundled, NotPushed, PushFailed, SentBack};
use althar_rt_workers::runs::files::Ref;
use althar_rt_workers::runs::settled::Refused;
use futures_util::future::BoxFuture;

use crate::merged::id;
use crate::stage::{Stage, TASK};
use crate::waiting::git;

/// The worker the task is placed on.
pub const WORKER: &str = "wrk_00000000000000000000000000000001";

impl Stage {
    /// Has the task's accepted plan place it on the worker.
    pub fn places_on_worker(&self) {
        self.run(&format!(
        "INSERT INTO workflow_definitions (id, name, created_at) VALUES ('{definition}', 'by hand', '2026-11-02T08:00:00.000Z');
         INSERT INTO workflow_versions (id, definition_id, version, content_hash, definition, created_at)
           VALUES ('{version}', '{definition}', 1, '{hash}', '{{}}', '2026-11-02T08:00:00.000Z');
         INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, state, parameters, proposed_by_actor_id, proposed_at, decided_at)
           SELECT '{plan}', project_id, id, '{version}', 'accepted', '{{\"workerId\":\"{WORKER}\"}}', created_by_actor_id, created_at, created_at
           FROM tasks WHERE id = '{TASK}'",
        hash = "5".repeat(64),
        definition = id("wdef", 7),
        version = id("wver", 7),
        plan = id("plan", 7),
    ));
    }
}

type Meanwhile = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub struct FakeWorkers {
    checkout: Mutex<Option<PathBuf>>,
    failing: Mutex<Option<PushFailed>>,
    meanwhile: Mutex<Option<Meanwhile>>,
    refusing: Mutex<Option<String>>,
    /// The worktrees asked for, each time.
    pub asked: Mutex<Vec<String>>,
    /// The pushes asked of it, each time, and whether it keeps a folder to push from.
    pub pushes: Mutex<Vec<BranchPush>>,
    pub keeps: Mutex<bool>,
    /// The refs brought to its checkout, by name, each time.
    pub brought: Mutex<Vec<String>>,
}

impl FakeWorkers {
    /// Its checkout of a worktree, cloned as it is now.
    pub fn checks_out(&self, worktree: &Path) -> PathBuf {
        let there = worktree.with_file_name("there");
        let (from, to) = (worktree.to_str().unwrap(), there.to_str().unwrap());
        git(worktree, &["clone", "-q", from, to]);
        *self.checkout.lock().unwrap() = Some(there.clone());
        there
    }

    /// Fails so from now on, until it is cleared.
    pub fn fails(&self, why: NotPushed, said: &str) {
        let said = said.to_owned();
        *self.failing.lock().unwrap() = Some(PushFailed { why, said });
    }

    pub fn clears(&self) {
        *self.failing.lock().unwrap() = None;
    }

    /// Refuses pushes in git's words there.
    #[cfg(unix)]
    pub fn refuses_pushes(&self, said: &str) {
        *self.refusing.lock().unwrap() = Some(said.to_owned());
    }

    /// Does something on this computer as the worker next sends, once.
    pub fn as_it_sends(&self, happens: impl FnOnce() + Send + 'static) {
        *self.meanwhile.lock().unwrap() = Some(Box::new(happens));
    }

    fn failed(&self) -> Result<(), PushFailed> {
        let failing = self.failing.lock().unwrap().clone();
        failing.map_or(Ok(()), Err)
    }

    fn sent(&self, known: &[String]) -> Result<Option<SentBack>, PushFailed> {
        self.failed()?;
        if let Some(happens) = self.meanwhile.lock().unwrap().take() {
            happens();
        }
        let Some(there) = self.checkout.lock().unwrap().clone() else {
            return Ok(None);
        };
        let commit = git(&there, &["rev-parse", "HEAD"]);
        let has = |one: &&String| git(&there, &["cat-file", "-t", one]) == "commit";
        let known: Vec<&String> = known.iter().filter(has).collect();
        let is_known = |one: &&String| git(&there, &["merge-base", &commit, one]) == commit;
        let bundle = if known.iter().any(is_known) {
            None
        } else {
            let file = there.with_file_name("sent.bundle");
            let not: Vec<String> = known.iter().map(|one| format!("^{one}")).collect();
            let mut args = vec!["bundle", "create", "-q", file.to_str().unwrap(), "HEAD"];
            args.extend(not.iter().map(String::as_str));
            git(&there, &args);
            Some(Bundled::of(&std::fs::read(&file).unwrap()).unwrap())
        };
        Ok(Some(SentBack {
            commit,
            is_dirty: false,
            bundle,
        }))
    }
}

impl SendsWork for FakeWorkers {
    fn called(&self, _: &str, _: &str) -> String {
        "hermes-box".to_owned()
    }

    fn sends<'a>(
        &'a self,
        at: At<'a>,
        known: &'a [String],
    ) -> BoxFuture<'a, Result<Option<SentBack>, PushFailed>> {
        assert_eq!(at.worker_id, WORKER);
        self.asked.lock().unwrap().push(at.worktree.to_owned());
        Box::pin(async { self.sent(known) })
    }

    fn pushes<'a>(
        &'a self,
        _: At<'a>,
        push: BranchPush,
    ) -> BoxFuture<'a, Result<bool, PushFailed>> {
        Box::pin(async move {
            if !*self.keeps.lock().unwrap() {
                return Ok(false);
            }
            self.pushes.lock().unwrap().push(push.clone());
            self.failed()?;
            if let Some(said) = self.refusing.lock().unwrap().clone() {
                let why = NotPushed::Refused;
                return Err(PushFailed { why, said });
            }
            let there = self.checkout.lock().unwrap().clone().unwrap();
            let spec = format!("{}:refs/heads/{}", push.commit, push.branch);
            git(&there, &["push", "-q", &push.url, &spec]);
            Ok(true)
        })
    }

    fn brings<'a>(&'a self, _: At<'a>, refs: &'a [Ref]) -> BoxFuture<'a, Result<(), Refused>> {
        let names = refs.iter().map(|one| one.name.clone());
        self.brought.lock().unwrap().extend(names);
        Box::pin(async { Ok(()) })
    }

    fn connected(&self) -> Vec<String> {
        match self.failed() {
            Ok(()) => vec![WORKER.to_owned()],
            Err(_) => Vec::new(),
        }
    }
}
