//! `thread/Tool`: one row per tool call, by kind: read, edit, search, run, fetch, and the rest; and `ToolGroup`, a
//! run of quiet calls folded into one line.
//!
//! ACP's statuses map to: pending and in progress (cobalt, a spinner for its glyph), completed (ink, and nothing
//! more said), failed (a red cross for its glyph, and the exit code in red where there is one). A call that never
//! ran because someone said no, or was stopped with the turn, is neither: it is set back and says so, without red.
//!
//! A command stays a row like the others: it shows once, on one line, and whole once opened, with what it printed
//! under it. Copy is an icon that shows on hover. An edit opened becomes one sheet: the row is its header and the
//! diff its body.
//!
//! On the web the toggle's hit area stretches over the whole row through its `::after`, placed against the row.
//! GPUI places what is absolute against its parent, so natively the toggle is pressed where it is drawn, which is the
//! row up to Copy and the caret.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::ToolKind, vocabulary::ToolState},
    primitives::{
        Caret, CopyButton, CopyText, Disclosure, DisclosureTrigger, Fold, OpenWith, Pressable,
        Spinner, SpinnerSize, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Window, div, prelude::FluentBuilder as _,
};

use crate::{
    part::{Held, IntoEl, holding},
    terminal::exit_shown::ExitShown,
};

static STYLES: Module = Module::new("thread/Tool/Tool.module.css");

/// The icon a tool call of a kind goes by: its row's, and its line while it is what a turn is doing now.
pub fn glyph_of(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Read => IconName::File,
        ToolKind::List => IconName::Folder,
        ToolKind::Search => IconName::Search,
        ToolKind::Edit => IconName::Edit,
        ToolKind::Create => IconName::Create,
        ToolKind::Delete => IconName::Remove,
        ToolKind::Move => IconName::Move,
        ToolKind::Run => IconName::Terminal,
        ToolKind::Think => IconName::Think,
        ToolKind::Fetch => IconName::Globe,
        ToolKind::Mcp => IconName::Plug,
        ToolKind::Agent => IconName::Agents,
        ToolKind::PullRequest => IconName::Pr,
        ToolKind::Comment => IconName::Answer,
        ToolKind::Push => IconName::Up,
        ToolKind::Skill => IconName::Knowledge,
        ToolKind::Other => IconName::Tool,
    }
}

/// A target as the row shows it: its first line, and an ellipsis when there are more.
pub fn one_line(target: &str) -> String {
    let mut lines = target.split('\n');
    let first = lines.next().unwrap_or("");
    if lines.any(|line| !line.trim().is_empty()) {
        format!("{} …", first.trim_end())
    } else {
        first.to_owned()
    }
}

/// The trailing note: words, or a part of its own.
enum Meta {
    Words(SharedString),
    Element(AnyElement),
}

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnOpenTarget = Rc<dyn Fn(&mut Window, &mut App)>;

