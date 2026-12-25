//! `setup/PhoneApproval`: whether a paired phone approves (ADR-119), under its name in its row: Let it approve where
//! it doesn't; while the phone finishes in Althar, the time left; its new key to confirm, by the print the phone
//! shows too, with where the key is kept and what confirming lets it do; and, once it approves, since when and where
//! its key is. Stop approvals asks first, as Remove does.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{Button, ButtonSize, ButtonVariant, Dialog, LinkButton},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

use super::pair_phone::minutes_left;

static STYLES: Module = Module::new("setup/Phones/PhoneApproval.module.css");

/// Whether a phone approves, as its row shows it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PhoneApproval {
    /// It doesn't: Let it approve.
    #[default]
    Off,
    /// Asked: the phone finishes in Althar within what is left, in milliseconds.
    Waiting { left: f64 },
    /// Its key enrolled, to confirm: the print the phone shows too, where the key is kept, and what each approval
    /// asks for.
    Confirm {
        print: SharedString,
        place: SharedString,
        unlock: SharedString,
    },
    /// It approves: since when ("Today", "3 Nov"), and where its key is kept.
    On {
        since: SharedString,
        place: SharedString,
    },
}

type Done = Rc<dyn Fn(&mut Window, &mut App)>;
type ById = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What the person does with a phone's approvals, each by the phone's id.
#[derive(Clone)]
pub struct PhoneApprovalActions {
    pub on_let_approve: ById,
    pub on_confirm: ById,
    /// Takes its key off: a key not yet confirmed, or Stop approvals once the person says so.
    pub on_stop: ById,
}

/// A phone's approvals under its name: one line, or its key to confirm.
pub fn phone_approval_part(
    id: &ElementId,
    key: &str,
    phone: &str,
    approval: &PhoneApproval,
    actions: &PhoneApprovalActions,
) -> El {
    let said = &words().kit.setup.phone_approval;
    let sub =
        |part: &str| ElementId::from((id.clone(), SharedString::from(format!("{part}-{key}"))));
    match approval {
        PhoneApproval::Off => el(&STYLES, "line").tag("span").element({
            let on = actions.on_let_approve.clone();
            let phone_id = key.to_string();
            LinkButton::new(sub("let-approve"), said.let_approve)
                .on_click(move |_, window, cx| on(&phone_id, window, cx))
        }),
        PhoneApproval::Waiting { left } => {
            let left = minutes_left(*left);
            el(&STYLES, "line")
                .tag("span")
                .child(el(&STYLES, "waiting").tag("span").text(said.waiting(phone)))
                .child(
                    el(&STYLES, "left")
                        .tag("span")
                        .attr("aria-label", said.left(&left))
                        .text(left),
                )
        }
        PhoneApproval::On { since, place } => {
            el(&STYLES, "on").tag("span").text(said.on(since, place))
        }
        PhoneApproval::Confirm {
            print,
            place,
            unlock,
        } => {
            let (decline, confirm) = (
                {
                    let on = actions.on_stop.clone();
                    let phone_id = key.to_string();
                    Button::new(sub("decline"), said.decline)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| on(&phone_id, window, cx))
                },
                {
                    let on = actions.on_confirm.clone();
                    let phone_id = key.to_string();
                    Button::new(sub("confirm"), said.confirm)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Signal)
                        .on_click(move |_, window, cx| on(&phone_id, window, cx))
                },
            );
            el(&STYLES, "confirm")
                .tag("section")
                .on(div()
                    .id(sub("confirm-region"))
                    .role(Role::Region)
                    .aria_label(said.check(phone)))
                .observed()
                .child(el(&STYLES, "check").tag("span").text(said.check(phone)))
                .child(el(&STYLES, "print").tag("span").text(print.clone()))
                .child(el(&STYLES, "kept").tag("span").text(said.kept(place)))
                .child(el(&STYLES, "note").tag("p").text(said.note(phone, unlock)))
                .child(
                    el(&STYLES, "actions")
                        .tag("span")
                        .element(decline)
                        .element(confirm),
                )
        }
    }
}

/// Asks before a phone's approvals stop.
#[derive(IntoElement)]
pub struct StopApprovals {
    id: ElementId,
    phone: SharedString,
    on_close: Done,
    on_stop: Done,
}

impl StopApprovals {
    pub fn new(
        id: impl Into<ElementId>,
        phone: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        on_stop: impl Fn(&mut Window, &mut App) + 'static,
    ) -> StopApprovals {
        StopApprovals {
            id: id.into(),
            phone: phone.into(),
            on_close: Rc::new(on_close),
            on_stop: Rc::new(on_stop),
        }
    }
}

impl RenderOnce for StopApprovals {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.phone_approval;
        let close = self.on_close.clone();
        let (close_here, stop_close, stop) = (
            self.on_close.clone(),
            self.on_close.clone(),
            self.on_stop.clone(),
        );
        Dialog::new(
            self.id.clone(),
            said.stop_title(&self.phone),
            move |w, cx| close(w, cx),
        )
        .description(said.stop_note(&self.phone))
        .actions([
            Button::new((self.id.clone(), "cancel"), said.cancel)
                .on_click(move |_, w, cx| close_here(w, cx))
                .into_any_element(),
            Button::new((self.id.clone(), "stop"), said.stop)
                .variant(ButtonVariant::Danger)
                .on_click(move |_, w, cx| {
                    stop_close(w, cx);
                    stop(w, cx);
                })
                .into_any_element(),
        ])
    }
}
