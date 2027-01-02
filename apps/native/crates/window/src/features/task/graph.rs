//! A task's Graph face, from its thread's snapshot (the renderer's `features/task/graph/graph.ts`): the runtime's rounds of
//! work and their steps (`task.graph`), each step with what it came to from its report, and the calls waiting on it from
//! the snapshot's attention. A lane for each agent and model that worked on it, the lead's first, and Althar's last; a
//! marker for each round, saying who started it.

use std::collections::{BTreeMap, HashMap};

use althar_contract::{
    AttentionRequest, AttentionRequestKind, ChangeSummaryState, GraphRound, GraphRoundHelperState,
    GraphStep, GraphStepHold, GraphStepState, HomeEventStepResultStep as StepKey, StepResultItem,
    ThreadItem, ThreadSnapshot,
};
use althar_words::words;

use super::opening::REQUEST;
use super::standing::calls_of as attention_of;
use crate::shared::models::catalog::ModelInfo;
use crate::shared::words::running;

/// A round's gap before it worth saying, in minutes: under five, it carried straight on.
const GAP: i64 = 5;

/// Althar's own lane.
const ALTHAR: &str = "althar";

/// Where a step stands on the face.
// kit: foundations/GraphNodeState, by the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeState {
    Done,
    Now,
    Next,
    Added,
    Stopped,
    Waiting,
    Held,
    Proposed,
}

impl NodeState {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeState::Done => "done",
            NodeState::Now => "now",
            NodeState::Next => "next",
            NodeState::Added => "added",
            NodeState::Stopped => "stopped",
            NodeState::Waiting => "waiting",
            NodeState::Held => "held",
            NodeState::Proposed => "proposed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub id: String,
    /// The model that works in it; none for Althar's own.
    pub model: Option<ModelInfo>,
    pub lead: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub id: String,
    pub by: &'static str,
    pub after: Option<String>,
    pub said: String,
    pub changed: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub id: String,
    pub lane: String,
    pub round: String,
    pub label: String,
    pub state: NodeState,
    pub corner: Option<String>,
    pub outcome: Option<String>,
    pub warn: bool,
}

/// What the face knows of a step beyond its card.
#[derive(Clone, Debug)]
pub struct Facts {
    pub step: GraphStep,
    pub report: Option<StepResultItem>,
    /// For a settling, how many the review it settled found, in its own round.
    pub reviewed: Option<usize>,
    pub calls: Vec<AttentionRequest>,
    pub state: NodeState,
}

#[derive(Clone, Debug)]
pub struct TaskGraph {
    pub lanes: Vec<Lane>,
    pub rounds: Vec<Marker>,
    pub steps: Vec<Step>,
    pub facts: HashMap<String, Facts>,
    /// Where each round's marker goes in the conversation, by the item's id: what started a follow-up, the request the
    /// thread opens with for the plan's ([`REQUEST`]), else its first report. Absent: the conversation as it is.
    pub said_at: BTreeMap<String, String>,
}

impl TaskGraph {
    /// The report of a review that found something and waits on nothing: its card opens on what it found, in the code.
    pub fn findings(&self, id: &str) -> Option<String> {
        let facts = self.facts.get(id)?;
        let report = facts.report.as_ref()?;
        (facts.step.key == StepKey::Review
            && facts.calls.is_empty()
            && !report.content.findings.is_empty())
        .then(|| report.id.clone())
    }
}

fn minutes_between(from: &str, to: &str) -> Option<i64> {
    let at = |iso: &str| iso.parse::<jiff::Timestamp>().ok();
    let ms = at(to)?.as_millisecond() - at(from)?.as_millisecond();
    Some((ms as f64 / 60_000.0).round() as i64)
}

/// Its report: the step's kind and how-manyth, in its round's span.
fn report_of<'a>(
    reports: &[&'a StepResultItem],
    key: StepKey,
    iteration: i64,
    round: &GraphRound,
    next: Option<&GraphRound>,
) -> Option<&'a StepResultItem> {
    reports.iter().rev().copied().find(|item| {
        item.content.step == key
            && item.content.round.get() == iteration as f64
            && item.created_at >= round.created_at
            && next.is_none_or(|next| item.created_at < next.created_at)
    })
}

