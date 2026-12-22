//! `screens/AccountDoor`: the first thing Althar shows on its first run, before the welcome: the two ways in, side by side
//! and neither the lesser, using Althar on this computer with no account or signing in to the person's Althar account,
//! and beside them what an account brings, drawn. Staying here is free and whole; signing in uploads nothing, and either
//! way the projects stay on this computer.
//!
//! Signing in, the app leads: the card turns at once to the code the cloud gave, which the browser, opened on its page,
//! only confirms. Signed in, it greets the person by name, and the welcome goes on. On the welcome's own light, so it reads
//! as its first page. Escape leaves a code for the door.
//!
//! [`CloudAccountPanel`] is the same sign-in in Settings › Your account.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{HalftoneMark, Icon, IconName, Light, LightMotion, device::device},
    observe::Observe as _,
    primitives::{Button, ButtonVariant, HeadingLevel, Pressable, Problem},
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Subscription, Window,
    canvas, div,
};
use serde::Deserialize;

mod benefits;
mod code;
mod panel;

pub use panel::CloudAccountPanel;

use crate::whats_new::{heading, sub};
use benefits::{Layout, benefits};
use code::{Ways, sign_in_code};

static STYLES: Module = Module::new("screens/AccountDoor/AccountDoor.module.css");
static WELCOME: Module = Module::new("screens/Welcome/Welcome.module.css");

/// At this width or less, the ways in stand over what an account brings (`@container`).
const NARROW: f32 = 940.;

pub(crate) type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// A press as a button hears it.
pub(crate) fn pressed(press: Press) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| press(window, cx)
}

pub(crate) fn nothing() -> Press {
    Rc::new(|_, _| {})
}

/// Where the door stands.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccountDoorStep {
    Door,
    /// Signing in: the cloud is asked for a code.
    Starting,
    /// The code shown, waiting on the browser, with how long it still works (9:41).
    Code {
        code: SharedString,
        left: SharedString,
    },
    RanOut {
        code: SharedString,
    },
    /// The person said in the browser that the code didn't match.
    Stopped,
    /// Why it stopped, in a line.
    Failed {
        said: SharedString,
    },
    SignedIn {
        name: SharedString,
        email: SharedString,
    },
}

impl AccountDoorStep {
    /// A code is asked for or shown.
    fn waiting(&self) -> bool {
        use AccountDoorStep::{Code, RanOut, Starting};
        matches!(self, Starting | Code { .. } | RanOut { .. })
    }

    /// Which it is, whatever it carries: its page comes in anew as this changes.
    fn kind(&self) -> &'static str {
        match self {
            AccountDoorStep::Door => "door",
            AccountDoorStep::Starting => "starting",
            AccountDoorStep::Code { .. } => "code",
            AccountDoorStep::RanOut { .. } => "ran-out",
            AccountDoorStep::Stopped => "stopped",
            AccountDoorStep::Failed { .. } => "failed",
            AccountDoorStep::SignedIn { .. } => "signed-in",
        }
    }
}

