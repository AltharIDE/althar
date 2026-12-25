//! Settings › Your account, signed in (the renderer's `shared/account/useCloudAccount.ts`): the person's Althar account as
//! the runtime keeps it and the cloud says it. Each change shows at once and is taken back, with its line where it was made,
//! where the cloud refuses it: the name and handle under their fields, the picture under it, a way in or a place under its
//! list. Removing a way in and deleting the account ask the person to prove it is them, as the cloud does: with a passkey,
//! on a page the runtime opens in their browser, after which coming back to the window tries again; or, with none, by
//! signing in again, after which it goes on by itself, once that sign-in is done, and only where it signed in to the same
//! account: what can't be taken back is bound to the account it was asked of, here and in the runtime.
//!
//! Picture changes reach the cloud in the order they were made: each waits for the one before, and one superseded before
//! it goes isn't sent, so the last one chosen, or removing it, is what the cloud keeps.
//!
//! What the browser did in the renderer, the view does: it opens `add_passkey`'s page, tells the model the window was
//! focused again (`window_focused`, which asks again what waits on a passkey) and that the sign-in it started moved
//! (`sign_in_moved`), and reads a chosen file into a [`Picture`].

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use althar_client::reads::{Again, keys};
use althar_client::{Failed, Pressed, Presses, Workspace, command_id, refusal_of};
use althar_contract::{
    CloudAccount, CloudPerson, CloudPersonDeletion, CloudPlace, CloudPlaceVia, CloudProvider,
    CloudSignInMethod, CloudSignInWays, CloudSignInWaysProviderProvider,
    ConfirmCloudIdentityPayload, EndCloudPlacePayload, Lane, RemoveCloudPasskeyPayload,
    RemoveCloudPicturePayload, ScheduleCloudDeletionPayload, SetCloudPicturePayload,
    SetCloudPicturePayloadMediaType, UnlinkCloudProviderPayload, calls,
};
use althar_words::dates::{self, Day};
use althar_words::words;
use jiff::{Timestamp, tz::TimeZone};

use super::cloud_sign_in::CloudSignInPort;
use crate::data::while_shown::WhileShown;
use crate::model::{Scope, State};
use crate::shared::unsent::Unsent;
use crate::shared::words::{ago, device};

/// How big a picture may be (the contract's `CLOUD_PICTURE_BYTES`).
pub const CLOUD_PICTURE_BYTES: usize = 5 * 1024 * 1024;

/// The kinds of picture the cloud takes (the kit's `PICTURE_TYPES`).
pub const PICTURE_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// Where a way in or a place is drawn, by what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayKind {
    Passkey,
    Email,
    Github,
    Google,
    Apple,
}

/// A way in, as a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInWay {
    pub id: String,
    pub kind: WayKind,
    pub title: String,
    pub note: String,
}

/// Where they're signed in, by what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Here,
    Browser,
    App,
}

/// A place they're signed in, as a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedInPlace {
    pub id: String,
    pub kind: PlaceKind,
    pub title: String,
    pub note: String,
}

/// What the cloud refused of the profile, under each field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileProblems {
    pub name: Option<String>,
    pub handle: Option<String>,
    pub picture: Option<String>,
}

/// How far deleting the account has got, as its dialog draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeletingStage {
    Ask,
    Busy,
    Confirm,
    Confirming,
    SignIn,
}

/// What the person did that waits on them proving it is them, and the account they did it on, by its id: nothing that can't
/// be taken back is asked without it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    Delete { account: String },
    Way { way: SignInWay, account: String },
}

impl Pending {
    fn account(&self) -> &str {
        match self {
            Pending::Delete { account } | Pending::Way { account, .. } => account,
        }
    }
}

/// How they prove it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Passkey,
    SignIn,
}

/// Waiting on the person to prove it is them: by a passkey in their browser, or by signing in again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proving {
    pub pending: Pending,
    pub by: By,
    /// Asked again of the cloud now.
    pub busy: bool,
    /// Signing in again started for it.
    pub started: bool,
    pub problem: Option<String>,
}

/// A file the person chose as their picture, read by the view: the DOM's `File`.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub media_type: String,
    pub size: usize,
    pub body_base64: String,
    /// What shows at once in its place (the renderer's object URL).
    pub shown: String,
}

