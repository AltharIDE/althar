//! `setup/ServerTiles`: its stories' `Kept`, the section with a model behind it (switches, sign-ins and removals change
//! what shows), each opened server a `ServerSheet`, and Add a server opening the `AddServerDialog`.

use std::collections::BTreeMap;

use althar_kit_setup::tool_tiles::{
    AddServerDialog, ServerSheet, ServerStarter, ServerTileModel, ServerTiles, TOOL_ROLES,
    ToolAgentView, ToolFileState, ToolFileView, ToolHereState, ToolProjectView, ToolSignInState,
    ToolSyncModel,
};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Window, div,
};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.local("src/setup/ToolTiles/ServerTiles.stories.tsx", "Kept", kept);
}

fn quoted(words: &[&str]) -> Vec<String> {
    words.iter().map(|one| format!("\"{one}\"")).collect()
}

/// The lines a server takes in an agent's own file, as that agent writes them (`fixtures/setup/tools.ts`' `linesFor`).
fn lines_for(agent: &str, name: &str, runs: &str) -> Vec<SharedString> {
    let address = runs.starts_with("http");
    let mut parts = runs.split(' ');
    let command = parts.next().unwrap_or("");
    let args: Vec<&str> = parts.collect();
    let lines: Vec<String> = match (agent, address) {
        ("codex", true) => vec![format!("[mcp_servers.{name}]"), format!("url = \"{runs}\"")],
        ("codex", false) => vec![
            format!("[mcp_servers.{name}]"),
            format!("command = \"{command}\""),
            format!("args = [{}]", quoted(&args).join(", ")),
        ],
        ("opencode", true) => vec![
            format!("\"{name}\": {{"),
            "  \"type\": \"remote\",".into(),
            format!("  \"url\": \"{runs}\""),
            "}".into(),
        ],
        ("opencode", false) => {
            let mut whole = vec![command];
            whole.extend(&args);
            vec![
                format!("\"{name}\": {{"),
                "  \"type\": \"local\",".into(),
                format!("  \"command\": [{}]", quoted(&whole).join(", ")),
                "}".into(),
            ]
        }
        (_, true) => vec![
            format!("\"{name}\": {{"),
            "  \"type\": \"http\",".into(),
            format!("  \"url\": \"{runs}\""),
            "}".into(),
        ],
        (_, false) => vec![
            format!("\"{name}\": {{"),
            format!("  \"command\": \"{command}\","),
            format!("  \"args\": [{}]", quoted(&args).join(", ")),
            "}".into(),
        ],
    };
    lines.into_iter().map(Into::into).collect()
}

/// Each agent's file as it keeps a server, from where it stands in each (`filesOf`).
fn files_of(one: &ServerTileModel, agents: &[ToolAgentView]) -> Vec<ToolFileView> {
    if one.repository.is_some() {
        return vec![ToolFileView {
            agent: "repository".into(),
            r#where: ".mcp.json".into(),
            state: ToolFileState::Yours,
            lines: lines_for("claude", &one.name, &one.runs),
            why: None,
            sign_in: ToolSignInState::None,
        }];
    }
    agents
        .iter()
        .map(|agent| {
            let state = match one
                .here
                .get(&agent.id)
                .copied()
                .unwrap_or(ToolHereState::Missing)
            {
                ToolHereState::In => ToolFileState::Yours,
                ToolHereState::Added => ToolFileState::Copied,
                ToolHereState::Differs => ToolFileState::Differs,
                ToolHereState::Out => ToolFileState::Out,
                ToolHereState::Missing => ToolFileState::Missing,
                ToolHereState::Cant => ToolFileState::Cant,
            };
            let runs: &str = match (state, one.name.as_ref()) {
                (ToolFileState::Differs, "github") => {
                    "docker run -i --rm ghcr.io/github/github-mcp-server"
                }
                _ => &one.runs,
            };
            ToolFileView {
                agent: agent.id.clone(),
                r#where: agent.file.clone(),
                state,
                lines: match state {
                    ToolFileState::Missing | ToolFileState::Cant => Vec::new(),
                    _ => lines_for(&agent.id, &one.name, runs),
                },
                why: match (state, one.name.as_ref()) {
                    (ToolFileState::Cant, "sentry") => {
                        Some("Codex doesn’t run servers over SSE.".into())
                    }
                    (ToolFileState::Cant, "docker") => {
                        Some("OpenCode can’t run the Docker gateway.".into())
                    }
                    _ => None,
                },
                sign_in: one
                    .sign_in
                    .get(&agent.id)
                    .copied()
                    .unwrap_or(ToolSignInState::Unknown),
            }
        })
        .collect()
}