fn state_of(step: &GraphStep) -> NodeState {
    match step.state {
        GraphStepState::Done => NodeState::Done,
        GraphStepState::Running => NodeState::Now,
        GraphStepState::Waiting => NodeState::Waiting,
        GraphStepState::Held => NodeState::Held,
        GraphStepState::Failed | GraphStepState::Cancelled => NodeState::Stopped,
        GraphStepState::Next if step.added => NodeState::Added,
        GraphStepState::Next => NodeState::Next,
    }
}

fn label_of(step: &GraphStep, round: &GraphRound) -> String {
    let (steps, text) = (&words().app.shared.steps, &words().app.task.graph);
    match step.key {
        StepKey::Implement if round.follow_up => steps.follow_up.to_owned(),
        StepKey::Implement => steps.label.implement.to_owned(),
        StepKey::Review => text.review((step.iteration + 1) as f64),
        StepKey::Settle => text.label.settle.to_owned(),
        StepKey::Publish => text.label.publish.to_owned(),
    }
}

/// What it came to: a review's verdict, how many findings a settling settled, the pull request it opened; and whether it
/// is one to look at.
fn outcome_of(snapshot: &ThreadSnapshot, facts: &Facts) -> (Option<String>, bool) {
    let text = &words().app.task.graph.outcome;
    if let Some(waiting) = facts.calls.first() {
        let said = match waiting.kind {
            AttentionRequestKind::Permission => text.permission,
            AttentionRequestKind::Question => text.question,
            _ => text.stuck,
        };
        return (Some(said.to_owned()), false);
    }
    let Some(report) = &facts.report else {
        return (None, false);
    };
    let content = &report.content;
    let found = content.findings.len() as f64;
    match facts.step.key {
        StepKey::Review => {
            let changes = content
                .verdict
                .as_ref()
                .is_some_and(|verdict| verdict.as_str() == "changes_requested");
            if changes {
                (Some(text.findings(found)), true)
            } else {
                (Some(text.passed(found)), false)
            }
        }
        StepKey::Settle => (
            facts.reviewed.map(|count| text.settled(count as f64)),
            false,
        ),
        StepKey::Publish => {
            let said = content.change.as_ref().map(|change| {
                let now = snapshot
                    .task
                    .changes
                    .iter()
                    .find(|one| one.url == change.url)
                    .unwrap_or(change);
                text.change(
                    now.draft,
                    &format!("{}{}", change.prefix, change.number.get()),
                    now.state == ChangeSummaryState::Merged,
                )
            });
            (said, false)
        }
        StepKey::Implement => (None, false),
    }
}

fn corner_of(
    step: &GraphStep,
    state: NodeState,
    calls: &[AttentionRequest],
    now: &str,
) -> Option<String> {
    let text = &words().app.task.graph.corner;
    let said = match state {
        NodeState::Done | NodeState::Stopped => {
            return Some(running(
                step.started_at.as_deref()?,
                step.ended_at.as_deref()?,
            ));
        }
        NodeState::Now => return Some(running(step.started_at.as_deref()?, now)),
        NodeState::Waiting => {
            if calls
                .iter()
                .any(|call| call.kind == AttentionRequestKind::Stuck)
            {
                text.stuck
            } else {
                text.asks
            }
        }
        NodeState::Held if step.hold == Some(GraphStepHold::UsageLimit) => text.limit,
        NodeState::Held => text.held,
        NodeState::Proposed => text.proposed,
        NodeState::Added => text.added,
        NodeState::Next => text.next,
    };
    Some(said.to_owned())
}

/// Who a step is, as its lane knows it: Althar's own, or an agent on a model.
fn who_key(step: &GraphStep) -> String {
    match &step.agent_id {
        None => ALTHAR.to_owned(),
        Some(agent) => format!("{agent}|{}", step.model.as_deref().unwrap_or_default()),
    }
}

/// Names a model by its agent and its own id.
pub type Named<'a> = &'a dyn Fn(&str, Option<&str>) -> ModelInfo;

