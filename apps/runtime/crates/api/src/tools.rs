//! The person's MCP servers and tools, of the `tools` area (packages/runtime/src/api/tools.ts): which roles and projects
//! get each, a server's detail, checking, adding and removing. Syncing them across agents' own files, and a server's
//! sign-in.

use althar_agents::servers::SyncedAgent;
use althar_rt_place::agents::tools::AgentTools;
use althar_rt_place::agents::tools::sync::Way;
use althar_rt_place::tool_roles;
use althar_wire::generated::{
    AddServerPayload, AgentTools as Shown, CheckServersPayload, CheckSetupPayload,
    GetAgentToolsPayload, GetServerDetailPayload, PickToolWayPayload, PickToolWayPayloadKind,
    PickToolWayPayloadWay, RemoveServerPayload, ServerDetail, SetToolKeptOutPayload,
    SetToolRolesPayload, SetToolSyncPayload, SignInToolServerPayload, SyncedAgent as Named,
    UndoToolSyncPayload,
};
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::{Commanded, act};
use crate::errors::{act_failed, skill_act_failed};

fn tools<P>(asked: &Commanded<P>) -> &AgentTools {
    &asked.services.agents.tools
}

fn agent(named: Named) -> SyncedAgent {
    match named {
        Named::Claude => SyncedAgent::Claude,
        Named::Codex => SyncedAgent::Codex,
        Named::Opencode => SyncedAgent::OpenCode,
    }
}

/// `GetAgentTools`.
pub async fn get_agent_tools(
    (services, _, payload): Asked<GetAgentToolsPayload>,
) -> Answered<Shown> {
    let shown = services.agents.tools.shown(payload.project_id.as_deref());
    shown.await.map_err(act_failed("GetAgentTools"))
}

/// `GetServerDetail`.
pub async fn get_server_detail(
    (services, _, payload): Asked<GetServerDetailPayload>,
) -> Answered<ServerDetail> {
    let tools = &services.agents.tools;
    let detail = tools.server_detail(&payload.name, payload.repository.as_deref());
    detail.await.map_err(act_failed("GetServerDetail"))
}

/// `SetToolRoles`: a skill of Althar's store is on while any role gets it.
pub async fn set_tool_roles(asked: Commanded<SetToolRolesPayload>) -> Answered<()> {
    if asked.payload.kind == PickToolWayPayloadKind::Skill {
        let failed = skill_act_failed(asked.caller.rules.tag);
        let given = &asked.payload;
        let set = tools(&asked).set_skill_roles(
            asked.cause(),
            given.name.clone(),
            given.roles.clone(),
            (given.project_id.clone(), given.repository.clone().flatten()),
        );
        return set.await.map_err(failed);
    }
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let repository = given.repository.as_ref().and_then(Option::as_deref);
        let key = tool_roles::key(&given.name, repository);
        let project_id = given.project_id.as_deref();
        tool_roles::set_roles(writing, ("server", &key), &given.roles, project_id)
    })
    .await
}

/// `AddServer`.
pub async fn add_server(asked: Commanded<AddServerPayload>) -> Answered<()> {
    let agents = asked.payload.agents.iter().map(|named| agent(*named));
    let added = tools(&asked).add_server(asked.payload.server.clone(), agents.collect());
    added.await.map_err(asked.failed())
}

/// `RemoveServer`.
pub async fn remove_server(asked: Commanded<RemoveServerPayload>) -> Answered<()> {
    let removed = tools(&asked).remove_server(&asked.payload.name);
    removed.await.map_err(asked.failed())
}

/// `SetToolSync`.
pub async fn set_tool_sync(asked: Commanded<SetToolSyncPayload>) -> Answered<()> {
    let (tools, given) = (tools(&asked), &asked.payload);
    let set = match given.kind {
        PickToolWayPayloadKind::Server => tools.sync_servers(given.on, given.take_back).await,
        PickToolWayPayloadKind::Skill => tools.sync_skills(given.on, given.take_back).await,
    };
    set.map_err(asked.failed())
}

/// `CheckServers`: how the person's servers stand in their agents, kept for the tiles.
pub async fn check_servers(asked: Commanded<CheckServersPayload>) -> Answered<()> {
    tools(&asked).check_servers().await;
    Ok(())
}

/// `CheckSetup`: what of the person's own setup Claude Code and Codex load, in their words, kept for Settings. A round of
/// its own in the background, which this waits for.
pub async fn check_setup(asked: Commanded<CheckSetupPayload>) -> Answered<()> {
    tools(&asked).check_setup().await;
    Ok(())
}

/// `SetToolKeptOut`.
pub async fn set_tool_kept_out(asked: Commanded<SetToolKeptOutPayload>) -> Answered<()> {
    let (tools, given) = (tools(&asked), &asked.payload);
    let (agent, name) = (agent(given.agent), given.name.as_str());
    let set = match given.kind {
        PickToolWayPayloadKind::Server => tools.keep_server_out(agent, name, given.out).await,
        PickToolWayPayloadKind::Skill => tools.keep_skill_out(agent, name, given.out).await,
    };
    set.map_err(asked.failed())
}

/// `PickToolWay`.
pub async fn pick_tool_way(asked: Commanded<PickToolWayPayload>) -> Answered<()> {
    let (tools, given) = (tools(&asked), &asked.payload);
    let way = match given.way {
        PickToolWayPayloadWay::Claude => Way::Claude,
        PickToolWayPayloadWay::Codex => Way::Codex,
        PickToolWayPayloadWay::Opencode => Way::OpenCode,
        PickToolWayPayloadWay::Apart => Way::Apart,
    };
    let picked = match given.kind {
        PickToolWayPayloadKind::Server => tools.pick_server(&given.name, way).await,
        PickToolWayPayloadKind::Skill => tools.pick_skill(&given.name, way).await,
    };
    picked.map_err(asked.failed())
}

/// `UndoToolSync`.
pub async fn undo_tool_sync(asked: Commanded<UndoToolSyncPayload>) -> Answered<()> {
    let undone = tools(&asked).undo(&asked.payload.id);
    undone.await.map_err(asked.failed())
}

/// `SignInToolServer`: the agent's own sign-in to a server, in the person's terminal, where one can be opened here.
pub async fn sign_in_tool_server(asked: Commanded<SignInToolServerPayload>) -> Answered<()> {
    let given = &asked.payload;
    let line = tools(&asked).sign_in(agent(given.agent), &given.name);
    let line = line.await.map_err(asked.failed())?;
    if let (Some(line), Some(open)) = (line, &asked.services.open_terminal) {
        open(line).await;
    }
    Ok(())
}