/// How many tools each offers, where Althar's own check could count them (`TOOL_COUNTS`).
fn tool_count(id: &str) -> Option<u32> {
    match id {
        "github" => Some(41),
        "linear" => Some(23),
        "figma" => Some(9),
        "sentry" => Some(14),
        "context7" => Some(2),
        "playwright" | "p1:site-browser" => Some(22),
        _ => None,
    }
}

type Servers = Entity<Vec<ServerTileModel>>;
/// The way back from a tile's sheet.
type Back = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// Changes one server of the model.
fn change(servers: &Servers, id: &str, cx: &mut App, to: impl FnOnce(&mut ServerTileModel)) {
    servers.update(cx, |servers, cx| {
        if let Some(one) = servers.iter_mut().find(|one| one.id.as_ref() == id) {
            to(one);
        }
        cx.notify();
    });
}

/// `Kept`: the section with a model behind it.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let agents: Vec<ToolAgentView> = props.get("agents").unwrap_or_default();
    let projects: Vec<ToolProjectView> = props.get("projects").unwrap_or_default();
    let given: Vec<ServerTileModel> = props.get("servers").unwrap_or_default();
    let given_sync: ToolSyncModel = props.get("sync").expect("a ServerTiles is given its sync");
    let servers: Servers = window.use_keyed_state((id.clone(), "servers"), cx, |_, _| given);
    let sync = window.use_keyed_state((id.clone(), "sync"), cx, |_, _| given_sync);
    let adding = window.use_keyed_state((id.clone(), "adding"), cx, |_, _| {
        None::<Option<ServerStarter>>
    });
    let (now_servers, now_sync, now_adding) = (
        servers.read(cx).clone(),
        sync.read(cx).clone(),
        adding.read(cx).clone(),
    );

    let sheet = {
        let (servers, agents, projects, id) = (
            servers.clone(),
            agents.clone(),
            projects.clone(),
            id.clone(),
        );
        let sync_on = now_sync.on;
        move |server: &ServerTileModel, back: Back| {
            let key: SharedString = server.id.clone();
            let files = files_of(server, &agents);
            let (on_roles, on_project, on_keep_out, on_use_way, on_sign_in, on_remove) = (
                servers.clone(),
                servers.clone(),
                servers.clone(),
                servers.clone(),
                servers.clone(),
                servers.clone(),
            );
            let keys = (
                key.clone(),
                key.clone(),
                key.clone(),
                key.clone(),
                key.clone(),
                key.clone(),
            );
            ServerSheet::new(
                (id.clone(), "sheet"),
                server.clone(),
                agents.clone(),
                projects.clone(),
                sync_on,
                Some(files),
            )
            .tools(tool_count(&server.id))
            .on_back(move |window, cx| back(window, cx))
            .on_roles(move |roles, _, cx| {
                change(&on_roles, &keys.0, cx, |one| one.roles = roles);
            })
            .on_project(move |project, on, _, cx| {
                change(&on_project, &keys.1, cx, |one| {
                    one.off_in.retain(|id| id != project);
                    if !on {
                        one.off_in.push(project.clone());
                    }
                });
            })
            .on_keep_out(move |agent, out, _, cx| {
                change(&on_keep_out, &keys.2, cx, |one| {
                    one.here.insert(
                        agent.clone(),
                        if out {
                            ToolHereState::Out
                        } else {
                            ToolHereState::Added
                        },
                    );
                });
            })
            .on_use_way(move |agent, _, cx| {
                change(&on_use_way, &keys.3, cx, |one| {
                    for (id, state) in one.here.iter_mut() {
                        *state = if id == agent {
                            ToolHereState::In
                        } else {
                            ToolHereState::Added
                        };
                    }
                });
            })
            .on_sign_in(move |agent, _, cx| {
                change(&on_sign_in, &keys.4, cx, |one| {
                    one.failed = None;
                    one.sign_in.insert(agent.clone(), ToolSignInState::Yes);
                });
            })
            .on_remove(move |_, cx| {
                let key = keys.5.clone();
                on_remove.update(cx, |servers, cx| {
                    servers.retain(|one| one.id != key);
                    cx.notify();
                });
            })
            .into_any_element()
        }
    };

    let mut tiles = ServerTiles::new(
        (id.clone(), "tiles"),
        now_servers.clone(),
        agents.clone(),
        projects,
        now_sync.clone(),
    )
    .loading(props.bool("loading"))
    .error(props.get::<SharedString>("error"))
    .default_open(props.get::<SharedString>("defaultOpen"))
    .sheet(sheet);
    if let Some(on) = props.handler("onRetry") {
        tiles = tiles.on_retry(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenChange") {
        tiles = tiles.on_open_change(move |open, _, _| on.call((open.map(|id| id.to_string()),)));
    }
    {
        let (on, servers) = (props.handler("onRoles"), servers.clone());
        tiles = tiles.on_roles(move |server, roles, _, cx| {
            if let Some(on) = &on {
                on.call((
                    serde_json::json!({ "id": server.id, "name": server.name }),
                    roles.iter().map(|role| role.name()).collect::<Vec<_>>(),
                ));
            }
            change(&servers, &server.id, cx, |one| one.roles = roles);
        });
    }
    {
        let (on, sync) = (props.handler("onSync"), sync.clone());
        tiles = tiles.on_sync(move |on_now, take_back, _, cx| {
            if let Some(on) = &on {
                on.call((on_now, take_back));
            }
            sync.update(cx, |sync, cx| {
                sync.on = on_now;
                cx.notify();
            });
        });
    }
    {
        let (on, sync) = (props.handler("onUndo"), sync.clone());
        tiles = tiles.on_undo(move |id, _, cx| {
            if let Some(on) = &on {
                on.call((id.to_string(),));
            }
            sync.update(cx, |sync, cx| {
                for one in sync.changes.iter_mut().flatten() {
                    if one.id.as_ref() == id {
                        one.undone = true;
                    }
                }
                cx.notify();
            });
        });
    }
    {
        let (on, adding) = (props.handler("onAdd"), adding.clone());
        tiles = tiles.on_add(move |start, _, cx| {
            if let Some(on) = &on {
                on.call((start
                    .map(|start| serde_json::json!({ "name": start.name, "runs": start.runs })),));
            }
            let start = start.cloned();
            adding.update(cx, |adding, cx| {
                *adding = Some(start);
                cx.notify();
            });
        });
    }

    let dialog = now_adding.map(|start| {
        let (close, add_to) = (adding.clone(), servers.clone());
        let adding_done = adding.clone();
        AddServerDialog::new(
            (id.clone(), "add"),
            now_sync.on,
            agents.clone(),
            move |_, cx| {
                close.update(cx, |adding, cx| {
                    *adding = None;
                    cx.notify();
                });
            },
        )
        .start(start)
        .taken(now_servers.iter().map(|one| one.name.clone()).collect())
        .on_add(move |server, _, _, cx| {
            let runs: SharedString = match &server.url {
                Some(url) => url.clone(),
                None => {
                    let mut whole: Vec<String> =
                        vec![server.command.clone().unwrap_or_default().to_string()];
                    whole.extend(server.args.iter().flatten().map(|one| one.to_string()));
                    whole.join(" ").into()
                }
            };
            let here: BTreeMap<SharedString, ToolHereState> = [
                ("claude", ToolHereState::In),
                ("codex", ToolHereState::Added),
                ("opencode", ToolHereState::Added),
            ]
            .into_iter()
            .map(|(agent, state)| (SharedString::from(agent), state))
            .collect();
            let sign_in: BTreeMap<SharedString, ToolSignInState> = ["claude", "codex", "opencode"]
                .into_iter()
                .map(|agent| (SharedString::from(agent), ToolSignInState::None))
                .collect();
            let added = ServerTileModel {
                id: server.name.clone(),
                name: server.name.clone(),
                brand: None,
                runs,
                roles: TOOL_ROLES.to_vec(),
                off_in: Vec::new(),
                repository: None,
                here,
                sign_in,
                failed: None,
            };
            add_to.update(cx, |servers, cx| {
                servers.push(added);
                cx.notify();
            });
            adding_done.update(cx, |adding, cx| {
                *adding = None;
                cx.notify();
            });
        })
    });
    match dialog {
        None => tiles.into_any_element(),
        Some(dialog) => div().child(tiles).child(dialog).into_any_element(),
    }
}
