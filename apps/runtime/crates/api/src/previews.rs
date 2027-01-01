//! What a run on a worker serves there, of the `workers` area (packages/runtime/src/api/workers.ts): a page of it read, and
//! the connections a window's page keeps open to it (packages/runtime/src/api/workerWorkspace/workerPreviewSockets.ts).
//!
//! A connection is its client's own, by the client's connection, which nobody else reads, writes or ends. It is held for a
//! reader that comes at once and for no other: let go of as that reader goes, or its client does, or where none came.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Latch, Scope};
use althar_kit::errors::Gone;
use althar_rt_place::launches::preview::{Duplex, PageAsked};
use althar_wire::generated::{
    CloseLaunchPreviewSocketPayload, OpenLaunchPreviewSocketPayload, ReadLaunchPreviewPayload,
    ReadLaunchPreviewPayloadMethod, ReadLaunchPreviewSocketPayload, WorkerPreviewResponse,
    WriteLaunchPreviewSocketPayload,
};
use althar_wire::server::{Answered, Failure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::Stream;
use futures_util::stream;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, ReadHalf, WriteHalf, split};

use crate::Asked;
use crate::errors::{act_failed, is_gone};

/// How many one client keeps at once, those it opens among them.
const MOST: usize = 8;
/// How long one waits for its reader.
const CLAIM_WITHIN: Duration = Duration::from_secs(5);
/// How much goes at once, either way.
const CHUNK: usize = 32 * 1024;

type Socket = Box<dyn Duplex>;

/// One of them.
struct Open {
    /// Its reader's, until it comes.
    from: Mutex<Option<ReadHalf<Socket>>>,
    /// Held while something is written.
    to: tokio::sync::Mutex<WriteHalf<Socket>>,
    /// Open once it is let go of.
    gone: Latch,
}

/// A client's.
#[derive(Default)]
struct Held {
    opening: usize,
    open: HashMap<String, Arc<Open>>,
}

fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The connections clients keep open to what runs on workers serve.
#[derive(Clone)]
pub struct PreviewSockets(Arc<Inner>);

struct Inner {
    /// Each client's, by its connection.
    all: Mutex<HashMap<Arc<str>, Held>>,
    background: Background,
    scope: Scope,
}

/// One on its way to being open: counted among its client's until it is, or it isn't.
struct Opening(PreviewSockets, Arc<str>);

impl Drop for Opening {
    fn drop(&mut self) {
        let mut all = locked(&self.0.0.all);
        if let Some(held) = all.get_mut(&self.1) {
            held.opening -= 1;
            if held.opening == 0 && held.open.is_empty() {
                all.remove(&self.1);
            }
        }
    }
}

/// Lets go of one as whoever has it does, unless they leave it.
struct Dropped(PreviewSockets, Arc<str>, String, bool);

impl Dropped {
    fn keep(mut self) {
        self.3 = false;
    }
}

impl Drop for Dropped {
    fn drop(&mut self) {
        if self.3 {
            self.0.end(&self.1, &self.2);
        }
    }
}

fn unavailable() -> Failure {
    is_gone(Gone::Preview)
}

impl PreviewSockets {
    pub fn new(background: Background, scope: Scope) -> Self {
        Self(Arc::new(Inner {
            all: Mutex::default(),
            background,
            scope,
        }))
    }

    fn get(&self, client: &Arc<str>, id: &str) -> Option<Arc<Open>> {
        locked(&self.0.all).get(client)?.open.get(id).cloned()
    }

