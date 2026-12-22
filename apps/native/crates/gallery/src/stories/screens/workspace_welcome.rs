//! `screens/WorkspaceWelcome`: a workspace's welcome, with no projects yet.

use althar_kit_screens::update_workspace::{
    WorkspaceInstalled, WorkspaceRelease, WorkspaceUpdateOffer, WorkspaceUpdateRun,
    WorkspaceUpdateStep,
};
use althar_kit_screens::workspace_welcome::{
    FoundThere, WorkspaceDoor, WorkspaceWelcome, WorkspaceWelcomeProps,
};
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};
use serde_json::Value;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/screens/WorkspaceWelcome/WorkspaceWelcome.tsx",
        "WorkspaceWelcome",
        workspace_welcome,
    );
}

fn said(of: &Value, name: &str) -> SharedString {
    of[name].as_str().unwrap_or_default().to_owned().into()
}

fn offer(given: &Value) -> Option<WorkspaceUpdateOffer> {
    given.as_object()?;
    let run = &given["run"];
    let busy = run["busy"].as_u64().unwrap_or(0) as u32;
    Some(WorkspaceUpdateOffer {
        command: said(given, "command"),
        installed: match given["installed"].as_str() {
            Some("custom") => WorkspaceInstalled::Custom,
            Some("unknown") => WorkspaceInstalled::Unknown,
            _ => WorkspaceInstalled::Known,
        },
        release: match given["release"].as_str() {
            Some("checking") => Some(WorkspaceRelease::Checking),
            Some("unreleased") => Some(WorkspaceRelease::Unreleased),
            _ => None,
        },
        run: match run["state"].as_str() {
            Some("idle") => Some(WorkspaceUpdateRun::Idle {
                busy,
                moves: run["moves"] == true,
            }),
            Some("confirm") => Some(WorkspaceUpdateRun::Confirm {
                from: said(run, "from"),
                to: said(run, "to"),
                busy,
            }),
            Some("running") => Some(WorkspaceUpdateRun::Running(match run["step"].as_str() {
                Some("restarting") => WorkspaceUpdateStep::Restarting,
                Some("reconnecting") => WorkspaceUpdateStep::Reconnecting,
                _ => WorkspaceUpdateStep::Getting,
            })),
            Some("failed") => Some(WorkspaceUpdateRun::Failed {
                problem: said(run, "problem"),
                offline: run["offline"] == true,
            }),
            _ => None,
        },
    })
}

fn workspace_welcome(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let whole = |name: &str| props.get::<Value>(name).unwrap_or_default();
    let found = match whole("found") {
        Value::Array(places) => FoundThere::At(
            (places.iter())
                .filter_map(|place| Some(place.as_str()?.to_owned().into()))
                .collect(),
        ),
        Value::String(_) => FoundThere::Failed,
        _ => FoundThere::Looking,
    };
    let given = WorkspaceWelcomeProps {
        name: props.text("name"),
        at: props.text("at"),
        machine: props.get("machine"),
        git: props.get("git"),
        needs: props.get("needs"),
        repositories: props.get("repositories").unwrap_or_default(),
        here: props.get("here").unwrap_or_default(),
        found,
        update: offer(&whole("update")),
        behind: offer(&whole("behind")),
        toured: whole("toured") == true,
    };
    let mut welcome = props.placed(WorkspaceWelcome::new(props.id(), given));
    macro_rules! wired {
        ($($on:ident $name:literal),+) => {
            $(if let Some(handler) = props.handler($name) {
                welcome = welcome.$on(move |_, _| handler.call(()));
            })+
        };
    }
    macro_rules! told {
        ($($on:ident $name:literal),+) => {
            $(if let Some(handler) = props.handler($name) {
                welcome = welcome.$on(move |said, _, _| handler.call((said.as_ref(),)));
            })+
        };
    }
    wired!(on_update "onUpdate", on_cancel_update "onCancelUpdate", on_check_again "onCheckAgain",
        on_toured "onToured");
    told!(on_sign_in "onSignIn", on_connect "onConnect", on_copy "onCopy", on_guide "onGuide");
    if let Some(handler) = props.handler("onDoor") {
        welcome = welcome.on_door(move |door, _, _| {
            let named = match door {
                WorkspaceDoor::Clone => "clone",
                WorkspaceDoor::Here => "here",
                WorkspaceDoor::Folder => "folder",
                WorkspaceDoor::Fresh => "fresh",
            };
            // And the door itself, an element on the web.
            handler.call((named, serde_json::json!({ "door": named })));
        });
    }
    welcome.into_any_element()
}
