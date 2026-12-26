//! The connections to workspaces elsewhere (Electron's main/workspaces/main.ts and process.ts, with
//! apps/desktop/tests/main/workspaces/workspaceProcess.test.ts's dialing): one connection for each saved workspace however
//! many windows follow it, each window told as it connects, didn't open or dropped; made again only as the person asks;
//! taken only from the attempt current and as who it should be; dialed through the relay only while the account is on;
//! and closed with the last window on it. The transport is a test's: the workspace's end is played here.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use althar_client::elsewhere::attention::{
    AttentionPort, Heard, HeardWhileConnected, HomeAttentionEvents, WorkspaceAttention,
};
use althar_client::elsewhere::cancel::Cancel;
use althar_client::elsewhere::connections::{Connections, Options};
use althar_client::elsewhere::controller::{self, Controller};
use althar_client::elsewhere::dialing::{RelayedDials, dialed};
use althar_client::elsewhere::model::{
    ConnectionState, HostStatus, Reach, RemoteWorkspace, SetupTarget, WindowWorkspace,
};
use althar_client::elsewhere::ports::{
    ApprovalPage, Dial, Keys, Link, OwnerKey, PendingKey, Restore, Signer, Transports,
};
use althar_client::elsewhere::servers::{
    ADD_WITHIN, AbortedAsItDrops, Adder, Signal, add_to, workspace_silent_on,
};
use althar_client::elsewhere::store::SavedWorkspaces;
use althar_client::{Standing, Workspaces};
use althar_contract::transport::Connection;
use althar_contract::transport::device::Sign;
use althar_contract::transport::https::HttpsTarget;
use althar_contract::transport::pairing::PairingCode;
use althar_contract::{
    AnswerPayload, ApiError, Client, ClientIdentity, ClientRole, Handshake, HeardAttention,
    NewServer, SyncedAgent, wire,
};
use althar_store::sync::Options as StoreOptions;
use althar_store::testing::TestRuntime;
use futures_lite::AsyncRead;
use futures_lite::future::{BoxedLocal, block_on};
use serde_json::json;

fn workspace_id() -> String {
    format!("home_{}", "1".repeat(32))
}

fn identity() -> ClientIdentity {
    serde_json::from_value(json!({
        "workspaceId": workspace_id(),
        "actorId": format!("act_{}", "3".repeat(32)),
        "deviceId": format!("dev_{}", "2".repeat(32)),
        "role": "socket",
    }))
    .unwrap()
}

fn over_ssh() -> RemoteWorkspace {
    RemoteWorkspace {
        id: format!("remote_{}", "4".repeat(32)),
        name: "VPS".into(),
        workspace_id: workspace_id(),
        reach: Reach::Ssh {
            ssh: althar_contract::transport::ssh::SshTarget {
                target: "fixture".into(),
                ..Default::default()
            },
        },
    }
}

fn paired(relays: Option<Vec<String>>) -> RemoteWorkspace {
    RemoteWorkspace {
        id: format!("remote_{}", "5".repeat(32)),
        name: "Paired".into(),
        workspace_id: workspace_id(),
        reach: Reach::Https {
            https: HttpsTarget {
                origin: "https://my-vps.test:6769".into(),
                workspace_id: workspace_id(),
                device_id: format!("dev_{}", "2".repeat(32)),
                tls_key_pin: "ab".repeat(32),
                tls_certificate: None,
                relays,
            },
        },
    }
}

/// The workspace's end of a connection: it says it's ready, then nothing, until the test ends it.
#[derive(Clone, Default)]
struct Pipe(Arc<Mutex<PipeState>>);

#[derive(Default)]
struct PipeState {
    ready: VecDeque<u8>,
    ended: bool,
    waker: Option<Waker>,
    /// Whether this end has closed the connection.
    closed: bool,
}

/// This end's hold on it, let go as its connection ends.
struct HeldPipe(Pipe);

impl Drop for HeldPipe {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().closed = true;
    }
}

impl AsyncRead for HeldPipe {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.0).poll_read(context, into)
    }
}