fn lane(id: &str, of: &str, lead: bool, named: Named<'_>) -> Lane {
    let (agent, model) = of.split_once('|').unwrap_or((of, ""));
    Lane {
        id: id.to_owned(),
        model: Some(named(agent, Some(model).filter(|model| !model.is_empty()))),
        lead,
    }
}

/// Its lanes, in the order their agents first worked on it, the lead's first and Althar's last; and each step's. A step
/// its plan names an agent's default model for (one to come) goes in the lane that agent last worked in, so its default
/// isn't a lane of its own.
fn lanes_of(
    snapshot: &ThreadSnapshot,
    rounds: &[GraphRound],
    named: Named<'_>,
) -> (Vec<Lane>, HashMap<String, String>) {
    let mut keys: Vec<String> = Vec::new();
    let mut lane_of = HashMap::new();
    for step in rounds.iter().flat_map(|round| &round.steps) {
        let theirs = step
            .agent_id
            .as_ref()
            .filter(|_| step.model.is_none())
            .and_then(|agent| {
                let own = format!("{agent}|");
                keys.iter().rev().find(|key| key.starts_with(&own)).cloned()
            });
        let key = theirs.unwrap_or_else(|| who_key(step));
        lane_of.insert(step.id.clone(), key.clone());
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let is_lead = |key: &str| {
        snapshot.task.lead.as_ref().is_some_and(|lead| {
            key.split_once('|').is_some_and(|(agent, model)| {
                agent == lead.agent_id && lead.model.as_deref().is_none_or(|own| own == model)
            })
        })
    };
    let (leads, rest): (Vec<String>, Vec<String>) = keys.into_iter().partition(|key| is_lead(key));
    let (own, others): (Vec<String>, Vec<String>) = rest.into_iter().partition(|key| key == ALTHAR);
    let lanes = leads
        .iter()
        .map(|key| lane(key, key, true, named))
        .chain(others.iter().map(|key| lane(key, key, false, named)))
        .chain(own.into_iter().map(|id| Lane {
            id,
            model: None,
            lead: false,
        }))
        .collect();
    (lanes, lane_of)
}

type Calls = HashMap<String, Vec<AttentionRequest>>;

/// Whether a call says its round's reviews ran out.
fn round_limit(call: &AttentionRequest) -> bool {
    call.stuck
        .as_ref()
        .is_some_and(|stuck| stuck.why.as_str() == "round_limit")
}

/// The calls waiting on a round's steps: a stuck step's on its own step, a permission or question on the step at work.
/// And the one that proposes another review.
fn calls_of(snapshot: &ThreadSnapshot, round: &GraphRound) -> (Calls, Option<AttentionRequest>) {
    let mut on = Calls::new();
    let last = |of: &dyn Fn(&GraphStep) -> bool| {
        round
            .steps
            .iter()
            .rev()
            .find(|step| of(step))
            .map(|step| step.id.clone())
    };
    let attention: Vec<&AttentionRequest> = attention_of(snapshot).collect();
    let stuck: Vec<_> = attention
        .iter()
        .copied()
        .filter(|call| call.kind == AttentionRequestKind::Stuck && call.stuck.is_some())
        .collect();
    for call in stuck.iter().filter(|call| !round_limit(call)) {
        let key = call.stuck.as_ref().map(|stuck| stuck.step.as_str());
        let step =
            last(&|step| Some(step.key.as_str()) == key && step.state != GraphStepState::Next);
        if let Some(step) = step {
            on.entry(step).or_default().push((*call).clone());
        }
    }
    let at_work = last(&|step| step.state == GraphStepState::Waiting)
        .or_else(|| last(&|step| step.state == GraphStepState::Running));
    for call in attention {
        let asks = matches!(
            call.kind,
            AttentionRequestKind::Permission | AttentionRequestKind::Question
        );
        if let Some(step) = at_work.clone().filter(|_| asks) {
            on.entry(step).or_default().push(call.clone());
        }
    }
    let proposal = stuck.into_iter().find(|call| round_limit(call)).cloned();
    (on, proposal)
}

/// A task's Graph face, from its snapshot, with the items of its thread held now; none where the runtime keeps no rounds
/// of work for it.
pub fn task_graph_of(
    snapshot: &ThreadSnapshot,
    items: &[ThreadItem],
    named: Named<'_>,
    now: &str,
) -> Option<TaskGraph> {
    let rounds = snapshot.task.graph.as_deref()?;
    if rounds.is_empty() {
        return None;
    }
    // Its steps' reports, whatever page they're on, and any that came since.
    let mut by_id: BTreeMap<&str, &StepResultItem> = BTreeMap::new();
    for item in snapshot.reports.iter().chain(items) {
        if let ThreadItem::StepResultItem(report) = item {
            by_id.insert(&report.id, report);
        }
    }
    let mut reports: Vec<&StepResultItem> = by_id.into_values().collect();
    reports.sort_by(|one, other| one.sequence.get().total_cmp(&other.sequence.get()));
    let (mut lanes, mut lane_of) = lanes_of(snapshot, rounds, named);
    // Its lead's helpers: a lane for each of their agents and models, after the steps' agents and before Althar's.
    let mut helpers: Vec<String> = Vec::new();
    for helper in rounds
        .iter()
        .flat_map(|round| round.helpers.iter().flatten())
    {
        let of = format!(
            "{}|{}",
            helper.agent_id,
            helper.model.as_deref().unwrap_or_default()
        );
        if !helpers.contains(&of) {
            helpers.push(of);
        }
    }
    let at = lanes
        .iter()
        .position(|lane| lane.id == ALTHAR)
        .unwrap_or(lanes.len());
    lanes.splice(
        at..at,
        helpers
            .iter()
            .map(|of| lane(&format!("helper|{of}"), of, false, named)),
    );
    let text = &words().app.task.graph;
    let mut graph = TaskGraph {
        lanes,
        rounds: Vec::new(),
        steps: Vec::new(),
        facts: HashMap::new(),
        said_at: BTreeMap::new(),
    };
    for (index, round) in rounds.iter().enumerate() {
        let next = rounds.get(index + 1);
        let (mut on, proposal) = if next.is_none() {
            calls_of(snapshot, round)
        } else {
            (Calls::new(), None)
        };
        let mut shown = round.steps.clone();
        // A fourth review the person's say would add: after the last review's settling, before what is still to come.
        let proposed_id = format!("{}:proposed", round.id);
        let last_review = shown
            .iter()
            .rev()
            .find(|step| step.key == StepKey::Review)
            .cloned();
        if let (Some(call), Some(review)) = (proposal, last_review) {
            let at = shown
                .iter()
                .position(|step| step.state == GraphStepState::Next)
                .unwrap_or(shown.len());
            let lane = lane_of
                .get(&review.id)
                .cloned()
                .unwrap_or_else(|| who_key(&review));
            lane_of.insert(proposed_id.clone(), lane);
            let round = call.stuck.as_ref().map_or(0.0, |stuck| stuck.round.get());
            shown.insert(
                at,
                GraphStep {
                    id: proposed_id.clone(),
                    iteration: round as i64,
                    state: GraphStepState::Next,
                    started_at: None,
                    ended_at: None,
                    ..review
                },
            );
            on.insert(proposed_id.clone(), vec![call]);
        }
        for step in shown {
            let calls = on.remove(&step.id).unwrap_or_default();
            let state = if step.id == proposed_id {
                NodeState::Proposed
            } else if !calls.is_empty() {
                NodeState::Waiting
            } else {
                state_of(&step)
            };
            let report = |key| report_of(&reports, key, step.iteration, round, next);
            let facts = Facts {
                report: report(step.key).cloned(),
                reviewed: (step.key == StepKey::Settle)
                    .then(|| report(StepKey::Review))
                    .flatten()
                    .map(|review| review.content.findings.len()),
                step: step.clone(),
                calls,
                state,
            };
            let (outcome, warn) = outcome_of(snapshot, &facts);
            graph.steps.push(Step {
                lane: lane_of
                    .get(&step.id)
                    .cloned()
                    .unwrap_or_else(|| who_key(&step)),
                round: round.id.clone(),
                label: label_of(&step, round),
                state,
                corner: corner_of(&step, state, &facts.calls, now),
                outcome,
                warn,
                id: step.id.clone(),
            });
            graph.facts.insert(step.id, facts);
        }
        // Its helpers, each on its model's lane in the round it started in: at work, done, or stopped.
        for helper in round.helpers.iter().flatten() {
            let ended = helper.ended_at.as_deref().unwrap_or(now);
            graph.steps.push(Step {
                id: format!("helper:{}", helper.id),
                lane: format!(
                    "helper|{}|{}",
                    helper.agent_id,
                    helper.model.as_deref().unwrap_or_default()
                ),
                round: round.id.clone(),
                label: helper.name.clone(),
                state: match helper.state {
                    GraphRoundHelperState::Working => NodeState::Now,
                    GraphRoundHelperState::Done => NodeState::Done,
                    _ => NodeState::Stopped,
                },
                corner: Some(running(&helper.started_at, ended)),
                outcome: match helper.state {
                    GraphRoundHelperState::Stopped => Some(text.helper.stopped.to_owned()),
                    GraphRoundHelperState::Failed => Some(text.helper.failed.to_owned()),
                    _ => None,
                },
                warn: helper.state == GraphRoundHelperState::Failed,
            });
        }
        let before = index.checked_sub(1).and_then(|before| rounds.get(before));
        graph.rounds.push(marker_of(snapshot, round, before));
        // What it goes to: what started a follow-up; for the plan's, the request the thread opens with; else where it
        // reported first.
        let first = round
            .steps
            .iter()
            .find_map(|step| graph.facts.get(&step.id)?.report.as_ref())
            .map(|report| report.id.clone());
        let asked = !round.follow_up && snapshot.task.request.is_some();
        let target = round
            .said
            .as_ref()
            .map(|said| said.item_id.clone())
            .or_else(|| asked.then(|| REQUEST.to_owned()))
            .or(first);
        if let Some(target) = target {
            graph.said_at.insert(round.id.clone(), target);
        }
    }
    Some(graph)
}

/// Its marker: who started it, how long after the round before, what they said, and what a change to its steps put in.
fn marker_of(snapshot: &ThreadSnapshot, round: &GraphRound, before: Option<&GraphRound>) -> Marker {
    let text = &words().app.task.graph;
    let steps = &words().app.shared.steps;
    let by = match &round.said {
        _ if round.ships == Some(true) => text.by.shipped,
        _ if !round.follow_up => text.by.asked,
        None => text.by.follow_up,
        Some(said) if said.relayed => text.by.relayed,
        Some(_) => text.by.followed_up,
    };
    let gap = before.and_then(|before| {
        let ended = before.ended_at.as_ref().unwrap_or(&before.created_at);
        minutes_between(ended, &round.created_at)
    });
    let mut added: Vec<&str> = Vec::new();
    for step in round.steps.iter().filter(|step| step.added) {
        let label = if step.key == StepKey::Publish {
            text.label.publish
        } else {
            steps.label.review
        };
        if !added.contains(&label) {
            added.push(label);
        }
    }
    Marker {
        id: round.id.clone(),
        by,
        after: gap
            .filter(|gap| *gap >= GAP)
            .map(|gap| text.later(gap as f64)),
        said: match &round.said {
            Some(said) => said.text.clone(),
            None if round.follow_up => String::new(),
            None => snapshot
                .task
                .request
                .clone()
                .unwrap_or_else(|| snapshot.task.description.clone()),
        },
        changed: (round.changed_at.is_some() && !added.is_empty()).then(|| text.added(&added)),
    }
}

/// Where a step without a report stands, in a line.
pub fn line_of(facts: &Facts, took: Option<&str>) -> String {
    let text = &words().app.task.graph_face;
    let said = match facts.state {
        NodeState::Now => return text.now(took),
        NodeState::Held if facts.step.hold == Some(GraphStepHold::UsageLimit) => text.limit,
        NodeState::Held => text.held,
        NodeState::Next => text.next,
        NodeState::Added => text.added,
        NodeState::Stopped => text.stopped,
        NodeState::Proposed => text.proposed,
        NodeState::Waiting => text.waiting,
        NodeState::Done => text.done,
    };
    said.to_owned()
}
