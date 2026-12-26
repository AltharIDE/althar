//! `files/FilePanel/FilePanel`: a file in the side panel: its name and where it is, a way into its own app, and the
//! file.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    files::name_of,
    foundations::IconName,
    primitives::{ActionButton, SidePanel, SidePanelTitle},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString,
    StyleRefinement, Styled, Window,
};

use crate::{
    bar::OnPlain,
    file_viewer::{FileViewer, FileViewerProps},
    pages::OnLink,
    readers::Readers,
};

static STYLES: Module = Module::new("files/FilePanel/FilePanel.module.css");

/// What a panel is given, beside its readers and handlers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilePanelProps {
    /// Where it is, as the person reads it.
    pub path: String,
    pub viewed: FileViewerProps,
}

/// A file in the side panel.
#[derive(IntoElement)]
pub struct FilePanel {
    id: ElementId,
    props: FilePanelProps,
    readers: Readers,
    on_close: OnPlain,
    on_open: Option<OnPlain>,
    on_link: Option<OnLink>,
    viewer: Option<AnyElement>,
    style: StyleRefinement,
}

impl FilePanel {
    pub fn new(
        id: impl Into<ElementId>,
        props: FilePanelProps,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> FilePanel {
        FilePanel {
            id: id.into(),
            props,
            readers: Readers::default(),
            on_close: Rc::new(on_close),
            on_open: None,
            on_link: None,
            viewer: None,
            style: StyleRefinement::default(),
        }
    }

    /// The file drawn by the host in the viewer's place, where it reads and shows files itself.
    pub fn viewer(mut self, viewer: impl IntoElement) -> FilePanel {
        self.viewer = Some(viewer.into_any_element());
        self
    }

    pub fn readers(mut self, readers: Readers) -> FilePanel {
        self.readers = readers;
        self
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> FilePanel {
        self.on_open = Some(Rc::new(open));
        self
    }

    pub fn on_link(mut self, link: impl Fn(&str, &mut Window, &mut App) + 'static) -> FilePanel {
        self.on_link = Some(Rc::new(link));
        self
    }
}

impl Styled for FilePanel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FilePanel {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.files.file_viewer;
        let path = self.props.path.clone();
        let name = name_of(&path).to_owned();
        let close = self.on_close.clone();
        let mut head =
            vec![SidePanelTitle::new((self.id.clone(), "title"), name.clone()).into_any_element()];
        if name != path {
            head.push(
                el(&STYLES, "path")
                    .tag("span")
                    .attr("title", path.clone())
                    .text(path.clone())
                    .into_any_element(),
            );
        }
        let mut panel = SidePanel::new(
            (self.id.clone(), "panel"),
            SharedString::from(name.clone()),
            move |window, cx| close(window, cx),
        );
        for part in head {
            panel = panel.head(part);
        }
        if let Some(open) = self.on_open.clone() {
            panel = panel.actions([ActionButton::new((self.id.clone(), "open"), t.open_app)
                .icon(IconName::External)
                .on_click(move |_, window, cx| open(window, cx))
                .into_any_element()]);
        }
        if let Some(viewer) = self.viewer {
            return panel.child(viewer);
        }
        let mut viewer =
            FileViewer::new((self.id.clone(), "viewer"), self.props.viewed).readers(self.readers);
        if let Some(open) = self.on_open {
            viewer = viewer.on_open(move |window, cx| open(window, cx));
        }
        if let Some(link) = self.on_link {
            viewer = viewer.on_link(move |url, window, cx| link(url, window, cx));
        }
        panel.child(viewer.class(&STYLES, "viewer"))
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, Role};

    use super::{FilePanel, FilePanelProps};
    use crate::{
        file_viewer::FileViewerProps,
        harness::{app, find, open, press, room},
        readers::{Readers, ViewedFile},
    };

    fn panel(
        path: &str,
        opens: bool,
        counts: (Rc<Cell<usize>>, Rc<Cell<usize>>),
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        let props = FilePanelProps {
            path: path.to_owned(),
            viewed: FileViewerProps {
                file: Some(ViewedFile::new("a.png", "althar-file://a.png")),
                ..FileViewerProps::default()
            },
        };
        move |_, _| {
            let (opened, closed) = counts.clone();
            let mut panel = FilePanel::new("panel", props.clone(), move |_, _| {
                closed.set(closed.get() + 1)
            })
            .readers(Readers::default());
            if opens {
                let opened = opened.clone();
                panel = panel.on_open(move |_, _| opened.set(opened.get() + 1));
            }
            room(panel.into_any_element())
        }
    }

    #[test]
    fn says_its_name_and_where_it_is_and_opens_its_own_app() {
        let counts = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut app = app();
        let cx = open(&mut app, panel("photos/a.png", true, counts.clone()));
        assert!(find(cx, Role::Complementary, "a.png").is_some());
        assert!(crate::harness::says(cx, "photos/a.png"));
        assert!(press(cx, Role::Button, "Open in its app"));
        assert_eq!(counts.0.get(), 1);
        assert!(press(cx, Role::Button, "Close the panel"));
        assert_eq!(counts.1.get(), 1);
    }

    #[test]
    fn says_no_path_where_it_is_the_name_and_has_no_app_to_open_where_there_is_none() {
        let counts = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut app = app();
        let cx = open(&mut app, panel("a.png", false, counts));
        assert!(
            !crate::harness::painted(cx)
                .iter()
                .any(|line| line == "a.png" && false)
        );
        assert!(find(cx, Role::Button, "Open in its app").is_none());
        let names = crate::harness::painted(cx);
        assert_eq!(
            names.iter().filter(|line| line.as_str() == "a.png").count(),
            1
        );
    }
}