pub struct Rows<T> {
    pub rows: Option<Vec<T>>,
    pub failed: Option<String>,
    pub said: Option<String>,
}

pub struct Deleting {
    pub stage: Option<DeletingStage>,
    /// The day it will be done, as the dialog says it.
    pub on: String,
    pub problem: Option<String>,
    /// Under Delete, once its dialog is closed: why what was asked wasn't done.
    pub said: Option<String>,
}

fn provider_name(provider: &CloudSignInWaysProviderProvider) -> Option<(&'static str, WayKind)> {
    match provider {
        CloudSignInWaysProviderProvider::Github => Some(("GitHub", WayKind::Github)),
        CloudSignInWaysProviderProvider::Google => Some(("Google", WayKind::Google)),
        CloudSignInWaysProviderProvider::Apple => Some(("Apple", WayKind::Apple)),
        CloudSignInWaysProviderProvider::Unknown(_) => None,
    }
}

/// A day as the person reads it: 5 January, and the year where it isn't this one, or where asked.
pub fn day_of(iso: &str, year: bool, now: Timestamp) -> String {
    let Ok(at) = iso.parse::<Timestamp>() else {
        return String::new();
    };
    let zone = TimeZone::system();
    let (at, now) = (
        at.to_zoned_datetime(zone.clone()),
        now.to_zoned_datetime(zone),
    );
    let with_year = year || at.year() != now.year();
    let what = if with_year {
        Day::LongMonthYear
    } else {
        Day::LongMonth
    };
    dates::day(at.date(), what)
}

/// The ways in as rows: the passkeys, then the code by email, then the accounts elsewhere.
pub fn way_rows(ways: &CloudSignInWays, now: Timestamp) -> Vec<SignInWay> {
    let text = &words().app.connections.cloud_account;
    let mut rows: Vec<SignInWay> = ways
        .passkeys
        .iter()
        .map(|passkey| SignInWay {
            id: passkey.id.clone(),
            kind: WayKind::Passkey,
            title: passkey.name.clone(),
            note: match &passkey.last_used_at {
                None => text.added(&day_of(&passkey.added_at, false, now)),
                Some(used) => text.last_used(&ago(used, now)),
            },
        })
        .collect();
    if let Some(email) = &ways.email {
        rows.push(SignInWay {
            id: "email".into(),
            kind: WayKind::Email,
            title: text.code_by_email.into(),
            note: email.clone(),
        });
    }
    rows.extend(ways.providers.iter().filter_map(|linked| {
        let (title, kind) = provider_name(&linked.provider)?;
        Some(SignInWay {
            id: linked.provider.as_str().to_owned(),
            kind,
            title: title.into(),
            note: text.linked(&day_of(&linked.linked_at, false, now)),
        })
    }));
    rows
}

/// How a place signed in, in words: none where it isn't known.
fn method_words(method: Option<&CloudSignInMethod>) -> Option<&'static str> {
    let methods = &words().app.connections.cloud_account.methods;
    match method? {
        CloudSignInMethod::Passkey => Some(methods.passkey),
        CloudSignInMethod::EmailCode => Some(methods.email_code),
        CloudSignInMethod::Github => Some(methods.github),
        CloudSignInMethod::Google => Some(methods.google),
        CloudSignInMethod::Apple => Some(methods.apple),
        CloudSignInMethod::Unknown(_) => None,
    }
}

/// Where they're signed in as rows: here first, then the rest as the cloud lists them, newest first.
pub fn place_rows(places: &[CloudPlace], now: Timestamp) -> Vec<SignedInPlace> {
    let text = &words().app.connections.cloud_account;
    let mut ordered: Vec<&CloudPlace> = places.iter().collect();
    ordered.sort_by_key(|place| std::cmp::Reverse(place.here));
    ordered
        .into_iter()
        .map(|place| {
            let how = method_words(place.method.as_ref());
            if place.here {
                return SignedInPlace {
                    id: place.id.clone(),
                    kind: PlaceKind::Here,
                    title: place
                        .device
                        .clone()
                        .unwrap_or_else(|| device().This.to_owned()),
                    note: text.here(device().This, &day_of(&place.signed_in_at, false, now)),
                };
            }
            let seen = text.seen(&ago(&place.last_seen_at, now), how);
            if place.via == CloudPlaceVia::Browser {
                SignedInPlace {
                    id: place.id.clone(),
                    kind: PlaceKind::Browser,
                    title: text.browser.into(),
                    note: seen,
                }
            } else {
                SignedInPlace {
                    id: place.id.clone(),
                    kind: PlaceKind::App,
                    title: place
                        .device
                        .clone()
                        .unwrap_or_else(|| text.a_computer.into()),
                    note: seen,
                }
            }
        })
        .collect()
}

