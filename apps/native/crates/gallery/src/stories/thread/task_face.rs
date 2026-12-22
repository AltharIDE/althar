//! `thread/TaskFace`: `<TaskFace composer panel? panelWidth? unseen? under?>{thread}</TaskFace>`, and the shell a
//! story gives its thread (`ThreadShellProvider`).

use std::{cell::RefCell, rc::Rc};

use althar_kit::css::El;
#[cfg(feature = "composer")]
use althar_kit::foundations::vocabulary::Delivery;
#[cfg(feature = "composer")]
use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
#[cfg(feature = "composer")]
use althar_kit_reads::shell::DocRef;
use althar_kit_reads::shell::{ImageRef, ThreadShell, ThreadShellProvider};
#[cfg(feature = "composer")]
use althar_kit_thread::{
    doc_panel::{DocPanel, DocPanelProps},
    part::Held,
    thread::Thread,
    turn::{Turn, prose},
    you::You,
};
use althar_kit_thread::{
    part::IntoEl as _,
    task_face::TaskFace,
    thread_navigator::{
        ThreadNavigator,
        navigation::{self, ThreadStop},
    },
};
#[cfg(feature = "composer")]
use gpui_kit::AnyElement;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window, canvas, div,
};

use super::flow::{held, says};
use crate::{
    data::Value,
    tree::{Node, Props, Registry},
};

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
                    // With the pictures as the story gives them, which hold more than the kit reads of one.
                    let mut given = Vec::new();
                    pictures(&props.scope().drawing().args, &mut given);
                    pictures(props.value(), &mut given);
                    shell.open_image = Some(Rc::new(move |image, set, _, _| {
                        let of = |image: &ImageRef| {
                            (given.iter())
                                .find(|one| matches!(one.get("name"), Some(Value::String(name)) if **name == *image.name))
                                .cloned()
                                .unwrap_or_else(|| Value::String(Rc::from(&*image.name)))
                        };
                        match set {
                            Some(set) => {
                                open.call((of(&image), set.iter().map(of).collect::<Vec<_>>()))
                            }
                            None => open.call((of(&image),)),
                        }
                    }));
                }
                if let Some(open) = value.handler("openDoc") {
                    shell.open_doc = Some(Rc::new(move |_, _, _| open.call(())));
                }
                if let Some(open) = value.handler("openStep") {
                    shell.open_step =
                        Some(Rc::new(move |step, _, _| open.call(step.id.to_string())));
                }
                if let Some(open) = value.handler("openFile") {
                    shell.open_file =
                        Some(Rc::new(move |file, _, _| open.call(file.path.to_string())));
                }
                if let Some(open) = value.handler("openLink") {
                    shell.open_link = Some(Rc::new(move |href, _, _| open.call(href.to_string())));
                }
                if let Some(open) = value.handler("openCanvas") {
                    shell.open_canvas = Some(Rc::new(move |canvas, _, _| {
                        open.call(canvas.canvas_id.to_string())
                    }));
                }
                shell.opened_canvas = value.get("openedCanvas");
            }
            // A provider has no element of its own.
            let mut children = props.children();
            let held = match children.len() {
                1 => children.remove(0),
                _ => div().children(children).into_any_element(),
            };
            ThreadShellProvider::new(shell, held).into_any_element()
        },
    );
    #[cfg(feature = "composer")]
    registry.local(STORIES, "Face", face);
}

/// The pictures among what a story gives its parts: what has a name and a `src`.
fn pictures(value: &Value, found: &mut Vec<Value>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| pictures(item, found)),
        Value::Element(element) => pictures(&element.props, found),
        Value::Object(entries) => {
            if value.get("name").is_some() && value.get("src").is_some() {
                found.push(value.clone());
            }
            for (_, inside) in entries.iter() {
                pictures(inside, found);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "composer")]
const STORIES: &str = "src/thread/TaskFace/TaskFace.stories.tsx";

/// What `Face`'s host keeps: the document open beside the thread, what is written, and what was said since.
#[cfg(feature = "composer")]
#[derive(Clone, Default)]
struct Hosted {
    doc: Option<DocRef>,
    draft: SharedString,
    said: Vec<SharedString>,
}