    /// Keeps one `connect` gives, by the id it is read, written and ended by. Refused past as many as a client keeps, with
    /// nothing opened.
    pub async fn open<S: Duplex + 'static>(
        &self,
        client: &Arc<str>,
        connect: impl Future<Output = Answered<S>>,
    ) -> Answered<String> {
        let opening = {
            let mut all = locked(&self.0.all);
            let held = all.entry(client.clone()).or_default();
            if self.0.scope.is_closed() || held.open.len() + held.opening >= MOST {
                return Err(unavailable());
            }
            held.opening += 1;
            Opening(self.clone(), client.clone())
        };
        let socket: Socket = Box::new(connect.await?);
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| unavailable())?;
        let id = format!("pvs_{:032x}", u128::from_be_bytes(random));
        let (from, to) = split(socket);
        let one = Arc::new(Open {
            from: Mutex::new(Some(from)),
            to: to.into(),
            gone: Latch::default(),
        });
        {
            let mut all = locked(&self.0.all);
            if self.0.scope.is_closed() {
                return Err(unavailable());
            }
            let held = all.entry(client.clone()).or_default();
            held.open.insert(id.clone(), one.clone());
        }
        drop(opening);
        let (this, client, unread) = (self.clone(), client.clone(), id.clone());
        let (background, scope) = (&self.0.background, &self.0.scope);
        // Between its opening and its reader nothing of it is under way, however long that is.
        background.run("PreviewSockets.claim", scope, |wait| async move {
            tokio::select! {
                () = wait.sleep(CLAIM_WITHIN) => {}
                () = one.gone.wait() => return,
            }
            if locked(&one.from).is_some() {
                this.end(&client, &unread);
            }
        });
        Ok(id)
    }

    /// What comes of one, to its one reader, who has it until they go or it ends.
    pub fn read(
        &self,
        client: &Arc<str>,
        id: &str,
    ) -> impl Stream<Item = Answered<Vec<String>>> + Send + use<> {
        let claimed = self.get(client, id).and_then(|one| {
            let from = locked(&one.from).take()?;
            let dropped = Dropped(self.clone(), client.clone(), id.to_owned(), true);
            Some((one, from, vec![0; CHUNK], dropped))
        });
        let begun = match claimed {
            Some(claimed) => Ok(Some(claimed)),
            None => Err(unavailable()),
        };
        stream::try_unfold(begun, |begun| async move {
            let Some((one, mut from, mut buffer, dropped)) = begun? else {
                return Ok(None);
            };
            let read = tokio::select! {
                biased;
                () = one.gone.wait() => return Err(unavailable()),
                read = from.read(&mut buffer) => read.map_err(|_| unavailable())?,
            };
            if read == 0 {
                return Ok(None);
            }
            let piece = STANDARD.encode(&buffer[..read]);
            Ok(Some((vec![piece], Ok(Some((one, from, buffer, dropped))))))
        })
    }

    /// Writes to one, a piece at a time. One given up on part way is let go of: what came after would follow half a piece.
    pub async fn write(&self, client: &Arc<str>, id: &str, data: &str) -> Answered<()> {
        let one = self.get(client, id).ok_or_else(unavailable)?;
        let mut to = one.to.try_lock().map_err(|_| unavailable())?;
        let data = STANDARD.decode(data).map_err(|_| unavailable())?;
        if data.is_empty() || data.len() > CHUNK {
            return Err(unavailable());
        }
        let kept = Dropped(self.clone(), client.clone(), id.to_owned(), true);
        let writing = async {
            to.write_all(&data).await?;
            to.flush().await
        };
        let written = tokio::select! {
            biased;
            () = one.gone.wait() => false,
            written = writing => written.is_ok(),
        };
        if !written {
            return Err(unavailable());
        }
        kept.keep();
        Ok(())
    }

    /// Lets go of one, whoever reads or writes it.
    pub fn end(&self, client: &Arc<str>, id: &str) {
        let mut all = locked(&self.0.all);
        let Some(held) = all.get_mut(client) else {
            return;
        };
        let one = held.open.remove(id);
        if held.opening == 0 && held.open.is_empty() {
            all.remove(client);
        }
        drop(all);
        if let Some(one) = one {
            one.gone.open();
        }
    }
}

/// `ReadLaunchPreview`.
pub async fn read_launch_preview(
    (services, _, payload): Asked<ReadLaunchPreviewPayload>,
) -> Answered<WorkerPreviewResponse> {
    let asked = PageAsked {
        head: payload.method == ReadLaunchPreviewPayloadMethod::Head,
        path: payload.path,
    };
    let run = (payload.project_id.as_str(), payload.id.as_str());
    let page = services.launches.preview(run, asked).await;
    page.map_err(act_failed("ReadLaunchPreview"))
}

/// `OpenLaunchPreviewSocket`.
pub async fn open_launch_preview_socket(
    (services, caller, payload): Asked<OpenLaunchPreviewSocketPayload>,
) -> Answered<String> {
    let connect = async {
        let run = (payload.project_id.as_str(), payload.id.as_str());
        let socket = services.launches.preview_socket(run).await;
        socket.map_err(act_failed("OpenLaunchPreviewSocket"))
    };
    services.previews.open(&caller.connection, connect).await
}

/// `ReadLaunchPreviewSocket`.
pub fn read_launch_preview_socket(
    (services, caller, payload): Asked<ReadLaunchPreviewSocketPayload>,
) -> impl Stream<Item = Answered<Vec<String>>> + Send + 'static {
    services.previews.read(&caller.connection, &payload.socket)
}

/// `WriteLaunchPreviewSocket`.
pub async fn write_launch_preview_socket(
    (services, caller, payload): Asked<WriteLaunchPreviewSocketPayload>,
) -> Answered<()> {
    let previews = &services.previews;
    previews
        .write(&caller.connection, &payload.socket, &payload.data)
        .await
}

/// `CloseLaunchPreviewSocket`.
pub async fn close_launch_preview_socket(
    (services, caller, payload): Asked<CloseLaunchPreviewSocketPayload>,
) -> Answered<()> {
    services.previews.end(&caller.connection, &payload.socket);
    Ok(())
}