const THIRTY_DAYS: i64 = 30 * 24 * 60 * 60 * 1000;

/// A line in its place in a turn: each picture change waits for the one before it to be sent.
#[derive(Default)]
struct Turns {
    done: Cell<u64>,
    wakers: RefCell<Vec<Waker>>,
}

impl Turns {
    fn finish(&self, turn: u64) {
        self.done.set(self.done.get().max(turn));
        for waker in self.wakers.borrow_mut().drain(..) {
            waker.wake();
        }
    }

    fn wait_for(self: &Rc<Turns>, turn: u64) -> WaitFor {
        WaitFor {
            turns: self.clone(),
            turn,
        }
    }
}

struct WaitFor {
    turns: Rc<Turns>,
    turn: u64,
}

impl Future for WaitFor {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if self.turns.done.get() >= self.turn {
            return Poll::Ready(());
        }
        self.turns.wakers.borrow_mut().push(context.waker().clone());
        Poll::Pending
    }
}

#[derive(Clone, Debug, Default)]
struct Held {
    problems: ProfileProblems,
    ways_said: Option<String>,
    places_said: Option<String>,
    proving: Option<Proving>,
    /// Deleting, asked of the account open as it was asked (`account`).
    deleting_open: bool,
    deleting_busy: bool,
    deleting_account: Option<String>,
    deleting_problem: Option<String>,
    deleting_said: Option<String>,
}

/// What an attempt that waited on proof came to.
enum Done {
    Deleted(String),
    Way,
}

pub struct CloudAccountModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    sign_in: Rc<dyn CloudSignInPort>,
    ways: WhileShown<CloudSignInWays>,
    places: WhileShown<Vec<CloudPlace>>,
    held: State<Held>,
    /// The name and the handle that didn't hold, by whose.
    unsent: Unsent,
    asked: Timestamp,
    presses: Presses,
    picture_presses: Presses,
    /// How many changes of the name and the handle were made, and which was the last of each.
    changes: Cell<[u64; 3]>,
    picture_turn: Cell<u64>,
    picture_sent: Rc<Turns>,
    /// The sign-in that proved it was handled once, as it came done.
    handled_sign_in: Cell<bool>,
}

fn said_by(failure: &Failed, why: &str) -> bool {
    refusal_of(failure.error()).is_some_and(|refusal| {
        refusal.name == "CloudRefused" && refusal.why.as_deref() == Some(why)
    })
}

impl CloudAccountModel {
    pub fn new(
        workspace: Rc<Workspace>,
        scope: &Scope,
        sign_in: Rc<dyn CloudSignInPort>,
        now: Timestamp,
    ) -> Rc<CloudAccountModel> {
        let model = CloudAccountModel {
            ways: WhileShown::new(workspace.clone(), keys::cloud_sign_in_ways, scope),
            places: WhileShown::new(workspace.clone(), keys::cloud_places, scope),
            workspace,
            scope: scope.clone(),
            sign_in,
            held: State::new(Held::default(), scope),
            unsent: Unsent::new(scope),
            asked: now,
            presses: Presses::new(),
            picture_presses: Presses::latest(),
            changes: Cell::default(),
            picture_turn: Cell::new(0),
            picture_sent: Rc::new(Turns::default()),
            handled_sign_in: Cell::new(false),
        };
        model.reconcile();
        Rc::new(model)
    }

    fn account_id(&self) -> Option<String> {
        self.sign_in.account()?.person?.id
    }

    /// Who is signed in; none until read.
    pub fn account(&self) -> Option<CloudAccount> {
        self.sign_in.account()
    }

