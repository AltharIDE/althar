//! This computer's own MCP servers and the skills the person added here from GitHub, for a window on another computer's
//! workspace, which offers to add those it hasn't there (Electron's `main/workspaces/main.ts` and `servers.ts`). A server
//! reaches the window by its name and the variables it reads, never what its settings write out: the app adds it to the
//! workspace itself once the person says so in a dialog of the system's. A skill is public, by where it came from and its
//! commit.
//!
//! The servers go through the workspace's one connection, where Electron opened another for them.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use althar_client::Workspaces;
use althar_client::elsewhere::cancel::Cancel;
use althar_client::elsewhere::model::{OwnSkill, ServerHere};
use althar_client::elsewhere::servers::{
    ADD, ADD_WITHIN, Adder, Signal, add_to, ask_dialog, own_skills_in, shown_of, workspace_silent,
};
use althar_contract::{NewServer, SyncedAgent};
use althar_shell::services::{OwnTools, Services};
use althar_window::host::{ServersAdded, ToolsHere};
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{AsyncApp, PromptButton, PromptLevel};

/// How long the runtime has to say what this computer has.
const SAYS_WITHIN: Duration = Duration::from_secs(30);

pub struct AppToolsHere {
    /// The workspace the window is on: its id, and its name.
    pub id: String,
    pub name: String,
    pub workspaces: Rc<Workspaces>,
    pub services: Arc<Services>,
    /// The add under way, given up where the person presses again.
    pub adding: Rc<RefCell<Option<Signal>>>,
    pub cx: AsyncApp,
}

/// What the runtime says of this computer's own, asked off the window's thread; none where it didn't.
async fn own(services: Arc<Services>, which: OwnTools, cx: &AsyncApp) -> Option<serde_json::Value> {
    (cx.background_executor())
        .spawn(async move { services.own_tools(which, SAYS_WITHIN) })
        .await
}

async fn servers_here(services: Arc<Services>, cx: &AsyncApp) -> Vec<NewServer> {
    let said = own(services, OwnTools::Servers, cx).await;
    said.and_then(|said| serde_json::from_value(said).ok())
        .unwrap_or_default()
}

/// Asks the person, in a dialog of the system's over the window: whether they said to add them.
async fn asked(names: &[&str], workspace: &str, cx: &mut AsyncApp) -> bool {
    let dialog = ask_dialog(names, workspace);
    // Cancel first, so Enter never says yes: the first button is the one it presses.
    let [add, cancel] = dialog.buttons;
    let mut buttons = [
        (ADD, PromptButton::new(add)),
        (dialog.cancel_id, PromptButton::cancel(cancel)),
    ];
    buttons.sort_by_key(|(at, _)| *at != dialog.default_id);
    let (ids, buttons): (Vec<_>, Vec<_>) = buttons.into_iter().unzip();
    let prompt = cx.update(|cx| {
        let window = cx
            .active_window()
            .or_else(|| cx.windows().first().copied())?;
        window
            .update(cx, |_, window, cx| {
                window.prompt(
                    PromptLevel::Info,
                    &dialog.message,
                    Some(&dialog.detail),
                    &buttons,
                    cx,
                )
            })
            .ok()
    });
    let Some(prompt) = prompt else { return false };
    (prompt.await.ok()).is_some_and(|pressed| ids.get(pressed) == Some(&ADD))
}

impl ToolsHere for AppToolsHere {
    fn servers(&self) -> BoxedLocal<Vec<ServerHere>> {
        let (services, cx) = (self.services.clone(), self.cx.clone());
        async move { shown_of(&servers_here(services, &cx).await) }.boxed_local()
    }

    fn add_servers(
        &self,
        names: Vec<String>,
        agents: Vec<SyncedAgent>,
    ) -> BoxedLocal<ServersAdded> {
        let (services, workspaces, mut cx) = (
            self.services.clone(),
            self.workspaces.clone(),
            self.cx.clone(),
        );
        let (id, name, adding) = (self.id.clone(), self.name.clone(), self.adding.clone());
        async move {
            let mut chosen = servers_here(services, &cx).await;
            chosen.retain(|server| names.contains(&server.name));
            if chosen.is_empty() || agents.is_empty() {
                return ServersAdded::default();
            }
            let called: Vec<&str> = chosen.iter().map(|server| server.name.as_str()).collect();
            if !asked(&called, &name, &mut cx).await {
                return ServersAdded {
                    cancelled: true,
                    failed: Vec::new(),
                };
            }
            let failed = |why| ServersAdded {
                cancelled: false,
                failed: vec![why],
            };
            let Some(workspace) = workspaces.workspace(&id) else {
                return failed(workspace_silent());
            };
            let signal = Signal::new();
            if let Some(earlier) = adding.replace(Some(signal.clone())) {
                earlier.abort_pressed_again();
            }
            let open = |_: Cancel| -> BoxedLocal<Result<Rc<dyn Adder>, String>> {
                let client = workspaces.connected(&id).and_then(|link| link.client());
                Box::pin(async move {
                    client
                        .map(|client| Rc::new(client) as Rc<dyn Adder>)
                        .ok_or_else(workspace_silent)
                })
            };
            let runtime = workspace.runtime().clone();
            // The connection gone, what waits on it won't be answered.
            let (gone, on, of) = (signal.clone(), Rc::downgrade(&workspaces), id.clone());
            let hears = workspaces.subscribe(move |id| {
                let open = |on: Rc<Workspaces>| on.connected(id).is_some_and(|link| link.is_open());
                if id == of && !on.upgrade().is_some_and(open) {
                    gone.abort();
                }
            });
            let failed = add_to(open, &runtime, &chosen, &agents, &signal, ADD_WITHIN).await;
            workspaces.unsubscribe(hears);
            ServersAdded {
                cancelled: false,
                failed,
            }
        }
        .boxed_local()
    }

    fn skills(&self) -> BoxedLocal<Vec<OwnSkill>> {
        let (services, cx) = (self.services.clone(), self.cx.clone());
        let log = services.clone();
        async move {
            let Some(said) = own(services, OwnTools::Skills, &cx).await else {
                return Vec::new();
            };
            own_skills_in(&said).unwrap_or_else(|| {
                let line =
                    "This computer’s skills came in a shape they never have: none are offered.";
                log.log().warn(line, &[]);
                Vec::new()
            })
        }
        .boxed_local()
    }
}