impl Pipe {
    fn new() -> Pipe {
        let ready = wire::encode_json(&json!([0])).unwrap();
        let mut frame = (ready.len() as u32).to_be_bytes().to_vec();
        frame.extend(ready);
        Pipe(Arc::new(Mutex::new(PipeState {
            ready: frame.into(),
            ended: false,
            waker: None,
            closed: false,
        })))
    }

    fn end(&self) {
        let waker = {
            let mut state = self.0.lock().unwrap();
            state.ended = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl AsyncRead for Pipe {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        let mut state = self.0.lock().unwrap();
        if !state.ready.is_empty() {
            let mut read = 0;
            while read < into.len()
                && let Some(byte) = state.ready.pop_front()
            {
                into[read] = byte;
                read += 1;
            }
            return Poll::Ready(Ok(read));
        }
        if state.ended {
            return Poll::Ready(Ok(0));
        }
        state.waker = Some(context.waker().clone());
        Poll::Pending
    }
}

/// How the test's transport answers a dial.
enum Answer {
    Open(ClientIdentity),
    Refuse(Box<ApiError>),
    /// Answers only once the gate opens, then as given.
    Held(Cancel, ClientIdentity),
}

#[derive(Default)]
struct FakeTransports {
    answers: RefCell<VecDeque<Answer>>,
    dials: RefCell<Vec<Dial>>,
    pipes: RefCell<Vec<Pipe>>,
    runtime: RefCell<Option<TestRuntime>>,
    /// The permissions' answers prepared, and done once the person confirms them in the browser.
    actions: RefCell<Vec<serde_json::Value>>,
    confirmed: RefCell<Cancel>,
    /// The relay names the workspace says as it connects.
    relays: RefCell<Option<Vec<String>>>,
}

impl FakeTransports {
    fn answer(&self, answer: Answer) {
        self.answers.borrow_mut().push_back(answer);
    }

    fn opened(&self) -> usize {
        self.dials.borrow().len()
    }

    fn last_pipe(&self) -> Pipe {
        self.pipes.borrow().last().cloned().unwrap()
    }
}

impl Transports for FakeTransports {
    fn inspect(&self, _target: &SetupTarget) -> BoxedLocal<Result<HostStatus, Box<ApiError>>> {
        unimplemented!()
    }

    fn pair(
        &self,
        _code: &PairingCode,
        _public_key: &str,
        _signer: Signer,
        _name: &str,
    ) -> BoxedLocal<Result<HttpsTarget, Box<ApiError>>> {
        unimplemented!()
    }

    fn open(&self, dial: Dial) -> BoxedLocal<Result<Link, Box<ApiError>>> {
        self.dials.borrow_mut().push(dial);
        let answer = self
            .answers
            .borrow_mut()
            .pop_front()
            .unwrap_or(Answer::Open(identity()));
        let relays = self.relays.borrow().clone();
        let pipe = Pipe::new();
        self.pipes.borrow_mut().push(pipe.clone());
        let runtime = self.runtime.borrow().clone().unwrap();
        Box::pin(async move {
            let identity = match answer {
                Answer::Refuse(error) => return Err(error),
                Answer::Open(identity) => identity,
                Answer::Held(gate, identity) => {
                    gate.cancelled().await;
                    identity
                }
            };
            let (connection, driver, _) =
                Connection::open(HeldPipe(pipe), futures_lite::io::sink(), Handshake::Trusted)
                    .await?;
            let ended = Cancel::new();
            let ending = ended.clone();
            runtime.start(async move {
                driver.await;
                ending.cancel();
            });
            Ok(Link {
                client: Client::unchecked(connection),
                identity,
                relays,
                ended: Box::pin(async move { ended.cancelled().await }),
            })
        })
    }

    fn approve_permission(
        &self,
        _target: &HttpsTarget,
        signer: Signer,
        action: serde_json::Value,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>> {
        assert_eq!(signer.sign("proof").unwrap(), "signed");
        self.actions.borrow_mut().push(action);
        let confirmed = self.confirmed.borrow().clone();
        Box::pin(async move {
            Ok(ApprovalPage {
                url: "https://my-vps.test:6769/approve-permission#one".into(),
                wait: Some(Box::pin(async move {
                    confirmed.cancelled().await;
                    Ok(())
                })),
            })
        })
    }

    fn enroll_approval_key(
        &self,
        _target: &HttpsTarget,
        _signer: Signer,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>> {
        Box::pin(async {
            Ok(ApprovalPage {
                url: "https://my-vps.test:6769/approval-key#two".into(),
                wait: None,
            })
        })
    }
}

struct Signs;

impl Sign for Signs {
    fn sign(&self, _message: &str) -> Result<String, Box<ApiError>> {
        Ok("signed".into())
    }
}

#[derive(Default)]
struct FakeKeys {
    owner: RefCell<Option<String>>,
    /// The ids whose keys are kept, and whether forgetting one fails.
    kept: Rc<RefCell<Vec<String>>>,
    refuse_forget: Cell<bool>,
}

impl Keys for FakeKeys {
    fn pending(
        &self,
        _hash: &str,
        _expires_at: i64,
        _used: Vec<String>,
    ) -> BoxedLocal<Result<PendingKey, String>> {
        unimplemented!()
    }

    fn device(&self, _id: &str) -> BoxedLocal<Result<Signer, String>> {
        Box::pin(async { Ok(Rc::new(Signs) as Signer) })
    }

    fn forget(&self, id: &str) -> BoxedLocal<Result<Option<Restore>, String>> {
        if self.refuse_forget.get() {
            return Box::pin(async { Err("The keyring is locked.".to_owned()) });
        }
        let kept = self.kept.clone();
        let id = id.to_owned();
        let had = kept.borrow().contains(&id);
        kept.borrow_mut().retain(|one| *one != id);
        Box::pin(async move {
            Ok(had.then(|| {
                let restore: Restore = Box::new(move || {
                    kept.borrow_mut().push(id);
                    Box::pin(async { Ok(()) })
                });
                restore
            }))
        })
    }

    fn owner(&self, _workspace_id: &str) -> BoxedLocal<Option<OwnerKey>> {
        let owner = self.owner.borrow().clone();
        Box::pin(async move {
            owner.map(|device_id| OwnerKey {
                device_id,
                signer: Rc::new(Signs),
            })
        })
    }
}

struct At {
    runtime: TestRuntime,
    transports: Rc<FakeTransports>,
    keys: Rc<FakeKeys>,
    relayed: Rc<Cell<bool>>,
    controller: Rc<Controller>,
    workspaces: Rc<Workspaces>,
    connections: Rc<Connections>,
    /// The pages opened in the browser.
    pages: Rc<RefCell<Vec<String>>>,
    /// Why the browser doesn't open, where it doesn't.
    unopened: Rc<RefCell<Option<String>>>,
    _profile: tempfile::TempDir,
}

fn fixture() -> At {
    let runtime = TestRuntime::new();
    let profile = tempfile::tempdir().unwrap();
    let controller = Controller::new(controller::Options::new(
        SavedWorkspaces::new(profile.path()),
        Rc::new(|_, _| unimplemented!()),
        Rc::new(|_| {}),
    ));
    let transports = Rc::new(FakeTransports::default());
    *transports.runtime.borrow_mut() = Some(runtime.clone());
    let keys = Rc::new(FakeKeys::default());
    let relayed = Rc::new(Cell::new(true));
    let workspaces = Workspaces::new();
    let reading = relayed.clone();
    let pages: Rc<RefCell<Vec<String>>> = Rc::default();
    let opens = pages.clone();
    let unopened: Rc<RefCell<Option<String>>> = Rc::default();
    let refuses = unopened.clone();
    let connections = Connections::new(Options {
        controller: controller.clone(),
        workspaces: workspaces.clone(),
        transports: transports.clone(),
        keys: keys.clone(),
        relayed: Rc::new(move || reading.get()),
        runtime: runtime.runtime(),
        open_page: Rc::new(move |url| {
            opens.borrow_mut().push(url.to_owned());
            let opened = refuses.borrow().clone().map_or(Ok(()), Err);
            Box::pin(async move { opened })
        }),
        store: Rc::new(StoreOptions::default),
    });
    At {
        runtime,
        transports,
        keys,
        relayed,
        controller,
        workspaces,
        connections,
        pages,
        unopened,
        _profile: profile,
    }
}

impl At {
    fn standing(&self, workspace: &RemoteWorkspace) -> Option<Standing> {
        self.workspaces.standing(&workspace.id)
    }

    fn connection(&self, owner: u64) -> ConnectionState {
        self.controller.state(owner).connection
    }
}

#[test]
fn connects_a_workspace_once_however_many_windows_follow_it_and_tells_each() {
    let at = fixture();
    at.connections.follow(1, WindowWorkspace::Local).unwrap();
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    // While it connects, it says so.
    assert_eq!(
        at.standing(&over_ssh()),
        Some(Standing::Opening { stage: None })
    );
    assert_eq!(at.connection(2), ConnectionState::Connecting);
    at.runtime.run();
    assert_eq!(at.standing(&over_ssh()), Some(Standing::Connected));
    assert_eq!(at.connection(2), ConnectionState::Connected);
    assert_eq!(at.controller.state(2).identity, Some(identity()));
    assert!(
        at.workspaces.opened(&over_ssh().id),
        "its store opens on its first connection"
    );
    at.connections
        .follow(3, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    assert_eq!(at.connection(3), ConnectionState::Connected);
    assert_eq!(at.transports.opened(), 1);
    assert_eq!(at.connection(1), ConnectionState::Local);
    // Over SSH, as its socket where the workspace took no key of this window's.
    assert!(
        matches!(&at.transports.dials.borrow()[0], Dial::Ssh { owner: None, workspace_id: dialed_id, .. } if *dialed_id == workspace_id())
    );
}

#[test]
fn says_why_a_workspace_didnt_open_and_connects_again_as_the_person_asks() {
    let at = fixture();
    at.transports.answer(Answer::Refuse(ApiError::new(
        "HostUnavailable",
        "The SSH host did not answer.",
    )));
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    let Some(Standing::Failed { reason }) = at.standing(&over_ssh()) else {
        panic!("it didn't open: {:?}", at.standing(&over_ssh()));
    };
    assert!(!reason.is_empty());
    assert_eq!(at.connection(2), ConnectionState::Disconnected);
    assert_eq!(at.controller.state(2).problem, Some(reason));
    // Not made again by itself.
    at.runtime.adjust(60_000);
    assert_eq!(at.transports.opened(), 1);
    at.connections.reconnect(&over_ssh().id);
    assert_eq!(at.connection(2), ConnectionState::Connecting);
    at.runtime.run();
    assert_eq!(at.standing(&over_ssh()), Some(Standing::Connected));
    assert_eq!(at.connection(2), ConnectionState::Connected);
}

#[test]
fn keeps_its_screens_saying_it_is_disconnected_when_a_connection_drops_and_reconnects_as_the_person_asks()
 {
    let at = fixture();
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    at.transports.last_pipe().end();
    at.runtime.run();
    let Some(Standing::Disconnected { reason }) = at.standing(&over_ssh()) else {
        panic!("it dropped: {:?}", at.standing(&over_ssh()));
    };
    assert_eq!(
        reason,
        "The workspace connection closed. Check the host and reconnect."
    );
    assert_eq!(at.connection(2), ConnectionState::Disconnected);
    assert!(!at.workspaces.connected(&over_ssh().id).unwrap().is_open());
    at.runtime.adjust(60_000);
    assert_eq!(
        at.transports.opened(),
        1,
        "a workspace elsewhere isn't made again by itself"
    );
    at.connections.reconnect(&over_ssh().id);
    // Its store showed what it held all along: it says it's reconnecting, over its screens.
    assert_eq!(at.standing(&over_ssh()), Some(Standing::Reconnecting));
    at.runtime.run();
    assert_eq!(at.standing(&over_ssh()), Some(Standing::Connected));
    assert!(at.workspaces.connected(&over_ssh().id).unwrap().is_open());
}

#[test]
fn a_reconnect_refused_says_why_over_the_window_and_tries_again_there() {
    let at = fixture();
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    at.transports.last_pipe().end();
    at.runtime.run();
    at.transports.answer(Answer::Refuse(ApiError::new(
        "HostUnavailable",
        "The SSH host did not answer.",
    )));
    at.connections.reconnect(&over_ssh().id);
    at.runtime.run();
    let Some(Standing::Failed { reason }) = at.standing(&over_ssh()) else {
        panic!("it was refused: {:?}", at.standing(&over_ssh()));
    };
    assert_eq!(reason, "The SSH host did not answer.");
    at.connections.reconnect(&over_ssh().id);
    assert_eq!(
        at.standing(&over_ssh()),
        Some(Standing::Opening { stage: None })
    );
    at.runtime.run();
    assert_eq!(at.standing(&over_ssh()), Some(Standing::Connected));
}

/// A workspace that takes a server and never says it did.
struct Silent;

impl Adder for Silent {
    fn add_server(&self, _: NewServer, _: Vec<SyncedAgent>) -> BoxedLocal<Result<(), String>> {
        Box::pin(std::future::pending())
    }
}

#[test]
fn gives_up_adding_servers_as_the_connection_drops_and_not_as_another_workspace_changes() {
    let at = fixture();
    let id = over_ssh().id;
    let on = WindowWorkspace::of(over_ssh());
    at.connections.follow(2, on).unwrap();
    at.runtime.run();
    let signal = Signal::new();
    let hears = AbortedAsItDrops::new(&at.workspaces, &id, &signal);
    let adding = at.runtime.start({
        let (runtime, signal) = (at.runtime.runtime(), signal.clone());
        let server = NewServer {
            name: "github".to_owned(),
            ..Default::default()
        };
        async move {
            let open = |_: Cancel| -> BoxedLocal<Result<Rc<dyn Adder>, String>> {
                Box::pin(async { Ok(Rc::new(Silent) as Rc<dyn Adder>) })
            };
            let agents = [SyncedAgent::Claude];
            add_to(open, &runtime, &[server], &agents, &signal, ADD_WITHIN).await
        }
    });
    at.runtime.run();
    at.workspaces.add("another", false);
    at.runtime.run();
    assert!(!signal.cancel().is_cancelled(), "its own is still open");
    // At once, long before the workspace's time to answer is up.
    at.transports.last_pipe().end();
    at.runtime.run();
    assert_eq!(adding.take(), [workspace_silent_on("github")]);
    // Let go, it hears no more.
    drop(hears);
    let later = Signal::new();
    drop(AbortedAsItDrops::new(&at.workspaces, &id, &later));
    at.workspaces.set_standing(&id, Standing::Reconnecting);
    assert!(!later.cancel().is_cancelled());
}

#[test]
fn drops_a_connection_whose_workspace_says_it_took_it_for_another() {
    let at = fixture();
    let other = ClientIdentity {
        workspace_id: format!("home_{}", "8".repeat(32)),
        ..identity()
    };
    at.transports.answer(Answer::Open(other));
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    assert_eq!(
        at.standing(&over_ssh()),
        Some(Standing::Failed {
            reason: "The workspace returned an unexpected identity or authority.".into()
        })
    );
    assert!(!at.workspaces.connected(&over_ssh().id).unwrap().is_open());
}

#[test]
fn takes_only_the_attempt_current_and_lets_one_overtaken_go() {
    let at = fixture();
    let gate = Cancel::new();
    at.transports.answer(Answer::Held(gate.clone(), identity()));
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    assert_eq!(at.connection(2), ConnectionState::Connecting);
    at.connections.reconnect(&over_ssh().id);
    at.runtime.run();
    assert_eq!(at.standing(&over_ssh()), Some(Standing::Connected));
    let held = at.workspaces.connected(&over_ssh().id).unwrap();
    gate.cancel();
    at.runtime.run();
    assert_eq!(at.transports.opened(), 2);
    assert_eq!(at.standing(&over_ssh()), Some(Standing::Connected));
    // The late one ending says nothing of the connection held.
    at.transports.pipes.borrow()[0].end();
    at.runtime.run();
    assert!(held.is_open());
    assert_eq!(at.connection(2), ConnectionState::Connected);
}

#[test]
fn closes_its_connection_with_the_last_window_that_follows_it() {
    let at = fixture();
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.connections
        .follow(3, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    at.connections.closed(2);
    assert!(at.workspaces.connected(&over_ssh().id).unwrap().is_open());
    at.connections.closed(3);
    assert!(!at.workspaces.connected(&over_ssh().id).unwrap().is_open());
    // Its store watches what happens there still, which held it open.
    at.runtime.run();
    assert!(at.transports.last_pipe().0.lock().unwrap().closed);
    // Followed again, it connects again.
    at.connections
        .follow(4, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    assert_eq!(at.connection(4), ConnectionState::Connected);
    assert_eq!(at.transports.opened(), 2);
}

/// Counts each time a workspace is heard anew.
#[derive(Default)]
struct Listens(RefCell<Vec<String>>);

impl AttentionPort for Listens {
    fn open(&self, id: &str, _cancel: Cancel) -> BoxedLocal<Result<Heard, String>> {
        self.0.borrow_mut().push(id.to_owned());
        Box::pin(async { Ok(Box::pin(futures_lite::stream::pending()) as Heard) })
    }
}

impl HomeAttentionEvents for Listens {
    fn heard(&self, _: &str, _: &HeardAttention) {}
    fn gone(&self, _: &str) {}
    fn failed(&self, _: &str, _: &str) {}
}

#[test]
fn hears_what_needs_the_person_on_each_connection_made() {
    let at = fixture();
    let listens = Rc::new(Listens::default());
    let hears = HeardWhileConnected::new(
        WorkspaceAttention::new(listens.clone(), listens.clone(), at.runtime.runtime()),
        &at.workspaces,
    );
    let heard = || listens.0.borrow().len();
    let follow = |owner| {
        at.connections
            .follow(owner, WindowWorkspace::of(over_ssh()))
            .unwrap();
        at.runtime.run();
    };
    follow(2);
    assert_eq!(heard(), 1);
    // Its last window closed: not heard, though it stands as it stood.
    at.connections.closed(2);
    hears.closed(&over_ssh().id);
    at.runtime.run();
    assert_eq!(heard(), 1);
    // Its window opened again.
    follow(3);
    assert_eq!(heard(), 2);
    // Connected again over the connection there was, as the account going off does.
    at.connections.reconnect(&over_ssh().id);
    at.runtime.run();
    assert_eq!(heard(), 3);
}

#[test]
fn signs_in_over_ssh_as_the_person_where_the_workspace_took_this_windows_key() {
    let at = fixture();
    let device = format!("dev_{}", "7".repeat(32));
    *at.keys.owner.borrow_mut() = Some(device.clone());
    let person = ClientIdentity {
        device_id: device.clone(),
        role: ClientRole::PairedDevice,
        ..identity()
    };
    at.transports.answer(Answer::Open(person.clone()));
    at.connections
        .follow(2, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    assert!(
        matches!(&at.transports.dials.borrow()[0], Dial::Ssh { owner: Some(owner), .. } if owner.device_id == device)
    );
    assert_eq!(at.controller.state(2).identity, Some(person));
}

#[test]
fn keeps_the_relay_names_a_paired_workspace_says_as_it_connects_and_none_a_relay_would_not_read() {
    let at = fixture();
    let kept = || {
        at.controller.list().unwrap()[0]
            .https()
            .unwrap()
            .relays
            .clone()
    };
    SavedWorkspaces::new(at._profile.path())
        .save(&paired(None))
        .unwrap();
    let relays = vec![format!("h-{}.eu.althar-relay.net", "1".repeat(32))];
    *at.transports.relays.borrow_mut() = Some(relays.clone());
    at.connections
        .follow(2, WindowWorkspace::of(paired(None)))
        .unwrap();
    at.runtime.run();
    assert_eq!(kept(), Some(relays.clone()));
    *at.transports.relays.borrow_mut() = Some(vec!["elsewhere.test".to_owned()]);
    at.connections.reconnect(&paired(None).id);
    at.runtime.run();
    assert_eq!(kept(), Some(relays));
}

#[test]
fn dials_a_paired_workspace_through_the_relay_only_while_the_account_is_on_and_again_without_it_as_it_goes_off()
 {
    let at = fixture();
    let relays = vec!["h-1.eu.relay.althar.ai".to_owned()];
    at.connections
        .follow(2, WindowWorkspace::of(paired(Some(relays.clone()))))
        .unwrap();
    at.runtime.run();
    let relays_of = |dial: &Dial| match dial {
        Dial::Https { target, .. } => target.relays.clone(),
        _ => panic!("dialed over HTTPS"),
    };
    assert_eq!(relays_of(&at.transports.dials.borrow()[0]), Some(relays));
    at.relayed.set(false);
    at.connections.relays_off();
    at.runtime.run();
    assert_eq!(at.transports.opened(), 2);
    assert_eq!(relays_of(&at.transports.dials.borrow()[1]), None);
    // Nothing goes through the relay any more, what was watched before among it.
    assert!(at.transports.pipes.borrow()[0].0.lock().unwrap().closed);
    assert!(!at.transports.pipes.borrow()[1].0.lock().unwrap().closed);
    // Dialed at its own address now, it isn't dialed again as the account goes off again.
    at.connections.relays_off();
    assert_eq!(at.transports.opened(), 2);
}

#[test]
fn dials_a_workspace_through_althars_relay_only_while_accounts_are_on_keeping_its_relay_names_either_way()
 {
    let relayed = paired(Some(vec!["h-1.eu.relay.althar.ai".into()]));
    // Off, as a release has it: its own address alone, as before the relay.
    assert_eq!(dialed(&relayed, false), paired(None));
    assert_eq!(
        relayed.https().unwrap().relays.as_deref(),
        Some(&["h-1.eu.relay.althar.ai".to_owned()][..])
    );
    // On, its names go with it; a workspace with none, or over SSH, is as it is.
    assert_eq!(dialed(&relayed, true), relayed);
    assert_eq!(dialed(&over_ssh(), false), over_ssh());
}

#[test]
fn names_the_windows_whose_workspace_was_dialed_through_the_relay_too_once_for_dialing_them_again_as_accounts_go_off()
 {
    let relayed = paired(Some(vec!["h-1.eu.relay.althar.ai".into()]));
    let dials = RelayedDials::default();
    dials.dialed("1", &relayed);
    dials.dialed("2", &paired(None));
    dials.dialed("3", &over_ssh());
    dials.dialed("4", &relayed);
    // Workspace 4 is dialed again, now at its own address alone: it's no longer one of them.
    dials.dialed("4", &dialed(&relayed, false));
    assert_eq!(dials.take(), vec!["1".to_owned()]);
    assert!(dials.take().is_empty());
}

#[test]
fn forgets_a_paired_workspaces_key_with_it_and_puts_both_back_on_undo() {
    let at = fixture();
    let workspace = paired(None);
    let store = althar_client::elsewhere::store::SavedWorkspaces::new(at._profile.path());
    store.save(&workspace).unwrap();
    at.keys.kept.borrow_mut().push(workspace.id.clone());
    at.connections.follow(1, WindowWorkspace::Local).unwrap();
    let id = json!(workspace.id);
    block_on(at.connections.forget(1, &id)).unwrap();
    assert!(at.controller.list().unwrap().is_empty());
    assert!(at.keys.kept.borrow().is_empty(), "its key went with it");
    block_on(at.connections.restore(1, &id)).unwrap();
    assert_eq!(at.controller.list().unwrap(), vec![workspace.clone()]);
    assert_eq!(
        *at.keys.kept.borrow(),
        vec![workspace.id.clone()],
        "its key came back first"
    );
    // Where its key can't be forgotten, the workspace stays.
    at.keys.refuse_forget.set(true);
    assert!(block_on(at.connections.forget(1, &id)).is_err());
    assert_eq!(at.controller.list().unwrap(), vec![workspace]);
}

type Came = Rc<RefCell<Option<Result<(), String>>>>;

/// What a press came to, once it did.
fn hears(at: &At, going: BoxedLocal<Result<(), String>>) -> Came {
    let came = Came::default();
    let told = came.clone();
    at.runtime
        .start(async move { *told.borrow_mut() = Some(going.await) });
    at.runtime.run();
    came
}

fn answer(id: &str) -> AnswerPayload {
    serde_json::from_value(json!({
        "commandId": id, "attentionId": "att_1", "decision": "allow", "always": "exact", "later": true,
    }))
    .unwrap()
}

/// Paired over HTTPS, a permission's answer waits for the person's security key on the page the workspace serves, one at a
/// time, and is given up as the connection begins again.
#[test]
fn answers_a_paired_workspaces_permission_on_the_page_the_person_confirms_it_on() {
    let at = fixture();
    let refused = |came: &Came| came.borrow().clone().and_then(Result::err);
    let said = althar_words::words().main.app.workspace_connections;
    let id = paired(None).id;
    let early = hears(&at, at.connections.enroll_approval_key(&id));
    assert_eq!(refused(&early).as_deref(), Some(said.open_paired));

    at.connections
        .follow(2, WindowWorkspace::of(paired(None)))
        .unwrap();
    at.runtime.run();
    let link = at.workspaces.connected(&id).unwrap();
    let answers = link.answers().expect("a paired workspace's own way");
    let going = answers(&answer("cmd_1"));
    let first = hears(
        &at,
        Box::pin(async move { going.await.map_err(|why| why.words()) }),
    );
    assert_eq!(
        *at.transports.actions.borrow(),
        [
            json!({ "commandId": "cmd_1", "attentionId": "att_1", "decision": "allow", "always": "exact" })
        ]
    );
    assert_eq!(at.pages.borrow().len(), 1);
    assert_eq!(*first.borrow(), None, "waiting on the person");
    let second = hears(&at, at.connections.answer_permission(&id, &answer("cmd_2")));
    assert_eq!(refused(&second).as_deref(), Some(said.confirmation_open));
    at.transports.confirmed.borrow().cancel();
    at.runtime.run();
    assert_eq!(*first.borrow(), Some(Ok(())));

    // Its key is set up on a page of its own, and nothing waits on it.
    let key = hears(&at, at.connections.enroll_approval_key(&id));
    assert_eq!(*key.borrow(), Some(Ok(())));
    assert!(at.pages.borrow()[1].contains("approval-key"));

    *at.transports.confirmed.borrow_mut() = Cancel::new();
    let left = hears(&at, at.connections.answer_permission(&id, &answer("cmd_3")));
    at.connections.reconnect(&id);
    at.runtime.run();
    assert_eq!(refused(&left).as_deref(), Some(said.connection_changed));
    // A page the browser didn't open is said at once: nobody can confirm on it.
    *at.unopened.borrow_mut() = Some("no browser".to_owned());
    let shut = hears(&at, at.connections.answer_permission(&id, &answer("cmd_4")));
    assert_eq!(refused(&shut).as_deref(), Some("no browser"));
    // Over SSH, the workspace takes the call itself.
    at.connections
        .follow(3, WindowWorkspace::of(over_ssh()))
        .unwrap();
    at.runtime.run();
    let ssh = at.workspaces.connected(&over_ssh().id).unwrap();
    assert!(ssh.answers().is_none());
}
