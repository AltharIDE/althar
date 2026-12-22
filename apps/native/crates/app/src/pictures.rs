//! The pictures a window draws by an address of Althar's own (`althar-picture://shot/<digest>`; apps/desktop/src/main's
//! places/pictures.ts and workspaces/pictures.ts): GPUI asks for one as it asks for a web page's, off the window's
//! thread, and keeps it as it decodes it. It is answered from what this window sent, which the store hasn't yet, from the
//! artifact store the runtime keeps in the profile, or from the workspace that keeps it, whose bytes are kept after in a
//! store of that workspace's own here (`home-pictures`), never in the runtime's. A digest's bytes are the same wherever they come from, so any workspace that has them may answer. Nothing
//! else is served: the window loads nothing from the web this way.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use althar_client::{HERE, Workspaces};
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

/// A picture's bytes from a workspace, and the workspace's identity where it is one elsewhere.
type Fetched = Option<(Option<String>, Vec<u8>)>;

/// A picture wanted of the workspaces, and where its bytes go.
type Wanted = (String, async_channel::Sender<Fetched>);

/// The pictures of workspaces elsewhere kept here, each workspace's in a store of its own under one folder.
#[derive(Clone)]
struct Elsewhere(PathBuf);

impl Elsewhere {
    fn of(&self, workspace_id: &str) -> Store {
        Store::new(self.0.join(workspace_id))
    }

    /// The store that has a picture already, and its bytes.
    fn read(&self, digest: &str) -> Option<(Store, Vec<u8>)> {
        let stores = std::fs::read_dir(&self.0).ok()?.flatten();
        stores
            .map(|folder| Store::new(folder.path()))
            .find_map(|store| store.read(digest).map(|bytes| (store, bytes)))
    }
}

struct Served {
    sent: Sent,
    store: Store,
    elsewhere: Elsewhere,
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
        let elsewhere = self.elsewhere.clone();
        async move {
            let Some(asked) = asked else {
                return answered(None);
            };
            let here = sent
                .read(&asked.digest)
                .or_else(|| store.read(&asked.digest));
            let here = (here.map(|bytes| (store.clone(), bytes)))
                .or_else(|| elsewhere.read(&asked.digest));
            let found = match here {
                Some(found) => Some(found),
                None => {
                    let (tell, told) = async_channel::bounded(1);
                    let _ = wanted.send((asked.digest.clone(), tell)).await;
                    let fetched = told.recv().await.ok().flatten();
                    fetched.and_then(|(from, bytes)| {
                        let kept = from.map_or(store, |from| elsewhere.of(&from));
                        kept.keep(&asked.digest, &bytes).then_some((kept, bytes))
                    })
                }
            };
            answered(found.and_then(|(store, bytes)| store.drawn(&asked, bytes)))
        }
        .boxed()
    }
}

/// A saved workspace's identity, by the id it is saved under.
type Identity = Rc<dyn Fn(&str) -> Option<String>>;

/// A picture's bytes from whichever workspace has it.
fn fetched(workspaces: &Rc<Workspaces>, identity: &Identity, digest: &str) -> BoxedLocal<Fetched> {
    let all: Vec<_> = (workspaces.ids().iter())
        .filter_map(|id| {
            // One no longer saved is asked for nothing.
            let from = if id == HERE {
                None
            } else {
                Some(identity(id)?)
            };
            Some((from, workspaces.workspace(id)?.calls().clone()))
        })
        .collect();
    let digest = digest.to_owned();
    async move {
        for (from, calls) in all {
            let read = calls
                .call::<calls::ReadPicture>(ReadPicturePayload {
                    digest: digest.clone(),
                    ..ReadPicturePayload::default()
                })
                .await;
            if let Ok(picture) = read {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(picture.body_base64)
                    .ok()?;
                return Some((from, bytes));
            }
        }
        None
    }
    .boxed_local()
}

/// Serves the window's pictures from now on, those read to send among them (`sent`).
pub fn serve(
    sent: Sent,
    profile: &Path,
    workspaces: Rc<Workspaces>,
    identity: impl Fn(&str) -> Option<String> + 'static,
    cx: &mut App,
) {
    let identity: Identity = Rc::new(identity);
    let _ = SENT.set(sent.clone());
    let (wanted, asks) = async_channel::unbounded::<Wanted>();
    cx.set_http_client(Arc::new(Served {
        sent,
        store: Store::new(profile.join("artifacts")),
        elsewhere: Elsewhere(profile.join("home-pictures")),
        wanted,
    }));
    cx.spawn(async move |cx| {
        while let Ok((digest, tell)) = asks.recv().await {
            let reading = fetched(&workspaces, &identity, &digest);
            cx.spawn(async move |_| {
                let _ = tell.send(reading.await).await;
            })
            .detach();
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use futures_lite::AsyncReadExt as _;
    use sha2::{Digest as _, Sha256};

    use super::*;

    #[test]
    fn a_workspace_elsewheres_picture_is_kept_apart_from_this_computers_and_drawn_from_there_again()
    {
        let profile = std::env::temp_dir().join(format!("althar-pictures-{}", std::process::id()));
        let bytes = include_bytes!("../../../../desktop/resources/icons/cobalt.png").to_vec();
        let digest = (Sha256::digest(&bytes).iter())
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let (wanted, asks) = async_channel::unbounded::<Wanted>();
        let served = Served {
            sent: Sent::default(),
            store: Store::new(profile.join("artifacts")),
            elsewhere: Elsewhere(profile.join("home-pictures")),
            wanted,
        };
        let ask = || {
            let address = format!("althar-picture://shot/{digest}");
            let request = Request::builder().uri(address).body(AsyncBody::empty());
            served.send(request.unwrap())
        };
        let read = |response: Response<AsyncBody>| async move {
            let mut read = Vec::new();
            response.into_body().read_to_end(&mut read).await.unwrap();
            read
        };
        async_io::block_on(async {
            let answers = async {
                let (_, tell) = asks.recv().await.unwrap();
                let fetched = Some((Some("home_1".to_owned()), bytes.clone()));
                tell.send(fetched).await.unwrap();
            };
            let (first, ()) = futures_lite::future::zip(ask(), answers).await;
            assert_eq!(read(first.unwrap()).await, bytes);
            // Asked of no workspace again.
            assert_eq!(read(ask().await.unwrap()).await, bytes);
        });
        assert!(asks.is_empty());
        let at = |store: &str| profile.join(store).join(&digest[..2]).join(&digest);
        assert!(at("home-pictures/home_1").is_file());
        assert!(!at("artifacts").exists());
        let _ = std::fs::remove_dir_all(profile);
    }
}
