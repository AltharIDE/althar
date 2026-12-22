//! What the app does with the workspace's workers for a window (the renderer's `window.althar.workers`): a worker added
//! over SSH, one at a time for the whole app, and what it asks one already added over the SSH address it was set up at.
//! The window's own workspace signs a worker's key; the app only hands what it gave to the worker. None in a window that
//! can't reach the person's SSH.

use std::rc::Weak;

use althar_client::elsewhere::model::{
    CheckedAgent, SetupWorkspace, WorkerReachFound, WorkerReleaseState, WorkerSandbox, WorkerSetup,
    WorkerSetupAction, WorkerSignInEvent,
};
use althar_contract::transport::ssh::SshTarget;
use futures_lite::future::BoxedLocal;

/// What the person does to a sign-in that waits on them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInAct {
    /// The code the provider's page gave, pasted back.
    Paste(String),
    Cancel,
}

pub type HearsSignIn = dyn Fn(&WorkerSignInEvent);

pub trait WorkersHost {
    /// Whether the newest host release can add a worker; `fresh` asks again rather than taking the last answer.
    fn release(&self, fresh: bool) -> BoxedLocal<Result<WorkerReleaseState, String>>;
    /// The worker being added, where one is.
    fn setup(&self) -> Option<WorkerSetup>;
    /// Tells `told` each time it moves, while it stands.
    fn hear_setup(&self, told: Weak<dyn Fn()>);
    /// Starts adding one at `target`; `here`, from the workspace on this computer; `workspace`, the one it is
    /// added to.
    fn set_up(
        &self,
        target: SshTarget,
        here: bool,
        workspace: SetupWorkspace,
    ) -> BoxedLocal<Result<(), String>>;
    fn act(&self, action: WorkerSetupAction);
    /// Its agents, each signed in started once: its whole check, run now.
    fn agents(&self, ssh: &str) -> BoxedLocal<Result<Vec<CheckedAgent>, String>>;
    /// Whether its sandbox starts, as soon as its check sees it; none from a release that doesn't say its check.
    fn check(&self, ssh: &str) -> BoxedLocal<Result<Option<WorkerSandbox>, String>>;
    /// Whether it reaches its workspace, given where the workspace asks workers to reach it now.
    fn reach(
        &self,
        ssh: &str,
        worker_id: &str,
        addresses: &[String],
    ) -> BoxedLocal<Result<WorkerReachFound, String>>;
    /// Starts an agent's sign-in there: with a one-time code (`device`), or by its provider's page.
    fn sign_in(&self, ssh: &str, agent: &str, device: bool) -> BoxedLocal<Result<(), String>>;
    fn sign_in_act(&self, act: SignInAct);
    /// Tells `told` each step the sign-in says, while it stands.
    fn hear_sign_in(&self, told: Weak<HearsSignIn>);
}
