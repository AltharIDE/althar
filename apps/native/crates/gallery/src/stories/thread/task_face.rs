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
use althar_kit_reads::shell::{ImageRef, PictureSaved, ThreadShell, ThreadShellProvider};
#[cfg(feature = "composer")]
use althar_kit_thread::{
    doc_panel::{DocPanel, DocPanelProps},
    thread::Thread,
    you::You,
};
use althar_kit_thread::{
    part::{Held, IntoEl as _},
    task_face::{TaskFace, clear},
    thread_navigator::{
        ThreadNavigator,
        navigation::{self, ThreadStop},
    },
    turn::{Turn, prose},
    virtual_blocks::{Block, Blocks, Ending, VirtualBlocks},
};
#[cfg(feature = "composer")]
use gpui_kit::AnyElement;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window, canvas, div,
};

use super::flow::{held, says};
use crate::{
    data::{ElementKind, Value},
    tree::{Node, Props, Registry},
};

pub fn register(registry: &mut Registry) {
    // Drawn by the face that holds it, which it is the scroller of (`batches_of`).
    registry.component(
        "src/thread/Thread/VirtualBlocks.tsx",
        "VirtualBlocks",
        |_, _, _| div().into_any_element(),
    );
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
                if let Some(save) = value.handler("savePicture") {
                    shell.save_picture = Some(Rc::new(move |image, _, _| {
                        save.call(image.name.to_string());
                        gpui_kit::Task::ready(PictureSaved::Saved)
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
    let mut face = TaskFace::new(props.id()).under(props.bool("under"));
    let batches = batches_of(&props.nodes("children"));
    face = match &batches {
        Some((label, count)) => {
            let (blocks, drawn) = batches_drawn(&props.id(), label, *count, window, cx);
            face.blocks(&blocks, drawn)
        }
        None => face.held(held(props.nodes("children"), window, cx)),
    };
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
    // A thread drawn in part gives its navigator itself.
    if batches.is_some() {
        return face.into_el(window, cx);
    }
    let mut prompts = Vec::new();
    prompts_of(&props.nodes("children"), &mut prompts);
    let face = navigated(&props.id(), face, prompts, window, cx);
    // The page it sits on, where a column raised off the page says it.
    match props.var("--face-surface") {
        Some(surface) => face.style("--face-surface", surface.to_string()),
        None => face,
    }
}

/// The thread drawn in part a face holds (`<Thread><VirtualBlocks count render/></Thread>`): its name, and how many
/// blocks it has.
fn batches_of(nodes: &[Node]) -> Option<(SharedString, usize)> {
    let [thread] = nodes else {
        return None;
    };
    let props = (thread.is("src/thread/Thread/Thread.tsx", "Thread"))
        .then(|| thread.props())
        .flatten()?;
    let children = props.nodes("children");
    let [blocks] = &children[..] else {
        return None;
    };
    let count = (blocks.is("src/thread/Thread/VirtualBlocks.tsx", "VirtualBlocks"))
        .then(|| blocks.props())
        .flatten()?
        .f32("count")?;
    Some((props.text("label"), count as usize))
}

/// What the one story of a thread drawn in part draws of it (`LatestClearsTheEdge`'s `render`, a function the export
/// can't carry): a turn for each batch, and the last message.
fn batches_drawn(
    id: &ElementId,
    label: &SharedString,
    count: usize,
    window: &mut Window,
    cx: &mut App,
) -> (Blocks, VirtualBlocks) {
    let blocks = window
        .use_keyed_state((id.clone(), "blocks"), cx, |_, _| {
            let blocks = Blocks::new();
            // The room at its end is the last of what it holds.
            blocks.set(
                (0..=count)
                    .map(|at| Block {
                        key: format!("block-{at}").into(),
                        ..Block::default()
                    })
                    .collect(),
            );
            blocks
        })
        .read(cx)
        .clone();
    let drawn = VirtualBlocks::new(&blocks, move |at, window, cx| {
        if at == count {
            return vec![Held::El(clear())];
        }
        let said = match at + 1 == count {
            true => "This is the last message.".to_owned(),
            false => format!(
                "Checked batch {} of the refunds: nothing to change.",
                at + 1
            ),
        };
        let model = crate::stories::reads::code::fixture_of("world/models", "OPUS");
        let turn = Turn::model(("batch", at), model)
            .at("12:01")
            .copy("Said.")
            .held([Held::El(prose(false).text(said))]);
        vec![Held::part(turn, window, cx)]
    })
    .ending(|_| Ending {
        actions: true,
        ..Ending::default()
    })
    .roomed(true)
    .label(label.clone());
    (blocks, drawn)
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
        } else if let Some(element) = node.element()
            && let ElementKind::Local(Some(renders)) = &element.kind
        {
            // A story's own component, for what it renders.
            let inside = Node::flatten(renders, &node.scope().child(&*element.name));
            prompts_of(&inside, prompts);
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
