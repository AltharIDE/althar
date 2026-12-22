//! This computer's Althar account, as the door before the welcome and Settings › Your account show it (the renderer's
//! `shared/account/useCloudSignIn.ts`): who is signed in, and signing in by a code the browser confirms (the runtime's
//! connections/cloudAccount.ts). Signing in shows at once, its cells held while the runtime asks the cloud for a code; the
//! window then asks how it stands each second, and counts the code's time down between. Signed in, the account is set where
//! every screen reads it. Signing out shows at once too, and comes back, with a line, where it fails.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Pressed, Presses, Workspace, command_id};
use althar_contract::{
    CancelCloudSignInPayload, CloudAccount, CloudPerson, CloudSignInState, GetCloudSignInPayload,
    Lane, SignOutOfCloudPayload, StartCloudSignInPayload, calls,
};
use althar_words::words;
use jiff::Timestamp;

use crate::model::{Scope, State, Task};

/// What Settings' address asks of Your account to start signing in, as the window's bar does:
/// /settings/account?signIn=althar.
pub const CLOUD_SIGN_IN: &str = "althar";

/// How often the window asks how a sign-in stands, in milliseconds.
const POLL: u64 = 1_000;

/// Where a sign-in stands, as the door and Settings draw it.
// kit: screens/AccountDoorStep once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountDoorStep {
    Door,
    Starting,
    Code { code: String, left: String },
    RanOut { code: String },
    Stopped,
    SignedIn { name: String, email: String },
    Failed { said: String },
}

/// A sign-in under way: its id once the runtime gave one, how it stands, and the code it showed last, to dim once it runs
/// out.
#[derive(Clone)]
struct Flow {
    id: Option<String>,
    state: CloudSignInState,
    shown: Option<String>,
}

/// A flow moved on to how it stands now, keeping the code it showed.
fn moved(was: &Flow, state: CloudSignInState) -> Flow {
    let shown = match &state {
        CloudSignInState::Code(code) => Some(code.code.clone()),
        _ => was.shown.clone(),
    };
    Flow {
        id: was.id.clone(),
        state,
        shown,
    }
}

