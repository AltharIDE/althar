//! A workspace's setup, step by step, drawn (the renderer's `InstallSteps` of `SetUp.tsx`): what each step did, where it
//! stopped and what to do, the server's key to trust, and what ran; in Connect a workspace, and in New project's offer of a
//! folder in a WSL distro.

use althar_client::elsewhere::model::SETUP_STEPS;
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{AskCard, Code, CopyButton, CopyTone, Fold, LinkButton};
use althar_kit_setup::setup_walk::{
    SetupCommand, SetupFailed, SetupHostKey, SetupProgress, SetupStep, SetupStepState, SetupSteps,
};
use althar_kit_thread::snippet::Snippet;
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, IntoElement, ParentElement};

use super::connect_view::{OpensPage, more};
use super::setup::{Failure, Piece, SetupView, StepState, Trouble};

static SET_UP: Module = Module::new("renderer/features/workspaces/SetUp.module.css");

/// The steps of a setup, whose links open in the person's browser.
pub(super) struct Steps {
    opens: OpensPage,
}

impl Steps {
    pub fn new(opens: OpensPage) -> Steps {
        Steps { opens }
    }

    /// The run, step by step: what each did, where it stopped and what to do, and what it ran, to show.
    pub fn draw(&self, setup: &SetupView) -> El {
        let t = &words().app.connections.set_up;
        let steps = (0..SETUP_STEPS.len())
            .map(|index| {
                let state = setup.step_state(index);
                let label = setup.step_label(index).unwrap_or_default();
                let mut step = SetupStep::new(
                    El::new().tag("span").text(label),
                    match state {
                        StepState::Done => SetupStepState::Done,
                        StepState::Now => SetupStepState::Now,
                        StepState::Later => SetupStepState::Later,
                        StepState::Failed => SetupStepState::Failed,
                    },
                );
                step.asks = setup.asks();
                step.detail = (setup.step_detail(index, state))
                    .map(|says| El::new().tag("span").text(says).into_any_element());
                step.progress = (setup.step_progress(index, state)).map(|progress| SetupProgress {
                    fraction: progress.fraction as f32,
                    paused: progress.paused,
                });
                step.children = if setup.shows_host_key(state) {
                    self.host_key(setup)
                } else {
                    (setup.failure_under(index, state)).map(|failure| self.failed(failure))
                };
                step
            })
            .collect();
        let log = &setup.log;
        el(&SET_UP, "install")
            .when_some(setup.stopped_note(), |install, note| {
                install.child(
                    el(&SET_UP, "resumeNote")
                        .tag("p")
                        .glyph(Icon::new(IconName::Info).size(12.))
                        .text(note),
                )
            })
            .element(SetupSteps::new("setup-steps", setup.steps_label(), steps))
            .when_some(setup.leaves_to_do(), |install, command| {
                install.element(left_to_do(command))
            })
            .when(!log.is_empty(), |install| {
                let lines = log.iter().fold(
                    el(&SET_UP, "log").child(
                        el(&SET_UP, "logCopy").element(
                            CopyButton::new("copy-log", log.join("\n"))
                                .ghost(true)
                                .tone(CopyTone::OnDark),
                        ),
                    ),
                    |lines, line| lines.child(El::new().tag("code").text(line.clone())),
                );
                install.element(
                    more("setup-log", &SET_UP, t.ran).child(Fold::new().bleed(false).child(lines)),
                )
            })
    }

    /// The server's key, the first time: the person's to trust.
    fn host_key(&self, setup: &SetupView) -> Option<AnyElement> {
        let t = &words().app.connections.set_up;
        let key = setup.setup.as_ref()?.host_key.as_ref()?;
        let note = self.pieces(El::new().tag("span"), setup.print_host_key());
        Some(
            SetupHostKey::new(
                "setup-host-key",
                t.first_time,
                t.is_key(&setup.host),
                key.fingerprint.clone(),
            )
            .note(note)
            .into_any_element(),
        )
    }

    fn pieces(&self, line: El, pieces: Vec<Piece>) -> El {
        pieces.into_iter().fold(line, |line, piece| match piece {
            Piece::Text(says) => line.text(says),
            Piece::Code(command) => line.inline(Code::new().child(command)),
            Piece::Link { label, href } => {
                let opens = self.opens.clone();
                line.inline(
                    LinkButton::new("setup-link", label).on_click(move |_, _, cx| opens(href, cx)),
                )
            }
        })
    }

    /// Where a step failed, under it: what happened, what to do, and the command that does it.
    fn failed(&self, failure: Failure) -> AnyElement {
        let Trouble {
            title,
            body,
            command,
            ..
        } = match failure {
            Failure::Trouble(trouble) => trouble,
            Failure::Unread(says) => {
                return SetupFailed::new("setup-failed", says).into_any_element();
            }
        };
        let note = self.pieces(el(&SET_UP, "note").tag("span"), body);
        El::new()
            .tag("span")
            .style("display", "grid")
            .style("gap", "8px")
            .element(SetupFailed::new("setup-failed", title))
            .child(note)
            .when_some(command, |failed, command| {
                failed.element(SetupCommand::new("setup-command", command))
            })
            .into_any_element()
    }
}

/// What's still to do on the server once it runs: offered, not waited on, so a quiet ask in ink.
pub(super) fn left_to_do(command: &str) -> AskCard {
    let t = &words().app.connections.set_up.logout;
    AskCard::new("left-to-do", IconName::Info, t.kicker)
        .what(t.what)
        .quiet(true)
        // Inline in the card's own lines, which are taller than its own.
        .child(
            el(&SET_UP, "note")
                .tag("span")
                .style("line-height", "20.15px")
                .text(t.note),
        )
        .child(Snippet::new("left-command", command.to_owned()))
}
