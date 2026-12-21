//! `chrome/UpdateReady`: a newer Althar is downloaded and in place. One quiet line, in the window's bar or Settings'
//! foot, never a banner. Restart is there only when the consumer may restart now; while work runs there is none, and
//! the line says the update installs as Althar quits. A restart that didn't happen says why, as a problem, with Restart
//! beside it to try again.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    observe::Observe as _,
    primitives::{LinkButton, Problem, ProblemSize},
};
use althar_words::{types::UpdateReadyText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("chrome/UpdateReady/UpdateReady.module.css");

/// The words UpdateReady says, each in place of the kit's where given (`text`). The sentences that take the version
/// or the reason are the kit's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateReadyWords {
    pub restart: Option<SharedString>,
    pub restarting: Option<SharedString>,
    pub on_quit: Option<SharedString>,
}

struct Said {
    ready: SharedString,
    restart: SharedString,
    restarting: SharedString,
    on_quit: SharedString,
    failed: Option<SharedString>,
}

impl UpdateReadyWords {
    fn over(&self, kit: &UpdateReadyText, version: &str, error: Option<&str>) -> Said {
        Said {
            ready: kit.ready(version).into(),
            restart: self.restart.clone().unwrap_or(kit.restart.into()),
            restarting: self.restarting.clone().unwrap_or(kit.restarting.into()),
            on_quit: self.on_quit.clone().unwrap_or(kit.on_quit.into()),
            failed: error.map(|why| kit.failed(why).into()),
        }
    }
}

/// What a story's JSON gives UpdateReady, beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateReadyProps {
    /// The version that is ready, as words: 0.1.1.
    pub version: SharedString,
    /// A restart is under way.
    pub restarting: bool,
    /// Why the last restart didn't happen.
    pub error: Option<SharedString>,
    pub text: UpdateReadyWords,
}

type Restart = Rc<dyn Fn(&mut Window, &mut App)>;

/// One quiet line, what is ready and then what to do about it: `UpdateReady::new("update", "0.1.1").on_restart(…)`.
/// A live status (`<output>`), read out as it appears; it comes in from the bar's end.
#[derive(IntoElement)]
pub struct UpdateReady {
    id: ElementId,
    props: UpdateReadyProps,
    /// Restarts into it. Left out while work runs: the line then says it installs as Althar quits.
    on_restart: Option<Restart>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl UpdateReady {
    pub fn new(id: impl Into<ElementId>, version: impl Into<SharedString>) -> UpdateReady {
        UpdateReady {
            id: id.into(),
            props: UpdateReadyProps {
                version: version.into(),
                ..UpdateReadyProps::default()
            },
            on_restart: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: UpdateReadyProps) -> UpdateReady {
        self.props = props;
        self
    }

    pub fn restarting(mut self, restarting: bool) -> UpdateReady {
        self.props.restarting = restarting;
        self
    }

    pub fn error(mut self, error: impl Into<SharedString>) -> UpdateReady {
        self.props.error = Some(error.into());
        self
    }

    pub fn text(mut self, text: UpdateReadyWords) -> UpdateReady {
        self.props.text = text;
        self
    }

    pub fn on_restart(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> UpdateReady {
        self.on_restart = Some(Rc::new(on));
        self
    }
}

impl Styled for UpdateReady {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Restart, as a link at the end of the line.
fn restart(id: ElementId, words: SharedString, on: Restart) -> LinkButton {
    LinkButton::new(id, words).on_click(move |_, window, cx| on(window, cx))
}

impl RenderOnce for UpdateReady {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        let said = props.text.over(
            &words().kit.chrome.update_ready,
            &props.version,
            props.error.as_deref(),
        );
        let button = (self.id.clone(), "restart");
        let failed = (self.id.clone(), "failed");
        // `<output className={s.line}>`: a live status, read out as it appears, which arrives from the bar's end.
        el(&STYLES, "line")
            .tag("output")
            .id(self.id.clone())
            .on(div().id(self.id).role(Role::Status))
            .finish(|line| {
                line.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .refine(&self.style)
            .child(el(&STYLES, "ready").tag("span").text(said.ready))
            .map(
                |line| match (props.restarting, said.failed, self.on_restart) {
                    (true, _, _) => line.child(El::new().tag("span").text(said.restarting)),
                    (false, Some(words), on) => {
                        let mut problem = Problem::new(failed, words).size(ProblemSize::Small);
                        if let Some(on) = on {
                            problem = problem.action(restart(button.into(), said.restart, on));
                        }
                        line.element(problem)
                    }
                    (false, None, None) => line.child(El::new().tag("span").text(said.on_quit)),
                    (false, None, Some(on)) => {
                        line.element(restart(button.into(), said.restart, on))
                    }
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use althar_tokens as tokens;
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::offline::harness::{self, Count};

    fn line(
        count: &Count,
        restart: bool,
    ) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyElement + use<> {
        let count = count.clone();
        move |_, _| {
            let mut line = UpdateReady::new("update", "0.1.1");
            if restart {
                let count = count.clone();
                line = line.on_restart(move |_, _| count.bump());
            }
            line.into_any_element()
        }
    }

    /// `RestartingOnClick`: the line says what is ready, and Restart restarts into it.
    #[test]
    fn restarts_on_click() {
        let mut app = harness::app();
        let count = Count::default();
        let cx = harness::open(&mut app, line(&count, true));
        harness::after(tokens::ENTER, cx);
        assert_eq!(harness::texts(cx), ["Althar 0.1.1 is ready", "Restart"]);
        let restart = harness::node(cx, Role::Button, "Restart");
        harness::click(harness::middle(&restart), cx);
        assert_eq!(count.get(), 1);
    }

    /// `NoRestartWhileWorkRuns`: it installs as Althar quits, and there is no button.
    #[test]
    fn no_restart_while_work_runs() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, line(&Count::default(), false));
        harness::after(tokens::ENTER, cx);
        assert_eq!(
            harness::texts(cx),
            ["Althar 0.1.1 is ready", "Installs when you quit"]
        );
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Button)
        );
    }

    /// A restart that didn't happen says why, with Restart beside it.
    #[test]
    fn a_failed_restart_says_why() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            UpdateReady::new("update", "0.1.1")
                .error("the update isn’t signed as this Althar is")
                .on_restart(|_, _| {})
                .into_any_element()
        });
        harness::after(tokens::ENTER, cx);
        let roles: Vec<Role> = harness::nodes(cx)
            .iter()
            .map(|node| node.node.role())
            .collect();
        assert_eq!(roles, [Role::Status, Role::Alert, Role::Button]);
    }
}
