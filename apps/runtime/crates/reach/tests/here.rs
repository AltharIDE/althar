//! Reaching this computer from anywhere, as this computer keeps it (apps/desktop/tests/runtime/relay.test.ts): the person's
//! account answering as each test says, and the real relay's node on loopback.

#[path = "../../../../relay/tests/common/mod.rs"]
#[allow(clippy::disallowed_methods, reason = "the relay's own tests' helpers")]
mod common;
#[path = "support/home.rs"]
mod support;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{Background, Queue, Scope};
use althar_rt_reach::door::{ServesApi, SocketIn, SocketOut};
use althar_rt_reach::network::Listens;
use althar_rt_reach::phones::{PhonesGiven, PhonesTls};
use althar_rt_reach::relay::here::{CloudAnswer, CloudRefused, Over, Parts, RelayCloud, RelayHere};
use althar_rt_reach::relay::reaches::{Problem, RelayReaches, Standing};
use althar_wire::generated::{ClientIdentity, RelayReachState as State, RelayStoppedWhy};
use common::{
    DOMAIN, HomeOptions, NodeOptions, TestNode, World, bind, eventually, home_id, signed_bundle,
    signed_pass,
};
use futures_util::future::{BoxFuture, ready};
use serde_json::{Value, json};
use support::{Home, home_of};

const SOON: Duration = Duration::from_secs(10);

struct Unasked;

impl ServesApi for Unasked {
    fn serve(&self, _: ClientIdentity, _: SocketIn, _: SocketOut) -> BoxFuture<'static, ()> {
        Box::pin(ready(()))
    }
}

struct Account {
    who: Option<&'static str>,
    session: u64,
    /// Each key registered.
    keys: Vec<String>,
    /// How many passes were asked for.
    asked: usize,
    /// What it answers first, before it takes what it is asked.
    passes: VecDeque<CloudRefused>,
    registrations: VecDeque<CloudRefused>,
}

/// The person's account in Althar Cloud, answering as the test scripts it.
struct Cloud {
    account: Mutex<Account>,
    changes: Mutex<Vec<Queue<()>>>,
}

fn refused(reason: &str) -> CloudRefused {
    CloudRefused {
        reason: Some(reason.to_owned()),
        status: None,
    }
}

impl Cloud {
    fn new(who: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            account: Mutex::new(Account {
                who,
                session: 1,
                keys: Vec::new(),
                asked: 0,
                passes: VecDeque::new(),
                registrations: VecDeque::new(),
            }),
            changes: Mutex::default(),
        })
    }

    fn told(&self) {
        for heard in self.changes.lock().unwrap().iter() {
            heard.offer(());
        }
    }

    /// A new sign-in, or a sign-out.
    fn sign(&self, who: Option<&'static str>) {
        {
            let mut account = self.account.lock().unwrap();
            account.who = who;
            account.session += 1;
        }
        self.told();
    }

    fn refuses(&self, reason: &str) {
        let mut account = self.account.lock().unwrap();
        account.passes.push_back(refused(reason));
    }

    fn keys(&self) -> Vec<String> {
        self.account.lock().unwrap().keys.clone()
    }

    fn asked(&self) -> usize {
        self.account.lock().unwrap().asked
    }
}

