//! `setup/Phones`: `<PhoneList workspace phones onRemove? approvals? dense? />` and
//! `<PairPhone workspace state layout? reach? … />`.

use std::rc::Rc;

use althar_kit_setup::phones::{PhoneApprovalActions, PhoneList, PhoneListProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const LIST: &str = "src/setup/Phones/PhoneList.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(LIST, "PhoneList", phone_list);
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
