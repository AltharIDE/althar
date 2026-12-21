//! `home/NeedLine`: `<NeedList bare? whose? headingLevel?>` of `<NeedLine kind project task? title command? brief?
//! actions? answer? focusOnMount? onOpen? headingLevel? />`.

use althar_kit_home::{Brief, NeedLine, NeedLineProps, NeedList, heading_level};
use gpui_kit::{AnyElement, App, IntoElement, Styled as _, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/NeedLine/NeedLine.tsx", "NeedLine", need_line);
    registry.component("src/home/NeedLine/NeedLine.tsx", "NeedList", need_list);
    registry.story("home-needline--answering", answering);
}

fn need_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut line = NeedLine::new(props.id(), props.de::<NeedLineProps>());
    if let Some(brief) = props.str("brief") {
        line = line.brief(Brief::Words(brief.to_owned().into()));
    } else if let Some(brief) = props.node("brief") {
        line = line.brief(Brief::Element(brief));
    }
    let actions = props.nodes("actions");
    if !actions.is_empty() {
        line = line.actions(actions.into_iter().map(IntoElement::into_any_element));
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        line = line.heading_level(heading_level(level));
    }
    if let Some(on_open) = props.handler("onOpen") {
        line = line.on_open(move |_, _| on_open.call(()));
    }
    line.into_any_element()
}

fn need_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut list = props
        .placed(NeedList::new(props.id(), props.children()))
        .bare(props.bool("bare"))
        .whose(props.get::<bool>("whose").unwrap_or(true));
    if let Some(level) = props.get::<u8>("headingLevel") {
        list = list.heading_level(heading_level(level));
    }
    list.into_any_element()
}

/// `Answering`'s render, which holds whether its line was answered: Allow once answers it, and the line, quiet, says
/// what was said and takes the focus.
fn answering(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    use althar_kit::primitives::{Button, ButtonSize, ButtonVariant};
    use althar_kit_home::{NeedAnswer, ProjectRef};

    thread_local! {
        static DATA: crate::data::Data = crate::data::Data::new();
    }
    let id = props.id();
    let answered = window.use_keyed_state((id.clone(), "answered"), cx, |_, _| false);
    let done = *answered.read(cx);
    let project = DATA
        .with(|data| data.fixture("home/home#/HALYARD"))
        .expect("HALYARD is exported");
    let project: ProjectRef = Props::new(&project, props.scope().clone()).de();
    let line = NeedLine::new(
        (id.clone(), "line"),
        NeedLineProps {
            kind: if done {
                "Allowed".into()
            } else {
                "Permission".into()
            },
            project,
            task: None,
            title: "Publish the gateway’s next release".into(),
            command: Some("npm publish --tag next --access public".into()),
            answer: done.then(|| NeedAnswer {
                said: "Once".into(),
                note: Some("in Halyard".into()),
                denied: false,
            }),
            focus_on_mount: done,
        },
    )
    .on_open(|_, _| {});
    let line = match done {
        true => line,
        false => line.actions([Button::new((id.clone(), "allow"), "Allow once")
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Signal)
            .on_click(move |_, window, cx| {
                answered.update(cx, |answered, _| *answered = true);
                window.refresh();
            })
            .into_any_element()]),
    };
    NeedList::new((id, "list"), [line.into_any_element()])
        .max_w(gpui_kit::px(760.))
        .into_any_element()
}
