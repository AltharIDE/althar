//! The edge, drawn (the renderer's `EdgeView`): the kit's `EdgeSheet` with what waits as the home lists it, answered here
//! when a click will do and opened in Althar's window when it needs reading, and the work in progress in one line at the
//! foot. Anything's title opens its task in the window. Round the notch it is the kit's `Island`, with the sheet in ink.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use althar_kit::code::command_glance::command_glance;
use althar_kit::dom::focus_quietly::focus_quietly;
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant};
use althar_kit::text::Typed as _;
use althar_kit::theme::ActiveTheme as _;
use althar_kit_home::{
    Brief, EdgeSheet, EdgeSheetProps, EdgeTone, EdgeWork, ISLAND_HOVER, Island, IslandProps,
    IslandSaying, NeedAnswer, NeedLine, NeedLineProps, NotchSize, ProjectRef as KitProject,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, WeakEntity, Window, div,
};
use jiff::Timestamp;

use super::model::EdgeModel;
use crate::data::boards::HomeAsked;
use crate::features::home::glance::{Glancing, HomeGlance, home_glance_of};
use crate::features::home::needs::{Need, ProjectRef, Saying};
use crate::shared::calls::Glance;
use crate::shared::tasks::waiting::kind_words;
use crate::views::live::{Live, scope};

/// Where the edge is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgePlaceShown {
    /// Under Althar's mark, in the menu bar or the tray.
    Menu,
    /// Round a Mac's notch.
    Island { notch: NotchSize },
}

/// Brings Althar's window forward, on a task's thread where one is named.
type Open = Rc<dyn Fn(Option<&str>, &mut App)>;
/// Hears where something draws, as it is laid out.
type Drawn = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// What the edge asks of the app around it.
#[derive(Clone)]
pub struct EdgeHost {
    /// Althar's window, brought forward, on a task's thread where one is named.
    pub open: Open,
    /// What it draws, as it is laid out: the sheet's height, or where the island is.
    pub drawn: Drawn,
}

pub struct EdgeScreen {
    model: EdgeModel,
    host: EdgeHost,
    place: EdgePlaceShown,
    /// The island, opened as the pointer rests on it.
    open: bool,
    /// The wait to open or close it.
    later: Option<Task<()>>,
    /// The first permission's Allow once: focus goes to it as the sheet opens, once.
    allow: FocusHandle,
    focused: bool,
    _telling: Task<()>,
    _observing: Subscription,
}

pub(crate) fn kit_project(project: &ProjectRef) -> Option<KitProject> {
    Some(KitProject {
        seed: project.seed.clone().into(),
        ink: serde_json::from_value(serde_json::Value::String(project.ink.as_str().to_owned()))
            .ok()?,
        name: project.name.clone().into(),
    })
}

/// What waits on the person and what is in progress, as an edge model has it now.
pub(crate) fn glance_of(model: &EdgeModel) -> HomeGlance {
    let name = model.agent_name();
    let none = HashMap::new();
    let home = model.home();
    home_glance_of(
        home.as_ref(),
        &Glancing {
            answered: model.answered(),
            merging: &HashSet::new(),
            merged_here: &HashSet::new(),
            // Where the person's chats on no project go, once the native window keeps them.
            places: &none,
        },
        &Saying {
            refs: &none,
            agent_name: &name,
            model_name: &|agent_id, _| name(Some(agent_id)),
            glance: &|command| {
                let glance = command_glance(command);
                Glance {
                    lines: glance.lines.len(),
                    has_summary: glance.summary.is_some(),
                }
            },
            now: Timestamp::now(),
        },
    )
}

