//! A canvas drawn in the helper (`views.ts`'s view, without its window): its page opened at the version's address,
//! its every request for `althar-canvas://` answered from the artifact store ([`super::serve::serve_canvas`]) for the
//! versions opened here alone, and none of its requests reaching Althar's own listeners (the helper refuses them,
//! [`crate::rules::reaches_althar`]).
//!
//! The window's canvas viewer, the cover, pins and the ground's messages (views.ts, boards.ts) come with the
//! window's own canvas screens. A navigation inside the view goes on within its version, out to the person's
//! browser for an HTTP page (the helper says it as a popup the window opens), and nowhere else.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::json;

use super::address::{canvas_address, canvas_host};
use super::serve::serve_canvas;
use super::views::{CanvasTarget, load_address};
use crate::protocol::{FromHelper, PageId, Purpose, ToHelper};
use crate::web::{OpenError, Opening, PageEvent, Web};

/// How long clearing a canvas's storage may take, its helper's start included, and then the clearing.
const FORGETS: Duration = Duration::from_secs(20);

/// The canvases the app draws.
#[derive(Clone)]
pub struct Canvases {
    web: Web,
    root: PathBuf,
    opened: Opened,
    /// `tokens.css` as a canvas reads it (`/.althar/tokens.css`).
    tokens: Arc<String>,
    listening: Arc<Mutex<Vec<u16>>>,
}

/// The versions open now, each by its project, its canvas's host and its number: the manifest digest it was opened at, and
/// how many pages show it.
type Opened = Arc<Mutex<HashMap<Version, (String, usize)>>>;
type Version = (String, String, u32);

/// A version served for as long as a page shows it, as that page's listener holds this.
struct Serves {
    opened: Opened,
    version: Version,
}

impl Serves {
    fn new(opened: &Opened, target: &CanvasTarget) -> Serves {
        let version = (
            target.project_id.clone(),
            canvas_host(&target.canvas_id).to_owned(),
            target.version,
        );
        let mut all = opened.lock().unwrap_or_else(|poison| poison.into_inner());
        let one = all.entry(version.clone()).or_default();
        *one = (target.manifest.clone(), one.1 + 1);
        drop(all);
        Serves {
            opened: opened.clone(),
            version,
        }
    }

    /// The manifest a version was opened at, in this one's own project.
    fn manifest(&self, host: &str, version: u32) -> Option<String> {
        let asked = (self.version.0.clone(), host.to_owned(), version);
        Some(self.opened.lock().ok()?.get(&asked)?.0.clone())
    }
}

impl Drop for Serves {
    fn drop(&mut self) {
        let mut all = (self.opened.lock()).unwrap_or_else(|poison| poison.into_inner());
        if let Some(one) = all.get_mut(&self.version) {
            one.1 -= 1;
            if one.1 == 0 {
                all.remove(&self.version);
            }
        }
    }
}

/// Whether a canvas's page is there to be looked at: once it is painted, each time it loads, and never for a load that
/// was answered with an error or failed.
#[derive(Clone, Default)]
pub struct Seen(Arc<AtomicBool>);

impl Seen {
    /// Its page was answered with this status, to be painted next.
    pub fn loaded(&self, status: u16) {
        self.0.store(status < 400, Ordering::SeqCst);
    }

    /// Whether what the page says now is that a load of it is there to be looked at: said once a load.
    pub fn by(&self, event: &PageEvent) -> bool {
        if matches!(event, PageEvent::Said(FromHelper::Failed { .. })) {
            self.0.store(false, Ordering::SeqCst);
        }
        matches!(event, PageEvent::Frame { .. }) && self.0.swap(false, Ordering::SeqCst)
    }
}

/// The profile a project's canvases keep what their pages store in (`canvasPartitionOf`).
pub fn profile_of(project_id: &str) -> String {
    let id = project_id.strip_prefix("proj_").unwrap_or(project_id);
    format!("canvases-{id}")
}

impl Canvases {
    /// `root` is the artifact store; `tokens` the stylesheet a canvas reads Althar's tokens from.
    pub fn new(web: Web, root: PathBuf, tokens: String) -> Self {
        Self {
            web,
            root,
            opened: Arc::default(),
            tokens: Arc::new(tokens),
            listening: Arc::default(),
        }
    }

    /// The ports of Althar's own listeners, as the runtime says them.
    pub fn set_listening(&self, ports: Vec<u16>) {
        *self
            .listening
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = ports;
    }

    /// Opens a version of a canvas; `hear` gets its frames and lines, its requests already answered, and `loaded` the
    /// status its own page is answered with, each time it loads.
    pub fn open(
        &self,
        target: &CanvasTarget,
        width: u32,
        height: u32,
        scale: f32,
        hear: impl Fn(PageEvent) + Send + Sync + 'static,
        loaded: impl Fn(u16) + Send + Sync + 'static,
    ) -> Result<PageId, OpenError> {
        let address = Some(load_address(target));
        self.open_at(target, address, (width, height), scale, hear, loaded)
    }

