//! How an agent is drawn: its mark, and its words (the renderer's `shared/models/agents.ts`). Who works is named by
//! model, from the agent's own list (see `catalog` and `model_names`).

use althar_contract::{
    AgentStatus, AgentStatusWay, HeldForConnection, HeldForExternal, Queued, SignIn,
};
use althar_words::words;

use super::catalog::Brand;
use crate::shared::words::device;

/// A quiet wait names the condition and when it will next be checked, without an idle work clock.
pub fn external_wait_words(wait: &HeldForExternal, clock: impl Fn(&str) -> String) -> String {
    words().app.conversation.agents.external_wait(
        &wait.reason,
        wait.last_check.as_deref().map(&clock).as_deref(),
        &clock(&wait.next_check),
        wait.error.as_deref(),
    )
}

/// Whether the person can pick the agent for work: it is installed here, and not signed out (one that doesn't say is let
/// through).
pub fn can_pick(agent: &AgentStatus) -> bool {
    agent.installed && agent.sign_in != SignIn::SignedOut
}

pub fn brand_of(agent_id: &str) -> Option<Brand> {
    Some(match agent_id {
        "claude-code" => Brand::Anthropic,
        "codex" => Brand::OpenAI,
        "opencode" => Brand::OpenCode,
        "copilot" | "copilot-direct" => Brand::GitHubCopilot,
        "junie" => Brand::Junie,
        "grok" => Brand::XAI,
        "kimi" => Brand::Moonshot,
        "mistral-vibe" => Brand::Mistral,
        "qwen-code" => Brand::Alibaba,
        "antigravity" => Brand::Antigravity,
        _ => return None,
    })
}

/// The work a step held for a usage limit stopped, as a card and the task's header say it: what waits.
fn held_work(step: Option<Option<&str>>) -> &'static str {
    match step {
        None => "alone",
        Some(Some("review")) => "review",
        Some(Some("settle")) => "settle",
        Some(_) => "work",
    }
}

/// What a step held for a usage limit waits for: the agent that ran out, and when it is back; with the step, what waits
/// too, where there is room for it, as in the task's header. A card says Paused and shows its step already. Held before it
/// ran out (`left`, a new step steered clear of an agent nearly out), it says it waits for the agent, which isn't out yet.
///
/// `step` is `None` where the step isn't said, `Some(None)` where it is said to be none.
pub fn waits_words(agent: &str, at: &str, step: Option<Option<&str>>, left: Option<f64>) -> String {
    let said = &words().app.conversation.agents;
    let work = held_work(step);
    if left.is_some_and(|left| left > 0.0) {
        let waits = &said.waits_for;
        match work {
            "alone" => waits.alone(agent, at),
            "review" => waits.review(agent, at),
            "settle" => waits.settle(agent, at),
            _ => waits.work(agent, at),
        }
    } else {
        let out = &said.out_of_usage;
        match work {
            "alone" => out.alone(agent, at),
            "review" => out.review(agent, at),
            "settle" => out.settle(agent, at),
            _ => out.work(agent, at),
        }
    }
}

/// What a step held for the connection waits for (ADR-060): the connection, while the computer is offline or its service
/// out of reach; else the try again at its service, which failed, and when. `at` says a time as the window does.
pub fn reconnects_words(held: &HeldForConnection, at: impl Fn(&str) -> String) -> String {
    let said = &words().app.conversation.agents;
    // Waiting on what stops its agent on this computer, as another task's card says it (DEV-285): never the provider's failure.
    if let Some(local) = &held.local {
        return said.cant_start(&local.replace('`', ""));
    }
    match &held.next {
        Some(next) if !held.offline => said.trying_again(&held.service, &at(next)),
        _ => said.waiting_for_connection.to_owned(),
    }
}

/// What work waiting for a free agent waits for (ADR-032): every agent this computer runs at once is busy, as the load
/// peek counts them. More busy than that, by what the person started or after they lowered the number, says how many are
/// busy and how many run at a time. Held back while memory or the CPU lets fewer work than the number, it says so and
/// until when: a count of busy agents under the number would read as room to spare.
pub fn queued_words(queued: &Queued) -> String {
    let said = &words().app.conversation.agents;
    if let Some(worker) = &queued.worker {
        return worker_wait_words(worker, Some((queued.busy, queued.at_once)));
    }
    match &queued.held {
        None => said.queued(queued.busy as f64, queued.at_once as f64),
        Some(held) => held_back_words(held.as_str()),
    }
}