/// One tool call's row.
#[derive(IntoElement)]
pub struct Tool {
    id: ElementId,
    kind: ToolKind,
    verb: SharedString,
    target: SharedString,
    meta: Option<(Meta, SharedString)>,
    exit: Option<f64>,
    state: ToolState,
    why: Option<SharedString>,
    answered_from: Option<SharedString>,
    took: Option<SharedString>,
    copy: Option<SharedString>,
    sheet: bool,
    children: Option<Vec<AnyElement>>,
    on_open_target: Option<OnOpenTarget>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl Tool {
    /// A call of `kind`: what it did (`verb`: Read, Ran, Edited) and what it did it to (`target`: a path, a command).
    pub fn new(
        id: impl Into<ElementId>,
        kind: ToolKind,
        verb: impl Into<SharedString>,
        target: impl Into<SharedString>,
    ) -> Tool {
        Tool {
            id: id.into(),
            kind,
            verb: verb.into(),
            target: target.into(),
            meta: None,
            exit: None,
            state: ToolState::Done,
            why: None,
            answered_from: None,
            took: None,
            copy: None,
            sheet: false,
            children: None,
            on_open_target: None,
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    /// A trailing note in words: a count.
    pub fn meta(mut self, meta: impl Into<SharedString>) -> Tool {
        let meta = meta.into();
        self.meta = Some((Meta::Words(meta.clone()), meta));
        self
    }

    /// A trailing note that is a part of its own (lines changed, a server), and what it says, for the row's name.
    pub fn meta_element(mut self, meta: impl IntoElement, says: impl Into<SharedString>) -> Tool {
        self.meta = Some((Meta::Element(meta.into_any_element()), says.into()));
        self
    }

    /// For a failed call: the exit code, shown in red.
    pub fn exit(mut self, exit: f64) -> Tool {
        self.exit = Some(exit);
        self
    }

    pub fn state(mut self, state: ToolState) -> Tool {
        self.state = state;
        self
    }

    /// For a declined call: who refused it and why, in a few words, after "Denied".
    pub fn why(mut self, why: impl Into<SharedString>) -> Tool {
        self.why = Some(why.into());
        self
    }

    /// Where the person allowed or denied it, where that wasn't here: the device, by its name, or the command line.
    pub fn answered_from(mut self, from: impl Into<SharedString>) -> Tool {
        self.answered_from = Some(from.into());
        self
    }

    pub fn took(mut self, took: impl Into<SharedString>) -> Tool {
        self.took = Some(took.into());
        self
    }

    /// For a command: what Copy puts on the clipboard.
    pub fn copy(mut self, copy: impl Into<SharedString>) -> Tool {
        self.copy = Some(copy.into());
        self
    }

    /// Opens as a sheet, its row the header: for a diff.
    pub fn sheet(mut self, sheet: bool) -> Tool {
        self.sheet = sheet;
        self
    }

    /// The output. Without it the row does not open.
    pub fn output(mut self, output: impl IntoElement) -> Tool {
        self.children
            .get_or_insert_default()
            .push(output.into_any_element());
        self
    }

    /// Opens what it acted on, like the file it edited. With it, the target is a link of its own.
    pub fn on_open_target(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Tool {
        self.on_open_target = Some(Rc::new(on));
        self
    }

    pub fn open(mut self, open: bool) -> Tool {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> Tool {
        self.default_open = open;
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Tool {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Tool {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Tool {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.tool;
        let id = self.id.clone();
        // The row's look follows it open, so the state is held here and handed to the disclosure.
        let default_open = self.default_open;
        let own = window.use_keyed_state((id.clone(), "tool-open"), cx, move |_, _| default_open);
        // Drawn before what opens it by itself came, as a command before its first line: it opens as that comes, unless
        // the person has opened or shut it.
        let touched = window.use_keyed_state((id.clone(), "tool-touched"), cx, |_, _| false);
        if default_open && !*own.read(cx) && !*touched.read(cx) {
            own.update(cx, |own, _| *own = true);
        }
        let open = self.open.unwrap_or(*own.read(cx));
        let opens = self.children.is_some();
        let run = self.kind == ToolKind::Run;
        let state = self.state;
        let linked = self.on_open_target.is_some();
        // A command opened shows whole, wrapping under itself, so it needn't be said again over its output.
        let whole = run && open && opens;
        let shown: SharedString = if whole {
            self.target.clone()
        } else {
            one_line(&self.target).into()
        };
        let declined = state == ToolState::Declined;
        let from: Option<SharedString> = self.answered_from.as_ref().map(|from| {
            if declined {
                t.denied_from(from).into()
            } else {
                t.allowed_from(from).into()
            }
        });

        // What the row says, in order: the toggle's name, as the web's button is named by what it holds.
        let mut said: Vec<SharedString> = vec![self.verb.clone(), shown.clone()];
        let exit = (state == ToolState::Failed)
            .then_some(self.exit)
            .flatten()
            .map(|exit| SharedString::from(t.exit(exit)));
        let mut note = el(
            &STYLES,
            if from.is_some() {
                "meta yields"
            } else {
                "meta"
            },
        )
        .tag("span");
        if let Some(exit) = &exit {
            said.push(exit.clone());
            note = note.child(el(&STYLES, "exit").tag("span").text(exit.clone()));
        }
        if declined {
            said.push(t.declined.into());
            note = note.child(el(&STYLES, "said").tag("span").text(t.declined));
            if let Some(why) = self.why.clone().filter(|why| !why.is_empty()) {
                said.push(why.clone());
                note = note.child(
                    el(&STYLES, "why")
                        .tag("span")
                        .attr("title", why.clone())
                        .text(why),
                );
            }
        }
        if state == ToolState::Cancelled {
            said.push(t.cancelled.into());
            note = note.child(el(&STYLES, "said").tag("span").text(t.cancelled));
        }
        if let Some((meta, says)) = self.meta {
            said.push(says);
            note = match meta {
                Meta::Words(words) => note.text(words),
                Meta::Element(element) => note.element(element),
            };
        }
        if let Some(from) = from.clone() {
            said.push(from.clone());
            note = note.child(
                el(&STYLES, if declined { "from why" } else { "from" })
                    .tag("span")
                    .attr("title", from.clone())
                    .text(from),
            );
        }
        if let Some(took) = self.took.clone() {
            said.push(took.clone());
            note = note.child(el(&STYLES, "took").tag("span").text(took));
        }

        let glyph: AnyElement = match state {
            ToolState::Running => Spinner::new((id.clone(), "spinner"))
                .size(SpinnerSize::Small)
                .into_any_element(),
            ToolState::Failed => Icon::new(IconName::Close).size(12.).into_any_element(),
            _ => Icon::new(glyph_of(self.kind)).size(12.).into_any_element(),
        };
        // A linked target is its own button, beside the toggle rather than in it; the toggle still says it.
        let (inside, note_after) = match linked {
            true => (None, Some(note)),
            false => (Some(note), None),
        };
        let (verb, shows) = (self.verb.clone(), shown.clone());
        // The whole of it on hover, where the row cuts it short.
        let title = (!whole).then(|| self.target.clone());
        let head = move |toggle: El| {
            let shown = shows;
            toggle
                .child(el(&STYLES, "glyph").tag("span").element(glyph))
                .child(el(&STYLES, "verb").tag("span").text(verb))
                .map(|toggle| match inside {
                    None => toggle.element(VisuallyHidden::new(shown.clone())),
                    Some(note) => toggle
                        .child(
                            el(&STYLES, "target")
                                .tag("span")
                                .when_some(title, |target, title| target.attr("title", title))
                                .text(shown.clone()),
                        )
                        .child(note),
                })
        };
        let name: SharedString = match linked {
            true => format!("{} {}", self.verb, shown).into(),
            false => said.join(" ").into(),
        };
        // `width: calc(100% + 16px)` between margins of -8px is the width a block takes by itself there, which is how
        // it is said here: the engine lays a share and px in a size out as the share alone.
        let mut row = el(&STYLES, "row")
            .style("width", "auto")
            .when(linked, |row| row.class(&STYLES, "linked"))
            .when(whole, |row| row.class(&STYLES, "whole"))
            .id((id.clone(), "row"));
        row = match opens {
            true => {
                let toggle_id: ElementId = (id.clone(), "toggle").into();
                // The row lights as its toggle is pointed at (`.row:has(> button.toggle:hover)`).
                let known = el(&STYLES, "toggle").tag("button");
                row.element_like(
                    known,
                    DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                        let forced = forced::take(Kind::new("button"));
                        // The press and the keys are the trigger's; this is the button it puts them on.
                        let mut pressable = Pressable::new(toggle_id.clone(), name, forced);
                        pressable.focus = Some(opening.focus);
                        pressable.expanded = opening.expanded;
                        let toggle = el(&STYLES, "toggle").tag("button").id(toggle_id);
                        (
                            Toggle {
                                pressable,
                                toggle: head(toggle),
                            }
                            .into_any_element(),
                            true,
                        )
                    }))),
                )
            }
            false => row.child(head(el(&STYLES, "toggle"))),
        };
        if let Some(on_open_target) = self.on_open_target.clone() {
            let link_id: ElementId = (id.clone(), "link").into();
            let label: SharedString = t.open_target(&shown).into();
            row = row
                .element(Link {
                    id: link_id,
                    label,
                    shown: shown.clone(),
                    on_click: on_open_target,
                })
                .map(|row| match note_after {
                    Some(note) => row.child(note),
                    None => row,
                });
        }
        if let Some(copy) = self.copy.clone().filter(|copy| !copy.is_empty()) {
            let text = CopyText {
                copy: Some(t.copy.copy.into()),
                ..CopyText::default()
            };
            row = row.child(
                el(&STYLES, "copy").tag("span").element(
                    CopyButton::new((id.clone(), "copy"), copy)
                        .text(text)
                        .ghost(true),
                ),
            );
        }
        if opens {
            row = row.child(el(&STYLES, "caret").tag("svg").styling(Caret::new()));
        }

        let sheet_open = open && self.sheet;
        let mut tool = el(&STYLES, "tool")
            // Done has no look of its own.
            .when(state != ToolState::Done, |tool| {
                tool.class(&STYLES, state.as_str())
            })
            .when(sheet_open, |tool| tool.class(&STYLES, "sheet"))
            .when(self.sheet, |tool| tool.class(&STYLES, "sheetable"))
            .attr("data-state", if open { "open" } else { "closed" })
            .attr(
                "data-rhythm",
                if sheet_open {
                    Rhythm::Sheet.name()
                } else {
                    Rhythm::Tool.name()
                },
            )
            .child(row);
        if let Some(children) = self.children {
            let exit_shown = state == ToolState::Failed && self.exit.is_some();
            let mut out = el(&STYLES, "out");
            for child in children {
                out = out.element(ExitShown::provide(exit_shown, child));
            }
            tool = tool.element(Fold::new().bleed(false).child(out));
        }

        let (controlled, on) = (self.open, self.on_open_change);
        let running = state == ToolState::Running;
        // The disclosure is drawn round the row and its fold, which read it; the element selectors see is `.tool`.
        tool.on(div().id((id.clone(), "tool"))).finish(move |host| {
            Disclosure::new(id)
                .open(open)
                .busy(running)
                .on_open_change(move |next, window, cx| {
                    if controlled.is_none() {
                        own.update(cx, |own, _| *own = next);
                        touched.update(cx, |touched, _| *touched = true);
                    }
                    if let Some(on) = &on {
                        on(next, window, cx);
                    }
                })
                .child(althar_kit::observe::ObservePart::part(host, "tool"))
                .into_any_element()
        })
    }
}

/// The row's toggle: the button its disclosure's trigger presses.
#[derive(IntoElement)]
struct Toggle {
    pressable: Pressable,
    toggle: El,
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = self.pressable.build(window, cx);
        self.toggle.pointer(pointer).on(root).observed()
    }
}

/// The target as a link of its own, which opens what the call acted on.
#[derive(IntoElement)]
struct Link {
    id: ElementId,
    label: SharedString,
    shown: SharedString,
    on_click: OnOpenTarget,
}

impl RenderOnce for Link {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let forced = forced::take(Kind::new("button").attr("aria-label", &self.label));
        let on_click = self.on_click;
        let mut pressable = Pressable::new(self.id.clone(), self.label, forced);
        pressable.on_click = Some(Rc::new(move |_, window, cx| on_click(window, cx)));
        let (root, pointer) = pressable.build(window, cx);
        el(&STYLES, "link")
            .tag("button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .observed()
            .text(self.shown)
    }
}

/// A run of quiet calls, folded into one line that says what the run was.
#[derive(IntoElement)]
pub struct ToolGroup {
    id: ElementId,
    summary: SharedString,
    took: Option<SharedString>,
    children: Vec<Held>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl ToolGroup {
    /// A run of calls, said in `summary`: Read 6 files.
    pub fn new(id: impl Into<ElementId>, summary: impl Into<SharedString>) -> ToolGroup {
        ToolGroup {
            id: id.into(),
            summary: summary.into(),
            took: None,
            children: Vec::new(),
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    pub fn took(mut self, took: impl Into<SharedString>) -> ToolGroup {
        self.took = Some(took.into());
        self
    }

    pub fn open(mut self, open: bool) -> ToolGroup {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> ToolGroup {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ToolGroup {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl ToolGroup {
    /// The calls it holds, each a part of the flow.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> ToolGroup {
        self.children.extend(held);
        self
    }
}

impl ParentElement for ToolGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements.into_iter().map(Held::Any));
    }
}

impl RenderOnce for ToolGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for ToolGroup {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let id = self.id.clone();
        let row_id: ElementId = (id.clone(), "row").into();
        let (summary, took) = (self.summary, self.took);
        let name: SharedString = match &took {
            Some(took) => format!("{summary} {took}").into(),
            None => summary.clone(),
        };
        let body = holding(el(&STYLES, "groupBody"), self.children);
        let (open, default_open, on) = (self.open, self.default_open, self.on_open_change);
        // The disclosure's own block, which what holds the group spaces as any part.
        El::new()
            .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                let forced = forced::take(Kind::new("button"));
                let mut pressable = Pressable::new(row_id.clone(), name, forced);
                pressable.focus = Some(opening.focus);
                pressable.expanded = opening.expanded;
                // As the row's: the width a block takes between its margins.
                let mut row = el(&STYLES, "groupRow")
                    .style("width", "auto")
                    .tag("button")
                    .id(row_id)
                    .child(el(&STYLES, "groupSummary").tag("span").text(summary));
                if let Some(took) = took {
                    row = row.child(el(&STYLES, "took push").tag("span").text(took));
                }
                (
                    Toggle {
                        pressable,
                        toggle: row.element(Caret::new()),
                    }
                    .into_any_element(),
                    true,
                )
            }))))
            .element(Fold::new().child(body))
            .on(div().id((id.clone(), "group")))
            .finish(move |host| {
                let mut group = Disclosure::new(id).default_open(default_open);
                if let Some(open) = open {
                    group = group.open(open);
                }
                if let Some(on) = on {
                    group = group.on_open_change(move |next, window, cx| on(next, window, cx));
                }
                group.child(host).into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::one_line;

    #[test]
    fn one_line_keeps_a_single_line_as_it_is() {
        assert_eq!(one_line("pnpm test refunds"), "pnpm test refunds");
    }

    #[test]
    fn one_line_says_there_is_more_under_the_first_line() {
        assert_eq!(one_line("pnpm test  \n  --watch"), "pnpm test …");
    }

    #[test]
    fn one_line_passes_over_empty_lines_after_the_first() {
        assert_eq!(one_line("pnpm test\n\n   \n"), "pnpm test");
    }
}

#[cfg(test)]
mod window_tests {
    use althar_kit::foundations::vocabulary::{ToolKind, ToolState};
    use gpui_kit::{IntoElement as _, ParentElement as _, Role, Styled as _, div, px};

    use super::{Tool, ToolGroup};
    use crate::{
        flow_test::{Count, app, named, names, open, press, says},
        part::{Held, IntoEl as _},
        turn::prose,
    };

    #[test]
    fn a_call_with_no_output_is_a_row_that_doesnt_open() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            div()
                .w(px(600.))
                .child(
                    Tool::new("tool", ToolKind::Read, "Read", "src/charges/limit.ts")
                        .meta("42 lines")
                        .into_el(window, cx),
                )
                .into_any_element()
        });
        assert!(names(Role::Button, cx).is_empty());
        assert!(says("src/charges/limit.ts", cx));
        assert!(says("42 lines", cx));
    }

