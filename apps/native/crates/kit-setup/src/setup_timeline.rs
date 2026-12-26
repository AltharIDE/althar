//! `setup/SetupTimeline`: a repository's setup (ADR-080), opened: a task's folder through its life, top to bottom on
//! one wire. What is copied in from the person's checkout, then the commands run in order, then the lead starts and
//! the task works; and what runs as its folder goes, its teardown. Each line is changed where it is: pressed, it is a
//! field (Enter or leaving it keeps it, Escape leaves it as it was, emptied it goes); on hover a command moves up or
//! goes; each step adds one at its foot, in a field that stays open for the next. Under the wire, whose it is (an
//! agent asks before changing the person's), why the last change didn't hold, and a way to hand it back for an agent
//! to record again. It stands on the page's canvas, each step's lines on a panel of their own: never a card in a card.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, Field, Form, IconButton, IconButtonSize, Pressable,
        Problem, ProblemSize, Provide,
    },
};
use althar_words::{types::SetupTimelineText, words};
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent, MouseDownEvent,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Subscription, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/SetupTimeline/SetupTimeline.module.css");

/// Who has a setup as it is: an agent that recorded it, or the person who changed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupBy {
    Agent,
    Person,
}

/// A repository's setup: what is copied in, what runs, and what undoes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderSetup {
    pub copy: Vec<SharedString>,
    pub commands: Vec<SharedString>,
    /// What undoes what the commands started outside the folder, run in it just before it goes; absent from an older
    /// workspace.
    pub teardown: Option<Vec<SharedString>>,
    pub by: Option<SetupBy>,
}

/// The setup as the person changed it: the whole of it, its empty lines gone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupLines {
    pub copy: Vec<SharedString>,
    pub commands: Vec<SharedString>,
    pub teardown: Vec<SharedString>,
}

/// A step of a folder's life that has lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SetupPart {
    Copy,
    Commands,
    Teardown,
}

impl SetupPart {
    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            SetupPart::Copy => "copy",
            SetupPart::Commands => "commands",
            SetupPart::Teardown => "teardown",
        }
    }

    /// Its mark on the wire.
    fn icon(self) -> IconName {
        match self {
            SetupPart::Copy => IconName::Copy,
            SetupPart::Commands => IconName::Terminal,
            SetupPart::Teardown => IconName::Remove,
        }
    }

    fn of(self, each: &althar_words::types::KitSetupSetupTimelineSteps) -> &'static str {
        match self {
            SetupPart::Copy => each.copy,
            SetupPart::Commands => each.commands,
            SetupPart::Teardown => each.teardown,
        }
    }
}

impl SetupLines {
    fn of(&self, part: SetupPart) -> &Vec<SharedString> {
        match part {
            SetupPart::Copy => &self.copy,
            SetupPart::Commands => &self.commands,
            SetupPart::Teardown => &self.teardown,
        }
    }

    /// With `part`'s lines `lines`, the empty ones gone.
    pub fn with(&self, part: SetupPart, lines: Vec<SharedString>) -> SetupLines {
        let lines = lines.into_iter().filter(|one| !one.is_empty()).collect();
        let mut next = self.clone();
        match part {
            SetupPart::Copy => next.copy = lines,
            SetupPart::Commands => next.commands = lines,
            SetupPart::Teardown => next.teardown = lines,
        }
        next
    }
}

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SetupTimelineProps {
    /// `None` until an agent records it.
    pub setup: Option<FolderSetup>,
    /// Why the last change didn't hold.
    pub error: Option<SharedString>,
}