/// `Face`: the host a product would write. What is sent while the lead is idle it answers; while it works, it waits.
#[cfg(feature = "composer")]
fn face(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let busy = props.bool("busy");
    let hosted = window.use_keyed_state((id.clone(), "hosted"), cx, |_, _| Hosted {
        doc: props.get("initialDoc"),
        ..Hosted::default()
    });
    let now = hosted.read(cx).clone();
    let kept = hosted.clone();
    let shell = ThreadShell {
        open_doc: Some(Rc::new(move |doc, _, cx| {
            kept.update(cx, |hosted, cx| {
                hosted.doc = Some(doc);
                cx.notify();
            })
        })),
        open_image: Some(Rc::new(|_, _, _, _| {})),
        ..ThreadShell::default()
    };
    let (change, send) = (hosted.clone(), hosted.clone());
    let composer = Composer::new(
        (id.clone(), "composer"),
        ComposerProps {
            value: now.draft.clone(),
            placeholder: "Tell the lead".into(),
            hint: Some("/".into()),
            busy,
            ..ComposerProps::default()
        },
    )
    .handlers(ComposerHandlers {
        on_change: Some(Rc::new(move |draft, _, cx| {
            change.update(cx, |hosted, cx| {
                hosted.draft = draft;
                cx.notify();
            })
        })),
        on_submit: Some(Rc::new(move |text, _, cx| {
            send.update(cx, |hosted, cx| {
                hosted.draft = SharedString::default();
                hosted.said.push(text);
                cx.notify();
            })
        })),
        ..ComposerHandlers::default()
    });
    let children = props.nodes("children");
    let mut prompts = Vec::new();
    prompts_of(&children, &mut prompts);
    let mut thread = held(children, window, cx);
    for (at, text) in now.said.iter().enumerate() {
        prompts.push(text.to_string());
        let you = You::new((id.clone(), format!("you-{at}")))
            .at("just now")
            .delivery(if busy {
                Delivery::Queued
            } else {
                Delivery::Delivered
            })
            .said(text.clone());
        thread.push(Held::part(you, window, cx));
        if !busy {
            let model = crate::stories::reads::code::fixture_of("world/models", "OPUS");
            let answer = prose(false)
                .text("Understood. I’ll take that into what I do next and say here what changed.");
            let turn = Turn::model((id.clone(), format!("turn-{at}")), model)
                .at("just now")
                .held([Held::El(answer)]);
            thread.push(Held::part(turn, window, cx));
        }
    }
    let thread = Thread::new((id.clone(), "thread"), "Task 432")
        .busy(busy)
        .held(thread);
    let mut face = TaskFace::new((id.clone(), "face"))
        .composer(composer)
        .held([Held::part(thread, window, cx)]);
    if let Some(doc) = now.doc {
        face = face.panel(DocPanel::new(
            (id.clone(), "doc"),
            DocPanelProps {
                doc,
                ..DocPanelProps::default()
            },
            move |_, cx| {
                hosted.update(cx, |hosted, cx| {
                    hosted.doc = None;
                    cx.notify();
                })
            },
        ));
    }
    let face = navigated(&id, face, prompts, window, cx);
    let page = div().w_full().h(window.viewport_size().height).child(face);
    ThreadShellProvider::new(shell, page).into_any_element()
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
    // Its story's `<SelectedWords within={thread}>`, beside it on the web, is of what its face shows here.
    if props.story().starts_with("thread-selectedwords--") {
        let args = Props::new(&props.scope().drawing().args, props.scope().clone());
        face = face.selecting(super::selected_words::selecting(&args, window, cx));
    }
    let mut prompts = Vec::new();
    prompts_of(&props.nodes("children"), &mut prompts);
    navigated(&props.id(), face, prompts, window, cx)
}

/// The face with the navigator the web's draws over its scroller: its stops are the person's messages in the thread,
/// and where they stand is read from what the last frame drew, as the web's reads its scroller.
fn navigated(
    id: &ElementId,
    mut face: TaskFace,
    prompts: Vec<String>,
    window: &mut Window,
    cx: &mut App,
) -> El {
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
        .use_keyed_state((id.clone(), "stood"), cx, |_, _| Stood::default())
        .read(cx)
        .clone();
    let (tops, overflow) = stood.0.borrow().clone();
    let active = navigation::active(&stops, |id| {
        let at = stops.iter().position(|stop| &*stop.id == id)?;
        tops.get(at).copied()
    });
    face = face.navigator(
        ThreadNavigator::new((id.clone(), "navigator"), stops)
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
        } else if (node.is("src/thread/Thread/Thread.tsx", "Thread")
            || node
                .element()
                .is_some_and(|element| matches!(&*element.name, "Fragment" | "div")))
            && let Some(props) = node.props()
        {
            prompts_of(&props.nodes("children"), prompts);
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
