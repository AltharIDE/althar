//! What a connection holds to beyond the steps the vectors do: a browser sign-in that comes back to this computer, gh and
//! glab as they answer here, two sign-ins to one account at once, a removal that waits for what reads through it, and a
//! token that is nowhere but in the keychain and on its way to its service (packages/runtime/tests/connections/
//! connecting.test.ts, connections.test.ts and connectionLooks.test.ts).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_connectors::http::{Fetch, NoReply, Request, Response};
use althar_connectors::model::Product;
use althar_kit::background::Scope;
use althar_rt_place::connections::{
    CliTokens as _, CliTool, ClisHere, ConnectionError, Connections, Connectors, Parts, Pasted,
    SignInAt, SignInStart, SignInState, State, TakenFrom,
};
use althar_web::Secret;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};

use crate::connections::{Case, by, until};
use crate::support::{Ground, PERSON};

/// What stands for a token here.
const TOKEN: &str = "made-up-for-a-test";
const SYSTEM: &str = "INSERT INTO actors (id, kind, display_name, created_at) VALUES ('act_00000000000000000000000000000002', 'system', 'Althar', '2026-11-01T09:00:00.000Z')";

fn pasted(token: &str) -> Pasted {
    Pasted {
        product: Product::GitHub,
        web_url: None,
        user: None,
        key: None,
        token: Secret::new(token),
        connection_id: None,
    }
}

/// GitHub, taking any token as the same person's.
fn anyone() -> Value {
    json!([{ "on": "GET https://api.github.com/user", "says": [{ "json": { "id": 5, "login": "you" } }] }])
}

async fn case(given: Value) -> Case {
    let mut given = given;
    given["seed"] = json!([SYSTEM]);
    Case::of(&given).await
}

/// What a browser that asks for `target` is answered.
async fn asks(port: u16, target: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let ask = format!("GET {target} HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\n\r\n");
    // In two parts, as a network may bring it.
    let (first, rest) = ask.split_at(9);
    stream.write_all(first.as_bytes()).await.unwrap();
    tokio::task::yield_now().await;
    stream.write_all(rest.as_bytes()).await.unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).await.unwrap();
    said
}

#[tokio::test]
async fn a_browser_sign_in_takes_only_the_code_that_comes_with_its_state() {
    let linear = json!({ "json": { "data": {
        "viewer": { "id": "u1", "name": "mate", "displayName": "mate" },
        "organization": { "urlKey": "fnt", "name": "Fnt" },
    } } });
    let handed = json!({ "json": { "access_token": TOKEN, "expires_in": 3600 } });
    let case = case(json!({
        "clientIds": { "linear": "the-app" },
        "routes": [
            { "on": "POST https://api.linear.app/oauth/token", "says": [handed] },
            { "on": "POST https://api.linear.app/graphql", "says": [linear] },
        ],
    }));
    let case = case.await;
    let all = &case.connections;
    let at = SignInAt {
        product: Product::Linear,
        web_url: None,
        connection_id: None,
    };
    let begun = all.start_sign_in(at, PERSON.to_owned()).await.unwrap();
    let SignInStart::Browser { url } = &begun.start else {
        panic!("a page to approve");
    };
    let url = url::Url::parse(url).unwrap();
    let given = |name: &str| {
        let mut pairs = url.query_pairs();
        pairs.find(|(key, _)| key == name).unwrap().1.into_owned()
    };
    let back = url::Url::parse(&given("redirect_uri")).unwrap();
    assert_eq!(
        (back.host_str(), back.path()),
        (Some("127.0.0.1"), "/callback")
    );
    let (port, state) = (back.port().unwrap(), given("state"));

    // One that connects and says nothing keeps no one else waiting.
    let _silent = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let elsewhere = asks(port, "/favicon.ico").await;
    assert!(elsewhere.starts_with("HTTP/1.1 404 "), "{elsewhere}");
    for wrong in [
        "/callback?code=one",
        "/callback?code=one&state=another",
        "/callback",
    ] {
        let refused = asks(port, wrong).await;
        assert!(refused.starts_with("HTTP/1.1 400 "), "{refused}");
        assert!(refused.ends_with("margin:3rem\">That sign-in didn’t come from Althar.</body>"));
        assert_eq!(all.sign_in(&begun.flow_id).unwrap(), SignInState::Waiting);
    }
    let taken = asks(port, &format!("/callback?code=the%20code&state={state}")).await;
    assert!(taken.starts_with("HTTP/1.1 200 "), "{taken}");
    assert!(taken.contains("content-type: text/html; charset=utf-8\r\n"));
    assert!(taken.contains("Signed in to Linear. You can close this tab and go back to Althar."));
    let over = || all.sign_in(&begun.flow_id).unwrap() != SignInState::Waiting;
    until("its end", over).await;
    let made = all.list().await.unwrap().remove(0);
    let done = SignInState::Done {
        connection_id: made.id.clone(),
    };
    assert_eq!(all.sign_in(&begun.flow_id).unwrap(), done);
    let sent = case.world.sent.lock().unwrap().clone();
    let exchange = sent
        .iter()
        .find(|one| one.contains("/oauth/token"))
        .unwrap();
    assert!(exchange.contains("code=the+code"), "{exchange}");
    // It listens no more.
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
}

