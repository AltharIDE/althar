//! `setup/SetupWalk`: `<SetupSteps label steps numbered? />`, `<SetupCommand command />`, `<SetupHostKey kicker what
//! fingerprint>{note}</SetupHostKey>`, and the stories' own `Walk`: a board over the walk's fields or its steps.

use althar_kit::{
    css::El,
    foundations::IconName,
    primitives::{Field, SegmentedOption},
};
use althar_kit_setup::setup_walk::{
    SetupBoard, SetupBoardHere, SetupBoardThere, SetupCommand, SetupFailed, SetupField,
    SetupHostKey, SetupMethod, SetupProgress, SetupStage, SetupStep, SetupStepState, SetupSteps,
};
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement, Styled, Window, div, px};

use crate::tree::{Props, Registry};

const STEPS: &str = "src/setup/SetupWalk/SetupSteps.tsx";
const STORIES: &str = "src/setup/SetupWalk/SetupWalk.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(STEPS, "SetupSteps", setup_steps);
    registry.component(STEPS, "SetupCommand", setup_command);
    registry.component(STEPS, "SetupHostKey", setup_host_key);
    registry.local(STORIES, "Walk", walk);
}

fn setup_steps(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let steps = props
        .list("steps")
        .iter()
        .map(|step| SetupStep {
            asks: step.bool("asks"),
            detail: step.node("detail"),
            progress: step.get::<SetupProgress>("progress"),
            children: step.node("children"),
            ..SetupStep::new(
                step.node("label")
                    .unwrap_or_else(|| div().into_any_element()),
                step.get::<SetupStepState>("state").unwrap_or_default(),
            )
        })
        .collect();
    SetupSteps::new(props.id(), props.text("label"), steps)
        .numbered(props.bool("numbered"))
        .into_any_element()
}

fn setup_command(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    SetupCommand::new(props.id(), props.text("command")).into_any_element()
}

fn setup_host_key(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut key = SetupHostKey::new(
        props.id(),
        props.text("kicker"),
        props.text("what"),
        props.text("fingerprint"),
    );
    if let Some(note) = props.node("children") {
        key = key.note(El::new().tag("span").element(note));
    }
    key.into_any_element()
}

/// `Walk({ stage, found, steps })`, as the stories file writes it.
fn walk(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let stage = props.get::<SetupStage>("stage").unwrap_or_default();
    let found = props.bool("found");
    let id = props.id();
    let sub = |part: &'static str| ElementId::from((id.clone(), part));
    let mut there = SetupBoardThere::new(IconName::Worker, "build-box");
    there.place = Some("build@build-box".into());
    there.found = found;
    let board = SetupBoard::new(
        sub("board"),
        stage,
        "ssh",
        SetupBoardHere {
            icon: IconName::House,
            name: "This Mac".into(),
            place: Some("Keeps your projects".into()),
        },
        there,
    );
    let walk = div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .w(px(612.))
        .p(px(24.))
        .child(board);
    if !props.bool("steps") {
        return walk
            .child(SetupMethod::new(
                sub("method"),
                "How to add it",
                vec![
                    SegmentedOption::new("ssh", "Over SSH"),
                    SegmentedOption::new("code", "With a code"),
                ],
                Some("ssh".into()),
            ))
            .child(
                SetupField::new(
                    sub("address"),
                    "SSH address",
                    Field::new(sub("address-field")).default_value("build@build-box"),
                )
                .help("As you would type it after ssh.")
                .mono(true),
            )
            .into_any_element();
    }
    let refused = stage == SetupStage::Refused;
    let mut install = SetupStep::new(
        "Install the worker",
        if refused {
            SetupStepState::Failed
        } else {
            SetupStepState::Now
        },
    );
    if refused {
        install.children = Some(
            SetupFailed::new(sub("failed"), "The release couldn’t get to build-box.")
                .body("Check its connection, then try again:")
                .command("curl -I https://releases.althar.dev")
                .into_any_element(),
        );
    } else {
        install.detail = Some("Downloading · 62 of 148 MB".into_any_element());
        install.progress = Some(SetupProgress {
            fraction: 0.42,
            paused: false,
        });
    }
    let mut look = SetupStep::new("Look it over", SetupStepState::Done);
    look.detail = Some("Linux · arm64 · 62 GB free".into_any_element());
    walk.child(SetupSteps::new(
        sub("steps"),
        "Setting up build-box",
        vec![
            SetupStep::new("Reach the machine", SetupStepState::Done),
            look,
            install,
            SetupStep::new("Start its service", SetupStepState::Later),
        ],
    ))
    .into_any_element()
}
