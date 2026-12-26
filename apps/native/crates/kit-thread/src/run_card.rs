//! `thread/RunCard`: a run of the project Althar started itself, in the thread it was asked for in. At a glance, only
//! what the person acts on: what runs, where it answers, to open, and Stop; how it ended, once it has, with the line
//! that says why, and Run again. Its dot stays still. The command and what it printed are a press away, in a console
//! over the card ([`RunConsole`]): the command at its head, read for a person, and its output under it, following the
//! end until the person scrolls up. It stays in the thread once the run is over.
//!
//! Where GPUI differs: a rolling tail that replaces its rows without growing isn't kept at the reader's line
//! (`useTailPosition` measures the rows the DOM drew), but where its oldest lines went from its top.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    code::run_command::{CommandOption, command_at_glance, read_command},
    css::{El, Module, el},
    dom::{Controlled, Rhythm, stick_to_bottom},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, CopyButton, CopyText, IconButton, IconButtonSize,
        InitialFocus, LinkButton, LiveDot, Path, Placement, Popover, PopoverRoom, Pressable,
        Spinner, SpinnerSize, provided,
    },
};
use althar_words::{types::RunCardText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    furniture::JumpToLatest,
    part::IntoEl as _,
    terminal::{Terminal, Tops},
};

static STYLES: Module = Module::new("thread/RunCard/RunCard.module.css");

/// What it printed, for its console: read while the console is open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunOutput {
    /// What it printed so far, the end of it; absent while it is read.
    pub text: Option<SharedString>,
    /// It couldn't be read, in words.
    pub error: Option<SharedString>,
}

/// It ended: by itself, with its exit code where known and the line that says why; or stopped.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunEnded {
    pub code: Option<f64>,
    pub stopped: bool,
    pub last: Option<SharedString>,
}

/// What a story's JSON gives a run's card.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunCardProps {
    /// Where it runs, in words: the task's title, the default branch, a branch. It names the card, and shows unless
    /// `own_thread`.
    pub r#where: SharedString,
    /// It is in its own task's thread, whose header says where it runs already.
    pub own_thread: bool,
    /// What the project keeps it as, in its Run list: Storybook. Without it, what the command runs, at a glance.
    pub name: Option<SharedString>,
    pub command: SharedString,
    /// Where it answers, as the card says it: localhost:5173. Without it, it is starting.
    pub url: Option<SharedString>,
    pub ended: Option<RunEnded>,
    /// What it printed. Without it, no console.
    pub output: Option<RunOutput>,
    /// Its console is open: to read what it printed only while it is.
    pub output_open: Option<bool>,
    pub default_output_open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Starting,
    Up,
    Failed,
    Finished,
    Stopped,
}

fn phase_of(url: Option<&str>, ended: Option<&RunEnded>) -> Phase {
    match ended {
        None if url.is_none() => Phase::Starting,
        None => Phase::Up,
        Some(ended) if ended.stopped => Phase::Stopped,
        Some(ended) if ended.code == Some(0.) => Phase::Finished,
        Some(_) => Phase::Failed,
    }
}

/// What it printed, as lines: those it ended, and the one still being written, which follows the last newline. Once
/// the run is over that line is one of the others, where it says anything.
fn printed(text: Option<&str>, running: bool) -> (Vec<String>, String) {
    let mut lines: Vec<String> = text.unwrap_or("").split('\n').map(str::to_owned).collect();
    let writing = lines.pop().unwrap_or_default();
    if !running && !writing.is_empty() {
        lines.push(writing.clone());
    }
    (lines, writing)
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

fn child_of(id: &ElementId, what: &str) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
}

/// A run of the project, in the thread it was asked for in.
#[derive(IntoElement)]
pub struct RunCard {
    id: ElementId,
    props: RunCardProps,
    on_open: Option<Then>,
    on_stop: Option<Then>,
    on_run_again: Option<Then>,
    on_help: Option<Then>,
    on_output_open_change: Option<OpenChange>,
    text: RunCardText,
}

impl RunCard {
    pub fn new(id: impl Into<ElementId>, props: RunCardProps) -> RunCard {
        RunCard {
            id: id.into(),
            props,
            on_open: None,
            on_stop: None,
            on_run_again: None,
            on_help: None,
            on_output_open_change: None,
            text: words().kit.thread.run_card,
        }
    }

