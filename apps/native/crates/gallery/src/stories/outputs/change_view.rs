//! `outputs/ChangeView`: `<ChangeView branch base? files selected view … />`, with the stories' own `Choosing` (the
//! chosen file kept, as the app keeps it) and `Reviewed` (the file and the finding you're on kept, each file's diff as
//! it was read).

use std::rc::Rc;

use althar_kit::{css::El, foundations::picture::Picture};
use althar_kit_outputs::{ChangeView, ChangeViewMarkdown, ChangeViewProps, FileView};
use althar_kit_reads::{diff::DiffLine, markdown::FileImage};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/outputs/ChangeView/ChangeView.tsx";
const STORIES: &str = "src/outputs/ChangeView/ChangeView.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "ChangeView", change_view);
    registry.local(STORIES, "Choosing", choosing);
    registry.local(STORIES, "Reviewed", reviewed);
    #[cfg(feature = "files")]
    registry.local(STORIES, "InAViewer", in_a_viewer);
}

thread_local! {
    static DATA: crate::data::Data = crate::data::Data::new();
}

/// The lines of a fixture diff.
fn lines(reference: &str) -> Option<Vec<DiffLine>> {
    let value = DATA.with(|data| data.fixture(reference)).ok()?;
    serde_json::from_value(serde_json::to_value(&value).ok()?).ok()
}

/// The story's picture standing in for a file's own.
fn picture(image: &FileImage, _: &mut Window, _: &mut App) -> AnyElement {
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"420\" height=\"90\"><rect width=\"420\" height=\"90\" rx=\"10\" fill=\"#efe9dd\"/><text x=\"20\" y=\"52\" font-family=\"sans-serif\" font-size=\"15\" fill=\"#5f574b\">{}</text></svg>",
        image.path
    );
    let id = ElementId::Name(format!("picture-{}", image.path).into());
    El::new()
        .tag("img")
        .id(id.clone())
        .on(div().id(id).role(Role::Image).aria_label(image.alt.clone()))
        .observed()
        .style("width", "420px")
        .style("height", "90px")
        .element(div().size_full().child(Picture::new(svg).image()))
        .into_any_element()
}

/// The view as the story gives it, its handlers heard.
pub(super) fn view(
    props: &Props,
    data: ChangeViewProps,
    on_select: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    on_finding: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> ChangeView {
    let on_close = props.handler("onClose");
    let mut view = ChangeView::new(props.id(), data, on_select, move |_, _| {
        if let Some(on) = &on_close {
            on.call(());
        }
    });
    if let Some(on) = props.handler("onRetry") {
        view = view.on_retry(move |_, _| on.call(()));
    }
    if props.handler("onFinding").is_some() {
        view = view.on_finding(on_finding);
    }
    if let Some(actions) = props.node("actions") {
        view = view.actions(actions);
    }
    if let Some(markdown) = props.at("markdown") {
        let open = markdown.handler("open");
        view = view.markdown(ChangeViewMarkdown {
            image: Some(Rc::new(picture)),
            open: open.map(|on| {
                Rc::new(move |path: &str, _: &mut Window, _: &mut App| {
                    on.call(path.to_owned());
                }) as _
            }),
        });
    }
    view
}

pub(super) fn selecting(props: &Props) -> impl Fn(&SharedString, &mut Window, &mut App) + 'static {
    let on = props.handler("onSelect");
    move |path, _, _| {
        if let Some(on) = &on {
            on.call(path.to_string());
        }
    }
}

pub(super) fn finding(props: &Props) -> impl Fn(&SharedString, &mut Window, &mut App) + 'static {
    let on = props.handler("onFinding");
    move |id, _, _| {
        if let Some(on) = &on {
            on.call(id.to_string());
        }
    }
}

fn change_view(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut data = props.de::<ChangeViewProps>();
    // The new and gone story's own state: the file chosen, and its lines with it.
    if let Some(held) = props.held("selected", "onSelect", window, cx) {
        data.selected = held.read(cx).clone();
        if data.selected.as_deref() == Some("docs/hosting.md")
            && let Some(gone) = lines("thread/diffs#/GONE_README_DIFF")
        {
            data.view = Some(FileView::Ready {
                lines: gone.into(),
                truncated: false,
                whole: true,
            });
        }
        return view(
            props,
            data,
            move |path, window, cx| {
                held.update(cx, |held, _| *held = Some(path.clone()));
                window.refresh();
            },
            finding(props),
        )
        .into_any_element();
    }
    view(props, data, selecting(props), finding(props)).into_any_element()
}

fn choosing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut data = props.de::<ChangeViewProps>();
    let first = data.selected.clone();
    let chosen = window.use_keyed_state((props.id(), "chosen"), cx, |_, _| first);
    data.selected = chosen.read(cx).clone();
    let heard = selecting(props);
    view(
        props,
        data,
        move |path, window, cx| {
            heard(path, window, cx);
            chosen.update(cx, |chosen, _| *chosen = Some(path.clone()));
            window.refresh();
        },
        finding(props),
    )
    .into_any_element()
}

/// The story's `InAViewer`: a picture's own viewer, on it as it was and as it is.
#[cfg(feature = "files")]
fn in_a_viewer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    use althar_kit_files::{FileViewer, FileViewerProps, ViewedFile};

    let chart = |name: &str| {
        let kept = DATA.with(|data| data.fixture(&format!("files/viewed#/{name}")));
        let url = kept.ok().and_then(|url| serde_json::to_value(&url).ok());
        url.and_then(|url| url.as_str().map(str::to_owned))
            .unwrap_or_default()
    };
    let (now, before) = (chart("chartNow"), chart("chartBefore"));
    view(
        props,
        props.de::<ChangeViewProps>(),
        selecting(props),
        finding(props),
    )
    .viewer(move |file, _, _| {
        let shown = FileViewerProps {
            file: Some(ViewedFile::new(file.path.to_string(), now.clone())),
            before: Some(ViewedFile::new(file.path.to_string(), before.clone())),
            ..FileViewerProps::default()
        };
        Some(FileViewer::new("viewer", shown).into_any_element())
    })
    .into_any_element()
}

fn reviewed(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut data = props.de::<ChangeViewProps>();
    let (selected, found) = (data.selected.clone(), data.finding.clone());
    let chosen = window.use_keyed_state((props.id(), "chosen"), cx, |_, _| selected);
    let on = window.use_keyed_state((props.id(), "finding"), cx, |_, _| found);
    data.selected = chosen.read(cx).clone();
    data.finding = on.read(cx).clone();
    let path = data
        .selected
        .clone()
        .or_else(|| data.files.first().map(|file| file.path.clone()));
    let read = path.and_then(|path| {
        let pointer = path.replace('~', "~0").replace('/', "~1");
        lines(&format!("thread/reviewFindings#/REVIEW_DIFFS/{pointer}"))
    });
    data.view = Some(FileView::Ready {
        lines: read.unwrap_or_default().into(),
        truncated: false,
        whole: false,
    });
    let (heard_select, heard_finding) = (selecting(props), finding(props));
    view(
        props,
        data,
        move |path, window, cx| {
            heard_select(path, window, cx);
            chosen.update(cx, |chosen, _| *chosen = Some(path.clone()));
            window.refresh();
        },
        move |id, window, cx| {
            heard_finding(id, window, cx);
            on.update(cx, |on, _| *on = Some(id.clone()));
            window.refresh();
        },
    )
    .into_any_element()
}
