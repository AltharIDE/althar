//! `setup/Phones`: `<PhoneList workspace phones onRemove? approvals? dense? />` and
//! `<PairPhone workspace state layout? reach? … />`.

use std::rc::Rc;

use althar_kit_setup::phones::{
    PairPhone, PairPhoneProps, PhoneApprovalActions, PhoneList, PhoneListProps,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const LIST: &str = "src/setup/Phones/PhoneList.tsx";
const PAIR: &str = "src/setup/Phones/PairPhone.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(LIST, "PhoneList", phone_list);
    registry.component(PAIR, "PairPhone", pair_phone);
}

fn phone_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut list = PhoneList::new(props.id(), props.de::<PhoneListProps>());
    if let Some(on_remove) = props.handler("onRemove") {
        list = list.on_remove(move |id, _, _| on_remove.call(id));
    }
    if let Some(approvals) = props.at("approvals") {
        let by_id = |key: &str| {
            let handler = approvals.handler(key);
            Rc::new(move |id: &str, _: &mut Window, _: &mut App| {
                if let Some(handler) = &handler {
                    handler.call(id);
                }
            }) as Rc<dyn Fn(&str, &mut Window, &mut App)>
        };
        list = list.approvals(PhoneApprovalActions {
            on_let_approve: by_id("onLetApprove"),
            on_confirm: by_id("onConfirm"),
            on_stop: by_id("onStop"),
        });
    }
    list.into_any_element()
}

fn pair_phone(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut pair = PairPhone::new(props.id(), props.de::<PairPhoneProps>());
    let heard = |key: &str| {
        props.handler(key).map(|handler| {
            Rc::new(move |_: &mut Window, _: &mut App| handler.call(()))
                as Rc<dyn Fn(&mut Window, &mut App)>
        })
    };
    if let Some(on) = heard("onLetIn") {
        pair = pair.on_let_in(move |w, cx| on(w, cx));
    }
    if let Some(on) = heard("onShutOut") {
        pair = pair.on_shut_out(move |w, cx| on(w, cx));
    }
    if let Some(on) = heard("onNewCode") {
        pair = pair.on_new_code(move |w, cx| on(w, cx));
    }
    if let Some(on) = heard("onDone") {
        pair = pair.on_done(move |w, cx| on(w, cx));
    }
    if let Some(on) = heard("onPairAnother") {
        pair = pair.on_pair_another(move |w, cx| on(w, cx));
    }
    pair.into_any_element()
}
