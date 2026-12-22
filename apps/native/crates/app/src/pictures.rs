//! The pictures a window draws by an address of Althar's own (`althar-picture://shot/<digest>`; apps/desktop/src/main's
//! places/pictures.ts and workspaces/pictures.ts): GPUI asks for one as it asks for a web page's, off the window's
//! thread, and keeps it as it decodes it. It is answered from what this window sent, which the store hasn't yet, from the
//! artifact store the runtime keeps in the profile, or from the workspace that keeps it, whose bytes are kept in the
//! store after. A digest's bytes are the same wherever they come from, so any workspace that has them may answer. Nothing
//! else is served: the window loads nothing from the web this way.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use althar_client::Workspaces;
use althar_contract::{ReadPicturePayload, calls};
use althar_shell::places::pictures::{Asked, Store};
use base64::Engine as _;
use futures_lite::future::{BoxedLocal, FutureExt as _};
use gpui_kit::App;
use gpui_kit::http_client::{
    AsyncBody, HttpClient, Request, Response, StatusCode, Url, http::HeaderValue,
};

/// How many of the pictures this window sent are kept to draw them from (the renderer's `PREVIEWS_KEPT`).
const SENT_KEPT: usize = 40;

/// A picture's digest, and its bytes.
type Read = (String, Arc<[u8]>);

/// The pictures this window read to send, the newest last. Clones are the same.
#[derive(Clone, Default)]
pub struct Sent(Arc<Mutex<VecDeque<Read>>>);

impl Sent {
    pub fn remember(&self, digest: &str, bytes: Vec<u8>) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(one, _)| one != digest);
        kept.push_back((digest.to_owned(), bytes.into()));
        if kept.len() > SENT_KEPT {
            kept.pop_front();
        }
    }

    fn read(&self, digest: &str) -> Option<Vec<u8>> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.iter()
            .find(|(one, _)| one == digest)
            .map(|(_, bytes)| bytes.to_vec())
    }
}

/// What this app's window read, once it serves them ([`serve`]).
static SENT: OnceLock<Sent> = OnceLock::new();

/// Keeps a picture the app made itself, as what a comment is on, to be drawn by its address as one read is.
pub fn remember(digest: &str, bytes: Vec<u8>) {
    if let Some(sent) = SENT.get() {
        sent.remember(digest, bytes);
    }
}

/// A picture wanted of the workspaces, and where its bytes go.
type Wanted = (String, async_channel::Sender<Option<Vec<u8>>>);

struct Served {
    sent: Sent,
    store: Store,
    wanted: async_channel::Sender<Wanted>,
}

/// What stands in for the bytes of one not served.
fn answered(bytes: Option<Vec<u8>>) -> anyhow::Result<Response<AsyncBody>> {
    let status = if bytes.is_some() {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    Ok(Response::builder()
        .status(status)
        .body(AsyncBody::from(bytes.unwrap_or_default()))?)
}

impl HttpClient for Served {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> futures_lite::future::Boxed<anyhow::Result<Response<AsyncBody>>> {
        let asked = Asked::of(&request.uri().to_string());
        let (sent, store, wanted) = (self.sent.clone(), self.store.clone(), self.wanted.clone());
        async move {
            let Some(asked) = asked else {
                return answered(None);
            };
            let here = sent
                .read(&asked.digest)
                .or_else(|| store.read(&asked.digest));
            let bytes = match here {
                Some(bytes) => Some(bytes),
                None => {
                    let (tell, told) = async_channel::bounded(1);
                    let _ = wanted.send((asked.digest.clone(), tell)).await;
                    let fetched = told.recv().await.ok().flatten();
                    fetched.filter(|bytes| store.keep(&asked.digest, bytes))
                }
            };
            answered(bytes.and_then(|bytes| store.drawn(&asked, bytes)))
        }
        .boxed()
    }
}

/// A picture's bytes from whichever workspace has it.
fn fetched(workspaces: &Rc<Workspaces>, digest: &str) -> BoxedLocal<Option<Vec<u8>>> {
    let all: Vec<_> = workspaces
        .ids()
        .iter()
        .filter_map(|id| workspaces.workspace(id))
        .map(|workspace| workspace.calls().clone())
        .collect();
    let digest = digest.to_owned();
    async move {
        for calls in all {
            let read = calls
                .call::<calls::ReadPicture>(ReadPicturePayload {
                    digest: digest.clone(),
                    ..ReadPicturePayload::default()
                })
                .await;
            if let Ok(picture) = read {
                return base64::engine::general_purpose::STANDARD
                    .decode(picture.body_base64)
                    .ok();
            }
        }
        None
    }
    .boxed_local()
}

/// Serves the window's pictures from now on, those read to send among them (`sent`).
pub fn serve(sent: Sent, store: Store, workspaces: Rc<Workspaces>, cx: &mut App) {
    let _ = SENT.set(sent.clone());
    let (wanted, asks) = async_channel::unbounded::<Wanted>();
    cx.set_http_client(Arc::new(Served {
        sent,
        store,
        wanted,
    }));
    cx.spawn(async move |cx| {
        while let Ok((digest, tell)) = asks.recv().await {
            let reading = fetched(&workspaces, &digest);
            cx.spawn(async move |_| {
                let _ = tell.send(reading.await).await;
            })
            .detach();
        }
    })
    .detach();
}