    pub(super) fn web(&self) -> &Web {
        &self.web
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    /// Opens an address of a version's, or an empty page where there is none.
    pub(super) fn open_at(
        &self,
        target: &CanvasTarget,
        address: Option<String>,
        (width, height): (u32, u32),
        scale: f32,
        hear: impl Fn(PageEvent) + Send + Sync + 'static,
        loaded: impl Fn(u16) + Send + Sync + 'static,
    ) -> Result<PageId, OpenError> {
        let serves = Serves::new(&self.opened, target);
        let (web, root, tokens) = (self.web.clone(), self.root.clone(), self.tokens.clone());
        let own = address.clone();
        let listening = self
            .listening
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone();
        self.web.open(
            Opening {
                url: address.unwrap_or_else(|| "about:blank".to_owned()),
                width,
                height,
                scale,
                purpose: Purpose::Canvas,
                // What its page keeps is kept, apart from other projects' (`canvasPartitionOf`).
                profile: Some(profile_of(&target.project_id)),
                listening,
                // Its navigations stay within its version (the helper steers them, `rules::steer_canvas`).
                allowed: vec![canvas_address(&target.canvas_id, target.version, "")],
            },
            move |event| {
                if let PageEvent::Said(FromHelper::Request { request, url, .. }) = &event {
                    let opened = |host: &str, version: u32| serves.manifest(host, version);
                    let answer = serve_canvas(&root, &opened, &|| tokens.to_string(), "GET", url);
                    if Some(url) == own.as_ref() {
                        loaded(answer.status);
                    }
                    web.send(ToHelper::Respond {
                        request: *request,
                        status: answer.status,
                        headers: answer.headers.clone(),
                        body: base64::engine::general_purpose::STANDARD.encode(&answer.body),
                        length: None,
                    });
                    return;
                }
                hear(event);
            },
        )
    }

    /// Whether a project's canvases drew a page, whose profile may keep something.
    pub fn keeps(&self, project_id: &str) -> bool {
        (self.web.profile_dir(&profile_of(project_id))).is_some_and(|dir| Path::new(&dir).is_dir())
    }

    /// Clears what a deleted canvas's pages kept, its storage and no other's of its project (views.ts's `forget`): asked in
    /// an empty page of their profile, since Chromium says so only inside one. Blocking. Nothing is there to clear where
    /// the project's canvases never drew a page.
    pub fn forget(&self, project_id: &str, canvas_id: &str) -> Result<(), String> {
        let profile = profile_of(project_id);
        if !self.keeps(project_id) || !self.web.has_cef() {
            return Ok(());
        }
        let (tell, heard) = mpsc::channel();
        let page = self
            .web
            .open(
                Opening {
                    url: "about:blank".to_owned(),
                    width: 1,
                    height: 1,
                    scale: 1.0,
                    purpose: Purpose::Canvas,
                    profile: Some(profile),
                    listening: vec![],
                    allowed: vec![],
                },
                move |event| {
                    let _ = tell.send(event);
                },
            )
            .map_err(|why| why.words())?;
        let cleared = (|| {
            let by = Instant::now() + FORGETS;
            loop {
                match heard.recv_timeout(by.saturating_duration_since(Instant::now())) {
                    Ok(PageEvent::Said(FromHelper::Address { loading: false, .. })) => break,
                    Ok(PageEvent::Gone) | Err(_) => return Err("no page opened".to_owned()),
                    Ok(_) => {}
                }
            }
            let devtools = self.web.devtools(page).ok_or("the page closed")?;
            let address = canvas_address(canvas_id, 0, "");
            let host = canvas_host(canvas_id);
            let origin = &address[..address.find(host).unwrap_or_default() + host.len()];
            devtools
                .call(
                    "Storage.clearDataForOrigin",
                    json!({ "origin": origin, "storageTypes": "all" }),
                    FORGETS,
                )
                .map(|_| ())
        })();
        self.web.close(page);
        cleared
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_seen_once_a_load_as_it_is_painted_and_not_where_the_load_failed() {
        let painted = PageEvent::Frame {
            width: 1,
            height: 1,
            pixels: Arc::default(),
        };
        let seen = Seen::default();
        assert!(!seen.by(&painted), "nothing loaded yet");
        seen.loaded(200);
        assert!(!seen.by(&PageEvent::Changed));
        assert!(seen.by(&painted));
        assert!(!seen.by(&painted), "said already");
        // Its file is missing: what is painted is an error's page.
        seen.loaded(404);
        assert!(!seen.by(&painted));
        // Loaded again, as the person asks, it is there.
        seen.loaded(200);
        assert!(seen.by(&painted));
    }

    #[test]
    fn a_version_is_served_while_a_page_shows_it_and_in_its_own_project_alone() {
        let opened = Opened::default();
        let target = |project: &str, version, manifest: &str| CanvasTarget {
            project_id: project.into(),
            canvas_id: "canv_plan".into(),
            version,
            manifest: manifest.into(),
            boards: false,
        };
        let host = canvas_host("canv_plan");
        let first = Serves::new(&opened, &target("proj_a", 1, "one"));
        let again = Serves::new(&opened, &target("proj_a", 1, "one"));
        let other = Serves::new(&opened, &target("proj_b", 2, "two"));
        assert_eq!(first.manifest(host, 1).as_deref(), Some("one"));
        assert_eq!(first.manifest(host, 2), None);
        assert_eq!(other.manifest(host, 1), None);
        drop(first);
        assert_eq!(again.manifest(host, 1).as_deref(), Some("one"));
        drop((again, other));
        assert!(opened.lock().unwrap().is_empty());
    }
}
