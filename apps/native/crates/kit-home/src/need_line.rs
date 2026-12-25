//! `home/NeedLine`: a call that needs the person, as a line across the home: what kind of call, then what it is, with
//! the command an agent asks to run or a few words to answer by, whose it is, and its answers, the one that matters
//! most in violet. A call answered in place stays its line, quiet, with what was said where its answers were. Lines
//! sit on one sheet, ruled apart ([`NeedList`]), which tells them whether to say whose they are and their titles'
//! rank, as the web's context does ([`Provide`]).
//!
//! The web's `title` on the heading (the whole title on hover, where it is cut) has no counterpart in GPUI.

use std::rc::Rc;

use althar_kit::{
    code::command_glance::command_glance,
    control::focus_handle,
    css::{El, Module, el},
    dom::focus_quietly::focus_quietly,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::ObservePart as _,
    primitives::{
        ClickHandler, HeadingLevel, Pressable, Provide, VisuallyHidden, after_frame, provided,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{ProjectRef, ProjectWord};

static STYLES: Module = Module::new("home/NeedLine/NeedLine.module.css");
/// `primitives/Code`'s module: the glance's command is a `<Code>`, drawn from it here.
static CODE: Module = Module::new("primitives/Code/Code.module.css");

/// The said answer's glyph's size, as its `<Icon size={12}>` says it.
const SAID: f32 = 12.;

/// What was said to a call answered where it is, standing where its answers were.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeedAnswer {
    /// What was said, in a word: Once, Always, Never.
    pub said: SharedString,
    /// Quieter, after it: where it was kept, or what to do instead.
    #[serde(default)]
    pub note: Option<SharedString>,
    /// A no: a cross where a yes has a check.
    #[serde(default)]
    pub denied: bool,
}

/// What a story's JSON gives a line beside its slots.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeedLineProps {
    /// What kind of call, in a word or two: Permission, Ready to accept, Decision, Stuck.
    pub kind: SharedString,
    pub project: ProjectRef,
    /// The task it comes from, by number, read out.
    #[serde(default)]
    pub task: Option<SharedString>,
    pub title: SharedString,
    /// The command an agent asks to run, drawn as code.
    #[serde(default)]
    pub command: Option<SharedString>,
    /// Answered: what was said, in place of its answers, and the line quiet.
    #[serde(default)]
    pub answer: Option<NeedAnswer>,
    /// Just answered here: focus moves to the line, so it isn't lost with the button pressed.
    #[serde(default)]
    pub focus_on_mount: bool,
}

/// What a [`NeedList`] tells its lines: whether to say whose they are, and their titles' rank.
#[derive(Clone, Copy, Debug)]
struct Lines {
    whose: bool,
    heading_level: HeadingLevel,
    /// Whether a line is over it, which its rule sets it apart from.
    after: bool,
}

/// The few words to answer by.
pub enum Brief {
    Words(SharedString),
    Element(AnyElement),
}

/// A call that needs the person, as a line.
#[derive(IntoElement)]
pub struct NeedLine {
    id: ElementId,
    props: NeedLineProps,
    brief: Option<Brief>,
    actions: Vec<AnyElement>,
    on_open: Option<ClickHandler>,
    heading_level: Option<HeadingLevel>,
    style: StyleRefinement,
}

impl NeedLine {
    pub fn new(id: impl Into<ElementId>, props: NeedLineProps) -> NeedLine {
        NeedLine {
            id: id.into(),
            props,
            brief: None,
            actions: Vec::new(),
            on_open: None,
            heading_level: None,
            style: StyleRefinement::default(),
        }
    }

    /// A few words to answer by, where there is no command: the change and its checks, the choices, why it stalled.
    pub fn brief(mut self, brief: Brief) -> NeedLine {
        self.brief = Some(brief);
        self
    }

    /// Its answers: buttons, the one that matters most in violet.
    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> NeedLine {
        self.actions = actions.into_iter().collect();
        self
    }

    /// Opens its task. Without it, the title is words.
    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> NeedLine {
        self.on_open = Some(Rc::new(
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| open(window, cx),
        ));
        self
    }

    /// The title's rank in the page's outline; by default, its list's.
    pub fn heading_level(mut self, level: HeadingLevel) -> NeedLine {
        self.heading_level = Some(level);
        self
    }
}