    /// `.row:has(> button.toggle:hover)`: a row that opens lights as it is pointed at, and is let go of after.
    #[test]
    fn a_row_that_opens_lights_under_the_pointer() {
        use althar_kit::{ActiveTheme as _, theme::colour};
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            div()
                .w(px(600.))
                .pb(px(200.))
                .child(
                    Tool::new("tool", ToolKind::Run, "Ran", "npm test")
                        .output(prose(false).text("38 passed"))
                        .into_el(window, cx),
                )
                .into_any_element()
        });
        let lit = |cx: &mut gpui_kit::VisualTestContext| {
            let ink = cx.update(|_, cx| colour(cx.theme().tokens.pressed_paper));
            let quads = cx.update(|window, _| window.painted_quads());
            (quads.iter()).any(|quad| quad.background.as_solid() == Some(ink))
        };
        let settle = |cx: &mut gpui_kit::VisualTestContext| {
            crate::flow_test::after(std::time::Duration::from_secs(1), cx)
        };
        let name = names(Role::Button, cx).remove(0);
        let row = named(Role::Button, &name, cx).expect("its row").bounds;
        assert!(!lit(cx));
        let none = gpui_kit::Modifiers::none();
        cx.simulate_mouse_move(row.center(), None, none);
        settle(cx);
        assert!(lit(cx), "pointed at");
        cx.simulate_mouse_move(gpui_kit::point(px(300.), px(150.)), None, none);
        settle(cx);
        assert!(!lit(cx), "let go of");
        // The keyboard's focus lights it too, while it is there.
        crate::flow_test::keys("tab", cx);
        cx.update(|window, cx| window.focus_next(cx));
        crate::flow_test::frame(cx);
        settle(cx);
        assert!(lit(cx), "focused");
        cx.update(|window, cx| window.blur(cx));
        crate::flow_test::frame(cx);
        settle(cx);
        assert!(!lit(cx), "blurred");
    }

    #[test]
    fn a_command_drawn_before_its_first_line_opens_as_that_comes_unless_the_person_shut_it() {
        let mut app = app();
        let prints = std::rc::Rc::new(std::cell::Cell::new(false));
        let printing = prints.clone();
        let cx = open(&mut app, move |window, cx| {
            div()
                .w(px(600.))
                .child(
                    Tool::new("tool", ToolKind::Run, "Running", "npm run dev")
                        .state(ToolState::Running)
                        .default_open(printing.get())
                        .output(prose(false).text("ready in 1 ms"))
                        .into_el(window, cx),
                )
                .into_any_element()
        });
        let row = |cx: &mut gpui_kit::VisualTestContext| {
            let name = names(Role::Button, cx).remove(0);
            (
                named(Role::Button, &name, cx)
                    .expect("its row")
                    .node
                    .is_expanded(),
                name,
            )
        };
        assert_eq!(row(cx).0, Some(false));
        prints.set(true);
        crate::flow_test::frame(cx);
        assert_eq!(row(cx).0, Some(true));
        let name = row(cx).1;
        press(Role::Button, &name, cx);
        crate::flow_test::frame(cx);
        assert_eq!(row(cx).0, Some(false));
    }

    #[test]
    fn a_command_opens_to_what_it_printed_and_is_named_by_its_row() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            div()
                .w(px(600.))
                .child(
                    Tool::new("tool", ToolKind::Run, "Ran", "pnpm lint\n  --fix")
                        .state(ToolState::Failed)
                        .exit(1.)
                        .took("4s")
                        .output(prose(false).text("2 problems"))
                        .into_el(window, cx),
                )
                .into_any_element()
        });
        // Shut, it shows the command's first line and says there is more.
        assert!(named(Role::Button, "Ran pnpm lint … exit 1 4s", cx).is_some());
        assert!(!says("2 problems", cx));
        press(Role::Button, "Ran pnpm lint … exit 1 4s", cx);
        assert!(says("2 problems", cx));
        // Opened, the command shows whole.
        assert!(says("--fix", cx));
    }

    #[test]
    fn a_target_that_opens_is_a_link_of_its_own() {
        let mut app = app();
        let opened = Count::default();
        let cx = open(&mut app, {
            let opened = opened.clone();
            move |window, cx| {
                let opened = opened.clone();
                div()
                    .w(px(600.))
                    .child(
                        Tool::new("tool", ToolKind::Edit, "Edited", "src/refunds/router.ts")
                            .on_open_target(move |_, _| opened.bump())
                            .into_el(window, cx),
                    )
                    .into_any_element()
            }
        });
        press(Role::Button, "Open src/refunds/router.ts", cx);
        assert_eq!(opened.get(), 1);
    }

    #[test]
    fn a_group_opens_to_its_calls() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            div()
                .w(px(600.))
                .child(
                    ToolGroup::new("group", "Explored 2 files")
                        .took("22s")
                        .held([Held::part(
                            Tool::new("a", ToolKind::Read, "Read", "src/a.ts"),
                            window,
                            cx,
                        )])
                        .into_el(window, cx),
                )
                .into_any_element()
        });
        assert!(!says("src/a.ts", cx));
        press(Role::Button, "Explored 2 files 22s", cx);
        assert!(says("src/a.ts", cx));
    }
}
