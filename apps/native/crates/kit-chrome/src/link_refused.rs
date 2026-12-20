//! `chrome/LinkRefused`: a link that opens Althar on a project with a task drafted (althar://new) that the window
//! can't follow as it is: it names a project Althar doesn't have, it names several, it says no project or too much,
//! its task starts with a command, or Althar couldn't look. Said over the window, with the way on where there is one:
//! New project, the project the person means, or Try again, the dialog staying up while Althar looks. Nothing in the
//! link is drafted until it has its project.
//!
//! The web sets the project's name in code among the description's words, in one inline formatting context, so a long
//! address breaks across lines inside its chip. GPUI has no inline boxes in text: the words before and after it are a
//! text each and the code a box of its own, laid in a wrapping row as the gallery lays a line's boxes
//! ([`althar_kit::primitives::Code`]).

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    control::{FOCUS_OFFSET, eased, focus_ring},
    forced::{self, Kind},
    foundations::{ProjectInk, ProjectMark},
    observe::Observe,
    primitives::{Button, ButtonVariant, Code, Dialog, Pressable},
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, TextOverflow, Window,
    div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::sheet::Then;

/// `width={440}`.
const WIDTH: f32 = 440.;

/// A project a link names, as the person knows it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkProject {
    pub id: SharedString,
    pub name: SharedString,
    pub seed: SharedString,
    pub ink: ProjectInk,
}

/// Why a link wasn't followed: what it names, where that matters to the person.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LinkRefusal {
    Unknown {
        project: SharedString,
    },
    Several {
        project: SharedString,
        projects: Vec<LinkProject>,
    },
    NoProject,
    TooLong {
        most: f64,
    },
    Command,
    /// `looking` while Althar looks again, as Try again asked.
    Failed {
        why: SharedString,
        #[serde(default)]
        looking: bool,
    },
}

type OnProject = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// `LinkRefused::new("refused", refusal).on_close(…).on_project(…).on_try_again(…)`.
#[derive(IntoElement)]
pub struct LinkRefused {
    id: ElementId,
    refusal: LinkRefusal,
    on_close: Option<Then>,
    on_new_project: Option<Then>,
    on_project: Option<OnProject>,
    on_try_again: Option<Then>,
}

