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
use std::sync::{Arc, Mutex};

use base64::Engine;

use super::address::{canvas_address, canvas_host};
use super::serve::serve_canvas;
use super::views::{CanvasTarget, load_address};
use crate::protocol::{FromHelper, PageId, Purpose, ToHelper};
use crate::web::{OpenError, Opening, PageEvent, Web};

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
                    });
                    return;
                }
                hear(event);
            },
        )
    }
}
