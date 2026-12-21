//! `chrome/ProjectHeader`: `<ProjectHeader name seed ink yours? needs? onYours? inProgress? room onRoom news? … parts?
//! panes? run? lights? />`.

use std::rc::Rc;

use althar_kit_chrome::{
    project_header::{ProjectHeader, ProjectHeaderProps, ProjectPart},
    work_status::WorkNeed,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::pane_layout::group_of;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/ProjectHeader/ProjectHeader.tsx",
        "ProjectHeader",
        project_header,
    );
}

fn project_header(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut header = ProjectHeader::new(props.id(), props.de::<ProjectHeaderProps>());
    if let Some(on) = props.handler("onYours") {
        header = header.on_yours(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRoom") {
        header = header.on_room(move |room, _, _| on.call([room.as_str()]));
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
    header = header.needs(needs);
    let parts = props
        .list("parts")
        .into_iter()
        .map(|part| {
            let mut made: ProjectPart = part.de();
            made.on_open = part.handler("onOpen").map(|on| {
                Rc::new(move |_: &mut Window, _: &mut App| on.call(()))
                    as Rc<dyn Fn(&mut Window, &mut App)>
            });
            made
        })
        .collect();
    header = header.parts(parts);
    if let Some(panes) = props.at("panes") {
        header = header.panes(group_of(&panes));
    }
    if let Some(run) = props.node("run") {
        header = header.run(run);
    }
    header.into_any_element()
}