#[tokio::test]
async fn gh_and_glab_are_asked_as_each_hands_its_token_out() {
    let ground = Ground::of(&json!({ "files": {
        // Says what it was asked, and what it was told of its surroundings.
        "bin/gh": "#!/bin/sh\necho \"$*\" >> \"$HOME/asked\"\ncase \"$4\" in\n  github.com) echo made-up-for-a-test-of-gh;;\n  odd.test) echo two words here and more;;\n  short.test) echo short;;\n  stuck.test) kill -9 $$;;\n  *) exit 1;;\nesac\n",
        "bin/glab": "#!/bin/sh\necho \"$* $GH_PROMPT_DISABLED$NO_COLOR\" >> \"$HOME/asked\"\necho \"  made-up-for-a-test-of-glab\"\n",
    } }))
    .await;
    let base = &ground.base;
    let clis = |env| ClisHere::new(base.spawner.clone(), env, ground.clock.shared());
    let here = clis(base.computer.env.clone());
    let token = async |tool, host| {
        let said = here.token(tool, host).await;
        said.map(|token| token.map(|token| token.told().to_owned()))
    };
    let of_gh = Some("made-up-for-a-test-of-gh".to_owned());
    assert_eq!(token(CliTool::Gh, "github.com").await, Ok(of_gh));
    assert_eq!(token(CliTool::Gh, "nowhere.test").await, Ok(None));
    assert_eq!(token(CliTool::Gh, "odd.test").await, Ok(None));
    assert_eq!(token(CliTool::Gh, "short.test").await, Ok(None));
    let of_glab = Some("made-up-for-a-test-of-glab".to_owned());
    assert_eq!(token(CliTool::Glab, "gitlab.com").await, Ok(of_glab));
    let stuck = token(CliTool::Gh, "stuck.test").await.unwrap_err();
    assert_eq!(stuck.to_string(), "gh didn’t answer (SIGKILL)");
    let asked = std::fs::read_to_string(format!("{}/home/asked", ground.at())).unwrap();
    assert!(asked.starts_with("auth token --hostname github.com\n"));
    assert!(asked.contains("config get token --host gitlab.com 11\n"));
    // Not installed, it has no sign-in to give.
    let mut nowhere = base.computer.env.clone();
    nowhere.set("PATH", format!("{}/home", ground.at()));
    let not_there = clis(nowhere).token(CliTool::Gh, "github.com").await;
    let installed = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"];
    if !installed.iter().any(|gh| std::path::Path::new(gh).exists()) {
        assert_eq!(not_there.map(|token| token.is_some()), Ok(false));
    }
}

