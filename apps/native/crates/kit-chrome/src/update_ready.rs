//! `chrome/UpdateReady`: a newer Althar is downloaded and in place. One quiet line, in the window's bar or Settings'
//! foot, never a banner. Restart is there only when the consumer may restart now; while work runs there is none, and
//! the line says the update installs as Althar quits. A restart that didn't happen says why, as a problem, with Restart
//! beside it to try again.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, Live},
    observe::Observe as _,
    primitives::{LinkButton, Problem, ProblemSize},
    theme::colour,
};
use althar_words::{types::UpdateReadyText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, Refineable, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div, px,
};
use serde::Deserialize;

use crate::offline::{SIZE, arrival, arrive};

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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let props = self.props;
        let said = props.text.over(
            &words().kit.chrome.update_ready,
            &props.version,
            props.error.as_deref(),
        );
        let at = arrival(self.id.clone(), window, cx);
        let button = (self.id.clone(), "restart");
        let what = match (props.restarting, said.failed, self.on_restart) {
            (true, _, _) => div().child(said.restarting).into_any_element(),
            (false, Some(failed), on) => {
                let mut problem =
                    Problem::new((self.id.clone(), "failed"), failed).size(ProblemSize::Small);
                if let Some(on) = on {
                    problem = problem.action(restart(button.into(), said.restart, on));
                }
                problem.into_any_element()
            }
            (false, None, None) => div().child(said.on_quit).into_any_element(),
            (false, None, Some(on)) => restart(button.into(), said.restart, on).into_any_element(),
        };
        let mut line = div()
            .id(self.id)
            .role(Role::Status)
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(px(10.))
            .gap_y(px(4.))
            .text_size(px(SIZE))
            .text_color(colour(theme.t_3));
        line.style().refine(&self.style);
        arrive(
            line.child(
                div()
                    .text_color(colour(theme.t_2))
                    .whitespace_nowrap()
                    .child(said.ready),
            )
            .child(what)
            .opacity(at.opacity)
            // An output is a live status: the line is read out as it appears.
            .aria(Aria {
                live: Some(Live::Polite),
                ..Aria::default()
            })
            .observe(),
            at,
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
