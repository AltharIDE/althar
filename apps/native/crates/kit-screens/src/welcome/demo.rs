//! What the welcome shows (`Welcome/demo.ts`): one made-up project, Kestrel, its repositories and its tasks, and one
//! task in it, 418, followed from what was asked to its review. Content, not fixtures: it ships with the welcome.

use althar_kit::{
    foundations::{
        IconName, ProjectInk,
        brands::Brand,
        vocabulary::{FindingState, GraphNodeState, Severity},
    },
    primitives::ModelInfo,
    seal::SealFacts,
};
use althar_kit_thread::{
    review::ReviewFinding,
    step_graph::{StepGraphLane, StepGraphRound, StepGraphStep, StepGraphWho},
};
use althar_words::words;

fn model(id: &'static str, name: &'static str, short: &'static str, mark: Brand) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        name: name.into(),
        short: short.into(),
        mark: Some(mark),
        context: Some(1000.),
        ..ModelInfo::default()
    }
}

/// The maker's agent that leads.
pub fn leads() -> ModelInfo {
    model("claude-opus-5", "Claude Opus 5", "Opus 5", Brand::Anthropic)
}

/// Another maker's, which reviews.
pub fn reviews() -> ModelInfo {
    model("gpt-5.2", "GPT-5.2", "GPT-5.2", Brand::OpenAI)
}

pub const PROJECT: (&str, &str, ProjectInk) = ("Kestrel", "kestrel", ProjectInk::Ochre);

/// Each repository: its name, where it is, and what it is.
pub fn repositories() -> [(&'static str, &'static str, &'static str); 3] {
    let roles = words().kit.screens.welcome_demo.roles;
    [
        ("kestrel/api", "~/Projects/kestrel-api", roles.service),
        ("kestrel/web", "~/Projects/kestrel-web", roles.frontend),
        (
            "kestrel/infra",
            "~/Projects/kestrel-infra",
            roles.infrastructure,
        ),
    ]
}

/// What every project has of its own.
pub fn has() -> [(IconName, &'static str); 4] {
    let has = words().kit.screens.welcome_demo.has;
    [
        (IconName::Agents, has.coordinator),
        (IconName::Work, has.board),
        (IconName::Lock, has.rules),
        (IconName::Knowledge, has.notes),
    ]
}

/// Each task: its number, its title and its branch.
pub fn tasks() -> [(&'static str, &'static str, &'static str); 3] {
    let tasks = words().kit.screens.welcome_demo.tasks;
    [
        ("418", tasks.token, "althar/repair-token-refresh"),
        ("421", tasks.refunds, "althar/rate-limit-refunds"),
        ("427", tasks.keys, "althar/backfill-keys"),
    ]
}

/// Task 418, asked of the coordinator.
pub fn asked() -> StepGraphRound {
    let t = words().kit.screens.welcome_demo;
    StepGraphRound {
        id: "r1".into(),
        by: t.asked.into(),
        said: t.said.into(),
        ..StepGraphRound::default()
    }
}

pub fn steps() -> [&'static str; 4] {
    let steps = words().kit.screens.welcome_demo.steps;
    [
        steps.implement,
        steps.review,
        steps.security_review,
        steps.verify,
    ]
}

/// What the lead is doing, step by step.
pub fn doing(at: usize) -> &'static str {
    let doing = words().kit.screens.welcome_demo.doing;
    [
        doing.writing,
        doing.reading,
        doing.security_review,
        doing.testing,
    ][at.min(3)]
}

/// The task's steps, a lane for each maker's agent.
pub fn lanes() -> Vec<StepGraphLane> {
    vec![
        StepGraphLane {
            id: "lead".into(),
            who: StepGraphWho::Model { model: leads() },
            lead: true,
        },
        StepGraphLane {
            id: "reviewer".into(),
            who: StepGraphWho::Model { model: reviews() },
            lead: false,
        },
    ]
}

/// The steps as they stand after each beat, 0 to 3: implemented, reviewed by another maker's agent, settled by the lead.
pub fn looped(beat: usize) -> Vec<StepGraphStep> {
    let t = &words().kit.screens.welcome_demo;
    let step = |id: &'static str, lane: &'static str, label: &'static str, state| StepGraphStep {
        id: id.into(),
        lane: lane.into(),
        round: "r1".into(),
        label: label.into(),
        state,
        ..StepGraphStep::default()
    };
    let corner = |step: StepGraphStep, corner: String| StepGraphStep {
        corner: Some(corner.into()),
        ..step
    };
    use GraphNodeState::{Done, Next, Now};
    let implement =
        |state, words| corner(step("implement", "lead", t.steps.implement, state), words);
    let review = |state, words| corner(step("review", "reviewer", t.steps.review, state), words);
    let settle = |state, words| corner(step("settle", "lead", t.steps.settle, state), words);
    let implemented = || implement(Done, t.minutes(24.));
    let reviewed = || StepGraphStep {
        outcome: Some(t.findings(2.).into()),
        warn: true,
        ..review(Done, t.minutes(2.))
    };
    match beat {
        0 => vec![
            implement(Now, t.minutes(4.)),
            review(Next, t.next.to_owned()),
        ],
        1 => vec![implemented(), review(Now, t.minutes(1.))],
        2 => vec![implemented(), reviewed(), settle(Now, t.minutes(3.))],
        _ => vec![
            implemented(),
            reviewed(),
            StepGraphStep {
                outcome: Some(t.settled(1., 1.).into()),
                ..settle(Done, t.minutes(6.))
            },
        ],
    }
}

/// Its review: the reviewer read what the lead wrote. The lead fixes the first finding, settled where `fixed`, and sets the
/// other aside, where `aside`.
pub fn findings(fixed: bool, aside: bool) -> Vec<ReviewFinding> {
    let t = &words().kit.screens.welcome_demo;
    let finding =
        |id: &'static str, severity, at: &'static str, claim: &'static str| ReviewFinding {
            id: id.into(),
            severity,
            at: at.into(),
            by: vec![reviews()],
            state: FindingState::Open,
            claim: claim.into(),
            against: None,
            ask: None,
            reason: None,
            told: None,
            round: None,
        };
    let mut fix = finding(
        "r1",
        Severity::High,
        "src/auth/refresh.ts:48",
        t.claims.cache,
    );
    if fixed {
        fix.state = FindingState::Fixed;
        fix.round = Some(2);
    }
    let mut set_aside = finding(
        "r2",
        Severity::Medium,
        "src/auth/principal.ts:21",
        t.claims.rotate,
    );
    if aside {
        set_aside.state = FindingState::Aside;
        set_aside.reason = Some(t.set_aside.into());
    }
    vec![fix, set_aside]
}

pub fn seal() -> SealFacts {
    SealFacts {
        model: "GPT-5.2".into(),
        sha: "2f67c42".into(),
        passes: 2,
        date: "2026-11-01".into(),
    }
}
