//! `thread/TaskFace`: `<TaskFace composer panel? panelWidth? unseen? under?>{thread}</TaskFace>`, and the shell a
//! story gives its thread (`ThreadShellProvider`).

use std::{cell::RefCell, rc::Rc};

use althar_kit::css::El;
use althar_kit_reads::shell::{ThreadShell, ThreadShellProvider};
use althar_kit_thread::{
    part::IntoEl as _,
    task_face::TaskFace,
    thread_navigator::{
        ThreadNavigator,
        navigation::{self, ThreadStop},
    },
};
use gpui_kit::{
    App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, canvas, div,
};

use super::flow::{held, says};
use crate::tree::{Node, Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/TaskFace/TaskFace.tsx",
        "TaskFace",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
    registry.component(
        "src/thread/Shell/Shell.tsx",
        "ThreadShellProvider",
        |props, _, _| {
            // The services a story's `value` names, each recording its call.
            let mut shell = ThreadShell::default();
            if let Some(value) = props.at("value") {
                if let Some(open) = value.handler("openImage") {
                    shell.open_image = Some(Rc::new(move |image, _, _, _| {
                        open.call(image.name.to_string())
                    }));
                }
                if let Some(open) = value.handler("openDoc") {
                    shell.open_doc = Some(Rc::new(move |_, _, _| open.call(())));
                }
                if let Some(open) = value.handler("openStep") {
                    shell.open_step =
                        Some(Rc::new(move |step, _, _| open.call(step.id.to_string())));
                }
            }
            ThreadShellProvider::new(shell, div().children(props.children())).into_any_element()
        },
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut face = TaskFace::new(props.id())
        .under(props.bool("under"))
        .held(held(props.nodes("children"), window, cx));
    if let Some(composer) = props.node("composer") {
        face = face.composer(composer);
    }
    if let Some(panel) = props.node("panel") {
        face = face.panel(panel);
    }
    if let Some(width) = props.f32("panelWidth") {
        face = face.panel_width(width);
    }
    if let Some(unseen) = props.f32("unseen") {
        face = face.unseen(unseen as u32);
    }
    // The navigator the web's face draws over its scroller: its stops are the person's messages in the thread, and
    // where they stand is read from what the last frame drew, as the web's reads its scroller.
    let mut prompts = Vec::new();
    prompts_of(&props.nodes("children"), &mut prompts);
    let stops: Vec<ThreadStop> = prompts
        .into_iter()
        .enumerate()
        .map(|(at, prompt)| ThreadStop {
            id: format!("drawn-{at}").into(),
            key: format!("drawn-{at}").into(),
            prompt: navigation::words(&prompt).into(),
            reply: SharedString::default(),
        })
        .collect();
    let stood = window
        .use_keyed_state((props.id(), "stood"), cx, |_, _| Stood::default())
        .read(cx)
        .clone();
    let (tops, overflow) = stood.0.borrow().clone();
    let active = navigation::active(&stops, |id| {
        let at = stops.iter().position(|stop| &*stop.id == id)?;
        tops.get(at).copied()
    });
    face = face.navigator(
        ThreadNavigator::new((props.id(), "navigator"), stops)
            .active(active)
            .overflow(overflow),
    );
    face.into_el(window, cx).element(
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let read = read_stood(window);
                if *stood.0.borrow() != read {
                    *stood.0.borrow_mut() = read;
                    window.refresh();
                }
            },
        )
        .absolute()
        .size_0(),
    )
}

/// Where the thread's prompts stood in the last frame, each one's top from its scroller's, and whether the thread
/// overflowed its view.
#[derive(Clone, Default)]
struct Stood(Rc<RefCell<(Vec<f32>, bool)>>);

/// The person's messages among a thread's nodes, in order: what each said.
fn prompts_of(nodes: &[Node], prompts: &mut Vec<String>) {
    for node in nodes {
        if node.is("src/thread/You/You.tsx", "You") {
            prompts.push(says(node).to_string());
        } else if node.is("src/thread/Thread/Thread.tsx", "Thread")
            || node
                .element()
                .is_some_and(|element| &*element.name == "Fragment")
        {
            if let Some(props) = node.props() {
                prompts_of(&props.nodes("children"), prompts);
            }
        }
    }
}

/// What the frame being painted drew of the face: its scroller, what stands in it, and the prompts.
fn read_stood(window: &Window) -> (Vec<f32>, bool) {
    let dom = althar_kit::observe::dom(window);
    // The last time it was drawn, where a frame was drawn more than once.
    let Some(scroller) = dom
        .iter()
        .rposition(|one| one.classes.iter().any(|class| &**class == "scroll"))
    else {
        return (Vec::new(), false);
    };
    let view = dom[scroller].bounds;
    let inside = dom
        .iter()
        .filter(|one| one.parent == Some(scroller))
        .map(|one| (f32::from(one.bounds.top()), f32::from(one.bounds.bottom())));
    let (top, bottom) = inside.fold((f32::MAX, f32::MIN), |(top, bottom), (t, b)| {
        (top.min(t), bottom.max(b))
    });
    let tops = dom[scroller..]
        .iter()
        .filter(|one| {
            one.attrs
                .iter()
                .any(|(name, _)| &**name == "data-thread-prompt")
        })
        .map(|one| f32::from(one.bounds.top() - view.top()))
        .collect();
    (
        tops,
        navigation::overflows(bottom - top, f32::from(view.size.height)),
    )
}
