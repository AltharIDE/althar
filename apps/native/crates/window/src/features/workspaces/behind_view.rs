//! Where a window on an older workspace would offer what that workspace refuses it, what's needed instead, once, at the
//! head of the section (`WorkspaceBehind.tsx`): a strip flat on the section's sheet, saying what the workspace's update
//! brings, with the update itself, run from here where the window can, else its command; or, where no release brings it
//! yet, that it comes with the next one, quietly, with Check again.
//!
//! A workspace's update is one for the window, however many sections say it; on a new release, it is looked at anew.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::Workspace;
use althar_kit_screens::update_workspace::{
    UpdateWorkspace, WorkspaceUpdateBrings, WorkspaceUpdateOffer,
};
use althar_words::words;
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, Global, IntoElement, RenderOnce, Task,
    Window,
};

use super::updating::{UpdateHost, WorkspaceUpdating};
use crate::model::Scope;
use crate::views::live::scope;

/// How long the copy says it was, in milliseconds.
const COPIED: u64 = 1_600;

/// What an older workspace's update brings, by what the section can't do: offered, and where no release brings it yet;
/// `since`, the last release without it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behind {
    pub update: String,
    pub coming: String,
    pub since: &'static str,
}

/// What one of the words' lines (`words.app.connections.workspaceBehind`) says, for a workspace of this name.
#[macro_export]
macro_rules! behind {
    ($line:ident, $name:expr, $since:expr) => {{
        let line = &althar_words::words().app.connections.workspace_behind.$line;
        $crate::features::workspaces::behind_view::Behind {
            update: line.update($name),
            coming: line.coming($name),
            since: $since,
        }
    }};
}

type HostOf = Rc<dyn Fn(&str) -> Option<Rc<dyn UpdateHost>>>;

struct Updates {
    host_of: HostOf,
    kept: RefCell<HashMap<String, Entity<Updating>>>,
}

impl Global for Updates {}

/// Gives the window what updates a workspace elsewhere, by its id here, once as the app starts.
pub fn set_update_hosts(of: impl Fn(&str) -> Option<Rc<dyn UpdateHost>> + 'static, cx: &mut App) {
    cx.set_global(Updates {
        host_of: Rc::new(of),
        kept: RefCell::default(),
    });
}

/// One workspace's update, and the copy of its command.
pub struct Updating {
    pub model: Rc<WorkspaceUpdating>,
    /// The release it was looked at on; none before the workspace said.
    pub release: Option<String>,
    copied: bool,
    scope: Scope,
    _putting_back: Option<Task<()>>,
    _hearing: Task<()>,
}

impl Updating {
    fn copy(&mut self, command: String, cx: &mut Context<Updating>) {
        cx.write_to_clipboard(ClipboardItem::new_string(command));
        self.copied = true;
        let scope = self.scope.clone();
        self._putting_back = Some(cx.spawn(async move |this, cx| {
            scope.sleep(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

/// The release the workspace runs, as it said when the window connected.
fn release_of(workspace: &Workspace) -> Option<String> {
    let client = workspace.calls().client()?;
    Some(client.info()?.app_version.clone())
}

/// The workspace's update, the window's one: none where the window can't ask after it, as on this computer's own.
pub fn updating_of(workspace: &Rc<Workspace>, cx: &mut App) -> Option<Entity<Updating>> {
    let release = release_of(workspace);
    let updates = cx.try_global::<Updates>()?;
    let kept = updates.kept.borrow().get(&workspace.id).cloned();
    if let Some(kept) = kept {
        let on = kept.read(cx).release.clone();
        if release.is_none() || on == release {
            return Some(kept);
        }
    }
    let host = (cx.global::<Updates>().host_of.clone())(&workspace.id)?;
    let made = cx.new(|cx| {
        let (scope, _hearing) = scope(workspace, cx);
        Updating {
            model: Rc::new(WorkspaceUpdating::new(host, &scope)),
            release,
            copied: false,
            scope,
            _putting_back: None,
            _hearing,
        }
    });
    let updates = cx.global::<Updates>();
    (updates.kept.borrow_mut()).insert(workspace.id.clone(), made.clone());
    Some(made)
}

/// The workspace's update, as a screen that says it its own way offers it: none before the app gives one.
pub fn update_offered(
    workspace: &Rc<Workspace>,
    since: &str,
    cx: &mut App,
) -> Option<WorkspaceUpdateOffer> {
    let updating = updating_of(workspace, cx)?;
    let model = &updating.read(cx).model;
    model.look();
    Some(model.offer(since))
}

/// What a press on that offer does.
pub fn update_does(
    workspace: &Rc<Workspace>,
    does: fn(&WorkspaceUpdating, &str),
    since: &str,
    cx: &mut App,
) {
    if let Some(updating) = updating_of(workspace, cx) {
        does(&updating.read(cx).model, since);
    }
}

/// The strip, at the head of what the workspace can't do yet.
#[derive(IntoElement)]
pub struct WorkspaceBehind {
    pub workspace: Rc<Workspace>,
    pub name: String,
    pub line: Behind,
}

impl RenderOnce for WorkspaceBehind {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let coming_line = words()
            .app
            .connections
            .workspace_behind
            .unreleased(&self.name);
        let brings = WorkspaceUpdateBrings {
            update: self.line.update.into(),
            coming: self.line.coming.into(),
            coming_line: coming_line.into(),
        };
        let since = self.line.since;
        let id = format!("workspace-behind-{}", brings.update);
        let Some(updating) = updating_of(&self.workspace, cx) else {
            return UpdateWorkspace::new(id, self.name, Default::default())
                .strip()
                .brings(brings)
                .into_any_element();
        };
        let (offer, copied) = {
            let now = updating.read(cx);
            now.model.look();
            (now.model.offer(since), now.copied)
        };
        let command = offer.command.to_string();
        let does = |act: fn(&WorkspaceUpdating, &'static str)| {
            let updating = updating.clone();
            move |_: &mut Window, cx: &mut App| act(&updating.read(cx).model, since)
        };
        let copies = updating.clone();
        UpdateWorkspace::new(id, self.name, offer)
            .strip()
            .brings(brings)
            .copied(copied)
            .on_update(does(|model, _| model.update()))
            .on_cancel(does(|model, _| model.cancel()))
            .on_check_again(does(WorkspaceUpdating::check_again))
            .on_copy(move |_, cx| {
                copies.update(cx, |updating, cx| updating.copy(command.clone(), cx));
            })
            .into_any_element()
    }
}