impl RelayCloud for Cloud {
    fn who(&self) -> BoxFuture<'_, Option<String>> {
        let who = self.account.lock().unwrap().who.map(str::to_owned);
        Box::pin(ready(who))
    }

    fn session(&self) -> BoxFuture<'_, u64> {
        Box::pin(ready(self.account.lock().unwrap().session))
    }

    fn register_key<'a>(&'a self, home: &'a str, key: &'a str) -> BoxFuture<'a, CloudAnswer> {
        assert_eq!(home, home_id().to_string());
        let mut account = self.account.lock().unwrap();
        account.keys.push(key.to_owned());
        let answer = account
            .registrations
            .pop_front()
            .map_or(Ok(Value::Null), Err);
        Box::pin(ready(answer))
    }

    fn pass<'a>(&'a self, home: &'a str) -> BoxFuture<'a, CloudAnswer> {
        assert_eq!(home, home_id().to_string());
        let mut account = self.account.lock().unwrap();
        account.asked += 1;
        let key = account.keys.last().cloned();
        // Fresh, so its link asks for no renewal of its own.
        let pass = || {
            signed_pass(|pass| {
                pass["key"] = json!(key);
                pass["issuedAt"] = json!("2026-12-01T08:00:00.000Z");
            })
        };
        let answer = account.passes.pop_front().map_or_else(|| Ok(pass()), Err);
        Box::pin(ready(answer))
    }

    fn changes(&self) -> Queue<()> {
        let heard = Queue::unbounded();
        self.changes.lock().unwrap().push(heard.clone());
        heard
    }
}

/// A computer: its profile stays as the runtime on it is started again.
struct Computer {
    home: Home,
    world: World,
    node: TestNode,
    profile: tempfile::TempDir,
    cloud: Arc<Cloud>,
}

/// The relay as one start of the runtime runs it.
struct Started {
    relay: RelayHere,
    reaches: RelayReaches,
    allowed: Arc<AtomicBool>,
    _scope: Scope,
}

async fn computer(who: Option<&'static str>) -> Computer {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    // Pinged seldom, as the computer's clock goes on in leaps here.
    options.ping = Duration::from_secs(300);
    let node = world.start(options, bind(false).await, Some(signed_bundle(|_| {})));
    Computer {
        home: home_of(&home_id().to_string()).await,
        node,
        world,
        profile: tempfile::tempdir().unwrap(),
        cloud: Cloud::new(who),
    }
}

impl Computer {
    async fn starts(&self) -> Started {
        let clock = self.home.clock.shared();
        let allowed = Arc::new(AtomicBool::new(true));
        let on = allowed.clone();
        let reaches = RelayReaches::new(
            self.home.identities.clone(),
            Arc::new(move || on.load(Ordering::Acquire)),
        );
        let given = PhonesGiven {
            host: Some("althar.local".to_owned()),
            port: None,
        };
        let (scope, address) = (Scope::new(), self.node.public);
        let parts = Parts {
            profile: self.profile.path().to_owned(),
            on: Listens {
                identities: self.home.identities.clone(),
                pairings: self.home.pairings.clone(),
                serves: Arc::new(Unasked),
                clock: clock.clone(),
                background: Background::new(clock.clone()),
            },
            cloud: self.cloud.clone(),
            tls: Arc::new(PhonesTls::new(self.profile.path(), given, clock)),
            software: "Althar test".to_owned(),
            workers: None,
            reaches: reaches.clone(),
            over: Over {
                domain: DOMAIN.to_owned(),
                nodes: Some(Arc::new(move |_| Box::pin(ready(Ok(vec![address]))))),
                authority: Some(self.world.public.roots()),
            },
            scope: scope.child(),
        };
        Started {
            relay: RelayHere::begin(parts).await,
            reaches,
            allowed,
            _scope: scope,
        }
    }

    fn kept(&self, name: &str) -> Value {
        let kept = std::fs::read(self.profile.path().join(name)).unwrap();
        serde_json::from_slice(&kept).unwrap()
    }

    /// Moves the clock on by so much at a time until something is so.
    async fn moves_until(&self, by: Duration, so: impl Fn() -> bool) {
        for _ in 0..60 {
            self.home.clock.advance(by).await;
            if eventually(Duration::from_millis(200), || ready(so())).await {
                return;
            }
        }
        panic!("it never came");
    }
}

impl Started {
    fn stands(&self) -> Standing {
        self.reaches.read().standing
    }

    async fn comes_to(&self, state: State) -> Standing {
        let stood = eventually(SOON, || ready(self.stands().state == state)).await;
        assert!(stood, "{:?}, not {state:?}", self.stands());
        self.stands()
    }