impl LinkRefused {
    pub fn new(id: impl Into<ElementId>, refusal: LinkRefusal) -> LinkRefused {
        LinkRefused {
            id: id.into(),
            refusal,
            on_close: None,
            on_new_project: None,
            on_project: None,
            on_try_again: None,
        }
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LinkRefused {
        self.on_close = Some(Rc::new(on));
        self
    }

    /// New project, for a link to one Althar doesn't have; left out where none can be made from here.
    pub fn on_new_project(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LinkRefused {
        self.on_new_project = Some(Rc::new(on));
        self
    }

    /// One of the projects a link names, by its id: its task is drafted there.
    pub fn on_project(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> LinkRefused {
        self.on_project = Some(Rc::new(on));
        self
    }

    /// Looking for its project again, where Althar couldn't.
    pub fn on_try_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LinkRefused {
        self.on_try_again = Some(Rc::new(on));
        self
    }
}

fn call(on: &Option<Then>) -> impl Fn(&mut Window, &mut App) + 'static {
    let on = on.clone();
    move |window, cx| {
        if let Some(on) = &on {
            on(window, cx);
        }
    }
}

/// A sentence with the project's name in code among its words: what it says, and how it is drawn.
pub fn with_code(parts: Vec<Part<SharedString>>) -> (String, AnyElement) {
    let said: String = parts
        .iter()
        .map(|part| match part {
            Part::Words(words) => words.as_ref(),
            Part::Item(name) => name.as_ref(),
        })
        .collect();
    let last = parts.len().saturating_sub(1);
    let drawn = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .content_start()
        .children(parts.into_iter().enumerate().map(|(at, part)| match part {
            Part::Words(words) => {
                // A block's first and last spaces aren't drawn; those between are the gap to the code beside them.
                let mut words = words.to_string();
                if at == 0 {
                    words = words.trim_start().to_owned();
                }
                if at == last {
                    words = words.trim_end().to_owned();
                }
                div().child(SharedString::from(words)).into_any_element()
            }
            Part::Item(name) => Code::new().child(name).into_any_element(),
        }))
        .into_any_element();
    (said, drawn)
}

impl RenderOnce for LinkRefused {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.link_refused;
        let id = self.id;
        let close = Button::new((id.clone(), "close"), t.close)
            .variant(ButtonVariant::Quiet)
            .on_click({
                let close = call(&self.on_close);
                move |_, window, cx| close(window, cx)
            })
            .into_any_element();
        let on_close = self.on_close.clone();
        let dialog = |title: &'static str| {
            Dialog::new(id.clone(), title, call(&on_close)).width(WIDTH)
        };
        match self.refusal {
            LinkRefusal::Unknown { project } => {
                let (said, drawn) = with_code(t.unknown_what(project));
                let mut actions = vec![close];
                if let Some(on) = self.on_new_project.clone() {
                    actions.push(
                        Button::new((id.clone(), "new"), t.new_project)
                            .on_click(move |_, window, cx| on(window, cx))
                            .into_any_element(),
                    );
                }
                dialog(t.unknown)
                    .description_drawn(said, drawn)
                    .actions(actions)
                    .into_any_element()
            }
            LinkRefusal::Several { project, projects } => {
                let (said, drawn) = with_code(t.several_what(project));
                let rows = projects
                    .into_iter()
                    .enumerate()
                    .map(|(at, project)| {
                        ProjectRow {
                            id: ElementId::NamedInteger("project".into(), at as u64),
                            project,
                            first: at == 0,
                            on: self.on_project.clone(),
                        }
                        .render(window, cx)
                    })
                    .collect::<Vec<_>>();
                dialog(t.several)
                    .description_drawn(said, drawn)
                    .actions([close])
                    .child(
                        div()
                            .id((id.clone(), "projects"))
                            .role(Role::List)
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .mx(px(-8.))
                            .children(rows)
                            .observe(),
                    )
                    .into_any_element()
            }
            LinkRefusal::Failed { why, looking } => {
                let again = {
                    let on = call(&self.on_try_again);
                    Button::new((id.clone(), "again"), t.try_again)
                        .busy(looking)
                        .on_click(move |_, window, cx| on(window, cx))
                        .into_any_element()
                };
                dialog(t.unread)
                    .description(why)
                    .actions([close, again])
                    .into_any_element()
            }
            LinkRefusal::NoProject => dialog(t.unread)
                .description(t.no_project)
                .actions([close])
                .into_any_element(),
            LinkRefusal::Command => dialog(t.unread)
                .description(t.command)
                .actions([close])
                .into_any_element(),
            LinkRefusal::TooLong { most } => dialog(t.unread)
                .description(t.too_long(most))
                .actions([close])
                .into_any_element(),
        }
    }
}

/// `li > button.project`: a project's mark beside its name, a row the list's width that washes as the pointer has it.
struct ProjectRow {
    id: ElementId,
    project: LinkProject,
    first: bool,
    on: Option<OnProject>,
}

impl ProjectRow {
    fn render(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme().tokens;
        let id = self.id;
        let forced = match self.first {
            true => forced::take(Kind::new("button")),
            false => forced::Forced::NONE,
        };
        let (on, project_id) = (self.on.clone(), self.project.id.clone());
        let (button, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| {
                if let Some(on) = &on {
                    on(&project_id, window, cx);
                }
            })),
            ..Pressable::new(
                (id.clone(), "button").into(),
                self.project.name.clone(),
                forced,
            )
        }
        .build(window, cx);
        // `transition: background var(--fast) var(--ease)`: none at rest, `--n-3` under the pointer and
        // `--pressed-paper` as it is pressed.
        let target = match (pointer.held, pointer.hovered) {
            (true, _) => colour(theme.pressed_paper),
            (false, true) => colour(theme.n_3),
            (false, false) => colour(theme.n_3).opacity(0.),
        };
        let wash = eased((id.clone(), "wash"), target, window, cx);
        let button = button
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .min_h(px(32.))
            .px(px(8.))
            .rounded(px(tokens::R))
            .bg(wash)
            .text_size(px(13.))
            .font_weight(FontWeight(560.))
            .text_color(colour(theme.t_1))
            .child(ProjectMark::new(self.project.seed.clone(), self.project.ink).size(15.))
            .child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_overflow(TextOverflow::Truncate("…".into()))
                    .whitespace_nowrap()
                    .child(self.project.name.clone()),
            )
            .when(pointer.focus_visible, |button| {
                button.child(focus_ring(tokens::R, FOCUS_OFFSET, cx))
            })
            .observe();
        div()
            .id(id)
            .role(Role::ListItem)
            .child(button)
            .observe()
            .into_any_element()
    }
}
