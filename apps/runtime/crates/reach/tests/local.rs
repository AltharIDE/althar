//! The command line's private socket and the person's switch for it, held to packages/runtime/tests/api/clients/apiSocket.test.ts
//! and apps/desktop/tests/runtime/localSocket.test.ts.

#[path = "support/home.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_protocol::frames::{AUTH_FRAME_LIMIT, Incoming as _, read_frame, write_frame};
use althar_rt_reach::identities::Registration;
use althar_rt_reach::local::{CommandLine, LocalGround, LocalIn, LocalOut, ServesLocal};
use althar_wire::generated::{ClientIdentity, ClientRole, RegisteredClientRole};
use althar_wire::{API_VERSION, wire};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{Value, json};
use support::{Home, home_of};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite};

/// Keeps who it was given, each until its connection ends.
#[derive(Default)]
struct Hears {
    taken: Mutex<Vec<ClientIdentity>>,
    at_once: Arc<AtomicUsize>,
}

impl ServesLocal for Hears {
    fn serve(
        &self,
        identity: ClientIdentity,
        mut incoming: LocalIn,
        _outgoing: LocalOut,
        admin: bool,
    ) -> BoxFuture<'static, ()> {
        assert!(!admin);
        self.taken.lock().unwrap().push(identity);
        self.at_once.fetch_add(1, Ordering::SeqCst);
        let at_once = self.at_once.clone();
        Box::pin(async move {
            while let Ok(Some(_)) = incoming.next().await {}
            at_once.fetch_sub(1, Ordering::SeqCst);
        })
    }
}

struct Here {
    home: Home,
    profile: tempfile::TempDir,
    hears: Arc<Hears>,
    line: CommandLine,
    _scope: Scope,
}

impl Here {
    async fn new() -> Self {
        let home = home_of(&format!("home_{:032}", 1)).await;
        let (profile, hears, scope) = (
            tempfile::tempdir().unwrap(),
            Arc::<Hears>::default(),
            Scope::new(),
        );
        let on = LocalGround {
            profile: profile.path().to_owned(),
            identities: home.identities.clone(),
            serves: hears.clone(),
            background: Background::new(home.clock.shared()),
            admin: false,
        };
        let line = CommandLine::new(on, scope.child());
        Self {
            home,
            profile,
            hears,
            line,
            _scope: scope,
        }
    }

    fn descriptor(&self) -> PathBuf {
        self.profile.path().join("api/endpoint.json")
    }

    fn said(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.descriptor()).unwrap()).unwrap()
    }

    fn hello(&self, auth: Value) -> Value {
        json!({
            "type": "Hello",
            "protocol": 1,
            "workspaceId": self.home.identities.instance().workspace_id,
            "apiVersion": API_VERSION,
            "auth": auth,
        })
    }

    fn with_secret(&self) -> Value {
        self.hello(json!({ "kind": "secret", "secret": self.said()["secret"] }))
    }

    /// Comes in by the secret, and is taken.
    async fn comes(&self) -> Client {
        let mut client = reach(&self.said()).await;
        client.says(&self.with_secret()).await;
        assert_eq!(client.hears().await.unwrap()["type"], "Authenticated");
        client
    }
}

trait Both: AsyncRead + AsyncWrite + Unpin {}
impl<T: AsyncRead + AsyncWrite + Unpin> Both for T {}

struct Client(Box<dyn Both>);

#[cfg(unix)]
async fn stream(address: &str) -> std::io::Result<Box<dyn Both>> {
    Ok(Box::new(tokio::net::UnixStream::connect(address).await?))
}

#[cfg(windows)]
async fn stream(address: &str) -> std::io::Result<Box<dyn Both>> {
    let opens = tokio::net::windows::named_pipe::ClientOptions::new();
    Ok(Box::new(opens.open(address)?))
}

async fn reach(said: &Value) -> Client {
    Client(stream(said["address"].as_str().unwrap()).await.unwrap())
}

impl Client {
    async fn says(&mut self, frame: &Value) {
        write_frame(&mut self.0, &wire::encode_json(frame).unwrap())
            .await
            .unwrap();
    }

    /// What it is answered; none once it is let go of.
    async fn hears(&mut self) -> Option<Value> {
        let read = read_frame(&mut self.0, AUTH_FRAME_LIMIT);
        let read = tokio::time::timeout(Duration::from_secs(10), read).await;
        let body = read.expect("an answer, or an end").ok()??;
        Some(wire::decode_json(&body).unwrap())
    }