#[tokio::test]
async fn gh_that_says_it_has_no_sign_in_is_asked_once_more_a_moment_later() {
    let refuses = json!({ "status": 401, "json": { "message": "Bad credentials" } });
    let you = json!({ "json": { "id": 5, "login": "you" } });
    let user = "GET https://api.github.com/user";
    let case = case(json!({
        "clis": { "gh github.com": ["gho_from_gh"] },
        "routes": [
            { "on": user, "token": "gho_from_gh", "says": [you, refuses] },
            { "on": user, "says": [you] },
        ],
    }));
    let case = case.await;
    let from = TakenFrom {
        product: Product::GitHub,
        web_url: "https://github.com".to_owned(),
        connection_id: None,
    };
    let made = case.connections.connect_cli(from, by()).await.unwrap();
    *case.world.clis.lock().unwrap() =
        json!({ "gh github.com": ["gho_from_gh", null, "gho_newer"] });
    let (_, adapters) = case.connections.adapters(&made.id).await.unwrap();
    let host = adapters.host.unwrap();
    let asking = host.account();
    let clock = async {
        let asked = || case.world.read.lock().unwrap()["gh github.com"];
        until("the first answer", || asked() == 2).await;
        until("the wait", || case.ground.clock.sleeping() > 0).await;
        case.ground.clock.advance(Duration::from_millis(999)).await;
        assert_eq!(asked(), 2);
        case.ground.clock.advance(Duration::from_millis(1)).await;
    };
    let (account, ()) = tokio::join!(asking, clock);
    assert_eq!(account.unwrap().login, "you");
}

#[tokio::test]
async fn two_sign_ins_to_one_account_at_once_make_one_connection() {
    let case = case(json!({ "routes": anyone() })).await;
    let all = &case.connections;
    let (one, other) = tokio::join!(
        all.connect_token(pasted("made-up-one"), by()),
        all.connect_token(pasted("made-up-other"), by()),
    );
    assert_eq!(one.unwrap().id, other.unwrap().id);
    let keychain = case.world.keychain.lock().unwrap().clone();
    assert_eq!(keychain.len(), 1);
    let facts = case.ground.rows("SELECT type FROM record_events").await;
    assert_eq!(facts, json!([["connection.added"], ["connection.renewed"]]));
}

#[tokio::test]
async fn one_let_go_of_as_it_is_kept_is_kept_whole() {
    let case = case(json!({ "routes": anyone() })).await;
    // Let go of once its token is in the keychain, before its connection is written.
    tokio::select! {
        biased;
        () = case.world.kept.notified() => {}
        _ = case.connections.connect_token(pasted(TOKEN), by()) => panic!("it was over"),
    }
    case.ground.base.background.settled().await;
    let made = case.connections.list().await.unwrap();
    assert_eq!(made.len(), 1);
    assert!(
        case.world
            .keychain
            .lock()
            .unwrap()
            .contains_key(&made[0].id)
    );
}

/// Linear, where the first token runs out within the hour, and the sign-in it hands out next is another.
fn runs_out() -> Value {
    let linear = json!({ "json": { "data": {
        "viewer": { "id": "u1", "name": "mate", "displayName": "mate" },
        "organization": { "urlKey": "fnt", "name": "Fnt" },
    } } });
    let hands = |token: &str, next: &str| json!({ "json": { "access_token": token, "refresh_token": next, "expires_in": 3600 } });
    let says = [
        hands(TOKEN, "made-up-to-renew"),
        hands("made-up-new", "made-up-next"),
    ];
    json!({
        "clientIds": { "linear": "the-app" },
        "routes": [
            { "on": "POST https://api.linear.app/oauth/token", "says": says },
            { "on": "POST https://api.linear.app/graphql", "says": [linear] },
        ],
    })
}

/// A sign-in to Linear, approved in the browser; its flow.
async fn approved(all: &Connections) -> String {
    let at = SignInAt {
        product: Product::Linear,
        web_url: None,
        connection_id: None,
    };
    let begun = all.start_sign_in(at, PERSON.to_owned()).await.unwrap();
    let SignInStart::Browser { url } = &begun.start else {
        panic!("a page to approve");
    };
    let url = url::Url::parse(url).unwrap();
    let given = |name: &str| {
        let mut pairs = url.query_pairs();
        pairs.find(|(key, _)| key == name).unwrap().1.into_owned()
    };
    let back = url::Url::parse(&given("redirect_uri")).unwrap();
    let target = format!("/callback?code=one&state={}", given("state"));
    asks(back.port().unwrap(), &target).await;
    begun.flow_id
}

