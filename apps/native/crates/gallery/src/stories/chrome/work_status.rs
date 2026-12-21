//! `chrome/WorkStatus`: `<WorkStatus running yours onYours? ring? needs? align? bare? />`.

use std::rc::Rc;

use althar_kit_chrome::work_status::{WorkNeed, WorkStatus, WorkStatusProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/WorkStatus/WorkStatus.tsx",
        "WorkStatus",
        work_status,
    );
    // `display: inline-flex` on the web.
    registry.inline("src/chrome/WorkStatus/WorkStatus.tsx", "WorkStatus");
}

fn work_status(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut status = WorkStatus::new(props.id(), props.de::<WorkStatusProps>());
    if let Some(on) = props.handler("onYours") {
        status = status.on_yours(move |_, _| on.call(()));
    }
    let needs = props
        .list("needs")
        .into_iter()
        .map(|need| {
            let on = need.handler("onOpen");
            WorkNeed {
                id: need.str("id").unwrap_or_default().to_owned().into(),
                kind: need.str("kind").unwrap_or_default().to_owned().into(),
                title: need.str("title").unwrap_or_default().to_owned().into(),
                meta: need.str("meta").map(|meta| meta.to_owned().into()),
                at: need.str("at").map(|at| at.to_owned().into()),
                here: need.bool("here"),
                on_open: on.map(|on| {
                    Rc::new(move |_: &mut Window, _: &mut App| on.call(()))
                        as Rc<dyn Fn(&mut Window, &mut App)>
                }),
            }
        })
        .collect();
    status.needs(needs).into_any_element()
}