type Changed = Rc<dyn Fn(&SetupLines, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Said = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
/// Leaves a field, keeping what is typed or not.
type Kept = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A repository's setup, as a task's folder lives it: each line changed where it is.
#[derive(IntoElement)]
pub struct SetupTimeline {
    id: ElementId,
    props: SetupTimelineProps,
    on_change: Option<Changed>,
    on_clear: Option<Then>,
    open_line: Option<usize>,
}

impl SetupTimeline {
    pub fn new(id: impl Into<ElementId>, setup: Option<FolderSetup>) -> SetupTimeline {
        SetupTimeline {
            id: id.into(),
            props: SetupTimelineProps { setup, error: None },
            on_change: None,
            on_clear: None,
            open_line: None,
        }
    }

    pub fn props(mut self, props: SetupTimelineProps) -> SetupTimeline {
        self.props = props;
        self
    }

    pub fn error(mut self, error: impl Into<SharedString>) -> SetupTimeline {
        self.props.error = Some(error.into());
        self
    }

    /// Its `nth` line, counted from the first step's, open as it is first drawn, and kept open where the focus
    /// leaves it: as the web's stories hold one.
    pub fn open_line(mut self, nth: usize) -> SetupTimeline {
        self.open_line = Some(nth);
        self
    }

    /// The setup as the person changed it.
    pub fn on_change(
        mut self,
        on: impl Fn(&SetupLines, &mut Window, &mut App) + 'static,
    ) -> SetupTimeline {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Hands it back, kept no more, for an agent to record again.
    pub fn on_clear(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SetupTimeline {
        self.on_clear = Some(Rc::new(on));
        self
    }
}

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// Whether `event` is Escape going down.
fn escape(event: &KeyDownEvent) -> bool {
    event.keystroke.key == "escape"
}

/// What a line's field keeps while it is open.
#[derive(Default)]
struct Open {
    /// What is typed; `None` while it is shut.
    typed: Option<SharedString>,
    /// Set once it is kept or left, so the blur as the field goes neither keeps it again nor keeps what Escape left.
    settled: bool,
    /// The field has been drawn, and asked for the focus.
    started: bool,
    heard: Option<Subscription>,
    /// How many times the foot's field was emptied for the next line: each is a field of its own.
    round: usize,
}

/// The field a line or a step's foot opens: its words, with the focus as it opens, what is typed kept, and its
/// leaving heard (the focus going out of it). What it holds is chosen whole as it opens.
#[allow(clippy::too_many_arguments)]
fn field(
    id: ElementId,
    open: &Entity<Open>,
    first: &SharedString,
    label: &'static str,
    on_blur: Then,
    window: &mut Window,
    cx: &mut App,
) -> Field {
    let focus = Rc::new(Cell::new(false));
    // The field took the focus as it was last drawn: what has it now is its line, whose leaving is heard.
    if open.read(cx).started
        && open.read(cx).heard.is_none()
        && let Some(line) = window.focused(cx)
    {
        let heard = window.on_focus_out(&line, cx, move |_, window, cx| on_blur(window, cx));
        open.update(cx, |open, _| open.heard = Some(heard));
    }
    if !open.read(cx).started {
        open.update(cx, |open, _| open.started = true);
        focus.set(true);
        window.refresh();
    }
    let typed = open.downgrade();
    Field::new(id)
        .spell_check(false)
        .default_value(first.to_string())
        .focus_when(focus)
        .selects_on_focus()
        .aria_label(label)
        .on_change(move |value, _, cx| {
            if let Some(open) = typed.upgrade() {
                let value = value.clone();
                open.update(cx, |open, _| {
                    if open.typed.is_some() {
                        open.typed = Some(value);
                    }
                });
            }
        })
}

/// A press anywhere else takes the focus from the line being typed, as a browser's does: GPUI keeps it where it was
/// until something takes it, so a line left that way would never be kept.
fn left() -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    |_, window, cx| window.blur(cx)
}

/// A line of a step: its words, pressed to change them; on hover, up and out.
#[derive(IntoElement)]
struct Line {
    id: ElementId,
    value: SharedString,
    n: usize,
    file: bool,
    label: &'static str,
    t: SetupTimelineText,
    on_change: Said,
    /// Moves it up one; `None` for the first, and for a file, whose order doesn't matter.
    on_up: Option<Then>,
    on_remove: Then,
    /// Open from the first, and held so.
    held: bool,
}

impl RenderOnce for Line {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let typed = self.held.then(|| self.value.clone());
        let open = window.use_keyed_state((id.clone(), "open"), cx, move |_, _| Open {
            typed,
            ..Open::default()
        });
        let mark = el(&STYLES, "mark").tag("span").map(|mark| match self.file {
            true => mark.glyph(Icon::new(IconName::File).size(12.)),
            false => mark.text(self.n.to_string()),
        });
        if open.read(cx).typed.is_some() {
            let finish: Kept = {
                let (open, value, on_change) =
                    (open.downgrade(), self.value.clone(), self.on_change.clone());
                Rc::new(move |keep, window, cx| {
                    let Some(open) = open.upgrade() else { return };
                    let typed = match open.read(cx) {
                        Open { settled: true, .. } | Open { typed: None, .. } => return,
                        Open {
                            typed: Some(typed), ..
                        } => SharedString::from(typed.trim().to_owned()),
                    };
                    open.update(cx, |open, _| {
                        *open = Open {
                            settled: true,
                            ..Open::default()
                        }
                    });
                    if keep && typed != value {
                        on_change(typed, window, cx);
                    }
                    window.refresh();
                })
            };
            let (keep, leave, blur) = (finish.clone(), finish.clone(), finish);
            let field = field(
                sub(&id, "field"),
                &open,
                &self.value,
                self.label,
                Rc::new({
                    let held = self.held;
                    move |window, cx| {
                        if !held {
                            blur(true, window, cx)
                        }
                    }
                }),
                window,
                cx,
            );
            let form = el(&STYLES, "line")
                .tag("form")
                .known_by(sub(&id, "form"))
                .attr("data-editing", "")
                .on_div(
                    div()
                        .on_key_down(move |event, window, cx| {
                            if escape(event) {
                                // Leaving the line, not what it is on.
                                cx.stop_propagation();
                                leave(false, window, cx);
                            }
                        })
                        .on_mouse_down_out(left()),
                )
                .child(mark)
                .child(el(&STYLES, "edit").styling(field));
            return Provide::new(
                Rc::new(Form::new(Rc::new(move |window, cx| keep(true, window, cx)))),
                form,
            )
            .into_any_element();
        }
        let words_id = sub(&id, "words");
        let (opening, value) = (open.clone(), self.value.clone());
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| {
                opening.update(cx, |open, _| {
                    *open = Open {
                        typed: Some(value.clone()),
                        ..Open::default()
                    }
                });
                window.refresh();
            })),
            description: Some(self.t.change.into()),
            ..Pressable::new(
                words_id.clone(),
                self.value.clone(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        let (on_remove, value) = (self.on_remove, self.value.clone());
        // The web's `<code>`, which the tree has as code.
        let code = sub(&id, "code");
        let code = El::new()
            .tag("code")
            // A box of its own, so that its words are painted in it: among its button's, it has none in the tree.
            .style("display", "block")
            .style("overflow", "hidden")
            .style("text-overflow", "ellipsis")
            .id(code.clone())
            .on(div().id(code).role(Role::Code))
            .observed()
            .text(value.clone());
        el(&STYLES, "line")
            .id(id.clone())
            .child(mark)
            .child(
                el(&STYLES, "words")
                    .tag("button")
                    .attr("data-line", "")
                    .id(words_id)
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .child(code),
            )
            .child(
                el(&STYLES, "actions")
                    .tag("span")
                    .when_some(self.on_up, |actions, on_up| {
                        actions.element(
                            IconButton::new(sub(&id, "up"), IconName::Up, self.t.earlier(&value))
                                .size(IconButtonSize::Small)
                                .on_click(move |_, window, cx| on_up(window, cx)),
                        )
                    })
                    .element(
                        IconButton::new(
                            sub(&id, "remove"),
                            IconName::Close,
                            match self.file {
                                true => self.t.drop.copy(&value),
                                false => self.t.drop.run(&value),
                            },
                        )
                        .size(IconButtonSize::Small)
                        .on_click(move |_, window, cx| on_remove(window, cx)),
                    ),
            )
            .into_any_element()
    }
}

/// A step's foot: a line to add one, open until it is left, so several go in one after another.
#[derive(IntoElement)]
struct Adding {
    id: ElementId,
    part: SetupPart,
    t: SetupTimelineText,
    on_add: Said,
}

impl RenderOnce for Adding {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| Open::default());
        let mark = el(&STYLES, "mark")
            .tag("span")
            .glyph(Icon::new(IconName::Plus).size(12.));
        let add = self.part.of(&self.t.add);
        if open.read(cx).typed.is_none() {
            let button_id = sub(&id, "add");
            let opening = open.clone();
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(move |_, window, cx| {
                    opening.update(cx, |open, _| {
                        *open = Open {
                            typed: Some("".into()),
                            ..Open::default()
                        }
                    });
                    window.refresh();
                })),
                ..Pressable::new(
                    button_id.clone(),
                    add.into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            return el(&STYLES, "adding")
                .tag("button")
                .id(button_id)
                .pointer(pointer)
                .on(root)
                .observed()
                .child(mark)
                .text(add)
                .into_any_element();
        }
        // What is typed, cut of the room round it; nothing where it is shut or left already.
        let typed = |open: &Open| match open {
            Open { settled: true, .. } | Open { typed: None, .. } => None,
            Open {
                typed: Some(typed), ..
            } => Some(SharedString::from(typed.trim().to_owned())),
        };
        let leave: Kept = {
            let (open, on_add) = (open.downgrade(), self.on_add.clone());
            Rc::new(move |keep, window, cx| {
                let Some(open) = open.upgrade() else { return };
                let Some(said) = typed(open.read(cx)) else {
                    return;
                };
                open.update(cx, |open, _| {
                    *open = Open {
                        settled: true,
                        ..Open::default()
                    }
                });
                if keep && !said.is_empty() {
                    on_add(said, window, cx);
                }
                window.refresh();
            })
        };
        let (blur, out) = (leave.clone(), leave);
        let round = open.read(cx).round;
        let field = field(
            sub(&id, format!("field-{round}")),
            &open,
            &"".into(),
            add,
            Rc::new(move |window, cx| blur(true, window, cx)),
            window,
            cx,
        )
        .placeholder(self.part.of(&self.t.placeholder));
        // Enter adds what is typed and leaves the field open, empty, for the next.
        let submit = {
            let (open, on_add) = (open.downgrade(), self.on_add);
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(open) = open.upgrade() else { return };
                let Some(said) = typed(open.read(cx)) else {
                    return;
                };
                if !said.is_empty() {
                    on_add(said, window, cx);
                }
                // An empty field of its own for the next, with the focus.
                open.update(cx, |open, _| {
                    *open = Open {
                        typed: Some("".into()),
                        round: open.round + 1,
                        ..Open::default()
                    }
                });
                window.refresh();
            })
        };
        let form = el(&STYLES, "line")
            .tag("form")
            // Known by what it is of: by how many lines are over it, its field would be another as one goes.
            .known_by(sub(&id, "form"))
            .attr("data-editing", "")
            .on_div(
                div()
                    .on_key_down(move |event, window, cx| {
                        if escape(event) {
                            cx.stop_propagation();
                            out(false, window, cx);
                        }
                    })
                    .on_mouse_down_out(left()),
            )
            .child(mark)
            .child(el(&STYLES, "edit").styling(field));
        Provide::new(Rc::new(Form::new(submit)), form).into_any_element()
    }
}

