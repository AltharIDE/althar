//! `setup/Computers/Computers`' `AddWorkerByHandDialog`: add a worker to a workspace that takes workers only by its
//! operator's certificates: what it takes, a step a line to run, and that it shows in Computers once it connects. A
//! workspace that is its own authority has `AddWorkerDialog` instead.

use std::rc::Rc;

use althar_kit::{
    css::el,
    foundations::IconName,
    primitives::{Button, Dialog},
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, RenderOnce, Window};

use super::{
    overview::{
        COMMANDS_AGENTS, COMMANDS_ENROLL, COMMANDS_LISTEN, COMMANDS_START, HOST_COMMANDS_ENROLL,
        HOST_COMMANDS_LISTEN, sub,
    },
    worker_reach_strip::STYLES,
};
use crate::setup_walk::{
    SetupBoard, SetupBoardHere, SetupBoardThere, SetupCommand, SetupStage, SetupStep,
    SetupStepState, SetupSteps,
};

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// Add a worker to a workspace that takes workers only by its operator's certificates.
#[derive(IntoElement)]
pub struct AddWorkerByHandDialog {
    id: ElementId,
    /// The workspace it joins, by name.
    workspace: String,
    /// Whether the workspace takes workers already: without, the first step lets it.
    enabled: bool,
    /// A Linux workspace of its own, set up there with althar-host, rather than the workspace in this app.
    standalone: bool,
    on_close: Then,
}

impl AddWorkerByHandDialog {
    pub fn new(
        id: impl Into<ElementId>,
        workspace: impl Into<String>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AddWorkerByHandDialog {
        AddWorkerByHandDialog {
            id: id.into(),
            workspace: workspace.into(),
            enabled: false,
            standalone: false,
            on_close: Rc::new(on_close),
        }
    }

    pub fn enabled(mut self, enabled: bool) -> AddWorkerByHandDialog {
        self.enabled = enabled;
        self
    }

    pub fn standalone(mut self, standalone: bool) -> AddWorkerByHandDialog {
        self.standalone = standalone;
        self
    }
}

impl RenderOnce for AddWorkerByHandDialog {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.computers;
        let id = self.id;
        let (listen, enroll) = if self.standalone {
            (
                (t.host_steps.listen, HOST_COMMANDS_LISTEN),
                (t.host_steps.enroll, HOST_COMMANDS_ENROLL),
            )
        } else {
            (
                (t.steps.listen, COMMANDS_LISTEN),
                (t.steps.enroll, COMMANDS_ENROLL),
            )
        };
        let mut steps = Vec::new();
        if !self.enabled {
            steps.push(listen);
        }
        steps.push(enroll);
        steps.push((t.steps.agents, COMMANDS_AGENTS));
        steps.push((t.steps.start, COMMANDS_START));
        let title = t.add_title(&self.workspace);
        let on_close = self.on_close;
        let done = {
            let on_close = on_close.clone();
            Button::new(sub(&id, "done"), t.done)
                .on_click(move |_, window, cx| on_close(window, cx))
                .into_any_element()
        };
        let board = {
            let mut there = SetupBoardThere::new(IconName::Worker, t.add_new);
            there.unnamed = true;
            there.place = Some(t.add_by_hand.into());
            there.nowhere = true;
            there.found = false;
            SetupBoard::new(
                sub(&id, "board"),
                SetupStage::Empty,
                "https",
                SetupBoardHere {
                    icon: IconName::House,
                    name: self.workspace.clone().into(),
                    place: Some(t.workspace_line.into()),
                },
                there,
            )
        };
        let walk = SetupSteps::new(
            sub(&id, "steps"),
            title.clone(),
            steps
                .into_iter()
                .enumerate()
                .map(|(index, (words, command))| {
                    let mut step = SetupStep::new(words, SetupStepState::Later);
                    step.children = Some(
                        SetupCommand::new(sub(&id, format!("command-{index}")), command)
                            .into_any_element(),
                    );
                    step
                })
                .collect(),
        )
        .numbered(true);
        let on_close_dialog = on_close.clone();
        Dialog::new(id.clone(), title, move |window, cx| {
            on_close_dialog(window, cx)
        })
        .description(t.add_note)
        .actions([done])
        .width(660.)
        .tall(true)
        .child(
            el(&STYLES, "adding")
                .element(board)
                .element(walk)
                .child(el(&STYLES, "addressHint").tag("span").text(t.add_waiting)),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::IntoElement as _;

    use super::AddWorkerByHandDialog;
    use crate::harness::{app, frame, open, painted};

    #[test]
    fn by_hand_for_a_workspace_that_takes_workers_by_its_operators_certificates() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            AddWorkerByHandDialog::new("by-hand", "studio", |_, _| {})
                .enabled(true)
                .standalone(true)
                .into_any_element()
        });
        frame(cx);
        let said: String = painted(cx).split_whitespace().collect();
        assert!(said.contains("althar-hostenroll-worker"), "{said}");
        assert!(!said.contains("configure-workers"), "{said}");
    }
}
