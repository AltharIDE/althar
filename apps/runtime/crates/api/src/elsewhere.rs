//! Other tools' work, of the `projects` area (`LookElsewhere`, `BringIn`; packages/runtime/src/api/projects.ts): what they
//! left for a project's repositories, or for a folder's before it is a project, and what of it the person picked, brought in.

use althar_domain::OtherTool as Tool;
use althar_rt_place::elsewhere::conversations::Agent;
use althar_rt_place::elsewhere::look::{FoundConversation, FoundSetupItem, FoundWorktree};
use althar_rt_workflow::elsewhere::{BroughtIn as Came, Looked, Picked};
use althar_wire::generated::{
    BringInPayload, BroughtIn, BroughtInFailedItem, ConversationAgent, Elsewhere,
    ElsewhereConversation, ElsewhereSetup, ElsewhereWorktree, ElsewhereWorktreePullRequest,
    LookElsewherePayload, OtherTool,
};
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::{act_failed, read_failed};
use crate::plans::steps_of;

/// So many, as the wire has a number.
fn number(count: i64) -> althar_wire::wire::Float {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of files, commits or prompts"
    )]
    (count as f64).into()
}

fn tool_of(tool: Tool) -> OtherTool {
    match tool {
        Tool::Conductor => OtherTool::Conductor,
        Tool::Orca => OtherTool::Orca,
        Tool::TThreeCode => OtherTool::TThreeCode,
        Tool::Paradev => OtherTool::Paradev,
        Tool::Cursor => OtherTool::Cursor,
        Tool::Codex => OtherTool::Codex,
        Tool::ClaudeCode => OtherTool::ClaudeCode,
        Tool::Hand => OtherTool::Hand,
    }
}

fn shaped(looked: Looked) -> Elsewhere {
    let Looked {
        found,
        tasks,
        current,
    } = looked;
    let task_of = |key: &str| tasks.get(key).cloned();
    let ran_in = |key: &str| {
        let said = found.conversations.iter();
        let said = said.filter(|one| one.worktree.as_deref() == Some(key));
        said.map(|one| one.key.clone()).collect()
    };
    let worktree = |one: &FoundWorktree| ElsewhereWorktree {
        task_id: task_of(&one.key),
        conversations: ran_in(&one.key),
        key: one.key.clone(),
        tool: tool_of(one.tool),
        repository_id: one.binding_id.clone(),
        repository: one.repository.clone(),
        path: one.path.clone(),
        branch: one.branch.clone(),
        name: one.name.clone(),
        uncommitted: number(one.uncommitted),
        unpushed: one.unpushed.map(number),
        ahead: one.ahead.map(number),
        pull_request: (one.pull_request.as_ref()).map(|pull| ElsewhereWorktreePullRequest {
            number: number(pull.number),
            url: pull.url.clone(),
            extra: Default::default(),
        }),
        archived: one.archived,
        last_at: one.last_at.clone(),
        extra: Default::default(),
    };
    let setup = |one: &FoundSetupItem| ElsewhereSetup {
        current: current.contains(&one.key),
        key: one.key.clone(),
        tool: tool_of(one.setup.tool),
        repository_id: one.binding_id.clone(),
        repository: one.repository.clone(),
        file: one.setup.file.clone(),
        commands: one.setup.commands.clone(),
        copy: one.setup.copy.clone(),
        extra: Default::default(),
    };
    let conversation = |one: &FoundConversation| ElsewhereConversation {
        key: one.key.clone(),
        agent: match one.said.agent {
            Agent::ClaudeCode => ConversationAgent::ClaudeCode,
            Agent::Codex => ConversationAgent::Codex,
        },
        title: one.said.title.clone(),
        started_at: one.said.started_at.clone(),
        last_at: one.said.last_at.clone(),
        prompts: one.said.prompts.map(number),
        worktree: one.worktree.clone(),
        task_id: task_of(&one.key),
        extra: Default::default(),
    };
    Elsewhere {
        worktrees: found.worktrees.iter().map(worktree).collect(),
        setups: found.setups.iter().map(setup).collect(),
        conversations: found.conversations.iter().map(conversation).collect(),
        extra: Default::default(),
    }
}

/// `LookElsewhere`: of a project, or of a folder the person chose, before its project is made.
pub async fn look((services, _, payload): Asked<LookElsewherePayload>) -> Answered<Elsewhere> {
    const CALL: &str = "LookElsewhere";
    let elsewhere = &services.elsewhere;
    let looked = match payload.grant {
        Some(grant) => {
            let path = services.folders.grants.path(&grant).await;
            let path = path.map_err(read_failed(CALL))?;
            let looked = elsewhere.look_in(&path).await;
            looked.map_err(act_failed(CALL))?
        }
        None => {
            let project = payload.project_id.unwrap_or_default();
            elsewhere.look(&project).await.map_err(read_failed(CALL))?
        }
    };
    Ok(shaped(looked))
}

/// `BringIn`.
pub async fn bring_in(asked: Commanded<BringInPayload>) -> Answered<BroughtIn> {
    let (failed, cause) = (asked.failed(), asked.cause());
    let given = asked.payload;
    let picked = Picked {
        steps: steps_of(&given.steps),
        project_id: given.project_id,
        worktrees: given.worktrees,
        setups: given.setups,
        conversations: given.conversations,
    };
    let came = asked.services.elsewhere.bring_in(&cause, picked).await;
    let Came {
        tasks,
        asides,
        setups,
        histories,
        failed: missed,
    } = came.map_err(failed)?;
    let missed = missed.into_iter().map(|one| BroughtInFailedItem {
        key: one.key,
        why: one.why,
        extra: Default::default(),
    });
    Ok(BroughtIn {
        tasks,
        asides,
        setups: number(setups.into()),
        histories: number(histories.into()),
        failed: missed.collect(),
        extra: Default::default(),
    })
}