impl RenderOnce for SetupTimeline {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.setup.setup_timeline;
        let id = self.id;
        // Handing it back takes every line with it, so it asks first, where the button was.
        let asking = window.use_keyed_state((id.clone(), "asking"), cx, |_, _| false);
        let asked = window.use_keyed_state((id.clone(), "asked"), cx, |_, _| false);
        let setup = self.props.setup;
        let parts = SetupLines {
            copy: setup
                .as_ref()
                .map(|one| one.copy.clone())
                .unwrap_or_default(),
            commands: setup
                .as_ref()
                .map(|one| one.commands.clone())
                .unwrap_or_default(),
            teardown: setup
                .as_ref()
                .and_then(|one| one.teardown.clone())
                .unwrap_or_default(),
        };
        let on_change = self.on_change;
        let open_line = self.open_line;
        let drawn = std::cell::Cell::new(0);
        let step = |part: SetupPart, window: &mut Window, cx: &mut App| {
            let _ = (&window, &cx);
            let lines = parts.of(part).clone();
            let file = part == SetupPart::Copy;
            let step_id = sub(&id, format!("step-{}", part.as_str()));
            let set = {
                let (parts, on_change) = (parts.clone(), on_change.clone());
                move |lines: Vec<SharedString>, window: &mut Window, cx: &mut App| {
                    if let Some(on_change) = &on_change {
                        on_change(&parts.with(part, lines), window, cx);
                    }
                }
            };
            let set = Rc::new(set);
            let rows = lines.iter().enumerate().map(|(index, one)| {
                let (changed, up, out) = (set.clone(), set.clone(), set.clone());
                let (all, all_up, all_out) = (lines.clone(), lines.clone(), lines.clone());
                let held = open_line == Some(drawn.replace(drawn.get() + 1));
                Line {
                    held,
                    id: sub(&step_id, format!("line-{index}:{one}")),
                    value: one.clone(),
                    n: index + 1,
                    file,
                    label: part.of(&t.field),
                    t,
                    on_change: Rc::new(move |value, window, cx| {
                        let mut next = all.clone();
                        next[index] = value;
                        changed(next, window, cx);
                    }),
                    on_up: (!file && index > 0).then(|| -> Then {
                        Rc::new(move |window, cx| {
                            let mut next = all_up.clone();
                            next.swap(index - 1, index);
                            up(next, window, cx);
                        })
                    }),
                    on_remove: Rc::new(move |window, cx| {
                        let mut next = all_out.clone();
                        next.remove(index);
                        out(next, window, cx);
                    }),
                }
            });
            let (added, all) = (set.clone(), lines.clone());
            el(&STYLES, "step")
                .tag("section")
                .attr("data-part", part.as_str())
                .on(div()
                    .id(step_id.clone())
                    .role(Role::Region)
                    .aria_label(part.of(&t.steps)))
                .observed()
                .child(
                    el(&STYLES, "node")
                        .tag("span")
                        .glyph(Icon::new(part.icon()).size(13.)),
                )
                .child(
                    el(&STYLES, "stepHead")
                        .child(el(&STYLES, "stepName").tag("span").text(part.of(&t.steps)))
                        .child(
                            el(&STYLES, "stepCount")
                                .tag("span")
                                .text(match lines.len() {
                                    0 => part.of(&t.none).to_owned(),
                                    n => t.count(part.as_str(), n as f64),
                                }),
                        ),
                )
                .child(
                    rows.fold(el(&STYLES, "lines"), |lines, row| lines.element(row))
                        .element(Adding {
                            id: sub(&step_id, "adding"),
                            part,
                            t,
                            on_add: Rc::new(move |value, window, cx| {
                                let mut next = all.clone();
                                next.push(value);
                                added(next, window, cx);
                            }),
                        }),
                )
        };
        let (copy, commands, teardown) = (
            step(SetupPart::Copy, window, cx),
            step(SetupPart::Commands, window, cx),
            step(SetupPart::Teardown, window, cx),
        );