/// The code of a sign-in under way, set at the start inside a row of settings; none where `step` has none.
pub fn sign_in_code_compact(
    id: &ElementId,
    step: &AccountDoorStep,
    open_page: impl Fn(&mut Window, &mut App) + 'static,
    cancel: impl Fn(&mut Window, &mut App) + 'static,
    new_code: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<El> {
    let ways = Ways {
        open_page: Rc::new(open_page),
        cancel: Rc::new(cancel),
        new_code: Rc::new(new_code),
    };
    sign_in_code(id, step, true, ways)
}

/// Two letters of a name, for where a picture of the person would be.
pub fn initials_of(name: &str) -> String {
    let first = |part: &str| part.chars().next().map(|letter| letter.to_uppercase());
    name.split_whitespace()
        .take(2)
        .filter_map(first)
        .flatten()
        .collect()
}

/// The first screen of a first run.
#[derive(IntoElement)]
pub struct AccountDoor {
    id: ElementId,
    step: AccountDoorStep,
    on_local: Press,
    on_sign_in: Press,
    on_open_page: Press,
    on_cancel: Press,
    on_continue: Press,
    style: StyleRefinement,
}

impl AccountDoor {
    pub fn new(id: impl Into<ElementId>, step: AccountDoorStep) -> AccountDoor {
        AccountDoor {
            id: id.into(),
            step,
            on_local: nothing(),
            on_sign_in: nothing(),
            on_open_page: nothing(),
            on_cancel: nothing(),
            on_continue: nothing(),
            style: StyleRefinement::default(),
        }
    }

    /// Uses Althar on this computer, with no account: the welcome goes on.
    pub fn on_local(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AccountDoor {
        self.on_local = Rc::new(on);
        self
    }

    /// Signs in, or asks for a new code.
    pub fn on_sign_in(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AccountDoor {
        self.on_sign_in = Rc::new(on);
        self
    }

    /// Opens the code's page in the browser again.
    pub fn on_open_page(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AccountDoor {
        self.on_open_page = Rc::new(on);
        self
    }

    /// Leaves the code for the door.
    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AccountDoor {
        self.on_cancel = Rc::new(on);
        self
    }

    /// Signed in: the welcome goes on.
    pub fn on_continue(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AccountDoor {
        self.on_continue = Rc::new(on);
        self
    }

    /// The two ways in, and why to sign in beside them.
    fn door(&self, narrow: bool, window: &mut Window, cx: &mut App) -> El {
        let (t, id) = (words().kit.screens.account_door(device().this), &self.id);
        let mark = El::new().tag("svg").styling(
            HalftoneMark::new(sub(id, "small-mark"))
                .size(20.)
                .rise(false),
        );
        let computer = El::new()
            .tag("svg")
            .styling(Icon::new(IconName::Computer).size(18.));
        let mut tile = |name: &'static str, icon: El, says: (String, String), press: &Press| {
            let id = sub(id, name);
            let press = press.clone();
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(pressed(press))),
                ..Pressable::new(
                    id.clone(),
                    format!("{} {}", says.0, says.1).into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            el(&STYLES, "tile")
                .tag("button")
                .id(id)
                .pointer(pointer)
                .on(root)
                .finish(|tile| tile.observe().into_any_element())
                .child(
                    el(&STYLES, "tileIcon")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .child(icon),
                )
                .child(el(&STYLES, "tileName").tag("span").text(says.0))
                .child(el(&STYLES, "tileNote").tag("span").text(says.1))
        };
        let local = tile("local", computer, (t.local, t.local_note), &self.on_local);
        let cloud = tile("cloud", mark, (t.sign_in, t.sign_in_note), &self.on_sign_in);
        let title = SharedString::from(t.welcome);
        self.card("wide", title.clone())
            .child(
                el(&STYLES, "door")
                    .child(self.mark())
                    .child(
                        el(&STYLES, "words")
                            .child(self.title(title))
                            .child(el(&STYLES, "line").tag("p").text(t.line)),
                    )
                    .child(el(&STYLES, "tiles").child(local).child(cloud))
                    .child(el(&STYLES, "stays").tag("p").text(t.stays)),
            )
            .child(
                el(&STYLES, "why")
                    .child(el(&STYLES, "whyTitle").tag("p").text(t.why))
                    .child(benefits(id, Layout::Grid { narrow }, cx)),
            )
    }

    fn mark(&self) -> El {
        let mark = HalftoneMark::new(sub(&self.id, "mark"));
        El::new().tag("svg").styling(mark.size(40.).rise(false))
    }

    fn title(&self, said: SharedString) -> El {
        heading(
            &STYLES,
            "title",
            sub(&self.id, "title"),
            HeadingLevel::H1,
            said,
        )
    }

    fn card(&self, class: &'static str, named: SharedString) -> El {
        el(&STYLES, "card")
            .class(&STYLES, class)
            // `align-items: safe center`: in the middle while it fits, and from the top once it doesn't.
            .style("margin-top", "auto")
            .style("margin-bottom", "auto")
            .tag("section")
            .on(div()
                .id(sub(&self.id, "card"))
                .role(Role::Region)
                .aria_label(named))
            .observed()
    }

    /// The code, how it ended, or who signed in: one thing on the card.
    fn signing_in(&self, window: &mut Window, cx: &mut App) -> El {
        let (t, id) = (words().kit.screens.account_door(device().this), &self.id);
        let (title, line) = match &self.step {
            AccountDoorStep::SignedIn { name, email } => {
                let first = name.split_whitespace().next().unwrap_or(name.as_ref());
                (t.greet(first), Some(t.signed_in_line(email)))
            }
            AccountDoorStep::Stopped => (t.stopped, Some(t.stopped_line)),
            AccountDoorStep::Failed { .. } => (t.failed, None),
            _ => (t.finish, Some(t.finish_line)),
        };
        let title = SharedString::from(title);
        let head = match &self.step {
            AccountDoorStep::SignedIn { name, .. } => el(&STYLES, "face")
                .tag("span")
                .attr("aria-hidden", "true")
                .text(initials_of(name)),
            _ => self.mark(),
        };
        let ways = Ways {
            open_page: self.on_open_page.clone(),
            cancel: self.on_cancel.clone(),
            new_code: self.on_sign_in.clone(),
        };
        let code = sign_in_code(id, &self.step, false, ways);
        let failed = match &self.step {
            AccountDoorStep::Failed { said } => Some(Problem::new(sub(id, "failed"), said.clone())),
            _ => None,
        };
        let stands = matches!(
            self.step,
            AccountDoorStep::Stopped | AccountDoorStep::Failed { .. }
        );
        let go = matches!(self.step, AccountDoorStep::SignedIn { .. }).then(|| {
            // Signed in, Continue takes the focus, so Return goes on.
            let focus = window.use_keyed_state(sub(id, "go-focus"), cx, |_, cx| cx.focus_handle());
            let taken = window.use_keyed_state(sub(id, "go-taken"), cx, |_, _| false);
            let focus = focus.read(cx).clone();
            if !*taken.read(cx) {
                taken.update(cx, |taken, _| *taken = true);
                window.focus(&focus, cx);
            }
            Button::new(sub(id, "go"), t.go)
                .variant(ButtonVariant::Signal)
                .class(&STYLES, "go")
                .track_focus(&focus)
                .on_click(pressed(self.on_continue.clone()))
        });
        self.card("narrow", title.clone()).child(head).child(
            el(&STYLES, "body")
                .id(sub(id, self.step.kind()))
                .child(
                    el(&STYLES, "words")
                        .class(&STYLES, "centred")
                        .child(self.title(title))
                        .when_some(line, |words, line| {
                            words.child(el(&STYLES, "line").tag("p").text(line))
                        }),
                )
                .when_some(code, El::child)
                .when_some(failed, El::element)
                .when(stands, |body| {
                    body.child(
                        el(&STYLES, "again")
                            .element(
                                Button::new(sub(id, "again"), t.try_again)
                                    .variant(ButtonVariant::Signal)
                                    .on_click(pressed(self.on_sign_in.clone())),
                            )
                            .element(
                                Button::new(sub(id, "local-instead"), t.local_instead)
                                    .variant(ButtonVariant::Quiet)
                                    .on_click(pressed(self.on_local.clone())),
                            ),
                    )
                })
                .when_some(go, El::element),
        )
    }
}

impl Styled for AccountDoor {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// While a code is shown, Escape leaves it for the door, wherever the keys are.
fn escapes(id: &ElementId, cancel: Option<Press>, window: &mut Window, cx: &mut App) {
    #[derive(Default)]
    struct Listening {
        on: Option<Press>,
        _heard: Option<Subscription>,
    }
    let listening = window.use_keyed_state(sub(id, "escape"), cx, |_, _| Listening::default());
    let handle = window.window_handle();
    listening.update(cx, |state, cx| {
        let (was, is) = (state.on.is_some(), cancel.is_some());
        state.on = cancel;
        if was == is {
            return;
        }
        let me = cx.entity().downgrade();
        state._heard = is.then(|| {
            cx.intercept_keystrokes(move |event, window, cx| {
                let modified = event.keystroke.modifiers.modified();
                if event.keystroke.key != "escape" || modified || window.window_handle() != handle {
                    return;
                }
                let on = me.upgrade().and_then(|state| state.read(cx).on.clone());
                if let Some(on) = on {
                    cx.stop_propagation();
                    on(window, cx);
                }
            })
        });
    });
}

impl RenderOnce for AccountDoor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let cancel = self.step.waiting().then(|| self.on_cancel.clone());
        escapes(&id, cancel, window, cx);
        let narrow = window.use_keyed_state(sub(&id, "narrow"), cx, |_, _| false);
        let small = *narrow.read(cx);
        let card = match self.step {
            AccountDoorStep::Door => self.door(small, window, cx),
            _ => self.signing_in(window, cx),
        };
        el(&WELCOME, "welcome")
            .class(&STYLES, "page")
            .on(div().id(id.clone()).overflow_y_scroll())
            // In a column, whose free room the card's margins share only where there is any.
            .style("flex-direction", "column")
            .style("align-items", "center")
            .style("justify-content", "flex-start")
            .refine(&self.style)
            .child(
                el(&WELCOME, "field").attr("aria-hidden", "true").element(
                    Light::new(sub(&id, "light"))
                        .height(0.5)
                        .motion(LightMotion::Drift),
                ),
            )
            .element(crate::welcome::veil(cx))
            .element(measured(narrow))
            .child(card)
    }
}

/// Hears whether the page is narrow, for what its container's queries can't say.
fn measured(narrow: gpui_kit::Entity<bool>) -> AnyElement {
    canvas(
        move |bounds, window, cx| {
            let now = f32::from(bounds.size.width) <= NARROW;
            if *narrow.read(cx) != now {
                narrow.update(cx, |narrow, _| *narrow = now);
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_are_the_first_two_names_letters() {
        assert_eq!(initials_of("Mara Okafor"), "MO");
        assert_eq!(initials_of("  élodie  van der berg "), "ÉV");
        assert_eq!(initials_of(""), "");
    }
}
