//! `UpdateWorkspace`, of the web's `screens/WorkspaceWelcome`: an older workspace's update, in place of what it can't do
//! yet. One panel that stays where it is as it goes: where the window runs it, its press, then where it's got to, then why
//! it stopped, with Try again; where it can't, Check again for once it's updated there. The command, to run there by hand,
//! is only folded away under it: where the window can't run it, or where it tried and couldn't.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    foundations::{Icon, IconName, device::device},
    observe::Observe as _,
    primitives::{
        Button, ButtonSize, ButtonVariant, Caret, Disclosure, DisclosureTrigger, Fold, LinkButton,
        OpenWith, Opening, Spinner, SpinnerSize, StepTrack, track_of,
    },
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

static STYLES: Module = Module::new("screens/WorkspaceWelcome/WorkspaceWelcome.module.css");

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// How sure the window is that the command is how the workspace was installed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceInstalled {
    #[default]
    Known,
    /// From a launcher saved for it, which may be a source checkout's.
    Custom,
    Unknown,
}

/// Whether a published release would help, where the window looks first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceRelease {
    Checking,
    /// None is out yet, which says so in place of the update.
    Unreleased,
}

/// Where an update under way has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceUpdateStep {
    Getting,
    Restarting,
    Reconnecting,
}

/// How an update the window runs itself stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceUpdateRun {
    /// Offered. `busy`, the tasks its restart would stop; `moves`, the window asks about the workspace's data itself.
    Idle {
        busy: u32,
        moves: bool,
    },
    /// The release moves the workspace's data to a new format: asked first.
    Confirm {
        from: SharedString,
        to: SharedString,
        busy: u32,
    },
    Running(WorkspaceUpdateStep),
    /// `offline`, the connection dropped on the way: the workspace may be serving its old release again.
    Failed {
        problem: SharedString,
        offline: bool,
    },
}

/// An older workspace's update, as its window offers it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceUpdateOffer {
    /// The command that updates it, run there.
    pub command: SharedString,
    pub installed: WorkspaceInstalled,
    /// The window runs it itself: how that stands.
    pub run: Option<WorkspaceUpdateRun>,
    pub release: Option<WorkspaceRelease>,
}

/// What its update brings, in place of the panel's own title: offered, and where no release brings it yet, with its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceUpdateBrings {
    pub update: SharedString,
    pub coming: SharedString,
    pub coming_line: SharedString,
}

#[derive(IntoElement)]
pub struct UpdateWorkspace {
    id: ElementId,
    name: SharedString,
    offer: WorkspaceUpdateOffer,
    strip: bool,
    brings: Option<WorkspaceUpdateBrings>,
    copied: bool,
    on_update: Option<Press>,
    on_cancel: Option<Press>,
    on_check: Option<Press>,
    on_copy: Option<Press>,
}

