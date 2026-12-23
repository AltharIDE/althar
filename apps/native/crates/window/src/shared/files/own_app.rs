//! Opens a thread's files in the app each kind has on this computer (the renderer's `shared/files/ownApp.ts`).

use std::rc::Rc;

use althar_client::{HERE, Workspace, command_id};
use althar_contract::{OpenCodePayload, calls};

use super::shown::has_own_app;
use crate::model::{Scope, State};

/// How the runtime is asked for the app a file's kind has, rather than an editor (`runtime/editors.ts`).
const OWN_APP: &str = "app";

/// What a viewer is given to open its file in its own app, and to say where it didn't.
#[derive(Clone)]
pub struct ViewedIn {
    pub opens: Rc<dyn Fn()>,
    /// Whether the last asked for, a file that didn't open.
    pub unopened: bool,
}

/// A thread's files opened in the app each kind has on this computer.
pub struct OwnApp {
    workspace: Rc<Workspace>,
    thread_id: String,
    scope: Scope,
    failed: State<Option<String>>,
}

impl OwnApp {
    /// None where the apps aren't here: without a thread, in a window on another computer's workspace or a task at work
    /// on a worker (`away`).
    pub fn new(
        workspace: Rc<Workspace>,
        thread_id: Option<&str>,
        away: bool,
        scope: &Scope,
    ) -> Option<OwnApp> {
        let thread_id = thread_id?;
        if away || workspace.id != HERE {
            return None;
        }
        Some(OwnApp {
            workspace,
            thread_id: thread_id.to_owned(),
            scope: scope.clone(),
            failed: State::new(None, scope),
        })
    }

    /// Whether a file of the thread's, by its whole path or as the thread names it, has an app to open in.
    pub fn opens(&self, path: &str) -> bool {
        has_own_app(path)
    }

    /// Opens a file in its app: said where it didn't, until it is asked for again.
    pub fn open(&self, path: &str) {
        if !self.opens(path) {
            return;
        }
        self.failed.set(None);
        let send = self
            .workspace
            .calls()
            .call::<calls::OpenCode>(OpenCodePayload {
                thread_id: self.thread_id.clone(),
                editor: OWN_APP.to_owned(),
                path: path.to_owned(),
                command_id: command_id(),
                ..Default::default()
            });
        let (failed, path) = (self.failed.clone(), path.to_owned());
        self.scope.detach(async move {
            if !send.await.unwrap_or(false) {
                failed.set(Some(path));
            }
        });
    }

    /// Whether a file was the last asked for, and didn't open.
    pub fn unopened(&self, path: &str) -> bool {
        self.failed.get().as_deref() == Some(path)
    }
}

/// What a viewer is given to open its file in its own app, and to say where it didn't: none where it has no app.
pub fn viewed_in(app: Option<&Rc<OwnApp>>, path: &str) -> Option<ViewedIn> {
    let app = app?;
    app.opens(path).then(|| ViewedIn {
        opens: {
            let (app, path) = (app.clone(), path.to_owned());
            Rc::new(move || app.open(&path))
        },
        unopened: app.unopened(path),
    })
}