    /// Whether it is let go of, nothing more said.
    async fn is_over(&mut self) -> bool {
        let mut rest = Vec::new();
        let read = self.0.read_to_end(&mut rest);
        let read = tokio::time::timeout(Duration::from_secs(10), read).await;
        read.is_ok() && rest.is_empty()
    }
}

async fn until(is_so: impl Fn() -> bool) {
    for _ in 0..500 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it never was so");
}

/// The names beside the descriptor: what a write left aside would be.
fn beside(descriptor: &Path) -> usize {
    std::fs::read_dir(descriptor.parent().unwrap())
        .unwrap()
        .count()
}

#[tokio::test]
async fn opens_once_however_often_it_is_said_and_afresh_once_shut() {
    let here = Here::new().await;
    assert!(!here.descriptor().exists());
    here.line.turn(true).await;
    let first = here.said();
    here.line.turn(true).await;
    assert_eq!(here.said(), first);
    assert_eq!(beside(&here.descriptor()), 1);
    let keys: Vec<&String> = first.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 5, "{keys:?}");
    assert_eq!(first["protocol"], 1);
    assert_eq!(
        first["homeId"],
        here.home.identities.instance().workspace_id.as_str()
    );
    assert_eq!(first["apiVersion"], API_VERSION);
    let mut client = here.comes().await;
    let identity = here.hears.taken.lock().unwrap()[0].clone();
    assert_eq!(identity.role, ClientRole::Socket);
    assert_eq!(
        identity.device_id,
        here.home.identities.instance().device_id
    );

    // Shut, its connections end, and nothing says where it was.
    here.line.turn(false).await;
    assert!(!here.descriptor().exists());
    assert!(client.is_over().await);
    assert!(stream(first["address"].as_str().unwrap()).await.is_err());
    here.line.turn(true).await;
    let again = here.said();
    assert_ne!(
        (&again["address"], &again["secret"]),
        (&first["address"], &first["secret"])
    );
    here.line.close().await;
    assert!(!here.descriptor().exists());
    // Said as the runtime quits, after the socket shut: it doesn't open again.
    here.line.turn(true).await;
    assert!(!here.descriptor().exists());
}

#[tokio::test]
async fn nobody_comes_in_by_a_wrong_secret_or_for_another_workspace_or_version() {
    let here = Here::new().await;
    here.line.turn(true).await;
    let secret = here.said()["secret"].as_str().unwrap().to_owned();
    let right = here.with_secret();
    let other = |at: &str, value: Value| {
        let mut hello = right.clone();
        *hello.pointer_mut(at).unwrap() = value;
        hello
    };
    for said in [
        other("/auth/secret", "0".repeat(64).into()),
        other("/auth/secret", secret.to_uppercase().into()),
        other("/auth/secret", secret[..63].into()),
        other("/auth/kind", "nobody".into()),
        other("/workspaceId", format!("home_{:032}", 2).into()),
        other("/apiVersion", (API_VERSION + 1).into()),
        other("/protocol", 2.into()),
        other("/type", "Hi".into()),
        here.hello(json!({ "kind": "device", "deviceId": format!("dev_{:032}", 9) })),
    ] {
        let mut client = reach(&here.said()).await;
        client.says(&said).await;
        assert!(client.is_over().await, "{said}");
    }
    // More than a Hello is, before anything says it may be sent.
    let mut client = reach(&here.said()).await;
    let long = json!({ "type": "Hello", "more": "x".repeat(AUTH_FRAME_LIMIT) });
    let _ = write_frame(&mut client.0, &wire::encode_json(&long).unwrap()).await;
    assert!(client.hears().await.is_none());
    assert!(here.hears.taken.lock().unwrap().is_empty());
}

#[tokio::test]
async fn one_that_says_nothing_is_let_go_of_within_ten_seconds() {
    let here = Here::new().await;
    here.line.turn(true).await;
    let mut client = reach(&here.said()).await;
    until(|| here.home.clock.sleeping() > 0).await;
    here.home.clock.advance(Duration::from_secs(11)).await;
    assert!(client.is_over().await);
}

