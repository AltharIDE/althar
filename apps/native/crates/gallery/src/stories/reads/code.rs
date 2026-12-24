//! `thread/Code`: `<CodePeek found where? read? onBeside? editor? onGo />`.

use std::rc::Rc;

use althar_kit::primitives::{Align, ButtonSize, Menu, MenuItem, MenuProps, SplitButton};
use althar_kit_reads::{
    code::{
        CodeMode, CodePanel, CodePeek, CodeRead, CodeWhere, Editor, FoundCode, Nav, WhereKind,
        code_key, panel_mode,
    },
    diff::DiffLine,
    markdown::Markdown,
    shell::{CodeShell, FoundNames, ThreadShell, ThreadShellProvider},
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div, px,
};
use serde::de::DeserializeOwned;

use crate::{
    data::Data,
    tree::{Props, Registry},
};

const STORIES: &str = "src/thread/Code/Code.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Code/CodeView.tsx", "CodePeek", peek);
    registry.component("src/thread/Code/CodeView.tsx", "CodePanel", panel);
    registry.local(STORIES, "Stateful", stateful);
    registry.story("thread-code--in-a-message", in_a_message);
}

fn peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let found: FoundCode = props.get("found").expect("a peek's found code");
    let go = props.handler("onGo");
    let mut peek = CodePeek::new(props.id(), found, move |path, _, _| {
        if let Some(go) = &go {
            go.call((path.to_owned(),));
        }
    })
    .place(props.get::<CodeWhere>("where"));
    if props.raw("read").is_some() {
        peek = peek.read(props.get::<Option<CodeRead>>("read").flatten());
    }
    if let Some(beside) = props.handler("onBeside") {
        peek = peek.on_beside(move |_, _| beside.call(()));
    }
    if let Some(editor) = props.at("editor") {
        let open = editor.handler("onOpen");
        peek = peek.editor(Editor {
            label: None,
            name: editor.get::<SharedString>("name").unwrap_or_default(),
            on_open: Rc::new(move |_, _| {
                if let Some(open) = &open {
                    open.call(());
                }
            }),
        });
    }
    peek.into_any_element()
}

/// `<CodePanel found where? mode onMode read? change? compact? onGo onClose onBack? />`.
fn panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let found: FoundCode = props.get("found").expect("a panel's found code");
    let mode = props.get::<CodeMode>("mode").unwrap_or(CodeMode::Now);
    let (on_mode, go, close) = (
        props.handler("onMode"),
        props.handler("onGo"),
        props.handler("onClose"),
    );
    let mut panel = CodePanel::new(
        props.id(),
        found,
        mode,
        move |mode, _, _| {
            if let Some(on_mode) = &on_mode {
                on_mode.call((mode.value(),));
            }
        },
        move |path, _, _| {
            if let Some(go) = &go {
                go.call((path.to_owned(),));
            }
        },
        move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        },
    )
    .place(props.get::<CodeWhere>("where"))
    .compact(props.bool("compact"));
    if props.raw("read").is_some() {
        panel = panel.read(props.get::<Option<CodeRead>>("read").flatten());
    }
    if props.raw("change").is_some() {
        panel =
            panel.change((props.get::<Option<Vec<DiffLine>>>("change").flatten()).map(Into::into));
    }
    panel = panel
        .change_whole(props.bool("changeWhole"))
        .actions(props.node("actions"));
    if let Some(back) = props.handler("onBack") {
        panel = panel.on_back(move |_, _| back.call(()));
    }
    if let Some(nav) = props.at("nav") {
        let step = nav.handler("onStep");
        panel = panel.nav(Nav {
            at: nav.get("at").unwrap_or(1),
            of: nav.get("of").unwrap_or(1),
            on_step: Rc::new(move |by, _, _| {
                if let Some(step) = &step {
                    step.call((by,));
                }
            }),
        });
    }
    panel.into_any_element()
}

/// `Stateful`: the panel keeps the way it shows a file, as the host does, with the editors its head opens.
pub fn stateful(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let found: FoundCode = props.get("found").expect("the panel's found code");
    let place: Option<CodeWhere> = props.get("where");
    // `read = limitsRead`, `change = limitsChange`: the story's defaults, where it gives neither.
    let read = match props.raw("read") {
        Some(_) => props.get::<Option<CodeRead>>("read").flatten(),
        None => Some(fixture("limitsRead")),
    };
    let change = match props.raw("change") {
        Some(_) => props.get::<Vec<DiffLine>>("change").unwrap_or_default(),
        None => fixture("limitsChange"),
    };
    the_panel(
        props.id(),
        found,
        place,
        read,
        change,
        props.bool("back"),
        window,
        cx,
    )
}