impl EdgeScreen {
    /// The edge of a workspace, followed from the start: the sheet is made as it opens, the island as it is put there.
    pub fn new(
        live: Entity<Live>,
        place: EdgePlaceShown,
        host: EdgeHost,
        cx: &mut Context<EdgeScreen>,
    ) -> EdgeScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let mut model = EdgeModel::new(workspace, &scope);
        model.follow(true);
        EdgeScreen {
            model,
            host,
            place,
            open: false,
            later: None,
            allow: cx.focus_handle(),
            focused: false,
            _telling: telling,
            _observing: cx.observe(&live, |this: &mut EdgeScreen, _, cx| {
                this.model.refresh();
                cx.notify();
            }),
        }
    }

    pub fn model(&self) -> &EdgeModel {
        &self.model
    }

    /// Whether the island is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The pointer came onto the island, or left it, as the app watches it: from an app in the background the island may
    /// not hear so itself. It opens and closes after the same rests as the kit's.
    pub fn pointed(&mut self, on: bool, cx: &mut Context<EdgeScreen>) {
        let wait: Duration = if on { ISLAND_HOVER.0 } else { ISLAND_HOVER.1 };
        self.later = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| this.set_open(on, cx));
        }));
    }

    /// Opens or closes the island: closed, the lines answered in it go.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<EdgeScreen>) {
        self.later = None;
        if self.open == open {
            return;
        }
        self.open = open;
        if !open {
            self.model.closed();
        }
        cx.notify();
    }

    fn glance(&self) -> HomeGlance {
        glance_of(&self.model)
    }

    fn answer(&mut self, call: HomeAsked, allow: bool, cx: &mut Context<EdgeScreen>) {
        let id = call.call.id.clone();
        let went = self.model.answer(call, allow);
        cx.notify();
        cx.spawn(async move |this, cx| {
            if !went.await {
                let _ = this.update(cx, |this, cx| {
                    this.model.came_back(&id);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// A need's line (`needLineOf`, as the edge asks it): a permission is answered here; anything else is a button that
    /// opens its task, as its title does.
    fn line(
        &self,
        need: &Need,
        default_answer: bool,
        me: &WeakEntity<EdgeScreen>,
    ) -> Option<AnyElement> {
        let text = &words().app.projects.needs;
        let id = SharedString::from(format!("need-{}", need.id));
        let open = {
            let (host, thread) = (self.host.clone(), need.thread_id.clone());
            move |cx: &mut App| (host.open)(Some(&thread), cx)
        };
        let answer = need.answer.as_ref().map(|answer| NeedAnswer {
            said: answer.said.clone().into(),
            note: Some(answer.note.clone().into()),
            denied: answer.denied,
        });
        let kind = need
            .answer
            .as_ref()
            .map_or(&need.kind, |answer| &answer.kind);
        let mut line = NeedLine::new(
            id,
            NeedLineProps {
                kind: kind.clone().into(),
                project: kit_project(&need.project)?,
                task: None,
                title: need.title.clone().into(),
                command: need.command.clone().map(Into::into),
                focus_on_mount: answer.is_some(),
                answer,
            },
        );
        if need.answer.is_none() {
            let button = |name: &str, words: String| {
                Button::new(SharedString::from(format!("{name}-{}", need.id)), words)
                    .size(ButtonSize::Small)
            };
            let actions: Vec<AnyElement> = if let Some(asked) = &need.permission {
                let answer = |allow: bool| {
                    let (me, asked) = (me.clone(), asked.clone());
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = me.update(cx, |this, cx| this.answer(asked.clone(), allow, cx));
                    }
                };
                let mut allow = button("allow", text.allow.to_owned())
                    .variant(ButtonVariant::Signal)
                    .on_click(answer(true));
                if default_answer {
                    allow = allow.track_focus(&self.allow);
                }
                vec![
                    button("deny", text.deny.to_owned())
                        .on_click(answer(false))
                        .into_any_element(),
                    allow.into_any_element(),
                ]
            } else {
                let question = need.kind == kind_words::question();
                let said = need
                    .opens
                    .clone()
                    .unwrap_or_else(|| if question { text.answer } else { text.look }.to_owned());
                let opens = open.clone();
                let mut look = button("open", said).on_click(move |_, _, cx| opens(cx));
                if question {
                    look = look.variant(ButtonVariant::Signal);
                }
                vec![look.into_any_element()]
            };
            line = line.actions(actions);
            if let Some(brief) = &need.brief {
                line = line.brief(Brief::Words(brief.clone().into()));
            }
        }
        Some(line.on_open(move |_, cx| open(cx)).into_any_element())
    }

    fn sheet(&self, glance: &HomeGlance, tone: EdgeTone, me: &WeakEntity<EdgeScreen>) -> EdgeSheet {
        let default_answer = glance
            .needs
            .iter()
            .find(|need| need.permission.is_some() && need.answer.is_none())
            .map(|need| need.id.clone());
        let host = self.host.clone();
        let work = &glance.edge.work;
        let mut sheet = EdgeSheet::new(
            "edge",
            EdgeSheetProps {
                waiting: glance.waiting as u32,
                work: EdgeWork {
                    in_progress: work.in_progress as u32,
                    held: Some(work.held as u32),
                },
                tone,
            },
        )
        .needs(
            glance
                .needs
                .iter()
                .filter_map(|need| self.line(need, default_answer.as_ref() == Some(&need.id), me)),
        )
        .on_open_app(move |_, cx| (host.open)(None, cx));
        if let Some(error) = self.model.error() {
            sheet = sheet.failure(error);
        }
        sheet
    }
}

impl Render for EdgeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<EdgeScreen>) -> impl IntoElement {
        let me = cx.weak_entity();
        let glance = self.glance();
        let drawn = self.host.drawn.clone();
        match self.place {
            EdgePlaceShown::Menu => {
                // As it opens, with what waits here, focus goes to the first permission's Allow once, so Enter answers it.
                // Never again while it is open: a second Enter allows nothing unread.
                if !self.focused && self.model.home().is_some() {
                    self.focused = true;
                    if window.focused(cx).is_none() {
                        let allow = self.allow.clone();
                        window.on_next_frame(move |window, cx| {
                            focus_quietly(&allow, None, window, cx);
                        });
                    }
                }
                div()
                    .size_full()
                    .bg(crate::views::style::colour(cx.theme().tokens.n_1))
                    .root_type(cx.theme())
                    .on_children_prepainted(move |children: Vec<Bounds<Pixels>>, window, cx| {
                        if let Some(sheet) = children.first() {
                            drawn(*sheet, window, cx);
                        }
                    })
                    .id("edge-menu")
                    .overflow_y_scroll()
                    .child(self.sheet(&glance, EdgeTone::Paper, &me))
                    .into_any_element()
            }
            EdgePlaceShown::Island { notch } => {
                let saying = self.model.saying().and_then(|saying| {
                    Some(IslandSaying {
                        project: kit_project(&saying.project)?,
                        kind: saying.kind.clone().into(),
                    })
                });
                let (opens, host) = (me.clone(), self.host.clone());
                // The island's own style puts it at the top of what holds it, centred: this is as large as its window,
                // which is centred on the notch.
                div()
                    .relative()
                    .size_full()
                    .root_type(cx.theme())
                    .on_children_prepainted(move |children: Vec<Bounds<Pixels>>, window, cx| {
                        if let Some(island) = children.first() {
                            drawn(*island, window, cx);
                        }
                    })
                    .child(
                        Island::new(
                            "island",
                            IslandProps {
                                notch,
                                waiting: glance.waiting as u32,
                                saying,
                                open: Some(self.open),
                                default_open: false,
                            },
                        )
                        .sheet(self.sheet(&glance, EdgeTone::Ink, &me))
                        .on_open_change(move |open, _, cx| {
                            let _ = opens.update(cx, |this, cx| this.set_open(open, cx));
                        })
                        .on_open_app(move |_, cx| (host.open)(None, cx)),
                    )
                    .into_any_element()
            }
        }
    }
}
