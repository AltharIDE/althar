//! The pictures a window draws by an address of Althar's own (`althar-picture://shot/<digest>`; apps/desktop/src/main's
//! places/pictures.ts and workspaces/pictures.ts): GPUI asks for one as it asks for a web page's, off the window's
//! thread, and keeps it as it decodes it. It is answered from what this window sent, which the store hasn't yet, from the
//! artifact store the runtime keeps in the profile, or, in a window on a workspace elsewhere, from that workspace, whose
//! bytes are kept after in a store of its own here (`home-pictures`): neither window reads the other's. Nothing else is
//! served: the window loads nothing from the web this way.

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

/// A picture wanted of a workspace, this computer's or one elsewhere by its identity, and where its bytes go.
type Wanted = (Of, String, async_channel::Sender<Option<Vec<u8>>>);

/// Whose pictures: this computer's workspace's, or one's elsewhere, by its identity.
type Of = Option<String>;

/// The pictures of one workspace: this computer's, read from its runtime's store, or one's elsewhere, from a store of its
/// own here, never the other's.
struct Served {
    of: Of,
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
        let address = request.uri().to_string();
        let asked = Asked::of(&address);
        let (sent, store, wanted) = (self.sent.clone(), self.store.clone(), self.wanted.clone());
        let of = self.of.clone();
        async move {
            // One the app keeps of an artifact as it drew it: this computer's, which alone are drawn here.
            if let (None, Some(still)) = (&of, crate::stills::at(&address)) {
                return answered(still);
            }
            if let (None, Some(icon)) = (&of, crate::editor_icons::at(&address)) {
                return answered(icon);
            }
            let Some(asked) = asked else {
                return answered(None);
            };
            let here = sent
                .read(&asked.digest)
                .or_else(|| store.read(&asked.digest));
            let found = match here {
                Some(bytes) => Some(bytes),
                None => {
                    let (tell, told) = async_channel::bounded(1);
                    let _ = wanted.send((of, asked.digest.clone(), tell)).await;
                    let fetched = told.recv().await.ok().flatten();
                    fetched.filter(|bytes| store.keep(&asked.digest, bytes))
                }
            };
            answered(found.and_then(|bytes| store.drawn(&asked, bytes)))
        }
        .boxed()
    }
}

/// A saved workspace's identity, by the id it is saved under.
type Identity = Rc<dyn Fn(&str) -> Option<String>>;

/// A picture's bytes from the workspace whose it is, where a window is on it.
fn fetched(
    workspaces: &Rc<Workspaces>,
    identity: &Identity,
    of: &Of,
    digest: &str,
) -> BoxedLocal<Option<Vec<u8>>> {
    let calls = (workspaces.ids().iter())
        .find(|id| match of {
            None => *id == HERE,
            Some(of) => *id != HERE && identity(id).as_ref() == Some(of),
        })
        .and_then(|id| Some(workspaces.workspace(id)?.calls().clone()));
    let digest = digest.to_owned();
    async move {
        let read = calls?.call::<calls::ReadPicture>(ReadPicturePayload {
            digest,
            ..ReadPicturePayload::default()
        });
        base64::engine::general_purpose::STANDARD
            .decode(read.await.ok()?.body_base64)
            .ok()
    }
    .boxed_local()
}

/// What the windows' pictures are read with, each workspace's its own.
pub struct Pictures {
    sent: Sent,
    profile: PathBuf,
    wanted: async_channel::Sender<Wanted>,
}

impl Pictures {
    /// What serves the pictures of the windows on this computer's workspace, or on one elsewhere by its identity.
    pub fn of(&self, workspace: Of) -> Arc<dyn HttpClient> {
        let store = match &workspace {
            None => self.profile.join("artifacts"),
            Some(id) => self.profile.join("home-pictures").join(id),
        };
        Arc::new(Served {
            of: workspace,
            sent: self.sent.clone(),
            store: Store::new(store),
            wanted: self.wanted.clone(),
        })
    }
}

/// Serves the windows' pictures from now on, those read to send among them (`sent`): this computer's, until a window is
/// drawn with its own ([`Pictures::of`]).
pub fn serve(
    sent: Sent,
    profile: &Path,
    workspaces: Rc<Workspaces>,
    identity: impl Fn(&str) -> Option<String> + 'static,
    cx: &mut App,
) -> Pictures {
    let identity: Identity = Rc::new(identity);
    let _ = SENT.set(sent.clone());
    let (wanted, asks) = async_channel::unbounded::<Wanted>();
    let pictures = Pictures {
        sent,
        profile: profile.to_owned(),
        wanted,
    };
    cx.set_http_client(pictures.of(None));
    cx.spawn(async move |cx| {
        while let Ok((of, digest, tell)) = asks.recv().await {
            let reading = fetched(&workspaces, &identity, &of, &digest);
            cx.spawn(async move |_| {
                let _ = tell.send(reading.await).await;
            })
            .detach();
        }
    })
    .detach();
    pictures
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
        let pictures = Pictures {
            sent: Sent::default(),
            profile: profile.clone(),
            wanted,
        };
        // This computer's has it too, which a window on a workspace elsewhere never reads.
        assert!(Store::new(profile.join("artifacts")).keep(&digest, &bytes));
        let served = pictures.of(Some("home_1".to_owned()));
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
                let (of, _, tell) = asks.recv().await.unwrap();
                assert_eq!(of.as_deref(), Some("home_1"));
                tell.send(Some(bytes.clone())).await.unwrap();
            };
            let (first, ()) = futures_lite::future::zip(ask(), answers).await;
            assert_eq!(read(first.unwrap()).await, bytes);
            // Asked of no workspace again.
            assert_eq!(read(ask().await.unwrap()).await, bytes);
        });
        assert!(asks.is_empty());
        let at = |store: &str| profile.join(store).join(&digest[..2]).join(&digest);
        assert!(at("home-pictures/home_1").is_file());
        let _ = std::fs::remove_dir_all(profile);
    }
}
