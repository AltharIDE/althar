//! Pair a phone… from the workspaces menu (`features/phones/PhonesDialog.tsx`): one dialog that pairs a phone with the
//! window's workspace and lists what it has paired with a code, each with Remove. Done closes it; Pair another phone
//! makes a new code in place. Over it, until the phone app is out, that it isn't in the app stores yet.

use std::rc::Rc;

use althar_client::Workspace;
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::IconName;
use althar_kit::primitives::{Dialog, Notice};
use althar_kit_setup::phones::{
    PairLayout, PairPhone, PairPhoneProps, PairPhoneState, PairedPhone, PhoneList, PhoneListProps,
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Context, IntoElement, ParentElement as _, Render, SharedString, Task, Window};
use jiff::Timestamp;

use super::days::paired_words;
use super::paired::{PairedPhones, Phone};
use super::pairing::{Pair, Pairing};
use crate::model::Scope;

static STYLES: Module = Module::new("renderer/features/phones/Phones.module.css");

type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// The dialog, for as long as it is open.
pub struct PhonesDialog {
    /// The window's workspace, as the window names it.
    workspace: SharedString,
    pairing: Rc<Pairing>,
    phones: Rc<PairedPhones>,
    close: Close,
    _telling: Task<()>,
}

impl PhonesDialog {
    pub fn new(
        name: impl Into<SharedString>,
        workspace: Rc<Workspace>,
        close: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<PhonesDialog>,
    ) -> PhonesDialog {
        let (changed, heard) = async_channel::unbounded::<()>();
        let scope = Scope::new(workspace.runtime().clone(), move || {
            let _ = changed.try_send(());
        });
        let _telling = cx.spawn(async move |this, cx| {
            while heard.recv().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        let phones = Rc::new(PairedPhones::new(workspace.clone(), &scope));
        let paired = phones.clone();
        PhonesDialog {
            workspace: name.into(),
            pairing: Pairing::new(workspace, &scope, Rc::new(move |id| paired.paired(id))),
            phones,
            close: Rc::new(close),
            _telling,
        }
    }
}

pub fn state_of(state: Pair) -> PairPhoneState {
    match state {
        Pair::Making => PairPhoneState::Making,
        Pair::Closed {
            switchable,
            letting,
            problem,
        } => PairPhoneState::Closed {
            switchable,
            letting: Some(letting),
            problem: problem.map(Into::into),
        },
        Pair::Waiting { code, link, left } => PairPhoneState::Waiting {
            code: code.into(),
            link: link.into(),
            left: left as f64,
        },
        Pair::Expired { code, link } => PairPhoneState::Expired {
            code: code.into(),
            link: link.into(),
        },
        Pair::Paired { code, device } => PairPhoneState::Paired {
            code: code.into(),
            device: device.into(),
        },
        Pair::Failed { problem, again } => PairPhoneState::Failed {
            problem: problem.into(),
            again: Some(again),
        },
    }
}

pub fn phone_of(phone: Phone, now: Timestamp) -> PairedPhone {
    PairedPhone {
        paired: paired_words(&phone.created_at, now).into(),
        id: phone.id.into(),
        name: phone.name.into(),
        fresh: phone.fresh,
        approval: None,
    }
}

impl Render for PhonesDialog {
    fn render(&mut self, _: &mut Window, _: &mut Context<PhonesDialog>) -> impl IntoElement {
        let text = &words().app.connections.phones_dialog;
        let (closes, done) = (self.close.clone(), self.close.clone());
        let [lets, shuts, renews, another] = std::array::from_fn(|_| self.pairing.clone());
        let pair = PairPhone::new(
            "pair-phone",
            PairPhoneProps {
                workspace: self.workspace.clone(),
                state: state_of(self.pairing.state()),
                layout: PairLayout::default(),
                reach: self.pairing.reach(false).map(Into::into),
                shut_problem: self.pairing.shut_problem().map(Into::into),
            },
        )
        .on_let_in(move |_, _| lets.let_in())
        .when(self.pairing.stoppable(), |pair| {
            pair.on_shut_out(move |_, _| shuts.shut_out())
        })
        .on_new_code(move |_, _| renews.again())
        .on_done(move |window, cx| done(window, cx))
        .on_pair_another(move |_, _| another.again());
        let now = Timestamp::now();
        let phones = self.phones.list().unwrap_or_default();
        let list = (!phones.is_empty()).then(|| {
            let removes = self.phones.clone();
            el(&STYLES, "paired")
                .tag("section")
                .child(el(&STYLES, "pairedHead").tag("span").text(text.paired))
                .element(
                    PhoneList::new(
                        "paired-phones",
                        PhoneListProps {
                            workspace: self.workspace.clone(),
                            phones: phones.into_iter().map(|one| phone_of(one, now)).collect(),
                            dense: false,
                        },
                    )
                    .on_remove(move |id, _, _| removes.remove(id))
                    .into_any_element(),
                )
                .when_some(self.phones.problem(), |list, problem| {
                    list.child(el(&STYLES, "problem").tag("span").text(problem))
                })
        });
        let soon = Notice::new("phones-soon", text.soon.title)
            .icon(IconName::Phone)
            .body(text.soon.body);
        Dialog::new(
            "phones-dialog",
            text.title(&self.workspace),
            move |window, cx| closes(window, cx),
        )
        .width(660.)
        .child(
            El::new()
                .child(el(&STYLES, "soon").element(soon.into_any_element()))
                .element(pair.into_any_element())
                .when_some(list, |body, list| body.child(list)),
        )
    }
}