#[tokio::test]
async fn a_device_comes_in_by_its_key_once_for_each_challenge() {
    let here = Here::new().await;
    here.line.turn(true).await;
    let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let given = Registration {
        name: "Terminal".to_owned(),
        public_key: URL_SAFE_NO_PAD.encode(pair.public_key()),
        role: RegisteredClientRole::Socket,
    };
    let device = here.home.identities.register(&given).await.unwrap();
    let hello = here.hello(json!({ "kind": "device", "deviceId": device.device_id }));
    let message = |challenge: &Value| {
        let read = althar_rt_reach::identities::Challenge::read(challenge).unwrap();
        URL_SAFE_NO_PAD.encode(pair.sign(read.message().as_bytes()))
    };
    let proof = |challenge: &Value, signature: String| json!({ "type": "Proof", "challenge": challenge, "signature": signature });

    let mut client = reach(&here.said()).await;
    client.says(&hello).await;
    let first = client.hears().await.unwrap();
    client.says(&proof(&first, message(&first))).await;
    let taken = client.hears().await.unwrap();
    assert_eq!(taken["identity"]["deviceId"], device.device_id.as_str());

    // One signed before, or one signed by nobody's key, is none of the next one's.
    for other in [true, false] {
        let mut client = reach(&here.said()).await;
        client.says(&hello).await;
        let next = client.hears().await.unwrap();
        let said = match other {
            true => proof(&first, message(&first)),
            false => proof(&next, URL_SAFE_NO_PAD.encode([0; 64])),
        };
        client.says(&said).await;
        assert!(client.is_over().await);
    }
    here.home
        .identities
        .revoke(&device.device_id)
        .await
        .unwrap();
    let mut client = reach(&here.said()).await;
    client.says(&hello).await;
    assert!(client.is_over().await);
    assert_eq!(here.hears.taken.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn takes_thirty_two_at_once() {
    let here = Here::new().await;
    here.line.turn(true).await;
    let mut clients = Vec::new();
    for _ in 0..32 {
        clients.push(here.comes().await);
    }
    let mut more = reach(&here.said()).await;
    assert!(more.is_over().await);
    // One's place is another's once it goes.
    clients.pop();
    until(|| here.hears.at_once.load(Ordering::SeqCst) == 31).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    here.comes().await;
}

#[tokio::test]
async fn what_was_said_last_holds() {
    let here = Here::new().await;
    // Both said before either is done.
    let (on, off) = (here.line.turn(true), here.line.turn(false));
    tokio::join!(on, off);
    assert!(!here.descriptor().exists());
    let (off, on) = (here.line.turn(false), here.line.turn(true));
    tokio::join!(off, on);
    here.comes().await;
}

#[tokio::test]
async fn what_a_crashed_launch_left_goes_whether_it_is_shut_or_can_t_open() {
    let here = Here::new().await;
    std::fs::create_dir(here.profile.path().join("api")).unwrap();
    std::fs::write(here.descriptor(), r#"{"protocol":1}"#).unwrap();
    here.line.turn(false).await;
    assert!(!here.descriptor().exists());
    // Another's, in the place of its own, stays as its own goes.
    here.line.turn(true).await;
    std::fs::write(here.descriptor(), r#"{"address":"elsewhere"}"#).unwrap();
    here.line.close().await;
    assert!(here.descriptor().exists());
}

#[cfg(unix)]
#[tokio::test]
async fn it_is_the_person_s_alone_and_never_through_a_link() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let here = Here::new().await;
    let api = here.profile.path().join("api");
    std::fs::create_dir(&api).unwrap();
    std::fs::set_permissions(&api, std::fs::Permissions::from_mode(0o755)).unwrap();
    here.line.turn(true).await;
    let address = PathBuf::from(here.said()["address"].as_str().unwrap());
    assert_eq!(mode(&api), 0o700);
    assert_eq!(mode(&here.descriptor()), 0o600);
    assert_eq!(mode(&address), 0o600);
    assert_eq!(mode(address.parent().unwrap()), 0o700);
    here.line.turn(false).await;
    assert!(!address.parent().unwrap().exists());

    // An API folder that is a link elsewhere is neither written in nor taken from.
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::remove_dir(&api).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), &api).unwrap();
    here.line.turn(true).await;
    assert!(!here.descriptor().exists());
    std::fs::write(elsewhere.path().join("endpoint.json"), "{}").unwrap();
    here.line.turn(false).await;
    assert!(here.descriptor().exists());
}
