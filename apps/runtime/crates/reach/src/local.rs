//! The private socket the command line reaches this computer's workspace on (`listenLocalApi`,
//! packages/runtime/src/api/clients/apiSocket.ts), and the person's switch for it (ADR-048;
//! apps/desktop/src/runtime/localSocket.ts). It is open while the person lets the command line in.
//!
//! Each opening is a socket and a secret of its own, said in the profile's `api/endpoint.json` only once it listens, a file
//! that is the person's alone; closing it ends every connection on it and takes both away. Shut, it leaves no such file
//! behind, one a launch that crashed left included, so a client is told nothing listens rather than trying a socket that is
//! gone. A client proves who it is by the secret, or as a device registered with the workspace by its key; one that doesn't
//! is let go of, nothing said. No secret is ever logged.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::files::{PrivateFileError, private_directory, write_private};
use althar_protocol::frames::{AUTH_FRAME_LIMIT, Frames, FramesOut, read_frame, write_frame};
use althar_protocol::handshake::{HANDSHAKE_TIME, Proves, SecretDoor, authenticated, hello};
use althar_wire::generated::ClientIdentity;
use althar_wire::{API_VERSION, wire};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{ReadHalf, WriteHalf};
use tokio::sync::{Mutex, Semaphore};

use crate::identities::{Challenge, ClientIdentities};
use system::{Listener, Stream};

/// Connections held at once, those still saying who they are among them: more are let go of as they come.
const MAX_CONNECTIONS: usize = 32;
/// How long a listener that couldn't take a connection waits before it takes the next.
const AGAIN: Duration = Duration::from_millis(100);

/// Where the profile says how to reach it.
const FOLDER: &str = "api";
const DESCRIPTOR: &str = "endpoint.json";

pub type LocalIn = Frames<ReadHalf<Stream>>;
pub type LocalOut = FramesOut<WriteHalf<Stream>>;

/// Serves the API to a client that came in on the private socket, until its connection closes. `admin` is whether the
/// person's own clients may make the calls there whose rules say so ([`LocalGround::admin`]).
pub trait ServesLocal: Send + Sync + 'static {
    fn serve(
        &self,
        identity: ClientIdentity,
        incoming: LocalIn,
        outgoing: LocalOut,
        admin: bool,
    ) -> BoxFuture<'static, ()>;
}

/// Why the socket didn't open.
#[derive(Debug, thiserror::Error)]
pub enum NotOpened {
    #[error("the profile's API folder isn't private: {0}")]
    Folder(#[from] PrivateFileError),
    #[error(transparent)]
    System(#[from] std::io::Error),
}

/// What the socket stands on.
#[derive(Clone)]
pub struct LocalGround {
    pub profile: PathBuf,
    pub identities: ClientIdentities,
    pub serves: Arc<dyn ServesLocal>,
    pub background: Background,
    /// Whether the person's own clients on it may make the calls whose rules say `admin`: pairing a device, the phone, the relay
    /// and workers. A workspace's service lets them, as its own operator and a window over SSH reach it only so; the
    /// desktop's socket doesn't, as anything running as the person reaches it, agents too, while Althar is open (ADR-048).
    pub admin: bool,
}

/// Work on the disk, off the threads that answer.
async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, NotOpened> + Send + 'static,
) -> Result<T, NotOpened> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|error| Err(std::io::Error::other(error).into()))
}