impl Styled for NeedLine {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The command a permission asks for, once and short: its first command or two, and what they leave out.
fn glance(line_id: &ElementId, command: &str) -> El {
    let glance = command_glance(command);
    el(&STYLES, "glance")
        .attr("title", command.to_owned())
        .children(glance.lines.into_iter().map(|line| {
            el(&STYLES, "brief").tag("p").child(
                el(&CODE, "code")
                    .class(&STYLES, "command")
                    .tag("code")
                    // Each line's own, so that two asking for one command don't ease as one.
                    .on(div().id((line_id.clone(), format!("glance-{line}"))))
                    // The part the capture follows as its colour eases, once the line is answered.
                    .finish(|host| host.part("code").into_any_element())
                    .text(line),
            )
        }))
        .when_some(glance.summary, |glance, summary| {
            glance.child(el(&STYLES, "brief").tag("p").text(summary))
        })
}

impl RenderOnce for NeedLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.home.need_line;
        let lines = provided::<Lines>().map(|lines| *lines).unwrap_or(Lines {
            whose: true,
            heading_level: HeadingLevel::H3,
            after: false,
        });
        let NeedLineProps {
            kind,
            project,
            task,
            title,
            command,
            answer,
            focus_on_mount,
        } = self.props;
        let line_forced = forced::take(Kind::new("article"));
        let level = self.heading_level.unwrap_or(lines.heading_level);
        let mut host = div()
            .id(self.id.clone())
            .role(Role::Article)
            .aria_label(title.clone());
        if focus_on_mount {
            let focus = focus_handle(&self.id, window, cx);
            let moved = window.use_keyed_state((self.id.clone(), "moved"), cx, |_, _| false);
            if !*moved.read(cx) {
                moved.update(cx, |moved, _| *moved = true);
                let focus = focus.clone();
                after_frame(window, cx, move |window, cx| {
                    focus_quietly(&focus, None, window, cx)
                });
            }
            host = host.track_focus(&focus).tab_index(-1);
        }
        if let Some(answer) = &answer {
            let said = match &answer.note {
                Some(note) => format!("{} · {}", answer.said, note),
                None => answer.said.to_string(),
            };
            host = host.aria_description(format!("{kind} {said}"));
        }
        let heading = div()
            .id((self.id.clone(), "title"))
            .role(Role::Heading)
            .aria_level(level.rank())
            .aria_label(title.clone());
        let title = match self.on_open {
            Some(on_open) => {
                let (root, pointer) = Pressable {
                    on_click: Some(on_open),
                    ..Pressable::new(
                        (self.id.clone(), "open").into(),
                        title.clone(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "title")
                    .tag("h3")
                    .attr("dir", "auto")
                    .attr("title", title.clone())
                    .on(heading)
                    .observed()
                    .child(
                        el(&STYLES, "open")
                            .tag("button")
                            .attr("type", "button")
                            .pointer(pointer)
                            .on(root)
                            .observed()
                            .text(title),
                    )
            }
            None => el(&STYLES, "title")
                .tag("h3")
                .attr("dir", "auto")
                .attr("title", title.clone())
                .on(heading)
                .observed()
                .text(title),
        };
        let alone = command.is_none() && self.brief.is_none();
        let settled = answer.is_some();
        let main = el(&STYLES, "main")
            .child(title)
            .map(|main| match (command, self.brief) {
                (Some(command), _) => main.child(glance(&self.id, &command)),
                (None, Some(Brief::Words(brief))) => {
                    main.child(el(&STYLES, "brief body").tag("p").text(brief))
                }
                (None, Some(Brief::Element(brief))) => {
                    main.child(el(&STYLES, "brief body").tag("p").inline(brief))
                }
                (None, None) => main,
            });
        let whose = el(&STYLES, "whose")
            .tag("span")
            .when(lines.whose, |whose| {
                whose.child(ProjectWord::new(project).el())
            })
            .when_some(task, |whose, task| {
                // Out of the flow, as the web's is: alone, it takes no line of its own.
                whose.element(VisuallyHidden::new(text.task_read(text.task, &task)))
            });
        let actions = match answer {
            Some(answer) => Some(
                el(&STYLES, "actions").child(
                    el(&STYLES, "said")
                        .tag("span")
                        .glyph(
                            Icon::new(if answer.denied {
                                IconName::Close
                            } else {
                                IconName::Check
                            })
                            .size(SAID),
                        )
                        .text(answer.said)
                        .when_some(answer.note, |said, note| {
                            said.text(" ")
                                .child(el(&STYLES, "note").tag("span").text(format!("· {note}")))
                        }),
                ),
            ),
            None if self.actions.is_empty() => None,
            None => Some(
                self.actions
                    .into_iter()
                    .fold(el(&STYLES, "actions"), |actions, action| {
                        actions.element(action)
                    }),
            ),
        };
        el(&STYLES, "line")
            .tag("article")
            .when(alone, |line| line.class(&STYLES, "alone"))
            .when(lines.after, |line| {
                line.style("border-top", "1px solid var(--line)")
            })
            .when(settled, |line| line.class(&STYLES, "settled"))
            .when(line_forced.focus_visible, |line| {
                line.state(althar_kit::css::State::FocusVisible, true)
            })
            .on(host)
            .observed()
            .refine(&self.style)
            .child(
                el(&STYLES, "kind")
                    .tag("span")
                    .on(div().id((self.id.clone(), "kind")))
                    // The part the capture follows as its colour eases, once the line is answered.
                    .finish(|host| host.part("kind").into_any_element())
                    .text(kind),
            )
            .child(main)
            .child(whose)
            .when_some(actions, |line, actions| line.child(actions))
    }
}

/// The lines on one sheet, ruled apart; an answered one stays where it was, quiet.
#[derive(IntoElement)]
pub struct NeedList {
    id: ElementId,
    bare: bool,
    whose: bool,
    heading_level: HeadingLevel,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl NeedList {
    pub fn new(
        id: impl Into<ElementId>,
        children: impl IntoIterator<Item = AnyElement>,
    ) -> NeedList {
        NeedList {
            id: id.into(),
            bare: false,
            whose: true,
            heading_level: HeadingLevel::H3,
            children: children.into_iter().collect(),
            style: StyleRefinement::default(),
        }
    }

    /// On a sheet of its own, such as the edge's: only the rules.
    pub fn bare(mut self, bare: bool) -> NeedList {
        self.bare = bare;
        self
    }

    /// Whether its lines say whose they are; not when they are gathered under their project's name.
    pub fn whose(mut self, whose: bool) -> NeedList {
        self.whose = whose;
        self
    }

    /// Its lines' titles' rank in the page's outline.
    pub fn heading_level(mut self, level: HeadingLevel) -> NeedList {
        self.heading_level = level;
        self
    }

    /// Its tree, for a part that gives it a class of its own (`<NeedList className={s.calls}>`).
    pub fn el(self) -> El {
        let (whose, heading_level) = (self.whose, self.heading_level);
        el(&STYLES, if self.bare { "list bare" } else { "list" })
            .id(self.id)
            .refine(&self.style)
            .children(self.children.into_iter().enumerate().map(|(at, child)| {
                let lines = Rc::new(Lines {
                    whose,
                    heading_level,
                    after: at > 0,
                });
                // The rule over it is the line's own (`.list > * + *`), inside its height.
                El::new()
                    .when(at > 0, |item| item.style("border-top", "0 solid"))
                    .element(Provide::new(lines, child))
            }))
    }
}

impl Styled for NeedList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for NeedList {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el()
    }
}

/// A heading's rank from the number the web gives it (`headingLevel={2}`).
pub fn heading_level(rank: u8) -> HeadingLevel {
    match rank {
        1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        6 => HeadingLevel::H6,
        _ => HeadingLevel::H3,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use althar_kit::foundations::ProjectInk;
    use gpui_kit::{IntoElement, Role};

    use super::{NeedLine, NeedLineProps};
    use crate::{
        ProjectRef,
        harness::{app, frame, nodes, open},
    };

    fn props(title: &str) -> NeedLineProps {
        NeedLineProps {
            kind: "Question".into(),
            project: ProjectRef {
                seed: "kestrel".into(),
                ink: ProjectInk::Moss,
                name: "Kestrel".into(),
            },
            task: None,
            title: title.to_owned().into(),
            command: None,
            answer: None,
            focus_on_mount: false,
        }
    }

    // Skipped, as far as the class goes: the web reads that the article has its `alone` class; a class isn't a node
    // here, so only that the call with nothing under its title is drawn, named by its title.
    #[test]
    fn sets_a_call_with_nothing_under_its_title_apart() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            NeedLine::new("need", props("Which ledger does this read?")).into_any_element()
        });
        assert!(
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::Article
                    && node.node.label() == Some("Which ledger does this read?"))
        );
    }

    #[test]
    fn doesnt_take_the_focus_once_it_stops_asking_before_it_got_it() {
        let asking = Rc::new(Cell::new(true));
        let mut app = app();
        let on = asking.clone();
        let cx = open(&mut app, move |_, _| {
            let mut line = props("Which ledger?");
            line.focus_on_mount = on.get();
            NeedLine::new("need", line).into_any_element()
        });
        // It stops asking before the frame that would have given it the focus.
        asking.set(false);
        for _ in 0..3 {
            frame(cx);
        }
        assert!(cx.update(|window, cx| window.focused(cx).is_none()));
    }
}