/// A task held back by memory or the CPU, as Up next and the task say it: “Held back until memory frees up”.
fn held_back_words(why: &str) -> String {
    words().kit.chrome.load.held_back(why)
}

/// Until when fewer may work: “until memory frees up”.
fn frees_up_words(why: &str) -> String {
    words().kit.chrome.load.frees_up(why)
}

/// Work placed on one of the workspace's workers waits for that worker, and for nothing of this computer's: only while it
/// is at its own number, as many at work there as it runs at once (an older release runs one). Said with how busy it is
/// against that number: Waits for build-box · 3 of 3 at work.
pub fn worker_wait_words(worker: &str, load: Option<(i64, i64)>) -> String {
    let said = &words().app.conversation.agents;
    match load {
        None => said.waits_for_worker(worker),
        Some((busy, at_once)) => said.waits_for_busy_worker(worker, busy as f64, at_once as f64),
    }
}

/// Why a task is held back, at length, for a hover: This Mac lets 1 agent work at a time, of your 4, until memory frees
/// up. `where` is this computer's name, as a title, unless another is given.
pub fn held_why_words(queued: &Queued, r#where: Option<&str>) -> Option<String> {
    let held = queued.held.as_ref()?;
    Some(words().app.conversation.agents.held_why(
        r#where.unwrap_or(device().This),
        queued.at_once as f64,
        queued.configured.map(|configured| configured as f64),
        &frees_up_words(held.as_str()),
    ))
}

/// How many may work for now, of the person's number, as Up next says it over what is held back: 1 of 4 at a time.
pub fn at_once_words(queued: &Queued) -> String {
    let said = &words().app.conversation.agents;
    match queued.configured {
        None => said.at_once(queued.at_once as f64),
        Some(configured) => said.at_once_of(queued.at_once as f64, configured as f64),
    }
}

/// Where a task waiting for a free agent stands in its project's line: Next in line, 2nd in line.
pub fn in_line_words(place: f64) -> String {
    words().app.conversation.agents.in_line(place)
}

/// Where a task waiting for a free agent stands in its project's line, as the chip over its composer says it: First in
/// Up next, 2nd in Up next.
pub fn up_next_words(place: f64) -> String {
    words().app.conversation.agents.up_next(place)
}

/// How busy this computer's agents are, as work that waits for one says it: a count, never the tasks.
pub fn busy_words(queued: &Queued) -> String {
    match &queued.worker {
        Some(worker) => worker_wait_words(worker, Some((queued.busy, queued.at_once))),
        None => words()
            .app
            .conversation
            .agents
            .busy(queued.busy as f64, queued.at_once as f64),
    }
}

/// Which tasks hold the agents, for a hover or a click on the wait line, a task kept only by what it left running with
/// what that is, as the chip over a composer says it (DEV-323): Fix checkout: bun run dev left running. None where Althar
/// doesn't know.
pub fn holders_words(queued: &Queued) -> Option<String> {
    struct Task<'a> {
        title: &'a str,
        count: u32,
        left: Option<Vec<&'a str>>,
    }
    let said = &words().app.conversation.agents;
    // In the order each task first holds one: a map that keeps its insertion order.
    let mut tasks: Vec<(&str, Task<'_>)> = Vec::new();
    for holder in queued.holders.iter().flatten() {
        let left = holder.kept.then(|| {
            holder
                .running
                .iter()
                .map(|command| {
                    command
                        .name
                        .as_deref()
                        .or(command.label.as_deref())
                        .unwrap_or(&command.command)
                })
                .collect::<Vec<_>>()
        });
        match tasks.iter_mut().find(|(id, _)| *id == holder.task_id) {
            None => tasks.push((
                &holder.task_id,
                Task {
                    title: &holder.title,
                    count: 1,
                    left,
                },
            )),
            Some((_, task)) => task.count += 1,
        }
    }
    let names: Vec<String> = tasks
        .iter()
        .map(|(_, task)| match &task.left {
            Some(left) => said.left_running(task.title, left),
            None if task.count > 1 => said.holding(task.title, f64::from(task.count)),
            None => task.title.to_owned(),
        })
        .collect();
    (!names.is_empty()).then(|| names.join("\n"))
}

/// How many of a project's tasks wait, where they wait for different things: 2 waiting.
pub fn queued_count_words(n: f64) -> String {
    words().app.conversation.agents.queued_count(n)
}