        let is_asking = *asking.read(cx);
        let clearing = focus_handle(&sub(&id, "clear"), window, cx);
        if is_asking != *asked.read(cx) {
            asked.update(cx, |asked, _| *asked = is_asking);
            if is_asking {
                clearing.focus(window, cx);
            }
        }
        let by = match &setup {
            None => t.unrecorded,
            Some(setup) if setup.by == Some(SetupBy::Agent) => t.by_agent,
            Some(_) => t.by_person,
        };
        let foot = el(&STYLES, "foot")
            .child(el(&STYLES, "by").tag("span").text(by))
            .when_some(self.props.error, |foot, error| {
                foot.element(Problem::new(sub(&id, "error"), error).size(ProblemSize::Small))
            })
            .when(setup.is_some(), |foot| match is_asking {
                true => {
                    let (cleared, kept, stay) = (asking.clone(), asking.clone(), asking.clone());
                    let on_clear = self.on_clear.clone();
                    foot.child(
                        el(&STYLES, "sure")
                            .tag("span")
                            // Escape, from either of its buttons, keeps it.
                            .on_div(div().on_key_down(move |event, window, cx| {
                                if escape(event) {
                                    cx.stop_propagation();
                                    stay.update(cx, |asking, _| *asking = false);
                                    window.refresh();
                                }
                            }))
                            .child(el(&STYLES, "sureWords").tag("span").text(t.sure))
                            .element(
                                Button::new(sub(&id, "clear"), t.clear)
                                    .variant(ButtonVariant::Danger)
                                    .size(ButtonSize::Small)
                                    .track_focus(&clearing)
                                    .on_click(move |_, window, cx| {
                                        cleared.update(cx, |asking, _| *asking = false);
                                        if let Some(on_clear) = &on_clear {
                                            on_clear(window, cx);
                                        }
                                        window.refresh();
                                    }),
                            )
                            .element(
                                Button::new(sub(&id, "keep"), t.keep)
                                    .variant(ButtonVariant::Quiet)
                                    .size(ButtonSize::Small)
                                    .on_click(move |_, window, cx| {
                                        kept.update(cx, |asking, _| *asking = false);
                                        window.refresh();
                                    }),
                            ),
                    )
                }
                false => {
                    let ask = asking.clone();
                    foot.element(
                        Button::new(sub(&id, "again"), t.again)
                            .variant(ButtonVariant::Quiet)
                            .size(ButtonSize::Small)
                            .icon(IconName::Reload)
                            .on_click(move |_, window, cx| {
                                ask.update(cx, |asking, _| *asking = true);
                                window.refresh();
                            }),
                    )
                }
            });