/// What is left of a code, as the person reads it: 9:41.
pub fn left_of(expires_at: &str, now: i64) -> String {
    let at = expires_at
        .parse::<Timestamp>()
        .map_or(f64::NAN, |at| at.as_millisecond() as f64);
    let seconds = (((at - now as f64) / 1000.0).ceil()).max(0.0);
    let seconds = if seconds.is_nan() { 0.0 } else { seconds } as i64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A sign-in's state as the door draws it, with the code it showed last, for when it runs out.
pub fn step_of(state: &CloudSignInState, shown: Option<&str>, now: i64) -> AccountDoorStep {
    let text = &words().app.connections.cloud_sign_in;
    match state {
        CloudSignInState::Starting(_) => AccountDoorStep::Starting,
        CloudSignInState::Code(code) => AccountDoorStep::Code {
            code: code.code.clone(),
            left: left_of(&code.expires_at, now),
        },
        CloudSignInState::Expired(_) => match shown {
            None => AccountDoorStep::Failed {
                said: text.ran_out.to_owned(),
            },
            Some(code) => AccountDoorStep::RanOut {
                code: code.to_owned(),
            },
        },
        CloudSignInState::Stopped(_) => AccountDoorStep::Stopped,
        CloudSignInState::Done(done) => AccountDoorStep::SignedIn {
            name: done.person.name.clone(),
            email: done.person.email.clone(),
        },
        CloudSignInState::Failed(failed) => AccountDoorStep::Failed {
            said: failed.message.clone(),
        },
        CloudSignInState::Unknown(_) => AccountDoorStep::Failed {
            said: text.unknown.to_owned(),
        },
    }
}

/// What Your account's model takes of a sign-in: who is signed in, and what the sign-in started for it did.
pub trait CloudSignInPort {
    /// Who is signed in; none until read.
    fn account(&self) -> Option<CloudAccount>;
    /// Who the sign-in started here signed in, once it is done; none before, and once it is left.
    fn done(&self) -> Option<CloudPerson>;
    fn sign_in(&self);
    fn cancel(&self);
}

struct Inner {
    flow: Option<Flow>,
    /// The clock the code's time is counted by, in milliseconds since the epoch: set as a sign-in starts, and each second
    /// while its code is shown.
    now: i64,
}

pub struct CloudSignIn {
    workspace: Rc<Workspace>,
    scope: Scope,
    account: Watch<CloudAccount>,
    inner: State<Inner>,
    presses: Presses,
    polling: RefCell<Option<Task>>,
}

fn epoch_now() -> i64 {
    Timestamp::now().as_millisecond()
}

impl CloudSignIn {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope, shown: bool) -> Rc<CloudSignIn> {
        let told = scope.clone();
        let account = workspace
            .reads()
            .watch(&keys::cloud_account(), shown, move || told.changed());
        Rc::new(CloudSignIn {
            workspace,
            scope: scope.clone(),
            account,
            inner: State::new(Inner { flow: None, now: 0 }, scope),
            presses: Presses::new(),
            polling: RefCell::new(None),
        })
    }

    /// Where it stands, as the door and Settings draw it.
    pub fn step(&self) -> AccountDoorStep {
        let (flow, now) = self.inner.read(|inner| (inner.flow.clone(), inner.now));
        if let Some(flow) = flow {
            return step_of(&flow.state, flow.shown.as_deref(), now);
        }
        match self.account().and_then(|account| account.person) {
            Some(person) => AccountDoorStep::SignedIn {
                name: person.name,
                email: person.email,
            },
            None => AccountDoorStep::Door,
        }
    }

    fn flow_id(&self) -> Option<String> {
        self.inner
            .read(|inner| inner.flow.as_ref().and_then(|flow| flow.id.clone()))
    }

    /// Asked each second while it waits on the cloud or the browser; what comes after it leaves is passed over.
    fn keep_asking(self: &Rc<CloudSignIn>) {
        let waiting = self.inner.read(|inner| {
            inner
                .flow
                .as_ref()
                .and_then(|flow| match (&flow.id, &flow.state) {
                    (Some(id), CloudSignInState::Starting(_) | CloudSignInState::Code(_)) => {
                        Some(id.clone())
                    }
                    _ => None,
                })
        });
        let Some(id) = waiting else {
            self.polling.borrow_mut().take();
            return;
        };
        let current = self.polling.borrow().is_some();
        if current {
            return;
        }
        let me = Rc::downgrade(self);
        let (scope, workspace) = (self.scope.clone(), self.workspace.clone());
        let task = self.scope.spawn(async move {
            loop {
                scope.sleep(POLL).await;
                let asked = workspace
                    .calls()
                    .call::<calls::GetCloudSignIn>(GetCloudSignInPayload {
                        flow_id: id.clone(),
                        ..Default::default()
                    })
                    .await;
                let Some(me) = me.upgrade() else { return };
                let Ok(next) = asked else { continue };
                me.inner.update(|inner| {
                    inner.now = epoch_now();
                    if let Some(was) = inner
                        .flow
                        .as_ref()
                        .filter(|was| was.id.as_deref() == Some(&id))
                    {
                        inner.flow = Some(moved(was, next));
                    }
                });
                me.signed_in();
                let still = me.flow_id().as_deref() == Some(&id);
                let waiting = me.inner.read(|inner| {
                    matches!(
                        inner.flow.as_ref().map(|flow| &flow.state),
                        Some(CloudSignInState::Starting(_) | CloudSignInState::Code(_))
                    )
                });
                if !still || !waiting {
                    // Not asked again: the next change starts it afresh.
                    me.polling.borrow_mut().take();
                    return;
                }
            }
        });
        *self.polling.borrow_mut() = Some(task);
    }

    /// Signed in: every screen that reads the account has it at once.
    fn signed_in(&self) {
        if let Some(person) = self.done() {
            self.workspace
                .reads()
                .set::<CloudAccount>(&keys::cloud_account().key, |_| {
                    Some(CloudAccount {
                        person: Some(person),
                        ..Default::default()
                    })
                });
        }
    }

    fn leave(&self, flow_id: Option<String>) {
        let Some(flow_id) = flow_id else { return };
        let cancelling =
            self.workspace
                .calls()
                .call::<calls::CancelCloudSignIn>(CancelCloudSignInPayload {
                    flow_id,
                    command_id: command_id(),
                    ..Default::default()
                });
        self.scope.detach(async move {
            let _ = cancelling.await;
        });
    }

    /// The link the code's page is at, for the view to open in the browser, while a code is shown.
    pub fn open_page(&self) -> Option<String> {
        self.inner
            .read(|inner| match inner.flow.as_ref().map(|flow| &flow.state) {
                Some(CloudSignInState::Code(code)) => Some(code.link.clone()),
                _ => None,
            })
    }

    pub fn cancel(self: &Rc<CloudSignIn>) {
        self.leave(self.flow_id());
        self.inner.update(|inner| inner.flow = None);
        self.keep_asking();
    }

    pub fn sign_in(self: &Rc<CloudSignIn>) {
        self.leave(self.flow_id());
        // The one before is asked after no more, so the new one is, however soon it starts.
        self.polling.borrow_mut().take();
        let (shown, kept, back) = (self.clone(), self.clone(), self.clone());
        let send =
            self.workspace
                .calls()
                .call::<calls::StartCloudSignIn>(StartCloudSignInPayload {
                    command_id: command_id(),
                    ..Default::default()
                });
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.inner.update(|inner| {
                        inner.flow = Some(Flow {
                            id: None,
                            state: CloudSignInState::Starting(Default::default()),
                            shown: None,
                        });
                    });
                },
                send,
                move |failed, _| {
                    back.inner.update(|inner| {
                        inner.flow = Some(Flow {
                            id: None,
                            state: CloudSignInState::Failed(
                                althar_contract::CloudSignInStateFailed {
                                    message: failed.words(),
                                    ..Default::default()
                                },
                            ),
                            shown: None,
                        });
                    });
                },
            )
            .kept(move |started, _| {
                let left = kept.inner.update(|inner| {
                    inner.now = epoch_now();
                    match inner.flow.as_ref() {
                        Some(was)
                            if was.id.is_none()
                                && matches!(was.state, CloudSignInState::Starting(_)) =>
                        {
                            let mut flow = moved(was, started.state.clone());
                            flow.id = Some(started.flow_id.clone());
                            inner.flow = Some(flow);
                            false
                        }
                        // Left before the runtime answered: the sign-in it started stops too.
                        _ => true,
                    }
                });
                if left {
                    kept.leave(Some(started.flow_id));
                }
                kept.signed_in();
                kept.keep_asking();
            }),
        );
    }

    pub fn sign_out(self: &Rc<CloudSignIn>) {
        let (shown, back) = (self.clone(), self.clone());
        let send = self
            .workspace
            .calls()
            .call::<calls::SignOutOfCloud>(SignOutOfCloudPayload {
                command_id: command_id(),
                ..Default::default()
            });
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.inner.update(|inner| inner.flow = None);
                    shown
                        .workspace
                        .reads()
                        .set::<CloudAccount>(&keys::cloud_account().key, |_| {
                            Some(CloudAccount::default())
                        });
                    shown.keep_asking();
                },
                send,
                move |_, _| {
                    back.workspace.reads().invalidate(
                        &keys::cloud_account().key,
                        Again::Shown,
                        Lane::Immediate,
                    );
                },
            ),
        );
    }
}