    /// Another account signed in, or none, while deleting was asked of one: what was asked of it closes, done for none.
    fn reconcile(&self) {
        let signed = self
            .sign_in
            .account()
            .is_some_and(|account| account.person.is_some());
        self.ways.set_shown(signed);
        self.places.set_shown(signed);
        let id = self.account_id();
        let held = self.held.get().clone();
        if held.deleting_open && held.deleting_account != id {
            self.held.update(|held| {
                held.deleting_open = false;
                held.deleting_busy = false;
                held.deleting_account = None;
                held.deleting_problem = None;
                if held
                    .proving
                    .as_ref()
                    .is_some_and(|proving| matches!(proving.pending, Pending::Delete { .. }))
                {
                    held.proving = None;
                }
                held.deleting_said = Some(your_account().another_account);
            });
        }
    }

    pub fn problems(&self) -> ProfileProblems {
        self.reconcile();
        self.held.get().problems.clone()
    }

    fn person(&self, change: impl FnOnce(CloudPerson) -> CloudPerson) {
        self.workspace
            .reads()
            .set::<CloudAccount>(&keys::cloud_account().key, |was| {
                let was = was?;
                let person = was.person.clone()?;
                Some(CloudAccount {
                    person: Some(change(person)),
                    ..was.clone()
                })
            });
    }

    fn read_account_again(&self) {
        self.workspace.reads().invalidate(
            &keys::cloud_account().key,
            Again::Shown,
            Lane::Immediate,
        );
    }

    pub fn read_ways_again(&self) {
        self.workspace.reads().invalidate(
            &keys::cloud_sign_in_ways().key,
            Again::Shown,
            Lane::Immediate,
        );
    }

    pub fn read_places_again(&self) {
        self.workspace
            .reads()
            .invalidate(&keys::cloud_places().key, Again::Shown, Lane::Immediate);
    }

    /// Where words refused of `field` are kept: with whose they are, as another may sign in.
    fn profile(&self, field: &str) -> String {
        format!("{field} {}", self.account_id().unwrap_or_default())
    }

    /// The name, or the handle, that didn't go through, there to send again.
    pub fn profile_unsent(&self, field: &str) -> Option<String> {
        self.unsent.of(&self.profile(field))
    }