/// 64 hexadecimal digits nobody can guess.
fn secret() -> std::io::Result<String> {
    let mut random = [0_u8; 32];
    getrandom::fill(&mut random).map_err(std::io::Error::other)?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The socket, open until it is closed.
struct LocalSocket {
    address: String,
    descriptor: PathBuf,
    scope: Scope,
    /// Where the socket is, a folder of its own.
    _place: system::Place,
}

impl LocalSocket {
    async fn open(
        on: &LocalGround,
        scope: &Scope,
        network_fingerprint: Option<&str>,
    ) -> Result<Self, NotOpened> {
        let folder = on.profile.join(FOLDER);
        let made = folder.clone();
        let place = on_disk(move || {
            private_directory(&made)?;
            Ok(system::Place::new()?)
        });
        let place = place.await?;
        let address = place.address();
        let instance = on.identities.instance();
        let door = SecretDoor {
            workspace_id: instance.workspace_id.clone(),
            secret: secret()?,
            person_id: instance.person_id.clone(),
            device_id: instance.device_id.clone(),
        };
        let listener = Listener::open(&address)?;
        // In the order, and by the names, a client of any release reads: the workspace's id keeps the key it had first.
        let mut said = json!({
            "protocol": 1,
            "homeId": door.workspace_id,
            "apiVersion": API_VERSION,
            "address": address,
            "secret": door.secret,
        });
        if let Some(fingerprint) = network_fingerprint {
            said["networkFingerprint"] = fingerprint.into();
        }
        let socket = Self {
            address,
            descriptor: folder.join(DESCRIPTOR),
            scope: scope.child(),
            _place: place,
        };
        let accepting = accepting(on.clone(), listener, Arc::new(door), socket.scope.child());
        on.background
            .run("the command line's socket", &socket.scope, accepting);
        let (descriptor, said) = (socket.descriptor.clone(), said.to_string());
        let written = on_disk(move || Ok(write_private(&descriptor, said.as_bytes())?));
        if let Err(error) = written.await {
            socket.close().await;
            return Err(error);
        }
        Ok(socket)
    }

    /// Takes it away: what says where it is first, then every connection on it.
    async fn close(self) {
        let (descriptor, address) = (self.descriptor.clone(), self.address.clone());
        let forgotten = on_disk(move || {
            // Only its own: another's in its place stays.
            let said = std::fs::read(&descriptor)?;
            let said: Option<Value> = serde_json::from_slice(&said).ok();
            if said.is_some_and(|said| said["address"] == address.as_str()) {
                std::fs::remove_file(&descriptor)?;
            }
            Ok(())
        });
        // Gone already, or not to be read: nothing of it is this one's to take.
        let _ = forgotten.await;
        self.scope.close().await;
        let place = self._place;
        let gone = on_disk(move || {
            drop(place);
            Ok(())
        });
        let _ = gone.await;
    }
}

/// Takes each connection as it comes, for as long as its loop lasts.
fn accepting(
    on: LocalGround,
    mut listener: Listener,
    door: Arc<SecretDoor>,
    connections: Scope,
) -> impl FnOnce(althar_kit::background::Loop) -> BoxFuture<'static, ()> {
    move |looping| {
        Box::pin(async move {
            let places = Arc::new(Semaphore::new(MAX_CONNECTIONS));
            loop {
                let stream = match listener.accept().await {
                    Ok(stream) => stream,
                    Err(error) => {
                        tracing::warn!(%error, "A connection of the command line's couldn't be taken");
                        looping.sleep(AGAIN).await;
                        continue;
                    }
                };
                let Ok(place) = places.clone().try_acquire_owned() else {
                    continue;
                };
                let (here, door) = (on.clone(), door.clone());
                let serving = async move {
                    let _held = place;
                    let (mut incoming, mut outgoing) = tokio::io::split(stream);
                    let taken = accept(&here, &door, &mut incoming, &mut outgoing).await;
                    if let Some(identity) = taken {
                        let (incoming, outgoing) = (Frames(incoming), FramesOut(outgoing));
                        let admin = here.admin;
                        here.serves.serve(identity, incoming, outgoing, admin).await;
                    }
                };
                on.background
                    .run("the command line on the API", &connections, |_| serving);
            }
        })
    }
}

/// Who a connection is, once it proved it and was told so; none where it is to be let go of, nothing said.
async fn accept(
    on: &LocalGround,
    door: &SecretDoor,
    incoming: &mut ReadHalf<Stream>,
    outgoing: &mut WriteHalf<Stream>,
) -> Option<ClientIdentity> {
    let proving = async {
        let body = read_frame(incoming, AUTH_FRAME_LIMIT).await.ok()??;
        let device_id = match hello(&body, &door.workspace_id)? {
            Proves::Secret(secret) => return door.opens(&secret),
            Proves::Device(device_id) => device_id,
        };
        let challenge = on.identities.challenge(&device_id).await.ok()?;
        let asked = wire::encode_json(&challenge.sent()).ok()?;
        write_frame(outgoing, &asked).await.ok()?;
        let body = read_frame(incoming, AUTH_FRAME_LIMIT).await.ok()??;
        let proof = wire::decode_json(&body).ok()?;
        let (signed, signature) = (
            Challenge::read(&proof["challenge"])?,
            proof["signature"].as_str()?,
        );
        if proof["type"] != "Proof" || signed.message() != challenge.message() {
            return None;
        }
        on.identities.authenticate(&signed, signature).await.ok()
    };
    let identity = tokio::select! {
        biased;
        identity = proving => identity?,
        () = on.background.clock().sleep(HANDSHAKE_TIME) => return None,
    };
    on.identities.check(&identity).await.ok()?;
    write_frame(outgoing, &authenticated(&identity)?)
        .await
        .ok()?;
    Some(identity)
}

/// What a switch holds, whole between one change and the next.
struct Held {
    open: Option<LocalSocket>,
    /// The runtime stops: it stays shut, whatever is said after.
    stopped: bool,
}

struct Inner {
    on: LocalGround,
    scope: Scope,
    /// What was asked last, which is what holds: a switch made while the one before is still opening waits for it, then goes
    /// its own way.
    wanted: AtomicBool,
    held: Mutex<Held>,
}

/// The person's switch for the command line's socket. Cloning it shares it.
#[derive(Clone)]
pub struct CommandLine(Arc<Inner>);

