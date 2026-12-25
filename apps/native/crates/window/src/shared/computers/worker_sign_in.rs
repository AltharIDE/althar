//! An agent's sign-in on a worker, over the SSH address it was set up at (`useWorkerSignIn`): its steps as the agent's
//! own sign-in says them. Once over, the worker says again who is signed in, which shows at once and is held until a read
//! of the workspace says so too, so an older read never takes it back.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::elsewhere::model::WorkerSignInEvent;
use althar_contract::WorkspaceWorker;
use althar_words::words;

use super::worker_host::{HearsSignIn, SignInAct, WorkersHost};
use crate::model::{Scope, State};

/// The step a sign-in is at.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Starting,
    /// Its own program, downloading to the worker before its sign-in starts.
    Getting {
        percent: f64,
    },
    /// Its sign-in is its own command: the line that runs it on the worker, for a terminal here, then Check.
    Terminal {
        command: String,
        checking: bool,
        /// Checked, and not signed in there yet.
        not_yet: bool,
    },
    Code {
        code: String,
        page: String,
    },
    Browser {
        link: Option<String>,
        paste: bool,
        refused: Option<String>,
    },
    Failed {
        message: String,
    },
}

/// A sign-in under way: which agent's, on which worker.
#[derive(Clone, Debug, PartialEq)]
pub struct SigningIn {
    pub worker_id: String,
    pub agent: String,
    pub step: Step,
}

#[derive(Default)]
struct Inner {
    signing_in: Option<SigningIn>,
    /// Who is signed in on a worker, as a sign-in that ended here showed it.
    held: HashMap<String, Vec<String>>,
}

pub struct WorkerSignIns {
    host: Option<Rc<dyn WorkersHost>>,
    state: State<Inner>,
    /// The worker a sign-in is under way on, by its SSH address, for Check.
    address: RefCell<Option<String>>,
    /// Which sign-in is under way, by a number of its own: what became of one before it, or taken back, says nothing.
    under_way: Rc<Cell<u64>>,
    scope: Scope,
    _hears: Rc<HearsSignIn>,
}

/// What a step the app says makes of the sign-in under way.
fn heard(state: &mut Inner, event: &WorkerSignInEvent) {
    let Some(on) = &mut state.signing_in else {
        return;
    };
    on.step = match event {
        WorkerSignInEvent::Getting { bytes, total_bytes } => Step::Getting {
            percent: match total_bytes {
                Some(total) if *total > 0 => {
                    (*bytes as f64 / *total as f64 * 100.).floor().min(100.)
                }
                _ => 0.,
            },
        },
        WorkerSignInEvent::Terminal { command } => Step::Terminal {
            command: command.clone(),
            checking: false,
            not_yet: false,
        },
        WorkerSignInEvent::Device { code, page, .. } => Step::Code {
            code: code.clone(),
            page: page.clone(),
        },
        WorkerSignInEvent::Browser { link, paste } => Step::Browser {
            link: link.clone(),
            paste: *paste,
            refused: None,
        },
        WorkerSignInEvent::Refused { message } => {
            if let Step::Browser { refused, .. } = &mut on.step {
                *refused = Some(message.clone());
            }
            return;
        }
        WorkerSignInEvent::Failed { message } => Step::Failed {
            message: message.clone(),
        },
        WorkerSignInEvent::Agents { agents } => {
            let signed_in: Vec<String> = agents
                .iter()
                .filter(|agent| agent.signed_in)
                .map(|agent| agent.id.clone())
                .collect();
            // A sign-in run in a terminal stays, its line and Check, until it is done there.
            let stays = matches!(on.step, Step::Terminal { .. }) && !signed_in.contains(&on.agent);
            state.held.insert(on.worker_id.clone(), signed_in);
            if !stays {
                state.signing_in = None;
            }
            return;
        }
        _ => return,
    };
}

impl WorkerSignIns {
    pub fn new(host: Option<Rc<dyn WorkersHost>>, scope: &Scope) -> Rc<WorkerSignIns> {
        let state = State::new(Inner::default(), scope);
        let hearing = state.downgrade();
        let hears: Rc<HearsSignIn> = Rc::new(move |event| {
            if let Some(state) = hearing.upgrade() {
                state.update(|state| heard(state, event));
            }
        });
        if let Some(host) = &host {
            host.hear_sign_in(Rc::downgrade(&hears));
        }
        Rc::new(WorkerSignIns {
            host,
            state,
            address: RefCell::default(),
            under_way: Rc::default(),
            scope: scope.clone(),
            _hears: hears,
        })
    }