    fn change(self: &Rc<CloudAccountModel>, name: Option<&str>, handle: Option<&str>) {
        let (value, field) = match (name, handle) {
            (Some(name), _) => (name.to_owned(), "name"),
            (_, Some(handle)) => (handle.to_owned(), "handle"),
            _ => return,
        };
        let last = if field == "name" { 1 } else { 2 };
        let mut changes = self.changes.get();
        changes[0] += 1;
        changes[last] = changes[0];
        self.changes.set(changes);
        let this = changes[0];
        let sending = self.unsent.say(&self.profile(field), &value);
        let (shown, kept, back) = (self.clone(), self.clone(), self.clone());
        let send = self.workspace.calls().call::<calls::ChangeCloudProfile>(
            althar_contract::ChangeCloudProfilePayload {
                name: name.map(str::to_owned),
                handle: handle.map(str::to_owned),
                command_id: command_id(),
                ..Default::default()
            },
        );
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown
                        .held
                        .update(|held| set_problem(&mut held.problems, field, None));
                    shown.person(|mut was| {
                        if field == "name" {
                            was.name = value;
                        } else {
                            was.handle = Some(value);
                        }
                        was
                    });
                },
                send,
                move |failed, _| {
                    let changes = back.changes.get();
                    // Changed since: its own answer has the account as the cloud keeps it, and why this one was refused
                    // is said only of a field left as it was.
                    if changes[0] == this {
                        back.read_account_again();
                    }
                    if changes[last] == this {
                        back.held.update(|held| {
                            set_problem(&mut held.problems, field, Some(failed.words()))
                        });
                    }
                    sending.went(false);
                },
            )
            .kept(move |person, _| {
                if kept.changes.get()[0] == this {
                    kept.person(|_| person);
                }
            }),
        );
    }

    pub fn set_name(self: &Rc<CloudAccountModel>, name: &str) {
        self.change(Some(name), None);
    }

    pub fn set_handle(self: &Rc<CloudAccountModel>, handle: &str) {
        self.change(None, Some(handle));
    }

    /// Opens the page where the person proves it is them, in their browser, through the runtime.
    fn open_proof_page(self: &Rc<CloudAccountModel>) {
        let me = self.clone();
        let opening = self.workspace.calls().call::<calls::ConfirmCloudIdentity>(
            ConfirmCloudIdentityPayload {
                command_id: command_id(),
                ..Default::default()
            },
        );
        self.scope.detach(async move {
            if let Err(failure) = opening.await {
                me.held.update(|held| {
                    if let Some(proving) = held.proving.as_mut() {
                        proving.problem = Some(failure.words());
                    }
                });
            }
        });
    }

    pub fn open_proof_page_now(self: &Rc<CloudAccountModel>) {
        self.open_proof_page();
    }

    fn send_of(&self, pending: &Pending) -> futures_lite::future::BoxedLocal<Result<Done, Failed>> {
        use futures_lite::future::FutureExt;
        let calls = self.workspace.calls();
        match pending {
            Pending::Delete { account } => {
                let sending =
                    calls.call::<calls::ScheduleCloudDeletion>(ScheduleCloudDeletionPayload {
                        account: Some(account.clone()),
                        command_id: command_id(),
                        ..Default::default()
                    });
                async move { sending.await.map(|answer| Done::Deleted(answer.due_at)) }
                    .boxed_local()
            }
            Pending::Way { way, account } if way.kind == WayKind::Passkey => {
                let sending = calls.call::<calls::RemoveCloudPasskey>(RemoveCloudPasskeyPayload {
                    passkey_id: way.id.clone(),
                    account: Some(account.clone()),
                    command_id: command_id(),
                    ..Default::default()
                });
                async move { sending.await.map(|()| Done::Way) }.boxed_local()
            }
            Pending::Way { way, account } => {
                let provider = match way.kind {
                    WayKind::Google => CloudProvider::Google,
                    WayKind::Apple => CloudProvider::Apple,
                    _ => CloudProvider::Github,
                };
                let sending =
                    calls.call::<calls::UnlinkCloudProvider>(UnlinkCloudProviderPayload {
                        provider,
                        account: Some(account.clone()),
                        command_id: command_id(),
                        extra: Default::default(),
                    });
                async move { sending.await.map(|()| Done::Way) }.boxed_local()
            }
        }
    }

    /// Does what waits, the first time or again once the person says they proved it is them.
    fn attempt(self: &Rc<CloudAccountModel>, pending: Pending, again: bool) {
        let (shown, kept, back) = (self.clone(), self.clone(), self.clone());
        let (shown_pending, kept_pending, back_pending) =
            (pending.clone(), pending.clone(), pending.clone());
        let send = self.send_of(&pending);
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.held.update(|held| {
                        if let Some(proving) = held.proving.as_mut() {
                            proving.busy = true;
                            proving.started = false;
                        }
                        held.deleting_said = None;
                        match &shown_pending {
                            Pending::Delete { .. } => {
                                held.deleting_busy = true;
                                held.deleting_problem = None;
                            }
                            Pending::Way { .. } => held.ways_said = None,
                        }
                    });
                    if let Pending::Way { way, .. } = &shown_pending {
                        shown.workspace.reads().set::<CloudSignInWays>(
                            &keys::cloud_sign_in_ways().key,
                            |was| {
                                let mut ways = was?.clone();
                                ways.passkeys.retain(|passkey| {
                                    way.kind != WayKind::Passkey || passkey.id != way.id
                                });
                                ways.providers
                                    .retain(|linked| linked.provider.as_str() != way.id);
                                Some(ways)
                            },
                        );
                    }
                },
                send,
                move |failed, _| {
                    match &back_pending {
                        Pending::Way { .. } => back.read_ways_again(),
                        Pending::Delete { .. } => {
                            back.held.update(|held| held.deleting_busy = false)
                        }
                    }
                    let by = if said_by(&failed, "confirm") {
                        Some(By::Passkey)
                    } else if said_by(&failed, "sign_in_again") {
                        Some(By::SignIn)
                    } else {
                        None
                    };
                    let Some(by) = by else {
                        back.held.update(|held| {
                            held.proving = None;
                            match &back_pending {
                                Pending::Delete { account } => {
                                    held.deleting_open = true;
                                    held.deleting_busy = false;
                                    held.deleting_account = Some(account.clone());
                                    held.deleting_problem = Some(failed.words());
                                }
                                Pending::Way { .. } => held.ways_said = Some(failed.words()),
                            }
                        });
                        return;
                    };
                    // Asked for proof the first time: the page opens at once in their browser.
                    if by == By::Passkey && !again {
                        back.held.update(|held| {
                            held.proving = Some(Proving {
                                pending: back_pending.clone(),
                                by,
                                busy: false,
                                started: false,
                                problem: None,
                            });
                        });
                        back.open_proof_page();
                    }
                    back.held.update(|held| {
                        held.proving = Some(Proving {
                            pending: back_pending.clone(),
                            by,
                            busy: false,
                            started: false,
                            problem: again.then(|| failed.words()),
                        });
                    });
                },
            )
            .kept(move |done, _| {
                kept.held.update(|held| held.proving = None);
                match (&kept_pending, done) {
                    (Pending::Delete { .. }, Done::Deleted(due_at)) => {
                        kept.held.update(|held| {
                            held.deleting_open = false;
                            held.deleting_busy = false;
                            held.deleting_account = None;
                            held.deleting_problem = None;
                        });
                        kept.person(|mut was| {
                            was.deletion = Some(CloudPersonDeletion {
                                due_at,
                                ..Default::default()
                            });
                            was
                        });
                    }
                    _ => kept.read_ways_again(),
                }
            }),
        );
    }

    /// Proving it with a passkey happens in the browser: coming back to the window, it is asked again.
    pub fn window_focused(self: &Rc<CloudAccountModel>) {
        let waiting = self
            .held
            .get()
            .proving
            .as_ref()
            .filter(|proving| proving.by == By::Passkey && !proving.busy)
            .map(|proving| proving.pending.clone());
        if let Some(pending) = waiting {
            self.attempt(pending, true);
        }
    }

    /// The sign-in started for it moved: signed in again to prove it, what waited goes on by itself, where it is the same
    /// account, as the cloud names it. Left, or signed in to another, or to one it doesn't name, nothing goes on.
    pub fn sign_in_moved(self: &Rc<CloudAccountModel>) {
        let proving = self.held.get().proving.clone();
        let done = proving
            .as_ref()
            .filter(|proving| proving.by == By::SignIn && proving.started && !proving.busy)
            .and_then(|_| self.sign_in.done());
        let (Some(proving), Some(done)) = (proving, done) else {
            self.handled_sign_in.set(false);
            return;
        };
        if self.handled_sign_in.replace(true) {
            return;
        }
        self.sign_in.cancel();
        if done.id.as_deref().is_none() || done.id.as_deref() != Some(proving.pending.account()) {
            self.held.update(|held| {
                held.proving = None;
                match proving.pending {
                    Pending::Delete { .. } => {
                        held.deleting_open = false;
                        held.deleting_busy = false;
                        held.deleting_account = None;
                        held.deleting_problem = None;
                        held.deleting_said = Some(your_account().another_account);
                    }
                    Pending::Way { .. } => held.ways_said = Some(your_account().another_account),
                }
            });
            return;
        }
        self.attempt(proving.pending, true);
    }

    /// A change of the picture, in its turn: shown at once, sent once the one before has gone, and not at all where another
    /// was made meanwhile; only the latest one's answer is shown, and only its failure taken back.
    fn change_picture(
        self: &Rc<CloudAccountModel>,
        show: impl FnOnce(&CloudAccountModel) + 'static,
        send: impl FnOnce() -> futures_lite::future::BoxedLocal<Result<CloudPerson, Failed>> + 'static,
    ) {
        use futures_lite::future::FutureExt;
        let turn = self.picture_turn.get() + 1;
        self.picture_turn.set(turn);
        let (shown, kept, back) = (self.clone(), self.clone(), self.clone());
        let (turns, current) = (self.picture_sent.clone(), self.clone());
        let sending = async move {
            turns.wait_for(turn - 1).await;
            // Not sent where another was made meanwhile.
            let sent = if current.picture_turn.get() == turn {
                Some(send().await)
            } else {
                None
            };
            turns.finish(turn);
            match sent {
                Some(Ok(person)) => Ok(Some(person)),
                Some(Err(failure)) => Err(failure),
                None => Ok(None),
            }
        }
        .boxed_local();
        self.picture_presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.held.update(|held| held.problems.picture = None);
                    show(&shown);
                },
                sending,
                move |failed, _| {
                    back.read_account_again();
                    back.held
                        .update(|held| held.problems.picture = Some(failed.words()));
                },
            )
            .kept(move |person, _| {
                if let Some(person) = person
                    && kept.picture_turn.get() == turn
                {
                    kept.person(|_| person);
                }
            }),
        );
    }

    pub fn choose_picture(self: &Rc<CloudAccountModel>, file: Picture) {
        let refused = &words().errors.workspace.cloud_refused;
        let wrong = if !PICTURE_TYPES.contains(&file.media_type.as_str()) {
            Some(refused.picture_unreadable)
        } else if file.size > CLOUD_PICTURE_BYTES {
            Some(refused.picture_too_large)
        } else {
            None
        };
        if let Some(wrong) = wrong {
            self.held
                .update(|held| held.problems.picture = Some(wrong.to_owned()));
            return;
        }
        let media_type = match file.media_type.as_str() {
            "image/jpeg" => SetCloudPicturePayloadMediaType::ImageJpeg,
            "image/webp" => SetCloudPicturePayloadMediaType::ImageWebp,
            _ => SetCloudPicturePayloadMediaType::ImagePng,
        };
        let calls = self.workspace.calls().clone();
        let shown = file.shown;
        self.change_picture(
            move |me| {
                me.person(|mut was| {
                    was.picture = Some(shown);
                    was
                })
            },
            move || {
                calls.call::<calls::SetCloudPicture>(SetCloudPicturePayload {
                    media_type,
                    body_base64: file.body_base64,
                    command_id: command_id(),
                    extra: Default::default(),
                })
            },
        );
    }

    pub fn remove_picture(self: &Rc<CloudAccountModel>) {
        let calls = self.workspace.calls().clone();
        self.change_picture(
            |me| {
                me.person(|mut was| {
                    was.picture = None;
                    was
                })
            },
            move || {
                calls.call::<calls::RemoveCloudPicture>(RemoveCloudPicturePayload {
                    command_id: command_id(),
                    ..Default::default()
                })
            },
        );
    }

    pub fn ways(&self) -> Rows<SignInWay> {
        self.reconcile();
        Rows {
            rows: self
                .ways
                .data()
                .map(|ways| way_rows(&ways, althar_words::clock::now())),
            failed: self.ways.failed().map(|failed| failed.words()),
            said: self.held.get().ways_said.clone(),
        }
    }

    pub fn places(&self) -> Rows<SignedInPlace> {
        self.reconcile();
        Rows {
            rows: self
                .places
                .data()
                .map(|places| place_rows(&places, althar_words::clock::now())),
            failed: self.places.failed().map(|failed| failed.words()),
            said: self.held.get().places_said.clone(),
        }
    }

    pub fn remove_way(self: &Rc<CloudAccountModel>, way: &SignInWay) {
        if way.kind == WayKind::Email {
            return;
        }
        let Some(account) = self.account_id() else {
            self.held
                .update(|held| held.ways_said = Some(your_account().account_unread));
            self.read_account_again();
            return;
        };
        self.attempt(
            Pending::Way {
                way: way.clone(),
                account,
            },
            false,
        );
    }

    /// The page to add a passkey, for the view to open in the browser, where the ways are read.
    pub fn add_passkey(&self) -> Option<String> {
        self.ways.data().map(|ways| ways.add_passkey.clone())
    }

    pub fn sign_out_place(self: &Rc<CloudAccountModel>, place: &SignedInPlace) {
        let (shown, back) = (self.clone(), self.clone());
        let id = place.id.clone();
        let send = self
            .workspace
            .calls()
            .call::<calls::EndCloudPlace>(EndCloudPlacePayload {
                place_id: place.id.clone(),
                command_id: command_id(),
                ..Default::default()
            });
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.held.update(|held| held.places_said = None);
                    shown
                        .workspace
                        .reads()
                        .set::<Vec<CloudPlace>>(&keys::cloud_places().key, |was| {
                            Some(was?.iter().filter(|one| one.id != id).cloned().collect())
                        });
                },
                send,
                move |failed, _| {
                    back.read_places_again();
                    back.held
                        .update(|held| held.places_said = Some(failed.words()));
                },
            ),
        );
    }

    /// Waiting on the person to prove it is them, for a way in.
    pub fn proving(&self) -> Option<Proving> {
        self.held
            .get()
            .proving
            .clone()
            .filter(|proving| matches!(proving.pending, Pending::Way { .. }))
    }

    /// Asks the cloud again, as they say they proved it.
    pub fn prove_again(self: &Rc<CloudAccountModel>) {
        let pending = self
            .held
            .get()
            .proving
            .as_ref()
            .map(|proving| proving.pending.clone());
        if let Some(pending) = pending {
            self.attempt(pending, true);
        }
    }

    pub fn sign_in_to_prove(&self) {
        self.held.update(|held| {
            if let Some(proving) = held.proving.as_mut() {
                proving.started = true;
                proving.problem = None;
            }
        });
        self.sign_in.sign_in();
    }

    pub fn stop_proving(&self) {
        if self
            .held
            .get()
            .proving
            .as_ref()
            .is_some_and(|proving| proving.started)
        {
            self.sign_in.cancel();
        }
        self.held.update(|held| held.proving = None);
    }

    pub fn deleting(&self) -> Deleting {
        self.reconcile();
        let held = self.held.get().clone();
        let proving = held
            .proving
            .as_ref()
            .filter(|proving| matches!(proving.pending, Pending::Delete { .. }));
        let stage = match proving {
            Some(proving) if proving.by == By::SignIn => Some(DeletingStage::SignIn),
            Some(proving) if proving.busy => Some(DeletingStage::Confirming),
            Some(_) => Some(DeletingStage::Confirm),
            None if held.deleting_open && held.deleting_busy => Some(DeletingStage::Busy),
            None if held.deleting_open => Some(DeletingStage::Ask),
            None => None,
        };
        let due = Timestamp::from_millisecond(self.asked.as_millisecond() + THIRTY_DAYS)
            .unwrap_or(self.asked);
        Deleting {
            stage,
            on: day_of(&due.to_string(), true, self.asked),
            problem: proving
                .and_then(|proving| proving.problem.clone())
                .or(held.deleting_problem),
            said: held.deleting_said,
        }
    }

    /// Asked of the account open now, by its id: not yet read, nothing is asked.
    pub fn ask_delete(&self) {
        let Some(id) = self.account_id() else {
            self.held
                .update(|held| held.deleting_said = Some(your_account().account_unread));
            self.read_account_again();
            return;
        };
        self.held.update(|held| {
            held.deleting_said = None;
            held.deleting_open = true;
            held.deleting_busy = false;
            held.deleting_account = Some(id);
            held.deleting_problem = None;
        });
    }

    /// For the account the dialog was opened for: what waits on proof keeps it, so it goes on only for that one.
    pub fn delete_account(self: &Rc<CloudAccountModel>) {
        let held = self.held.get().clone();
        if let Some(proving) = held
            .proving
            .filter(|proving| matches!(proving.pending, Pending::Delete { .. }))
        {
            self.attempt(proving.pending, true);
        } else if let Some(account) = held.deleting_account {
            self.attempt(Pending::Delete { account }, false);
        }
    }

    pub fn close_delete(&self) {
        if self
            .held
            .get()
            .proving
            .as_ref()
            .is_some_and(|proving| proving.started)
        {
            self.sign_in.cancel();
        }
        self.held.update(|held| {
            held.proving = None;
            held.deleting_open = false;
            held.deleting_busy = false;
        });
    }
}

fn set_problem(problems: &mut ProfileProblems, field: &str, problem: Option<String>) {
    if field == "name" {
        problems.name = problem;
    } else {
        problems.handle = problem;
    }
}

/// What Settings › Your account says that the model says too.
struct YourAccount {
    choose_picture: String,
    another_account: String,
    account_unread: String,
}

/// What the system's picker says as it asks for the person's picture.
pub fn choose_picture_words() -> String {
    your_account().choose_picture
}

fn your_account() -> YourAccount {
    let device = device();
    let text = words()
        .kit
        .screens
        .your_account(&althar_words::args::KitScreensYourAccountOn {
            this: device.this,
            This: device.This,
        });
    YourAccount {
        choose_picture: text.choose_picture,
        another_account: text.another_account,
        account_unread: text.account_unread,
    }
}