        el(&STYLES, "setup")
            .child(copy)
            .child(commands)
            .child(
                el(&STYLES, "lead")
                    .child(
                        el(&STYLES, "node")
                            .tag("span")
                            .attr("data-lead", "")
                            .glyph(Icon::new(IconName::Agents).size(13.)),
                    )
                    .child(el(&STYLES, "leadWords").tag("span").text(t.lead)),
            )
            .child(teardown)
            .child(foot)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement as _, Role, SharedString, TestAppContext, VisualTestContext};

    use super::{FolderSetup, SetupBy, SetupLines, SetupTimeline};
    use crate::harness::{Count, app, click, frame, keys, nodes, open};

    const COMMANDS: &str = "Then it runs, in order";
    const FILES: &str = "Copied in from your checkout";

    fn strings(of: &[&str]) -> Vec<SharedString> {
        of.iter().map(|one| (*one).into()).collect()
    }

    fn setup() -> FolderSetup {
        FolderSetup {
            by: Some(SetupBy::Agent),
            copy: strings(&[".env"]),
            commands: strings(&["bun install", "bun run build"]),
            teardown: Some(Vec::new()),
        }
    }

    fn lines(copy: &[&str], commands: &[&str], teardown: &[&str]) -> SetupLines {
        SetupLines {
            copy: strings(copy),
            commands: strings(commands),
            teardown: strings(teardown),
        }
    }

    type Changes = Rc<RefCell<Vec<SetupLines>>>;

    fn show<'a>(
        app: &'a mut TestAppContext,
        setup: Option<FolderSetup>,
        error: Option<&'static str>,
        changes: &Changes,
        cleared: &Count,
    ) -> &'a mut VisualTestContext {
        let (changes, cleared) = (changes.clone(), cleared.clone());
        open(app, move |_, _| {
            let (changes, cleared) = (changes.clone(), cleared.clone());
            let mut timeline = SetupTimeline::new("setup", setup.clone())
                .on_change(move |lines, _, _| changes.borrow_mut().push(lines.clone()))
                .on_clear(move |_, _| cleared.bump());
            if let Some(error) = error {
                timeline = timeline.error(error);
            }
            timeline.into_any_element()
        })
    }

    fn painted(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    fn step(cx: &mut VisualTestContext, name: &str) -> Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::Region && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no step named {name:?}"))
    }

    /// The buttons in a step, or in the whole of it.
    fn buttons(cx: &mut VisualTestContext, within: Option<&str>) -> Vec<Node> {
        let within = within.map(|name| step(cx, name).bounds);
        nodes(cx)
            .into_iter()
            .filter(|node| {
                node.node.role() == Role::Button
                    && within.is_none_or(|step| step.contains(&node.bounds.center()))
            })
            .collect()
    }

    fn button(cx: &mut VisualTestContext, within: Option<&str>, name: &str) -> Option<Node> {
        buttons(cx, within)
            .into_iter()
            .find(|node| node.node.label() == Some(name))
    }

    fn press(cx: &mut VisualTestContext, within: Option<&str>, name: &str) {
        let button = button(cx, within, name).unwrap_or_else(|| panic!("no button named {name:?}"));
        click(button.bounds.center(), cx);
        // A field it opens takes the focus as it is next drawn.
        frame(cx);
        frame(cx);
    }

    fn typed(cx: &mut VisualTestContext, words: &str) {
        cx.simulate_input(words);
        frame(cx);
    }

    #[test]
    fn leaves_a_line_as_it_was_with_escape_and_the_blur_as_its_field_goes_keeps_nothing() {
        let changes = Changes::default();
        let mut app = app();
        let cx = show(&mut app, Some(setup()), None, &changes, &Default::default());
        press(cx, Some(FILES), ".env");
        typed(cx, ".local");
        // Escape shuts the field, and the focus leaves it as it goes.
        keys("escape", cx);
        frame(cx);
        assert!(changes.borrow().is_empty());
        assert!(button(cx, Some(FILES), ".env").is_some());
    }

    #[test]
    fn says_each_line_as_code() {
        let changes = Changes::default();
        let mut app = app();
        let cx = show(&mut app, Some(setup()), None, &changes, &Default::default());
        // Where its words are painted is kept only when asked.
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        for (name, lines) in [(COMMANDS, 2), (FILES, 1)] {
            let within = step(cx, name).bounds;
            let code = nodes(cx)
                .into_iter()
                .filter(|node| {
                    node.node.role() == Role::Code
                        && within.contains(&node.bounds.center())
                        // Its words are painted in it.
                        && !node.lines.is_empty()
                })
                .count();
            assert_eq!(code, lines, "{name}");
        }
    }

    #[test]
    fn takes_a_line_emptied_out() {
        let changes = Changes::default();
        let mut app = app();
        let cx = show(&mut app, Some(setup()), None, &changes, &Default::default());
        press(cx, Some(COMMANDS), "bun run build");
        keys("end", cx);
        for _ in "bun run build".chars() {
            keys("backspace", cx);
        }
        keys("enter", cx);
        assert_eq!(
            changes.borrow().last(),
            Some(&lines(&[".env"], &["bun install"], &[]))
        );
    }

    #[test]
    fn moves_a_command_up_and_takes_one_out_a_file_has_no_order_to_move_in() {
        let changes = Changes::default();
        let mut app = app();
        let cx = show(&mut app, Some(setup()), None, &changes, &Default::default());
        assert!(button(cx, Some(COMMANDS), "Run bun install earlier").is_none());
        press(cx, Some(COMMANDS), "Run bun run build earlier");
        assert_eq!(
            changes.borrow().last(),
            Some(&lines(&[".env"], &["bun run build", "bun install"], &[]))
        );
        press(cx, Some(COMMANDS), "Run bun install no more");
        assert_eq!(
            changes.borrow().last(),
            Some(&lines(&[".env"], &["bun run build"], &[]))
        );
        assert!(!buttons(cx, Some(FILES)).iter().any(|button| {
            button
                .node
                .label()
                .is_some_and(|name| name.ends_with("earlier"))
        }));
        press(cx, Some(FILES), "Copy .env no more");
        assert_eq!(
            changes.borrow().last(),
            Some(&lines(&[], &["bun install", "bun run build"], &[]))
        );
    }

    #[test]
    fn says_whose_it_is_why_the_last_change_didnt_hold_and_hands_it_back_for_an_agent_to_record_again()
     {
        let cleared = Count::default();
        let mut app = app();
        let cx = show(
            &mut app,
            Some(setup()),
            Some("Couldn’t keep the setup."),
            &Default::default(),
            &cleared,
        );
        let said = painted(cx);
        assert!(
            said.join(" ")
                .contains("Recorded by an agent as it set a task up; yours once you change it"),
            "{said:?}"
        );
        let alert = nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::Alert)
            .expect("the alert");
        assert!(
            said[alert.lines.clone()]
                .join(" ")
                .contains("Couldn’t keep the setup.")
        );
        // Asked first: Keep it, or Escape, leaves it as it is.
        press(cx, None, "Let an agent record it again");
        let said = painted(cx).join(" ");
        assert!(
            said.contains("Clear this setup? The next task’s agent records it again."),
            "{said}"
        );
        press(cx, None, "Keep it");
        press(cx, None, "Let an agent record it again");
        keys("escape", cx);
        assert!(button(cx, None, "Clear it").is_none());
        assert_eq!(cleared.get(), 0);
        press(cx, None, "Let an agent record it again");
        press(cx, None, "Clear it");
        assert_eq!(cleared.get(), 1);
    }

    #[test]
    fn says_the_persons_is_theirs_and_none_recorded_has_nothing_to_hand_back() {
        let mut app = app();
        let cx = show(
            &mut app,
            Some(FolderSetup {
                by: Some(SetupBy::Person),
                ..setup()
            }),
            None,
            &Default::default(),
            &Default::default(),
        );
        let said = painted(cx).join(" ");
        assert!(
            said.contains("Yours: an agent asks before it changes it"),
            "{said}"
        );
        let mut app = crate::harness::app();
        let cx = show(
            &mut app,
            None,
            None,
            &Default::default(),
            &Default::default(),
        );
        let said = painted(cx);
        assert!(
            said.join(" ")
                .contains("An agent records one as it first sets a task up"),
            "{said:?}"
        );
        assert!(said.iter().any(|line| line == "Nothing run"), "{said:?}");
        assert!(button(cx, None, "Let an agent record it again").is_none());
    }

    /// A press on the page, away from everything, as `userEvent.click(document.body)`.
    fn leave(cx: &mut VisualTestContext) {
        click(gpui_kit::point(gpui_kit::px(1500.), gpui_kit::px(900.)), cx);
        frame(cx);
        frame(cx);
    }

    #[test]
    fn keeps_a_line_changed_as_the_person_leaves_it_and_only_where_it_changed() {
        let changes = Changes::default();
        let mut app = app();
        let cx = show(&mut app, Some(setup()), None, &changes, &Default::default());
        // Focus is only heard leaving in the window that has it.
        cx.update(|window, _| window.activate_window());
        press(cx, Some(COMMANDS), "bun install");
        keys("end", cx);
        typed(cx, " --frozen-lockfile  ");
        leave(cx);
        assert_eq!(
            *changes.borrow(),
            [lines(
                &[".env"],
                &["bun install --frozen-lockfile", "bun run build"],
                &[]
            )]
        );
        // Opened and left as it was, nothing is kept.
        press(cx, Some(COMMANDS), "bun run build");
        keys("enter", cx);
        frame(cx);
        assert_eq!(changes.borrow().len(), 1);
    }

    #[test]
    fn a_line_opened_is_typed_over() {
        let changes = Changes::default();
        let mut app = app();
        let cx = show(&mut app, Some(setup()), None, &changes, &Default::default());
        press(cx, Some(FILES), ".env");
        typed(cx, ".env.local");
        keys("enter", cx);
        assert_eq!(
            *changes.borrow(),
            [lines(
                &[".env.local"],
                &["bun install", "bun run build"],
                &[]
            )]
        );
    }

    #[test]
    fn adds_several_to_a_step_one_after_another_and_nothing_escape_leaves() {
        let changes = Changes::default();
        let mut app = app();
        let cx = show(&mut app, None, None, &changes, &Default::default());
        const AFTER: &str = "As its folder goes";
        // Focus is only heard leaving in the window that has it.
        cx.update(|window, _| window.activate_window());
        press(cx, Some(AFTER), "Add a command");
        typed(cx, "docker compose down");
        keys("enter", cx);
        frame(cx);
        // The field still has the focus: what is typed next goes in it, and is kept as it is left.
        typed(cx, "rm -rf .cache");
        leave(cx);
        assert_eq!(
            *changes.borrow(),
            [
                lines(&[], &[], &["docker compose down"]),
                lines(&[], &[], &["rm -rf .cache"])
            ]
        );
        press(cx, Some(AFTER), "Add a command");
        typed(cx, "make clean");
        keys("escape", cx);
        leave(cx);
        assert_eq!(changes.borrow().len(), 2);
    }

    /// The field stays for the next line when what was added is refused: the lines go back, and why is said.
    #[test]
    fn a_line_refused_leaves_the_field_open_for_another() {
        let shown = Rc::new(RefCell::new((setup(), None::<&'static str>)));
        let mut app = app();
        let drawn = shown.clone();
        let cx = open(&mut app, move |_, _| {
            let (setup, error) = drawn.borrow().clone();
            let added = drawn.clone();
            let mut timeline =
                SetupTimeline::new("setup", Some(setup)).on_change(move |lines, window, _| {
                    let mut shown = added.borrow_mut();
                    shown.0.copy.clone_from(&lines.copy);
                    window.refresh();
                });
            if let Some(error) = error {
                timeline = timeline.error(error);
            }
            timeline.into_any_element()
        });
        cx.update(|window, _| window.activate_window());
        press(cx, Some(FILES), "Add a file");
        typed(cx, "../secrets.env");
        keys("enter", cx);
        frame(cx);
        assert_eq!(shown.borrow().0.copy.len(), 2);
        shown.borrow_mut().1 = Some("Name each file from the root");
        cx.update(|window, _| window.refresh());
        frame(cx);
        shown.borrow_mut().0.copy.pop();
        cx.update(|window, _| window.refresh());
        frame(cx);
        frame(cx);
        typed(cx, ".env.local");
        keys("enter", cx);
        assert_eq!(shown.borrow().0.copy, strings(&[".env", ".env.local"]));
    }
}