impl CommandLine {
    /// Shut, until the app says what the person chose.
    pub fn new(on: LocalGround, scope: Scope) -> Self {
        Self(Arc::new(Inner {
            on,
            scope,
            wanted: AtomicBool::new(false),
            held: Mutex::new(Held {
                open: None,
                stopped: false,
            }),
        }))
    }

    /// Opens it or shuts it, as the person's switch says now: what was said last holds, however close together they come.
    pub fn turn(&self, on: bool) -> impl Future<Output = ()> + Send + use<> {
        self.0.wanted.store(on, Ordering::SeqCst);
        let this = self.clone();
        async move {
            let mut held = this.0.held.lock().await;
            if held.stopped {
                return;
            }
            if !this.0.wanted.load(Ordering::SeqCst) {
                return this.shut(&mut held).await;
            }
            if held.open.is_some() {
                return;
            }
            match LocalSocket::open(&this.0.on, &this.0.scope, None).await {
                Ok(socket) => held.open = Some(socket),
                Err(error) => {
                    this.forget_stale().await;
                    tracing::warn!(%error, "The command line’s socket could not open");
                }
            }
        }
    }

    /// Opens it for as long as the runtime runs, as a workspace's service does, its endpoint saying the settings devices reach it
    /// by, where it has any (`network_fingerprint`), for its operator to tell whether they changed since.
    pub async fn listen(&self, network_fingerprint: Option<&str>) -> Result<(), NotOpened> {
        let mut held = self.0.held.lock().await;
        if held.open.is_none() && !held.stopped {
            let opened = LocalSocket::open(&self.0.on, &self.0.scope, network_fingerprint).await?;
            held.open = Some(opened);
        }
        Ok(())
    }

    async fn shut(&self, held: &mut Held) {
        match held.open.take() {
            Some(socket) => socket.close().await,
            None => self.forget_stale().await,
        }
    }

    /// Shuts it for good, as the runtime stops.
    pub async fn close(&self) {
        let mut held = self.0.held.lock().await;
        held.stopped = true;
        self.shut(&mut held).await;
    }

    /// What no socket of this runtime's is behind: taken away, where the profile's API folder is a folder of its own. Only the
    /// runtime that holds the profile's store gets this far, so whatever it finds while shut is stale.
    async fn forget_stale(&self) {
        let folder = self.0.on.profile.join(FOLDER);
        let forgotten = on_disk(move || {
            if std::fs::symlink_metadata(&folder)?.is_dir() {
                std::fs::remove_file(folder.join(DESCRIPTOR))?;
            }
            Ok(())
        });
        // There is none, as a rule.
        let _ = forgotten.await;
    }
}

#[cfg(unix)]
mod system {
    use std::fs::Permissions;
    use std::io;
    use std::os::unix::fs::PermissionsExt as _;

    use althar_kit::files::private_temp;
    use tokio::net::{UnixListener, UnixStream};

    pub type Stream = UnixStream;

    /// A folder of the socket's own, the person's alone, gone with it.
    pub struct Place(tempfile::TempDir);

    impl Place {
        pub fn new() -> io::Result<Self> {
            Ok(Self(private_temp("althar-api-")?))
        }

        pub fn address(&self) -> String {
            self.0
                .path()
                .join("api.sock")
                .to_string_lossy()
                .into_owned()
        }
    }

    pub struct Listener(UnixListener);

    impl Listener {
        pub fn open(address: &str) -> io::Result<Self> {
            let listener = UnixListener::bind(address)?;
            std::fs::set_permissions(address, Permissions::from_mode(0o600))?;
            Ok(Self(listener))
        }

        pub async fn accept(&mut self) -> io::Result<Stream> {
            Ok(self.0.accept().await?.0)
        }
    }
}

#[cfg(windows)]
mod system {
    use std::io;

    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    pub type Stream = NamedPipeServer;

    /// A pipe's name nobody can guess, gone with its last end.
    pub struct Place(String);

    impl Place {
        pub fn new() -> io::Result<Self> {
            let mut random = [0_u8; 16];
            getrandom::fill(&mut random).map_err(io::Error::other)?;
            let name: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            Ok(Self(format!(r"\\.\pipe\althar-{name}")))
        }

        pub fn address(&self) -> String {
            self.0.clone()
        }
    }

    pub struct Listener {
        address: String,
        /// The end the next client finds: there is always one, so none is told that nothing listens.
        next: NamedPipeServer,
    }

    impl Listener {
        pub fn open(address: &str) -> io::Result<Self> {
            // The first by its name, or none: nobody else's pipe is taken for it. Clients of this computer alone.
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(address)?;
            Ok(Self {
                address: address.to_owned(),
                next,
            })
        }

        pub async fn accept(&mut self) -> io::Result<Stream> {
            self.next.connect().await?;
            let next = ServerOptions::new()
                .reject_remote_clients(true)
                .create(&self.address)?;
            Ok(std::mem::replace(&mut self.next, next))
        }
    }
}
