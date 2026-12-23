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
    /// The manifest digest each version was opened at, by its canvas's host and number.
    opened: Arc<Mutex<HashMap<(String, u32), String>>>,
    /// `tokens.css` as a canvas reads it (`/.althar/tokens.css`).
    tokens: Arc<String>,
    listening: Arc<Mutex<Vec<u16>>>,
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

    /// Opens a version of a canvas; `hear` gets its frames and lines, its requests already answered.
    pub fn open(
        &self,
        target: &CanvasTarget,
        width: u32,
        height: u32,
        scale: f32,
        hear: impl Fn(PageEvent) + Send + Sync + 'static,
    ) -> Result<PageId, OpenError> {
        self.open_at(
            target,
            Some(load_address(target)),
            width,
            height,
            scale,
            hear,
        )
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
        width: u32,
        height: u32,
        scale: f32,
        hear: impl Fn(PageEvent) + Send + Sync + 'static,
    ) -> Result<PageId, OpenError> {
        self.opened
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(
                (canvas_host(&target.canvas_id).to_owned(), target.version),
                target.manifest.clone(),
            );
        let (web, root, opened, tokens) = (
            self.web.clone(),
            self.root.clone(),
            self.opened.clone(),
            self.tokens.clone(),
        );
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
                    let opened = |host: &str, version: u32| {
                        opened
                            .lock()
                            .ok()?
                            .get(&(host.to_owned(), version))
                            .cloned()
                    };
                    let answer = serve_canvas(&root, &opened, &|| tokens.to_string(), "GET", url);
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

    /// Clears what a deleted canvas's pages kept, its storage and no other's of its project (views.ts's `forget`): asked in
    /// an empty page of their profile, since Chromium says so only inside one. Blocking. Nothing is there to clear where
    /// the project's canvases never drew a page.
    pub fn forget(&self, project_id: &str, canvas_id: &str) -> Result<(), String> {
        let profile = profile_of(project_id);
        let kept = (self.web.profile_dir(&profile)).is_some_and(|dir| Path::new(&dir).is_dir());
        if !kept || !self.web.has_cef() {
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