    /// Open where it answers. Without it, the address is plain text.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RunCard {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Stop it. Without it, no Stop.
    pub fn on_stop(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RunCard {
        self.on_stop = Some(Rc::new(on));
        self
    }

    /// Run it again, once it ended. Without it, no Run again.
    pub fn on_run_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RunCard {
        self.on_run_again = Some(Rc::new(on));
        self
    }

    /// Put a prompt about its failure in the composer, unsent, once it failed. Without it, no Help me fix it.
    pub fn on_help(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RunCard {
        self.on_help = Some(Rc::new(on));
        self
    }

    pub fn on_output_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> RunCard {
        self.on_output_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for RunCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let RunCard {
            id,
            props,
            on_open,
            on_stop,
            on_run_again,
            on_help,
            on_output_open_change,
            text: t,
        } = self;
        let child = |what: &str| child_of(&id, what);
        let default_open = props.default_output_open;
        let kept =
            window.use_keyed_state(child("open"), cx, move |_, _| Controlled::new(default_open));
        let open = kept.update(cx, |kept, _| *kept.value(props.output_open.as_ref()));
        let set_open: OpenChange = {
            let driven = props.output_open.is_some();
            Rc::new(move |next, window, cx| {
                kept.update(cx, |kept, cx| {
                    kept.set(next, driven, None);
                    cx.notify();
                });
                if let Some(on) = &on_output_open_change {
                    on(next, window, cx);
                }
            })
        };
        let ended = props.ended.as_ref();
        let phase = phase_of(props.url.as_deref(), ended);
        let called: SharedString = match &props.name {
            Some(name) => name.clone(),
            None => command_at_glance(&props.command).into(),
        };
        let why = ended
            .filter(|_| phase == Phase::Failed)
            .and_then(|ended| ended.last.clone());

        let glyph = |name: IconName, size: f32, class: Option<&'static str>| {
            let glyph = match class {
                Some(class) => el(&STYLES, class),
                None => El::new(),
            };
            glyph.tag("svg").styling(Icon::new(name).size(size))
        };
        let mark = el(&STYLES, "mark").tag("span").attr("aria-hidden", "true");
        let mark = match phase {
            Phase::Starting => {
                mark.element(Spinner::new(child("spinner")).size(SpinnerSize::Small))
            }
            Phase::Up => mark.element(LiveDot::new(child("dot"))),
            Phase::Failed => mark.child(glyph(IconName::Close, 11., Some("bad"))),
            Phase::Finished => mark.child(glyph(IconName::Check, 11., None)),
            Phase::Stopped => mark.child(glyph(IconName::Square, 10., Some("faint"))),
        };

        let mut sub = el(&STYLES, "sub").tag("span");
        sub = match (&props.url, phase) {
            (Some(url), Phase::Up) => match on_open.clone() {
                Some(on) => sub.element(
                    LinkButton::new(child("address"), url.clone())
                        .class(&STYLES, "address")
                        .aria_label(t.open_label(url))
                        .trailing(Icon::new(IconName::External).size(11.))
                        .on_click(move |_, window, cx| on(window, cx)),
                ),
                None => sub.child(el(&STYLES, "address").tag("span").text(url.clone())),
            },
            _ => sub.child(
                el(&STYLES, "word")
                    .tag("span")
                    .when(phase == Phase::Failed, |word| word.class(&STYLES, "bad"))
                    .text(match phase {
                        Phase::Starting | Phase::Up => t.starting,
                        Phase::Failed => t.failed,
                        Phase::Finished => t.finished,
                        Phase::Stopped => t.stopped,
                    }),
            ),
        };
        if let Some(why) = why {
            sub = sub.child(match props.output {
                None => el(&STYLES, "why")
                    .tag("code")
                    .attr("title", why.clone())
                    .text(why),
                // Pressed, the console.
                Some(_) => {
                    let set_open = set_open.clone();
                    let (root, pointer) = Pressable {
                        on_click: Some(Rc::new(move |_, window, cx| set_open(true, window, cx))),
                        ..Pressable::new(
                            child("why"),
                            why.clone(),
                            forced::take(Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    el(&STYLES, "why press")
                        .tag("button")
                        .attr("title", why.clone())
                        .attr("type", "button")
                        .id(child("why"))
                        .pointer(pointer)
                        .on(root)
                        .finish(|button| {
                            button
                                .aria(Aria {
                                    has_popup: Some(HasPopup::Dialog),
                                    ..Aria::default()
                                })
                                .observe()
                                .into_any_element()
                        })
                        .text(why)
                }
            });
        }
        if !props.own_thread {
            sub = sub.child(
                el(&STYLES, "where")
                    .tag("span")
                    .attr("title", props.r#where.clone())
                    .text(props.r#where.clone()),
            );
        }

        let main = el(&STYLES, "main")
            .tag("span")
            .child(
                el(&STYLES, "name")
                    .tag("span")
                    .when(props.name.is_none(), |name| name.class(&STYLES, "mono"))
                    .attr("title", called.clone())
                    .text(called.clone()),
            )
            .child(sub);

        let act = |name: &str, words: &'static str, label: String, on: Then| {
            Button::new(child(name), words)
                .size(ButtonSize::Small)
                .class(&STYLES, "act")
                .aria_label(label)
                .on_click(move |_, window, cx| on(window, cx))
        };
        let mut card = el(&STYLES, "card")
            .tag("article")
            .when(ended.is_some(), |card| card.class(&STYLES, "ended"))
            .attr("data-rhythm", Rhythm::Card.name())
            .id(id.clone())
            .on(div()
                .id(child("card"))
                .role(Role::Article)
                .aria_label(t.label(&props.r#where)))
            .observed()
            .child(mark)
            .child(main);
        if let (None, Some(on)) = (ended, on_stop) {
            card = card.element(
                act("stop", t.stop, t.stop_label(&called), on).variant(ButtonVariant::Quiet),
            );
        }
        if let (Phase::Failed, Some(on)) = (phase, on_help) {
            card = card.element(
                act("help", t.help, t.help_label(&called), on)
                    .variant(ButtonVariant::Quiet)
                    .icon(IconName::Agents),
            );
        }
        if let (Some(_), Some(on)) = (ended, on_run_again) {
            card = card.element(act("again", t.again, t.again_label(&called), on));
        }
        if let Some(output) = props.output.clone() {
            let mut console = RunConsole::new(
                child("console"),
                props.command.clone(),
                output,
                ended.is_none(),
            )
            .copy(t.copy);
            if let (Phase::Failed, Some(code)) = (phase, ended.and_then(|ended| ended.code)) {
                console = console.exit(code);
            }
            let trigger = IconButton::new(child("output"), IconName::Terminal, t.output)
                .size(IconButtonSize::Small)
                .tooltip_align(Align::End)
                .pressed(open);
            card = card.element(
                Popover::new(child("popover"), trigger, t.output_of(&called))
                    .placement(Placement::Below)
                    .align(Align::End)
                    .width(544.)
                    .padded(false)
                    .initial_focus(InitialFocus::Panel)
                    .open(open)
                    .on_open_change(move |next, window, cx| set_open(next, window, cx))
                    .child(console),
            );
        }
        card
    }
}

/// A run's console: the command at its head, read for a person, and what it printed under it, following the end.
/// Over its card, as tall as the room there; with `fill`, as tall as what holds it, as the window's drawer does.
#[derive(IntoElement)]
pub struct RunConsole {
    id: ElementId,
    command: SharedString,
    output: RunOutput,
    running: bool,
    exit: Option<f64>,
    fill: bool,
    copy: SharedString,
}

impl RunConsole {
    pub fn new(
        id: impl Into<ElementId>,
        command: impl Into<SharedString>,
        output: RunOutput,
        running: bool,
    ) -> RunConsole {
        RunConsole {
            id: id.into(),
            command: command.into(),
            output,
            running,
            exit: None,
            fill: false,
            copy: words().kit.thread.run_card.copy.into(),
        }
    }

    /// How it ended, where it failed.
    pub fn exit(mut self, code: f64) -> RunConsole {
        self.exit = Some(code);
        self
    }

    pub fn fill(mut self, fill: bool) -> RunConsole {
        self.fill = fill;
        self
    }

    /// What its Copy says, in place of the kit's.
    pub fn copy(mut self, copy: impl Into<SharedString>) -> RunConsole {
        self.copy = copy.into();
        self
    }
}

/// An option with its value, kept to a line where it fits.
fn option(option: &CommandOption) -> El {
    let part = el(&STYLES, "part")
        .tag("span")
        .child(el(&STYLES, "flag").tag("span").text(option.flag.clone()));
    match &option.value {
        None => part,
        Some(value) => match option.joined {
            true => part.child(el(&STYLES, "eq").tag("span").text("=")),
            false => part.text(" "),
        }
        .child(el(&STYLES, "value").tag("span").text(value.clone())),
    }
}

/// The command as a prompt: the folder it runs in, quiet, then what it runs, in the syntax inks; long, it wraps under
/// its own start.
fn read(id: &ElementId, command: &str) -> El {
    let read = read_command(command);
    let mut typed = el(&STYLES, "typed").tag("code");
    for (key, value) in &read.env {
        typed = typed
            .child(
                el(&STYLES, "part")
                    .tag("span")
                    .child(el(&STYLES, "env").tag("span").text(key.clone()))
                    .child(el(&STYLES, "eq").tag("span").text("="))
                    .child(el(&STYLES, "value").tag("span").text(value.clone())),
            )
            .text(" ");
    }
    typed = typed.child(
        el(&STYLES, "program")
            .tag("span")
            .text(read.program.clone()),
    );
    for word in &read.words {
        typed = typed.text(format!(" {word}"));
    }
    for each in &read.options {
        typed = typed.text(" ").child(option(each));
    }
    el(&STYLES, "prompt")
        .tag("span")
        .when_some(read.dir.clone(), |prompt, dir| {
            prompt.child(
                el(&STYLES, "dir")
                    .tag("span")
                    .element(Path::new(child_of(id, "dir"), dir)),
            )
        })
        .child(typed)
}

/// What a console had as it was last drawn, so a reader's place is kept as its oldest lines go, as a browser keeps it (its
/// scroll anchoring).
#[derive(Default)]
struct Rows {
    lines: Vec<String>,
    /// Where each was laid, from the window's top.
    tops: Tops,
}

impl Rows {
    /// The lines now: scrolled as far back as what went over them was tall, where the reader has left its end.
    fn now(&mut self, lines: &[String], scroll: &ScrollHandle, at_bottom: bool) {
        if self.lines == lines {
            return;
        }
        let mut tops = self.tops.borrow_mut();
        if !at_bottom
            && let Some(gone) = gone_from(&self.lines, lines)
            && let (Some(first), Some(kept)) = (tops.first(), tops.get(gone))
        {
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, (offset.y + (*kept - *first)).min(px(0.))));
        }
        *tops = vec![px(0.); lines.len()];
        self.lines = lines.to_vec();
    }
}

/// How many of a console's oldest lines went, those after them still there; none where nothing of it is.
fn gone_from(before: &[String], now: &[String]) -> Option<usize> {
    (0..before.len()).find(|gone| now.starts_with(&before[*gone..]))
}

impl RenderOnce for RunConsole {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let RunConsole {
            id,
            command,
            output,
            running,
            exit,
            fill,
            copy,
        } = self;
        let child = |what: &str| child_of(&id, what);
        let scroll = window
            .use_keyed_state(child("scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let stick = stick_to_bottom(child("stick"), &scroll, px(12.), window, cx);

        let (lines, writing) = printed(output.text.as_deref(), running);
        let reading = output.text.is_none() && output.error.is_none();
        let rows = window.use_keyed_state(child("rows"), cx, |_, _| Rows::default());
        rows.update(cx, |rows, _| rows.now(&lines, &scroll, stick.at_bottom));
        let mut terminal = Terminal::new(child("printed"), lines)
            .flush(true)
            .loading(reading)
            .tops(rows.read(cx).tops.clone());
        if running && !reading {
            terminal = terminal.live(writing);
        }
        if let Some(error) = output.error {
            terminal = terminal.error(error);
        }
        if let Some(code) = exit {
            terminal = terminal.exit(code);
        }
        let terminal = terminal.into_el(window, cx);

        let jump = (!stick.at_bottom).then(|| {
            let to_bottom = stick.clone();
            JumpToLatest::new(child("latest"), move |window, cx| {
                to_bottom.to_bottom(window, cx)
            })
            .into_el(window, cx)
            .class(&STYLES, "latest")
        });

        // The room Radix says its panel has, which the console's height reads: the window's until the panel is placed.
        let room = provided::<PopoverRoom>().map_or(window.viewport_size().height, |room| room.0);
        let room = format!("{}px", f32::from(room));
        el(&STYLES, "console")
            .when(fill, |console| console.class(&STYLES, "fill"))
            .style("--radix-popover-content-available-height", room)
            .id(id.clone())
            .child(
                el(&STYLES, "head")
                    // As tall as the command however little room there is: `min-height: auto` keeps it so in Chromium,
                    // where taffy takes the height the command has before it wraps.
                    .style("flex", "none")
                    .child(read(&id, &command))
                    .child(
                        el(&STYLES, "copy").element(
                            CopyButton::new(child("copy"), command.clone())
                                .ghost(true)
                                .text(CopyText {
                                    copy: Some(copy),
                                    ..CopyText::default()
                                }),
                        ),
                    )
                    // Where the web's CopyButton says what came of a copy (`aria-live`), beside its button: empty,
                    // it still takes the head's gap.
                    .child(El::new().tag("span")),
            )
            .child(
                el(&STYLES, "printed")
                    .child(
                        el(&STYLES, "scroll")
                            .on(div()
                                .id(child("scroller"))
                                .overflow_y_scroll()
                                .track_scroll(&scroll))
                            .child(terminal),
                    )
                    .when_some(jump, |printed, jump| printed.child(jump)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(code: Option<f64>, stopped: bool) -> RunEnded {
        RunEnded {
            code,
            stopped,
            last: None,
        }
    }

    #[test]
    fn its_oldest_lines_go_and_the_rest_are_known_again() {
        let lines = |of: &[&str]| of.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>();
        let before = lines(&["a", "b", "c"]);
        assert_eq!(gone_from(&before, &lines(&["b", "c", "d", "e"])), Some(1));
        assert_eq!(gone_from(&before, &lines(&["a", "b", "c", "d"])), Some(0));
        assert_eq!(gone_from(&before, &lines(&["x", "y"])), None);
    }

    #[test]
    fn a_run_is_starting_until_it_answers_and_ends_as_its_code_says() {
        assert_eq!(phase_of(None, None), Phase::Starting);
        assert_eq!(phase_of(Some("localhost:5173"), None), Phase::Up);
        assert_eq!(
            phase_of(Some("localhost:5173"), Some(&ended(Some(1.), false))),
            Phase::Failed
        );
        assert_eq!(
            phase_of(None, Some(&ended(None, false))),
            Phase::Failed,
            "no code known is no success"
        );
        assert_eq!(
            phase_of(None, Some(&ended(Some(0.), false))),
            Phase::Finished
        );
        assert_eq!(
            phase_of(None, Some(&ended(None, true))),
            Phase::Stopped,
            "stopped, whatever its code"
        );
        assert_eq!(phase_of(None, Some(&ended(Some(0.), true))), Phase::Stopped);
    }

    #[test]
    fn what_follows_the_last_newline_is_the_line_still_being_written() {
        let (lines, writing) = printed(Some("one\ntwo\nthr"), true);
        assert_eq!(lines, ["one", "two"]);
        assert_eq!(writing, "thr");
        let (lines, writing) = printed(Some("one\n"), true);
        assert_eq!(lines, ["one"]);
        assert_eq!(writing, "");
    }

    #[test]
    fn once_over_the_line_being_written_is_one_of_the_others() {
        assert_eq!(printed(Some("one\ntwo"), false).0, ["one", "two"]);
        assert_eq!(printed(Some("one\n"), false).0, ["one"]);
        assert!(printed(None, false).0.is_empty());
    }

    #[test]
    fn reads_story_props() {
        let props: RunCardProps = serde_json::from_str(
            r#"{ "where": "main", "ownThread": false, "command": "bun run dev", "url": "localhost:5173",
                 "ended": { "code": null, "stopped": true }, "output": {}, "defaultOutputOpen": true }"#,
        )
        .unwrap();
        assert_eq!(props.r#where, "main");
        assert_eq!(props.ended, Some(ended(None, true)));
        assert_eq!(props.output, Some(RunOutput::default()));
        assert!(props.default_output_open && props.output_open.is_none());
        assert!(props.name.is_none());
    }
}