    pub fn signing_in(&self) -> Option<SigningIn> {
        self.state.read(|state| state.signing_in.clone())
    }

    /// Who is signed in on a worker, where a sign-in here showed it and no read has said so yet.
    pub fn held(&self, worker_id: &str) -> Option<Vec<String>> {
        self.state.read(|state| state.held.get(worker_id).cloned())
    }

    /// Lets go of each a read now says as it was shown.
    pub fn confirmed(&self, workers: &[WorkspaceWorker]) {
        self.state.update_if(|state| {
            let before = state.held.len();
            state.held.retain(|id, signed_in| {
                !workers.iter().any(|worker| {
                    let said = worker.signed_in.as_deref().unwrap_or_default();
                    worker.worker_id == *id
                        && said.len() == signed_in.len()
                        && said.iter().all(|one| signed_in.contains(one))
                })
            });
            state.held.len() != before
        });
    }

    pub fn start(&self, worker: &WorkspaceWorker, agent: &str) {
        let (Some(host), Some(ssh)) = (&self.host, &worker.ssh) else {
            return;
        };
        *self.address.borrow_mut() = Some(ssh.clone());
        let at = |step| SigningIn {
            worker_id: worker.worker_id.clone(),
            agent: agent.to_owned(),
            step,
        };
        let starting = at(Step::Starting);
        self.state.update(|state| state.signing_in = Some(starting));
        // Codex signs in with a one-time code on another device; Claude Code's page shows a code to paste back.
        let started = host.sign_in(ssh, agent, agent == "codex");
        let (state, failed) = (self.state.clone(), at(Step::Starting));
        let (under_way, this) = (self.under_way.clone(), self.another());
        self.scope.detach(async move {
            if let Err(why) = started.await
                && under_way.get() == this
            {
                let message = if why.is_empty() {
                    words().app.connections.workers.sign_in_failed.to_owned()
                } else {
                    why
                };
                state.update(|state| {
                    state.signing_in = Some(SigningIn {
                        step: Step::Failed { message },
                        ..failed
                    });
                });
            }
        });
    }

    /// The code the provider's page gave.
    pub fn paste(&self, code: &str) {
        if let Some(host) = &self.host {
            host.sign_in_act(SignInAct::Paste(code.to_owned()));
        }
    }

    /// Reads who is signed in on the worker again, for a sign-in run in a terminal there.
    pub fn check(&self) {
        let (Some(host), Some(ssh), Some(at)) =
            (&self.host, self.address.borrow().clone(), self.signing_in())
        else {
            return;
        };
        self.state.update(|state| {
            if let Some(SigningIn {
                step: Step::Terminal {
                    checking, not_yet, ..
                },
                ..
            }) = &mut state.signing_in
            {
                (*checking, *not_yet) = (true, false);
            }
        });
        let asked = host.agents(&ssh);
        let state = self.state.clone();
        self.scope.detach(async move {
            let ids = asked.await.ok().map(|agents| {
                agents
                    .into_iter()
                    .filter(|one| one.signed_in)
                    .map(|one| one.id)
                    .collect::<Vec<_>>()
            });
            let done = ids.as_ref().is_some_and(|ids| ids.contains(&at.agent));
            state.update(|state| {
                // Its answer, for the sign-in it was asked for, as long as that is still the one under way.
                if let Some(on) = &mut state.signing_in
                    && on.worker_id == at.worker_id
                    && on.agent == at.agent
                    && let Step::Terminal {
                        checking, not_yet, ..
                    } = &mut on.step
                {
                    (*checking, *not_yet) = (false, ids.is_some());
                    if done {
                        state.signing_in = None;
                    }
                }
                if done && let Some(ids) = ids {
                    state.held.insert(at.worker_id, ids);
                }
            });
        });
    }

    fn another(&self) -> u64 {
        self.under_way.set(self.under_way.get() + 1);
        self.under_way.get()
    }

    pub fn cancel(&self) {
        self.another();
        self.state.update(|state| state.signing_in = None);
        if let Some(host) = &self.host {
            host.sign_in_act(SignInAct::Cancel);
        }
    }
}