impl UpdateWorkspace {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        offer: WorkspaceUpdateOffer,
    ) -> UpdateWorkspace {
        UpdateWorkspace {
            id: id.into(),
            name: name.into(),
            offer,
            strip: false,
            brings: None,
            copied: false,
            on_update: None,
            on_cancel: None,
            on_check: None,
            on_copy: None,
        }
    }

    /// A strip the width of what it sits in, flat on its sheet, as a section of Settings has it; else a card of its own.
    pub fn strip(mut self) -> UpdateWorkspace {
        self.strip = true;
        self
    }

    pub fn brings(mut self, brings: WorkspaceUpdateBrings) -> UpdateWorkspace {
        self.brings = Some(brings);
        self
    }

    /// The command was copied a moment ago.
    pub fn copied(mut self, copied: bool) -> UpdateWorkspace {
        self.copied = copied;
        self
    }

    pub fn on_update(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> UpdateWorkspace {
        self.on_update = Some(Rc::new(on));
        self
    }

    /// Cancel, where the window asked about the workspace's data.
    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> UpdateWorkspace {
        self.on_cancel = Some(Rc::new(on));
        self
    }

    pub fn on_check_again(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> UpdateWorkspace {
        self.on_check = Some(Rc::new(on));
        self
    }

    pub fn on_copy(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> UpdateWorkspace {
        self.on_copy = Some(Rc::new(on));
        self
    }
}

/// The link that opens the command by hand: its words, then a caret.
fn by_hand(id: ElementId, words: SharedString) -> OpenWith {
    OpenWith(Box::new(move |opening: Opening| {
        let mut link = LinkButton::new(id, words)
            .track_focus(&opening.focus)
            .trailing(Caret::new());
        if let Some(expanded) = opening.expanded {
            link = link.expanded(expanded);
        }
        let link = el(&STYLES, "byHandTrigger").styling(link);
        (link.into_any_element(), true)
    }))
}

/// A command to run, each word whole, so it wraps only at its spaces.
fn command_text(command: &str) -> El {
    let mut code = el(&STYLES, "command")
        .class(&STYLES, "updateCommand")
        .tag("code");
    for (at, word) in command.split(' ').enumerate() {
        if at > 0 {
            code = code.text(" ");
        }
        code = code.child(el(&STYLES, "commandWord").tag("span").text(word.to_owned()));
    }
    code
}

fn pressed(button: Button, press: &Option<Press>) -> Button {
    match press.clone() {
        Some(press) => button.on_click(move |_, window, cx| press(window, cx)),
        None => button,
    }
}

impl RenderOnce for UpdateWorkspace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let all = words().kit.screens.workspace_welcome(device().this);
        let (t, name) = (&all.update, self.name.as_ref());
        let sub = |part: &'static str| -> ElementId { (self.id.clone(), part).into() };
        let run = self.offer.run.clone();
        let busy = match &run {
            Some(
                WorkspaceUpdateRun::Idle { busy, .. } | WorkspaceUpdateRun::Confirm { busy, .. },
            ) => *busy,
            _ => 0,
        };
        // Pressed on a busy workspace: asked first, in the same panel, unless the window asks itself. Anything else under
        // way ends the asking.
        let asking = window.use_keyed_state(sub("asking"), cx, |_, _| false);
        if *asking.read(cx) && (busy == 0 || !matches!(run, Some(WorkspaceUpdateRun::Idle { .. })))
        {
            asking.update(cx, |asking, _| *asking = false);
        }
        let ask = {
            let asking = asking.clone();
            move |on: bool, cx: &mut App| {
                asking.update(cx, |asking, cx| {
                    *asking = on;
                    cx.notify();
                });
            }
        };
        let asks = *asking.read(cx);
        let brings = self.brings.as_ref();
        let title = brings.map_or_else(|| t.title.clone(), |one| one.update.to_string());
        let steps = [
            t.steps.getting.clone(),
            t.steps.restarting(name),
            t.steps.reconnecting.clone(),
        ];
        let at = match &run {
            Some(WorkspaceUpdateRun::Running(step)) => *step as usize,
            _ => 0,
        };
        use WorkspaceUpdateRun as Run;
        let (state, title, line) = match (self.offer.release, &run) {
            (Some(WorkspaceRelease::Unreleased), _) => match brings {
                Some(one) => (
                    "unreleased",
                    one.coming.to_string(),
                    one.coming_line.to_string(),
                ),
                None => (
                    "unreleased",
                    all.unreleased.title.clone(),
                    all.unreleased.line(name),
                ),
            },
            (Some(WorkspaceRelease::Checking), _) => ("checking", title, all.looking.clone()),
            (None, None) => (
                "there",
                brings.map_or_else(|| t.there(name), |_| title),
                t.there_line.clone(),
            ),
            (None, Some(Run::Confirm { from, to, busy })) => (
                "confirm",
                t.moves.title(name, to),
                t.moves.line(name, from, f64::from(*busy)),
            ),
            (None, Some(Run::Idle { busy, .. })) if asks => {
                ("asking", t.stop(f64::from(*busy)), t.stop_line(name))
            }
            (None, Some(Run::Idle { busy, .. })) => (
                "idle",
                title,
                match busy {
                    0 => t.line(name),
                    busy => t.busy(f64::from(*busy), name),
                },
            ),
            (None, Some(Run::Running(_))) => ("running", t.running(name), steps[at].clone()),
            (None, Some(Run::Failed { problem, .. })) => {
                ("failed", t.failed(name), problem.to_string())
            }
        };
        let tile = el(&STYLES, "updateTile").tag("span").map(|tile| {
            if matches!(state, "running" | "checking") {
                let size = match self.strip {
                    true => SpinnerSize::Small,
                    false => SpinnerSize::Large,
                };
                return tile.element(Spinner::new(sub("spinner")).size(size));
            }
            let icon = match state {
                "failed" | "asking" => IconName::Problem,
                "unreleased" => IconName::Clock,
                _ => IconName::Download,
            };
            tile.glyph(Icon::new(icon).size(if self.strip { 16. } else { 20. }))
        });
        let text = el(&STYLES, "updateText")
            .tag("span")
            .on(div().id(sub("text")))
            .child(el(&STYLES, "updateTitle").tag("span").text(title))
            .child(
                el(&STYLES, "updateLine")
                    .tag("span")
                    .attr("title", line.clone())
                    .text(line),
            )
            .finish(|text| {
                text.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            });
        // In a strip, its presses as small as the rows of settings around it, and Check again quiet.
        let small = |button: Button| match self.strip {
            true => button.size(ButtonSize::Small),
            false => button,
        };
        let check = || {
            let button = Button::new(sub("check"), t.check_again.clone()).icon(IconName::Reload);
            let button = match self.strip {
                true => small(button).variant(ButtonVariant::Quiet),
                false => button,
            };
            (self.on_check.is_some()).then(|| pressed(button, &self.on_check))
        };
        let actions = || el(&STYLES, "updateActions").tag("span");
        let end = el(&STYLES, "updateEnd").tag("span");
        let end = match (state, &run) {
            ("checking", _) => end,
            ("unreleased" | "there", _) => end.when_some(check(), El::element),
            ("running", _) => {
                let names = steps.each_ref().map(String::as_str);
                let track = StepTrack::new(sub("track"), track_of(&names, at, at, false))
                    .label(all.update_label(name));
                end.child(el(&STYLES, "updateTrack").styling(track))
            }
            ("confirm", _) => {
                let cancel = LinkButton::new(sub("cancel"), t.cancel.clone());
                let cancel = match self.on_cancel.clone() {
                    Some(on) => cancel.on_click(move |_, window, cx| on(window, cx)),
                    None => cancel,
                };
                let press = Button::new(sub("update"), t.moves.press.clone())
                    .variant(ButtonVariant::Signal);
                end.child(
                    actions()
                        .element(cancel)
                        .element(pressed(press, &self.on_update)),
                )
            }
            ("asking", _) => {
                let (stops, goes, on) = (ask.clone(), ask.clone(), self.on_update.clone());
                end.child(
                    actions()
                        .element(
                            LinkButton::new(sub("cancel"), t.cancel.clone())
                                .on_click(move |_, _, cx| stops(false, cx)),
                        )
                        .element(
                            Button::new(sub("anyway"), t.anyway.clone())
                                .variant(ButtonVariant::Danger)
                                .on_click(move |_, window, cx| {
                                    goes(false, cx);
                                    if let Some(on) = &on {
                                        on(window, cx);
                                    }
                                }),
                        ),
                )
            }
            (_, Some(Run::Failed { offline, .. })) => {
                let reconnect = (*offline && self.on_check.is_some()).then(|| {
                    pressed(
                        Button::new(sub("reconnect"), t.reconnect.clone()),
                        &self.on_check,
                    )
                });
                let again =
                    Button::new(sub("again"), t.try_again.clone()).variant(ButtonVariant::Signal);
                end.child(
                    actions()
                        .when_some(reconnect, El::element)
                        .element(pressed(again, &self.on_update)),
                )
            }
            _ => {
                let press =
                    small(Button::new(sub("update"), t.press(name)).variant(ButtonVariant::Signal));
                let moves = matches!(run, Some(Run::Idle { moves: true, .. }));
                end.element(if busy > 0 && !moves {
                    press.on_click(move |_, _, cx| ask(true, cx))
                } else {
                    pressed(press, &self.on_update)
                })
            }
        };
        let hand = (state == "there" || state == "failed").then(|| {
            let words = match state {
                "there" => t.how.clone(),
                _ => t.by_hand(name),
            };
            let copy = Button::new(
                sub("copy"),
                if self.copied {
                    all.copied.clone()
                } else {
                    all.copy.clone()
                },
            )
            .size(ButtonSize::Small)
            .icon(if self.copied {
                IconName::Check
            } else {
                IconName::Copy
            })
            .aria_label(all.copy_update.clone());
            let unsure = match self.offer.installed {
                WorkspaceInstalled::Known => None,
                WorkspaceInstalled::Custom => Some("custom"),
                WorkspaceInstalled::Unknown => Some("unknown"),
            };
            let body = el(&STYLES, "byHandBody")
                .child(
                    el(&STYLES, "byHandCommand")
                        .child(command_text(&self.offer.command))
                        .element(pressed(copy, &self.on_copy)),
                )
                .when_some(unsure, |body, unsure| {
                    let said = all.update_unsure(name, unsure);
                    body.child(el(&STYLES, "updateUnsure").tag("p").text(said))
                });
            // The class's own animation is of a part the engine draws, not of a component it styles.
            let mut folds = Disclosure::new(sub("by-hand"))
                .w_full()
                .flex()
                .flex_col()
                .child(DisclosureTrigger::new(by_hand(
                    sub("trigger"),
                    words.into(),
                )))
                .child(div().w_full().child(Fold::new().bleed(false).child(body)));
            folds = match self.strip {
                true => folds.items_start(),
                false => folds.items_center(),
            };
            el(&STYLES, "byHand").id(sub("hand")).element(folds)
        });
        el(&STYLES, "updating")
            .tag("section")
            .on(div()
                .id(self.id.clone())
                .role(Role::Region)
                .aria_label(all.update_label(name)))
            .observed()
            .attr("data-layout", if self.strip { "strip" } else { "card" })
            .child(
                el(&STYLES, "update")
                    .attr("data-state", state)
                    .child(tile)
                    .child(text)
                    .child(end),
            )
            .when_some(hand, El::child)
    }
}
