//! Pair a phone… (`PhonesDialog.tsx`): one dialog that pairs a phone with the window's workspace and lists what it has
//! paired with a code, each with Remove. Done closes it; Pair another phone makes a new code in place. Over it, until the
//! phone app is out, that it isn't in the app stores yet.

use std::rc::Rc;

use althar_client::Workspace;
use althar_kit::css::{Module, el};
use althar_kit::foundations::IconName;
use althar_kit::primitives::{Dialog, Notice};
use althar_kit_setup::phones::{
    PairPhone, PairPhoneProps, PairPhoneState, PairedPhone, PhoneList, PhoneListProps,
};
use althar_kit_setup::relay::RelayFar;
use althar_words::words;
use gpui_kit::{App, Context, IntoElement, ParentElement as _, Render, Task, Window};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::model::{PairedPhones, Pairing, PairingModel, paired_words};
use crate::host::Hosted;
use crate::shared::relay::view::RelayPlace;
use crate::views::live::scope;

static STYLES: Module = Module::new("renderer/features/phones/Phones.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct PhonesDialog {
    /// The window's workspace, as the window names it.
    name: String,
    phones: Rc<PairedPhones>,
    pairing: Rc<PairingModel>,
    /// Reaching this computer away from its Wi-Fi, offered at the foot.
    relay: Option<RelayPlace>,
    on_close: Then,
    _telling: Task<()>,
}

/// The phones paired, as the kit lists them.
pub fn listed(phones: &PairedPhones) -> Vec<PairedPhone> {
    let (now, zone) = (Timestamp::now(), TimeZone::system());
    phones
        .devices()
        .unwrap_or_default()
        .into_iter()
        .map(|device| PairedPhone {
            paired: paired_words(&device.created_at, now, &zone).into(),
            fresh: phones.is_fresh(&device.device_id),
            id: device.device_id.into(),
            name: device.name.into(),
            approval: None,
        })
        .collect()
}

fn state_of(pairing: Pairing) -> PairPhoneState {
    match pairing {
        Pairing::Making => PairPhoneState::Making,
        Pairing::Closed {
            switchable,
            letting,
            problem,
        } => PairPhoneState::Closed {
            switchable,
            letting: Some(letting),
            problem: problem.map(Into::into),
        },
        Pairing::Waiting { code, link, left } => PairPhoneState::Waiting {
            code: code.into(),
            link: link.into(),
            left: left as f64,
        },
        Pairing::Expired { code, link } => PairPhoneState::Expired {
            code: code.into(),
            link: link.into(),
        },
        Pairing::Paired { code, device } => PairPhoneState::Paired {
            code: code.into(),
            device: device.into(),
        },
        Pairing::Failed { problem, again } => PairPhoneState::Failed {
            problem: problem.into(),
            again: Some(again),
        },
    }
}

impl PhonesDialog {
    pub fn new(
        workspace: Rc<Workspace>,
        name: String,
        host: Hosted,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<PhonesDialog>,
    ) -> PhonesDialog {
        let (scope, _telling) = scope(&workspace, cx);
        let phones = PairedPhones::new(workspace.clone(), &scope);
        let paired = phones.clone();
        PhonesDialog {
            name,
            relay: RelayPlace::new(&workspace, host, &scope),
            pairing: PairingModel::new(workspace, move |id| paired.paired(id), &scope),
            phones,
            on_close: Rc::new(on_close),
            _telling,
        }
    }
}

impl Render for PhonesDialog {
    fn render(&mut self, _: &mut Window, _: &mut Context<PhonesDialog>) -> impl IntoElement {
        let t = &words().app.connections.phones_dialog;
        let (closes, done) = (self.on_close.clone(), self.on_close.clone());
        let pairing = || self.pairing.clone();
        let (lets, codes, another) = (pairing(), pairing(), pairing());
        let anywhere = (self.relay.as_ref()).is_some_and(RelayPlace::is_on);
        let mut pair = PairPhone::new(
            "pair-phone",
            PairPhoneProps {
                workspace: self.name.clone().into(),
                state: state_of(self.pairing.shows()),
                reach: self.pairing.reach(anywhere).map(Into::into),
                shut_problem: self.pairing.shut_problem().map(Into::into),
                ..PairPhoneProps::default()
            },
        )
        .on_let_in(move |_, _| lets.let_in())
        .on_new_code(move |_, _| codes.again())
        .on_done(move |window, cx| done(window, cx))
        .on_pair_another(move |_, _| another.again());
        if self.pairing.shuts_out() {
            let shuts = pairing();
            pair = pair.on_shut_out(move |_, _| shuts.shut_out());
        }
        let list = listed(&self.phones);
        let mut dialog = Dialog::new("phones", t.title(&self.name), move |window, cx| {
            closes(window, cx)
        })
        .width(660.)
        .child(
            el(&STYLES, "soon").styling(
                Notice::new("phones-soon", t.soon.title)
                    .icon(IconName::Phone)
                    .body(t.soon.body),
            ),
        )
        .child(pair);
        let offer = (self.relay.as_ref()).and_then(|relay| relay.offer(RelayFar::Phone));
        if let Some(offer) = offer {
            dialog = dialog.child(offer);
        }
        let problem = self.phones.problem();
        if !list.is_empty() {
            let removes = self.phones.clone();
            let mut paired = el(&STYLES, "paired")
                .tag("section")
                .child(el(&STYLES, "pairedHead").tag("span").text(t.paired))
                .element(
                    PhoneList::new(
                        "phones-paired",
                        PhoneListProps {
                            workspace: self.name.clone().into(),
                            phones: list,
                            dense: false,
                        },
                    )
                    .on_remove(move |id, _, _| removes.remove(id)),
                );
            if let Some(problem) = problem {
                paired = paired.child(el(&STYLES, "problem").tag("span").text(problem));
            }
            dialog = dialog.child(paired);
        }
        dialog
    }
}