/// The same, short, for a project's tasks on the home, which is this computer's anyway: how many wait, and for what, in
/// the line under the project's name.
pub fn queued_of_words(n: f64, queued: &Queued) -> String {
    let of = &words().app.conversation.agents.queued_of;
    match (&queued.worker, &queued.held) {
        (Some(worker), _) => of.for_worker(n, worker),
        (None, Some(held)) => of.held_back(n, &frees_up_words(held.as_str())),
        (None, None) => of.busy(n, queued.busy as f64, queued.at_once as f64),
    }
}

/// What an agent signs in to in the browser, as the window names it: the plan, and the site that asks.
pub fn sign_in_words_of(agent_id: &str) -> (&'static str, &'static str) {
    match agent_id {
        "claude-code" => ("Claude", "claude.ai"),
        "codex" => ("ChatGPT", "chatgpt.com"),
        "copilot-direct" => ("GitHub", "github.com"),
        "antigravity" => ("Google", "accounts.google.com"),
        _ => {
            let said = &words().app.conversation.agents;
            (said.sign_in_account, said.sign_in_page)
        }
    }
}

/// What an agent's maker puts on signing in from an app such as Althar, said before the person signs in (ADR-050).
pub fn sign_in_caution_of(agent_id: &str) -> Option<&'static str> {
    (agent_id == "antigravity").then(|| words().app.conversation.agents.antigravity_caution)
}

/// The agents whose sign-in in the browser comes back as a code to paste (Claude Code's page shows one), rather than to a
/// port on the computer the agent runs on: from a window on another computer's workspace, only theirs can finish in this
/// one's browser. The rest sign in there by a one-time code, where they have one, or in a terminal on the workspace.
fn pastes_back(agent_id: &str) -> bool {
    agent_id == "claude-code"
}

/// The ways an agent signs in from this window: on another computer's workspace, a browser way only where it comes back
/// as a code.
pub fn ways_from(agent: &AgentStatus, remote: bool) -> Vec<AgentStatusWay> {
    agent
        .ways
        .iter()
        .filter(|way| !remote || **way != AgentStatusWay::Browser || pastes_back(&agent.id))
        .copied()
        .collect()
}

/// Who makes an agent, as Settings says it under its name; none for one that runs anyone's models.
fn maker_of(agent_id: &str) -> Option<&'static str> {
    Some(match agent_id {
        "copilot-direct" => "Althar",
        "claude-code" => "Anthropic",
        "codex" => "OpenAI",
        "grok" => "xAI",
        "kimi" => "Moonshot AI",
        "mistral-vibe" => "Mistral AI",
        "antigravity" => "Google",
        _ => return None,
    })
}

/// A download of one version from its maker.
// kit: setup/PinnedDownload once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedDownload {
    pub from: String,
    pub version: String,
}

/// A download of one version from its maker (Antigravity's server, from Google), rather than a latest release on GitHub:
/// who from, and which.
pub fn pinned_of(agent: &AgentStatus) -> Option<PinnedDownload> {
    let version = agent.download.as_ref()?.pinned.clone()?;
    Some(PinnedDownload {
        from: maker_of(&agent.id).map_or_else(|| agent.name.clone(), str::to_owned),
        version,
    })
}

/// What Settings says under an agent's name: who makes it, and its version, where known.
pub fn agent_line_of(agent_id: &str, version: Option<&str>) -> Option<String> {
    let line = [maker_of(agent_id), version]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    (!line.is_empty()).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_said_by_its_maker_and_version() {
        assert_eq!(
            agent_line_of("claude-code", Some("2.1.263")).as_deref(),
            Some("Anthropic · 2.1.263")
        );
        assert_eq!(agent_line_of("opencode", None), None);
        assert_eq!(
            agent_line_of("opencode", Some("1.0")).as_deref(),
            Some("1.0")
        );
    }

    #[test]
    fn work_held_for_a_limit_says_what_waits() {
        assert_eq!(held_work(None), "alone");
        assert_eq!(held_work(Some(Some("review"))), "review");
        assert_eq!(held_work(Some(Some("build"))), "work");
        assert_eq!(held_work(Some(None)), "work");
    }

    #[test]
    fn what_the_agent_signs_in_to_is_its_plan_and_site() {
        assert_eq!(sign_in_words_of("codex"), ("ChatGPT", "chatgpt.com"));
        assert_eq!(sign_in_caution_of("codex"), None);
        assert!(sign_in_caution_of("antigravity").is_some());
    }
}
