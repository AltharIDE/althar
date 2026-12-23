//! `screens/AccountDoor/CloudAccountPanel`: Settings › Your account: the same sign-in as the door's, for whoever used
//! Althar on this computer first, in place. Signed out, one row offers it, and under it what an account brings; signing in,
//! the row opens out into the code; signed in, it says who, with signing out at its end.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    foundations::{HalftoneMark, IconName, device::device},
    primitives::{Button, ButtonSize, ButtonVariant, Problem},
};
use althar_kit_setup::SettingGroup;
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, RenderOnce, Window};

use super::benefits::{Layout, benefits};
use super::code::{Ways, sign_in_code};
use super::{AccountDoorStep, Press, STYLES, initials_of, nothing, pressed};
use crate::whats_new::sub;

/// Signing in later, in place, as the door does; and signed in.
#[derive(IntoElement)]
pub struct CloudAccountPanel {
    id: ElementId,
    step: AccountDoorStep,
    on_sign_in: Press,
    on_open_page: Press,
    on_cancel: Press,
    on_sign_out: Press,
}

impl CloudAccountPanel {
    /// Where it stands: `Door` while nobody is signed in and no sign-in is under way.
    pub fn new(id: impl Into<ElementId>, step: AccountDoorStep) -> CloudAccountPanel {
        CloudAccountPanel {
            id: id.into(),
            step,
            on_sign_in: nothing(),
            on_open_page: nothing(),
            on_cancel: nothing(),
            on_sign_out: nothing(),
        }
    }

    pub fn on_sign_in(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CloudAccountPanel {
        self.on_sign_in = Rc::new(on);
        self
    }

    pub fn on_open_page(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CloudAccountPanel {
        self.on_open_page = Rc::new(on);
        self
    }

    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CloudAccountPanel {
        self.on_cancel = Rc::new(on);
        self
    }

    pub fn on_sign_out(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CloudAccountPanel {
        self.on_sign_out = Rc::new(on);
        self
    }
}

fn row_words(name: String, note: String) -> El {
    el(&STYLES, "rowWords")
        .tag("span")
        .child(el(&STYLES, "rowName").tag("span").text(name))
        .child(el(&STYLES, "rowNote").tag("span").text(note))
}

impl RenderOnce for CloudAccountPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, id) = (
            words().kit.screens.cloud_account_panel(device().this),
            self.id,
        );
        if let AccountDoorStep::SignedIn { name, email } = &self.step {
            let head = el(&STYLES, "rowHead")
                .child(
                    el(&STYLES, "rowFace")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text(initials_of(name)),
                )
                .child(row_words(name.to_string(), email.to_string()))
                .element(
                    Button::new(sub(&id, "sign-out"), t.sign_out)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(pressed(self.on_sign_out)),
                );
            return el(&STYLES, "panel")
                .child(el(&STYLES, "row").child(head))
                .child(el(&STYLES, "panelNote").tag("p").text(t.stays));
        }
        let offering = self.step == AccountDoorStep::Door;
        let words = match (&self.step, offering) {
            (_, true) => row_words(t.sign_in, t.sign_in_note),
            (AccountDoorStep::Stopped, _) => row_words(t.finish, t.stopped),
            _ => row_words(t.finish, t.finish_line),
        };
        let mark = HalftoneMark::new(sub(&id, "mark")).size(22.).rise(false);
        let head = el(&STYLES, "rowHead")
            .child(
                el(&STYLES, "rowMark")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .child(El::new().tag("svg").styling(mark)),
            )
            .child(words)
            .when(offering, |head| {
                head.element(
                    Button::new(sub(&id, "sign-in"), t.sign_in_button)
                        .size(ButtonSize::Small)
                        .icon(IconName::External)
                        .on_click(pressed(self.on_sign_in.clone())),
                )
            });
        let ways = Ways {
            open_page: self.on_open_page,
            cancel: self.on_cancel,
            new_code: self.on_sign_in.clone(),
        };
        let code = sign_in_code(&id, &self.step, true, ways);
        let failed = match &self.step {
            AccountDoorStep::Failed { said } => {
                Some(Problem::new(sub(&id, "failed"), said.clone()))
            }
            _ => None,
        };
        let stands = failed.is_some() || self.step == AccountDoorStep::Stopped;
        let row = el(&STYLES, "row")
            .child(head)
            .when_some(code, |row, code| {
                row.child(el(&STYLES, "rowUnder").child(code))
            })
            .when(stands, |row| {
                let again = Button::new(sub(&id, "again"), t.try_again).size(ButtonSize::Small);
                row.child(
                    el(&STYLES, "rowUnder")
                        .when_some(failed, El::element)
                        .child(
                            el(&STYLES, "againStart")
                                .element(again.on_click(pressed(self.on_sign_in.clone()))),
                        ),
                )
            });
        el(&STYLES, "panel").child(row).when(offering, |panel| {
            let brings = SettingGroup::new(sub(&id, "brings"), t.brings);
            let brings = brings.class(&STYLES, "brings");
            panel.element(brings.child(benefits(&id, Layout::Row, window, cx)))
        })
    }
}