impl CloudSignInPort for Rc<CloudSignIn> {
    fn account(&self) -> Option<CloudAccount> {
        self.account.data().map(|account| (*account).clone())
    }

    fn done(&self) -> Option<CloudPerson> {
        self.inner
            .read(|inner| match inner.flow.as_ref().map(|flow| &flow.state) {
                Some(CloudSignInState::Done(done)) => Some(done.person.clone()),
                _ => None,
            })
    }

    fn sign_in(&self) {
        CloudSignIn::sign_in(self);
    }

    fn cancel(&self) {
        CloudSignIn::cancel(self);
    }
}

impl CloudSignIn {
    /// Who is signed in; none until read.
    pub fn account(&self) -> Option<CloudAccount> {
        self.account.data().map(|account| (*account).clone())
    }

    /// Who the sign-in started here signed in, once it is done.
    pub fn done(&self) -> Option<CloudPerson> {
        self.inner
            .read(|inner| match inner.flow.as_ref().map(|flow| &flow.state) {
                Some(CloudSignInState::Done(done)) => Some(done.person.clone()),
                _ => None,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(value: serde_json::Value) -> CloudSignInState {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn counts_a_codes_time_down_and_never_below_nothing() {
        let expires = "2026-12-21T12:10:00Z";
        let at = |iso: &str| iso.parse::<Timestamp>().unwrap().as_millisecond();
        assert_eq!(left_of(expires, at("2026-12-21T12:00:19Z")), "9:41");
        assert_eq!(left_of(expires, at("2026-12-21T12:09:59.5Z")), "0:01");
        assert_eq!(left_of(expires, at("2026-12-21T13:00:00Z")), "0:00");
        assert_eq!(left_of("not a time", 0), "0:00");
    }

    #[test]
    fn draws_how_a_sign_in_stands() {
        let code = state(
            json!({ "state": "code", "code": "ABCD-1234", "expiresAt": "2026-12-21T12:10:00Z", "link": "https://althar.ai/x", "page": "p" }),
        );
        let now = "2026-12-21T12:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_millisecond();
        assert_eq!(
            step_of(&code, None, now),
            AccountDoorStep::Code {
                code: "ABCD-1234".into(),
                left: "10:00".into()
            }
        );
        let expired = state(json!({ "state": "expired" }));
        assert_eq!(
            step_of(&expired, Some("ABCD-1234"), now),
            AccountDoorStep::RanOut {
                code: "ABCD-1234".into()
            }
        );
        assert_eq!(
            step_of(&expired, None, now),
            AccountDoorStep::Failed {
                said: words().app.connections.cloud_sign_in.ran_out.into()
            }
        );
        let done =
            state(json!({ "state": "done", "person": { "name": "Mara", "email": "m@k.dev" } }));
        assert_eq!(
            step_of(&done, None, now),
            AccountDoorStep::SignedIn {
                name: "Mara".into(),
                email: "m@k.dev".into()
            }
        );
        let newer = state(json!({ "state": "somethingNew" }));
        assert_eq!(
            step_of(&newer, None, now),
            AccountDoorStep::Failed {
                said: words().app.connections.cloud_sign_in.unknown.into()
            }
        );
    }
}