async fn signed_in(all: &Connections) -> String {
    let flow = approved(all).await;
    let over = || all.sign_in(&flow).unwrap() != SignInState::Waiting;
    until("its end", over).await;
    match all.sign_in(&flow).unwrap() {
        SignInState::Done { connection_id } => connection_id,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn quitting_in_the_middle_of_a_renewal_keeps_the_next_sign_in_and_starts_none_after() {
    let case = case(runs_out()).await;
    let id = signed_in(&case.connections).await;
    let host = case.connections.adapters(&id).await.unwrap().1;
    let tracker = host.tracker.unwrap();
    case.ground.clock.advance(Duration::from_secs(3600)).await;
    let renewing = case.world.hold("kept made-up-next");
    let quitting = async {
        renewing.came.notified().await;
        let scope = &case.ground.base.scope;
        let mut closing = Box::pin(scope.close());
        assert!(futures_util::poll!(&mut closing).is_pending());
        renewing.on.notify_one();
        closing.await;
    };
    let (_, ()) = tokio::join!(tracker.account(), quitting);
    let keychain = || case.world.keychain.lock().unwrap()[&id].clone();
    assert!(keychain().contains("made-up-next"));

    // Started again, it is signed in still.
    let again = Connections::begin(Parts {
        scope: Arc::new(Scope::new()),
        ..case.parts.clone()
    });
    let again = again.await;
    let tracker = again.adapters(&id).await.unwrap().1.tracker.unwrap();
    assert_eq!(tracker.account().await.unwrap().login, "mate");
    assert_eq!(again.list().await.unwrap()[0].state, State::Ready);

    // What asks once Althar has stopped spends nothing, and neither saves nor removes.
    case.ground.clock.advance(Duration::from_secs(3600)).await;
    let (kept, sent) = (keychain(), case.world.sent.lock().unwrap().len());
    let late = case.connections.adapters(&id).await.unwrap().1;
    assert!(late.tracker.unwrap().account().await.is_err());
    assert_eq!(case.world.sent.lock().unwrap().len(), sent);
    assert!(case.connections.remove(&id, by()).await.is_err());
    assert_eq!(keychain(), kept);
    assert_eq!(again.list().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_sign_in_cancelled_before_it_is_saved_changes_nothing() {
    let case = case(runs_out()).await;
    let all = &case.connections;
    // Approved, and held as Linear is asked who it is.
    let asking = case.world.hold("sent made-up-for-a-test");
    let flow = approved(all).await;
    asking.came.notified().await;
    assert_eq!(all.cancel_sign_in(&flow).await, None);
    asking.on.notify_one();
    case.ground.base.background.settled().await;
    assert!(all.list().await.unwrap().is_empty());
    assert!(case.world.keychain.lock().unwrap().is_empty());
    assert!(all.sign_in(&flow).is_err());
}

#[tokio::test]
async fn a_sign_in_cancelled_while_it_waits_its_turn_to_be_saved_changes_nothing() {
    let case = case(runs_out()).await;
    let all = &case.connections;
    let id = signed_in(all).await;
    let was = case.world.keychain.lock().unwrap().clone();
    // The renewal has the connection's turn, held on its way to the keychain.
    case.ground.clock.advance(Duration::from_secs(3600)).await;
    let tracker = all.adapters(&id).await.unwrap().1.tracker.unwrap();
    let first = case.world.hold("kept made-up-next");
    let sent = case.world.sent.lock().unwrap().len();
    let person = async {
        first.came.notified().await;
        let flow = approved(all).await;
        // Its code exchanged and its account asked, it waits.
        let asked = || case.world.sent.lock().unwrap().len() >= sent + 3;
        until("its account", asked).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(all.sign_in(&flow).unwrap(), SignInState::Waiting);
        assert_eq!(all.cancel_sign_in(&flow).await, None);
        first.on.notify_one();
    };
    let (_, ()) = tokio::join!(tracker.account(), person);
    case.ground.base.background.settled().await;
    let facts = case.ground.rows("SELECT type FROM record_events").await;
    assert_eq!(facts, json!([["connection.added"]]));
    let now = case.world.keychain.lock().unwrap().clone();
    assert_eq!((now.len(), now == was), (1, false));
}

#[tokio::test]
async fn a_sign_in_cancelled_as_it_is_saved_is_saved_and_the_cancel_says_so() {
    let case = case(runs_out()).await;
    let all = &case.connections;
    let saving = case.world.hold("kept made-up-to-renew");
    let flow = approved(all).await;
    saving.came.notified().await;
    let mut cancelling = Box::pin(all.cancel_sign_in(&flow));
    assert!(futures_util::poll!(&mut cancelling).is_pending());
    saving.on.notify_one();
    let ended = cancelling.await.expect("how it ended");
    let connection_id = all.list().await.unwrap().remove(0).id;
    assert_eq!(ended, SignInState::Done { connection_id });
    assert_eq!(all.sign_in(&flow).unwrap(), ended);
}

/// A network whose first answer never comes, as its asking panics.
struct Panics;

impl Fetch for Panics {
    fn fetch(&self, _: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        panic!("a test's own")
    }
}

#[tokio::test]
async fn a_sign_in_whose_work_panics_says_it_didnt_finish() {
    let mut given = runs_out();
    given["seed"] = json!([SYSTEM]);
    let theirs = |of: &mut Connectors| of.fetch = Arc::new(Panics);
    let case = Case::with(&given, theirs).await;
    let all = &case.connections;
    let flow = approved(all).await;
    let over = || all.sign_in(&flow).unwrap() != SignInState::Waiting;
    until("its end", over).await;
    let SignInState::Ended { message, .. } = all.sign_in(&flow).unwrap() else {
        panic!("it made one")
    };
    assert_eq!(message, "Sign-in didn’t finish.");
}

#[tokio::test]
async fn gh_is_stopped_as_its_asker_goes() {
    let ground = Ground::of(&json!({ "files": {
        "bin/gh": "#!/bin/sh\necho $$ > \"$HOME/part\"\nmv \"$HOME/part\" \"$HOME/pid\"\nexec sleep 60\n",
    } }))
    .await;
    let base = &ground.base;
    let env = base.computer.env.clone();
    let here = ClisHere::new(base.spawner.clone(), env, ground.clock.shared());
    let pid = format!("{}/home/pid", ground.at());
    let there = || std::path::Path::new(&pid).exists();
    tokio::select! {
        _ = here.token(CliTool::Gh, "github.com") => panic!("it answered"),
        () = until("gh", there) => {}
    }
    let pid = std::fs::read_to_string(&pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    until("its end", || !althar_kit::machine::reader::runs(pid)).await;
}

#[tokio::test]
async fn a_connections_adapters_are_made_again_once_its_address_changes() {
    let case = case(json!({ "routes": anyone() })).await;
    let all = &case.connections;
    let made = all.connect_token(pasted(TOKEN), by()).await.unwrap();
    all.adapters(&made.id).await.unwrap();
    let moves = "UPDATE connections SET api_url = 'https://moved.test'";
    let beside = rusqlite::Connection::open(case.ground.store()).unwrap();
    beside.execute(moves, ()).unwrap();
    case.world.sent.lock().unwrap().clear();
    let host = all.adapters(&made.id).await.unwrap().1.host.unwrap();
    let _ = host.account().await;
    let sent = case.world.sent.lock().unwrap().join(" ");
    assert!(sent.contains("https://moved.test/"), "{sent}");
}

#[tokio::test]
async fn one_reading_inside_another_never_waits_for_the_removal_between_them() {
    let case = case(json!({ "routes": anyone() })).await;
    let all = case.connections.clone();
    let made = all.connect_token(pasted(TOKEN), by()).await.unwrap();
    let mut removing = Box::pin(all.remove(&made.id, by()));
    let read = all.while_there(&made.id, async {
        let inside = all.while_there(&made.id, async { 1 }).await.unwrap();
        assert!(futures_util::poll!(&mut removing).is_pending());
        (
            inside,
            all.while_there(&made.id, async { 2 }).await.unwrap(),
        )
    });
    let read = tokio::time::timeout(Duration::from_secs(20), read).await;
    assert_eq!(read.unwrap().unwrap(), Some((Some(1), None)));
    removing.await.unwrap();
}

#[tokio::test]
async fn a_removal_waits_for_what_reads_through_it_and_nothing_reads_after() {
    let case = case(json!({ "routes": anyone() })).await;
    let all = case.connections.clone();
    let made = all.connect_token(pasted(TOKEN), by()).await.unwrap();
    let (reading, done) = (tokio::sync::Notify::new(), tokio::sync::Notify::new());
    let read = all.while_there(&made.id, async {
        reading.notify_one();
        done.notified().await;
        all.list().await.unwrap().len()
    });
    let removal = async {
        reading.notified().await;
        let mut removing = Box::pin(all.remove(&made.id, by()));
        assert!(futures_util::poll!(&mut removing).is_pending());
        // Once a removal has begun, nothing more is read.
        assert_eq!(all.while_there(&made.id, async { 1 }).await.unwrap(), None);
        assert_eq!(all.list().await.unwrap().len(), 1);
        done.notify_one();
        removing.await.unwrap();
    };
    let (read, ()) = tokio::join!(read, removal);
    assert_eq!(read.unwrap(), Some(1));
    assert!(all.list().await.unwrap().is_empty());
    assert_eq!(all.while_there(&made.id, async { 1 }).await.unwrap(), None);
}

/// GitHub, where the token `made-up-old` worked once and no more, and any other does.
fn worked_once(then: usize) -> Value {
    let refuses = json!({ "status": 401, "json": { "message": "Bad credentials" } });
    let you = json!({ "json": { "id": 5, "login": "you" } });
    let mut says = vec![you.clone(); then];
    says.push(refuses);
    let user = "GET https://api.github.com/user";
    json!([
        { "on": user, "token": "gho_made-up-old", "says": says },
        { "on": user, "says": [you] },
    ])
}

#[tokio::test]
async fn one_signed_in_again_while_it_is_looked_at_stays_ready_and_the_call_goes_on_with_the_new_token()
 {
    let case = case(json!({ "routes": worked_once(1) })).await;
    let all = &case.connections;
    let made = all
        .connect_token(pasted("gho_made-up-old"), by())
        .await
        .unwrap();
    let host = all.adapters(&made.id).await.unwrap().1.host.unwrap();
    // The call is refused, and the look that follows is held on its way.
    let first = case.world.hold("sent gho_made-up-old");
    let asking = host.account();
    let person = async {
        first.came.notified().await;
        let look = case.world.hold("sent gho_made-up-old");
        first.on.notify_one();
        look.came.notified().await;
        let again = Pasted {
            connection_id: Some(made.id.clone()),
            ..pasted("made-up-new")
        };
        all.connect_token(again, by()).await.unwrap();
        look.on.notify_one();
    };
    let (account, ()) = tokio::join!(asking, person);
    assert_eq!(account.unwrap().login, "you");
    assert_eq!(all.list().await.unwrap()[0].state, State::Ready);
    assert!(case.world.keychain.lock().unwrap()[&made.id].contains("made-up-new"));
}

/// gh's connection, whose copy of its token no longer works, being given gh's newer one: held on its way to the keychain
/// while `meanwhile` is done.
async fn while_ghs_is_kept(meanwhile: impl AsyncFnOnce(&Case, &str)) -> (Case, String) {
    let case = case(json!({
        "clis": { "gh github.com": ["gho_made-up-old"] },
        "routes": worked_once(1),
    }))
    .await;
    let from = TakenFrom {
        product: Product::GitHub,
        web_url: "https://github.com".to_owned(),
        connection_id: None,
    };
    let made = case.connections.connect_cli(from, by()).await.unwrap();
    *case.world.clis.lock().unwrap() = json!({ "gh github.com": ["gho_made-up-newer"] });
    let host = case.connections.adapters(&made.id).await.unwrap().1.host;
    let host = host.unwrap();
    let held = case.world.hold("kept gho_made-up-newer");
    let asking = async {
        // Whatever comes of the call itself: it was made as the connection changed under it.
        let _ = host.account().await;
    };
    let person = async {
        held.came.notified().await;
        let doing = meanwhile(&case, &made.id);
        let letting = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            held.on.notify_one();
        };
        tokio::join!(doing, letting);
    };
    tokio::join!(asking, person);
    case.ground.base.background.settled().await;
    drop(host);
    (case, made.id)
}

#[tokio::test]
async fn the_token_its_person_signs_in_with_is_kept_over_ghs() {
    let (case, id) = while_ghs_is_kept(async |case, id| {
        let again = Pasted {
            connection_id: Some(id.to_owned()),
            ..pasted("made-up-by-its-person")
        };
        case.connections.connect_token(again, by()).await.unwrap();
    })
    .await;
    let keychain = case.world.keychain.lock().unwrap().clone();
    assert!(keychain[&id].contains("made-up-by-its-person"));
    assert_eq!(keychain.len(), 1);
}

#[tokio::test]
async fn one_removed_while_ghs_token_is_kept_stays_removed_with_no_token() {
    let (case, _) = while_ghs_is_kept(async |case, id| {
        case.connections.remove(id, by()).await.unwrap();
    })
    .await;
    assert!(case.world.keychain.lock().unwrap().is_empty());
    assert!(case.connections.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn one_removed_while_it_is_looked_at_stays_removed_and_gh_takes_nothing_over() {
    let case = case(json!({
        "clis": { "gh github.com": ["gho_made-up-newer"] },
        "routes": worked_once(1),
    }))
    .await;
    let all = &case.connections;
    let made = all
        .connect_token(pasted("gho_made-up-old"), by())
        .await
        .unwrap();
    let host = all.adapters(&made.id).await.unwrap().1.host.unwrap();
    let first = case.world.hold("sent gho_made-up-old");
    let person = async {
        first.came.notified().await;
        let look = case.world.hold("sent gho_made-up-old");
        first.on.notify_one();
        look.came.notified().await;
        all.remove(&made.id, by()).await.unwrap();
        look.on.notify_one();
    };
    let (account, ()) = tokio::join!(host.account(), person);
    assert!(account.is_err());
    case.ground.base.background.settled().await;
    assert!(all.list().await.unwrap().is_empty());
    assert!(case.world.keychain.lock().unwrap().is_empty());
}

/// What is logged, as it would be written.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl<S: tracing::Subscriber> Layer<S> for Log {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        struct Said<'a>(&'a mut String);
        impl tracing::field::Visit for Said<'_> {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0.push_str(&format!("{field}={value:?} "));
            }
        }
        event.record(&mut Said(&mut self.0.lock().unwrap()));
    }
}

#[tokio::test]
async fn a_token_is_in_no_error_log_or_record() {
    let log = Log::default();
    let _logs = tracing::subscriber::set_default(tracing_subscriber::registry().with(log.clone()));
    let refuses = json!({ "status": 401, "json": { "message": "Bad credentials" } });
    let you = json!({ "json": { "id": 5, "login": "you" } });
    let case = case(json!({ "routes": [
        { "on": "GET https://api.github.com/user", "says": [refuses, you, refuses] },
    ] }))
    .await;
    let all = &case.connections;
    let asked = Pasted {
        user: Some("me".to_owned()),
        key: Some(Secret::new(TOKEN)),
        ..pasted(TOKEN)
    };
    let mut said = vec![format!("{asked:?}")];
    let mut failed = |error: ConnectionError| said.push(format!("{error:?} {error}"));
    failed(all.connect_token(asked.clone(), by()).await.unwrap_err());
    let made = all.connect_token(asked.clone(), by()).await.unwrap();
    let (_, adapters) = all.adapters(&made.id).await.unwrap();
    failed(adapters.host.unwrap().account().await.unwrap_err().into());
    *case.world.away.lock().unwrap() = Some("It is locked.".to_owned());
    failed(all.connect_token(asked, by()).await.unwrap_err());
    failed(all.check(&made.id, None, None).await.unwrap_err());
    case.ground.base.background.settled().await;
    // It is where it is meant to be: in the keychain, and on its way to GitHub.
    assert!(case.world.keychain.lock().unwrap()[&made.id].contains(TOKEN));
    assert!(
        case.world
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|one| one.contains(TOKEN))
    );
    let log = log.0.lock().unwrap().clone();
    assert!(log.contains("needs signing in again"), "{log}");
    said.push(log);
    for said in &said {
        assert!(!said.contains(TOKEN), "{said}");
    }
    let store = case.ground.store();
    let beside = std::fs::read_dir(store.parent().unwrap()).unwrap();
    for file in beside
        .map(|file| file.unwrap().path())
        .filter(|path| path.is_file())
    {
        let holds = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
        assert!(!holds.contains(TOKEN), "{}", file.display());
    }
}