/// What a story's fixture of code (`thread/code`) names `name`.
pub fn fixture<T: DeserializeOwned>(name: &str) -> T {
    fixture_of("thread/code", name)
}

/// What the fixture file `file` names `name`, its references followed.
pub fn fixture_of<T: DeserializeOwned>(file: &str, name: &str) -> T {
    thread_local! {
        static DATA: Data = Data::new();
    }
    let read = DATA
        .with(|data| data.fixture(&format!("{file}#/{name}")))
        .unwrap_or_else(|why| panic!("{name}: {why:#}"));
    T::deserialize(&read).unwrap_or_else(|why| panic!("{name}: {why}"))
}

/// `TASK`: where the stories' task reads its code.
pub fn task() -> CodeWhere {
    CodeWhere {
        kind: WhereKind::Task,
        branch: "althar/refund-rate-limits".into(),
        said: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn the_panel(
    id: ElementId,
    found: FoundCode,
    place: Option<CodeWhere>,
    read: Option<CodeRead>,
    change: Vec<DiffLine>,
    back: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let kept = window.use_keyed_state((id.clone(), "mode"), cx, |_, _| panel_mode(&found));
    let mode = *kept.read(cx);
    let menu: ElementId = (id.clone(), "editors-menu").into();
    let actions = SplitButton::new(
        (id.clone(), "editors"),
        "Open in Cursor",
        "Open in another editor",
    )
    .size(ButtonSize::Small)
    .on_click(|_, _, _| {})
    .menu(move |chevron| {
        Menu::new(menu, chevron, "Open in another editor")
            .props(MenuProps {
                label: "Open in another editor".into(),
                align: Align::End,
                ..MenuProps::default()
            })
            .child(MenuItem::new("Open in VS Code"))
            .child(MenuItem::new("Show in Finder"))
            .into_any_element()
    });
    let mut panel = CodePanel::new(
        id,
        found,
        mode,
        move |mode, _, cx| {
            kept.update(cx, |kept, cx| {
                *kept = mode;
                cx.notify();
            })
        },
        |_, _, _| {},
        |_, _| {},
    )
    .place(place)
    .read(read)
    .change(Some(change.into()))
    .change_whole(true)
    .actions([actions.into_any_element()])
    .nav(Nav {
        at: 2,
        of: 5,
        on_step: Rc::new(|_, _, _| {}),
    });
    if back {
        panel = panel.on_back(|_, _| {});
    }
    panel.into_any_element()
}

/// What the story's lead said, its names the files they name.
pub const SAID: &str = "The limiter is in `src/refunds/limits.ts:22-33`: `checkRefundLimit` counts the merchant's refunds since the window opened. I also wrote docs/decisions/012-refund-limits.md. The old path `src/refund/limit.ts` is gone, and `npm test` passes.";

/// `InAMessage`: a lead's message in a thread whose host finds its code, peeks at it, and says which is open.
fn in_a_message(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let opened = window.use_keyed_state((id.clone(), "opened"), cx, |_, _| None::<SharedString>);
    let found: FoundNames = [
        ("src/refunds/limits.ts:22-33", "limitsFound"),
        ("checkRefundLimit", "limitFn"),
        ("docs/decisions/012-refund-limits.md", "decisionFound"),
        ("src/refund/limit.ts", "limitsMissing"),
    ]
    .into_iter()
    .map(|(name, of)| (name.into(), fixture(of)))
    .collect();
    let found = Rc::new(found);
    let read: CodeRead = fixture("limitsRead");
    let peek_id: ElementId = (id.clone(), "peek").into();
    let (open, close) = (opened.clone(), opened.clone());
    let code = CodeShell {
        found: Rc::new(move |_, _, _| Some(found.clone())),
        peek: Rc::new(move |found, _, _, _| {
            CodePeek::new(peek_id.clone(), found.clone(), |_, _, _| {})
                .place(Some(task()))
                .read(Some(read.clone()))
                .on_beside(|_, _| {})
                .into_any_element()
        }),
        open: Rc::new(move |found, _, _, cx| {
            open.update(cx, |opened, cx| {
                *opened = Some(code_key(found));
                cx.notify();
            })
        }),
        open_by_name: None,
        open_in_editor: None,
        opened: opened.read(cx).clone(),
        sought: None,
        close: Some(Rc::new(move |_, cx| {
            close.update(cx, |opened, cx| {
                *opened = None;
                cx.notify();
            })
        })),
    };
    let shell = ThreadShell {
        code: Some(Rc::new(code)),
        ..ThreadShell::default()
    };
    div()
        .p(px(32.))
        .max_w(px(680.))
        .child(ThreadShellProvider::new(
            shell,
            Markdown::new((id, "said"), SAID),
        ))
        .into_any_element()
}