    async fn stops_for(&self, problem: Problem) {
        let stood = self.comes_to(State::Stopped).await;
        assert_eq!(stood.problem, Some(problem));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signed_in_it_registers_its_key_and_links_and_keeps_both_across_a_restart() {
    let computer = computer(Some("ada")).await;
    let first = computer.starts().await;
    assert!(first.comes_to(State::On).await.on);
    assert!(first.reaches.read().switchable);
    assert_eq!(computer.home.pairings.relays().len(), 2);
    let keys = computer.cloud.keys();
    assert_eq!(keys.len(), 1);
    assert_eq!(
        computer.kept("relay.json"),
        json!({ "linked": true, "registered": keys[0] })
    );
    first.relay.end().await;
    assert!(computer.home.pairings.relays().is_empty());

    let again = computer.starts().await;
    again.comes_to(State::On).await;
    assert_eq!(computer.cloud.keys(), keys);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signed_out_it_wants_a_sign_in_and_once_it_had_linked_says_its_pass_lapsed() {
    let computer = computer(None).await;
    let here = computer.starts().await;
    assert_eq!(here.comes_to(State::SignedOut).await.why, None);
    computer.cloud.sign(Some("ada"));
    here.comes_to(State::On).await;
    computer.cloud.sign(None);
    let stood = here.comes_to(State::SignedOut).await;
    assert_eq!(stood.why, Some(RelayStoppedWhy::Lapsed));
    assert!(computer.home.pairings.relays().is_empty());
    // Off, whatever it stands at, where the account it is behind is off.
    here.allowed.store(false, Ordering::Release);
    assert_eq!(here.stands(), Standing::off());
    assert!(!here.reaches.read().switchable);
    assert!(here.reaches.set(true).await.is_err());
    assert!(here.reaches.new_key().await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turned_off_it_stays_off_through_a_sign_in_and_a_restart() {
    let computer = computer(Some("ada")).await;
    let here = computer.starts().await;
    here.comes_to(State::On).await;
    assert_eq!(
        here.reaches.set(false).await.unwrap().standing,
        Standing::off()
    );
    assert!(computer.home.pairings.relays().is_empty());
    let asked = computer.cloud.asked();
    computer.cloud.sign(Some("ada"));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(here.stands(), Standing::off());
    here.relay.end().await;
    let again = computer.starts().await;
    assert_eq!(again.stands(), Standing::off());
    assert_eq!(computer.cloud.asked(), asked);
    again.reaches.set(true).await.unwrap();
    again.comes_to(State::On).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cloud_that_fails_is_asked_again_and_never_taken_for_a_refusal() {
    let computer = computer(Some("ada")).await;
    {
        let mut account = computer.cloud.account.lock().unwrap();
        account.passes.extend([
            CloudRefused::default(),
            refused("unreachable"),
            refused("status_503"),
            refused("status_429"),
            CloudRefused {
                reason: Some("home_removed".to_owned()),
                status: Some(500),
            },
        ]);
    }
    let here = computer.starts().await;
    let unreached = || here.stands().problem == Some(Problem::CloudUnreached);
    assert!(eventually(SOON, || ready(unreached())).await);
    assert_eq!(here.stands().state, State::Connecting);
    computer
        .moves_until(Duration::from_secs(5), || here.stands().state == State::On)
        .await;
    assert_eq!(computer.cloud.asked(), 6);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn keys_paused_are_asked_for_an_hour_apart() {
    let computer = computer(Some("ada")).await;
    let paused = refused("key_changes_paused");
    computer
        .cloud
        .account
        .lock()
        .unwrap()
        .registrations
        .push_back(paused);
    let here = computer.starts().await;
    let paused = || here.stands().problem == Some(Problem::KeysPaused);
    assert!(eventually(SOON, || ready(paused())).await);
    computer
        .home
        .clock
        .advance(Duration::from_secs(5 * 60))
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(computer.cloud.keys().len(), 1);
    computer
        .moves_until(Duration::from_secs(3_600), || {
            here.stands().state == State::On
        })
        .await;
    assert_eq!(computer.cloud.keys().len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_cloud_refuses_it_for_is_how_it_stands() {
    let computer = computer(Some("ada")).await;
    computer.cloud.refuses("home_removed");
    let here = computer.starts().await;
    let stood = here.comes_to(State::SignedOut).await;
    assert_eq!(stood.why, Some(RelayStoppedWhy::Removed));
    // The same person signed in again: each time, until the cloud gives a pass.
    for (reason, problem) in [
        ("too_many_computers", Problem::TooManyComputers),
        ("too_many_key_changes", Problem::TooManyKeys),
        ("not_found", Problem::AnotherAccount),
        ("something_new", Problem::Refused),
    ] {
        computer.cloud.refuses(reason);
        let asked = computer.cloud.asked();
        computer.cloud.sign(Some("ada"));
        assert!(eventually(SOON, || ready(computer.cloud.asked() > asked)).await);
        here.stops_for(problem).await;
    }
    computer.cloud.refuses("signed_out");
    computer.cloud.sign(Some("ada"));
    let stood = here.comes_to(State::SignedOut).await;
    assert_eq!(stood.why, Some(RelayStoppedWhy::Lapsed));
    computer.cloud.sign(Some("ada"));
    here.comes_to(State::On).await;
    assert_eq!(computer.cloud.keys().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_to_the_profile_leaves_the_link_and_another_person_takes_it_over() {
    let computer = computer(Some("ada")).await;
    let here = computer.starts().await;
    here.comes_to(State::On).await;
    let asked = computer.cloud.asked();
    computer.cloud.told();
    computer.cloud.sign(Some("ada"));
    computer.cloud.told();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(computer.cloud.asked(), asked);
    assert_eq!(here.stands().state, State::On);
    computer.cloud.sign(Some("grace"));
    assert!(eventually(SOON, || ready(computer.cloud.asked() > asked)).await);
    here.comes_to(State::On).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_the_account_lost_is_registered_again_and_another_computers_made_afresh() {
    let computer = computer(Some("ada")).await;
    computer.cloud.refuses("no_relay_key");
    let here = computer.starts().await;
    here.comes_to(State::On).await;
    let keys = computer.cloud.keys();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], keys[1]);
    here.relay.end().await;

    computer.cloud.refuses("key_used");
    let again = computer.starts().await;
    again.comes_to(State::On).await;
    let keys = computer.cloud.keys();
    assert_eq!(keys.len(), 3);
    assert_ne!(keys[1], keys[2]);
    assert_eq!(computer.kept("relay.json")["registered"], keys[2]);
    again.relay.end().await;

    // Once more is no use: the cloud refuses it.
    computer.cloud.refuses("key_used");
    let used = refused("key_used");
    computer
        .cloud
        .account
        .lock()
        .unwrap()
        .registrations
        .extend([used.clone(), used]);
    computer.starts().await.stops_for(Problem::Refused).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_computer_with_its_key_stops_it_until_a_new_key_shuts_that_out() {
    let computer = computer(Some("ada")).await;
    // The vectors' own key, so the other computer has it too.
    let key = json!({ "seed": common::vectors()["keys"]["home"]["seed"] });
    std::fs::write(
        computer.profile.path().join("relay-key.json"),
        key.to_string(),
    )
    .unwrap();
    let here = computer.starts().await;
    here.comes_to(State::On).await;
    let _other = common::linked(&computer.world, &computer.node, HomeOptions::default()).await;
    here.comes_to(State::Copied).await;
    let closed = || computer.home.pairings.relays().is_empty();
    assert!(eventually(SOON, || ready(closed())).await);
    here.reaches.new_key().await.unwrap();
    here.comes_to(State::On).await;
    let keys = computer.cloud.keys();
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0], keys[1]);
}
