//! `thread/Code/CodeView`'s panel: a file an agent named, whole, beside the conversation, scrolled to the lines it
//! named, with the ways to see it (`modes_of`) and to open it elsewhere.
//!
//! Not yet as the web's: the host's keys while focus is in it (`onKeyDown`).

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    files::formats::is_shown_format,
    foundations::{Icon, IconName},
    primitives::{
        CopyButton, CopyText, IconButton, IconButtonSize, Path, Placement, Segmented,
        SegmentedOption, SidePanel,
    },
    theme::colour,
};
use althar_words::{types::CodeViewText, words};
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, Hsla, IntoElement, KeyDownEvent, ParentElement as _,
    RenderOnce, SharedString, Window,
};

use super::{
    CodeMode, CodeRead, CodeWhere, Content, FoundCode, OnGo, OnMode, Then, WhereKind, code_title,
    code_view::{body, notes_with, reading},
    copy_of, folder_of, is_markdown, is_written, name_of,
};
use crate::{
    diff::{Diff, DiffLines},
    markdown::{
        DrawImage, FileImage, Markdown, MarkdownFile, MarkdownMarks, MarkdownSize, mark_changes,
    },
};

static STYLES: Module = Module::new("thread/Code/Code.module.css");

impl CodeMode {
    /// As the web writes it.
    pub fn value(self) -> &'static str {
        match self {
            CodeMode::Rendered => "rendered",
            CodeMode::Now => "now",
            CodeMode::Then => "then",
            CodeMode::Change => "change",
            CodeMode::Source => "source",
        }
    }

    pub fn of(value: &str) -> Option<CodeMode> {
        Some(match value {
            "rendered" => CodeMode::Rendered,
            "now" => CodeMode::Now,
            "then" => CodeMode::Then,
            "change" => CodeMode::Change,
            "source" => CodeMode::Source,
            _ => return None,
        })
    }
}

/// A way to see a file: its value, its label, and its tooltip with the key that shows it, where it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeOption {
    pub mode: CodeMode,
    pub label: String,
    pub tip: Option<(String, Option<String>)>,
}

/// The ways to see a file: when said and now, where it changed since; the file and what the task changed in it. A
/// markdown file is a page first; a drawing, a table or a notebook what it shows first, then its source.
pub fn modes_of(found: &FoundCode, t: &CodeViewText) -> Vec<ModeOption> {
    let Some(file) = found.file() else {
        return Vec::new();
    };
    // A PDF is one thing to look at, though git may take it for text.
    if file.content != Content::Text || is_shown_format(&file.path) {
        return Vec::new();
    }
    let option = |mode, label: String, tip: Option<(&str, Option<&str>)>| ModeOption {
        mode,
        label,
        tip: tip.map(|(label, kbd)| (label.to_owned(), kbd.map(str::to_owned))),
    };
    let mut modes = Vec::new();
    if file.since.is_some() {
        modes.push(option(
            CodeMode::Then,
            t.when_said.into(),
            Some((t.when_said_tip, None)),
        ));
        modes.push(option(
            CodeMode::Now,
            t.now_label.into(),
            Some((t.now_tip, None)),
        ));
    }
    if let Some(changed) = file.changed {
        if modes.is_empty() {
            modes.push(option(CodeMode::Now, t.file.into(), None));
        }
        modes.push(option(
            CodeMode::Change,
            format!("{} +{} −{}", t.change, changed.add, changed.del),
            Some((t.change_tip, None)),
        ));
    }
    let kbd = Some(t.show_key);
    if is_markdown(found) {
        let diff = file.changed.is_some() && file.line.is_none();
        let source_tip = if diff { t.change_tip } else { t.source };
        let sources: Vec<ModeOption> = modes
            .iter()
            .filter(|mode| mode.mode != CodeMode::Change)
            .map(|mode| match mode.mode {
                CodeMode::Now => option(
                    if diff {
                        CodeMode::Source
                    } else {
                        CodeMode::Now
                    },
                    t.source.into(),
                    Some((source_tip, kbd)),
                ),
                _ => mode.clone(),
            })
            .collect();
        let mut out = vec![option(
            CodeMode::Rendered,
            t.rendered.into(),
            Some((t.rendered_tip, kbd)),
        )];
        if let Some(changed) = file.changed {
            out.push(option(
                CodeMode::Change,
                format!("{} +{} −{}", t.changes, changed.add, changed.del),
                Some((t.changes_tip, kbd)),
            ));
        }
        if sources.is_empty() {
            out.push(option(
                if diff {
                    CodeMode::Source
                } else {
                    CodeMode::Now
                },
                t.source.into(),
                Some((source_tip, kbd)),
            ));
        } else {
            out.extend(sources);
        }
        return out;
    }
    if is_written(found) {
        let mut out = vec![option(
            CodeMode::Rendered,
            t.rendered.into(),
            Some((t.shown_tip, kbd)),
        )];
        let rest = if modes.is_empty() {
            vec![option(CodeMode::Now, t.source.into(), None)]
        } else {
            modes
        };
        out.extend(rest.into_iter().map(|mode| match mode.mode {
            CodeMode::Now => option(CodeMode::Now, t.source.into(), Some((t.source, kbd))),
            _ => mode,
        }));
        return out;
    }
    if modes.len() > 1 { modes } else { Vec::new() }
}

/// Steps to the reference before (-1) or after (1).
pub type OnStep = Rc<dyn Fn(isize, &mut Window, &mut App)>;

/// Its place among the conversation's references, to step to the one before or after.
#[derive(Clone)]
pub struct Nav {
    pub at: usize,
    pub of: usize,
    pub on_step: OnStep,
}

type OnKey = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

/// A file an agent named, whole, beside the conversation.
#[derive(IntoElement)]
pub struct CodePanel {
    id: ElementId,
    found: FoundCode,
    place: Option<CodeWhere>,
    mode: CodeMode,
    on_mode: OnMode,
    read: Option<Option<CodeRead>>,
    change: Option<Option<DiffLines>>,
    change_whole: bool,
    actions: Vec<AnyElement>,
    nav: Option<Nav>,
    on_go: OnGo,
    on_back: Option<Then>,
    on_close: Then,
    compact: bool,
    viewer: Option<AnyElement>,
    image: Option<DrawImage<FileImage>>,
    on_key: Option<OnKey>,
    text: CodeViewText,
}

impl CodePanel {
    pub fn new(
        id: impl Into<ElementId>,
        found: FoundCode,
        mode: CodeMode,
        on_mode: impl Fn(CodeMode, &mut Window, &mut App) + 'static,
        on_go: impl Fn(&str, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CodePanel {
        CodePanel {
            id: id.into(),
            found,
            place: None,
            mode,
            on_mode: Rc::new(on_mode),
            read: None,
            change: None,
            change_whole: false,
            actions: Vec::new(),
            nav: None,
            on_go: Rc::new(on_go),
            on_back: None,
            on_close: Rc::new(on_close),
            compact: false,
            viewer: None,
            image: None,
            on_key: None,
            text: words().kit.thread.code_view,
        }
    }

    pub fn place(mut self, place: Option<CodeWhere>) -> CodePanel {
        self.place = place;
        self
    }

    /// Its lines in the mode shown: `None` where they couldn't be read.
    pub fn read(mut self, read: Option<CodeRead>) -> CodePanel {
        self.read = Some(read);
        self
    }

    /// What the task changed in it, for Change: `None` where it couldn't be read.
    pub fn change(mut self, change: Option<DiffLines>) -> CodePanel {
        self.change = Some(change);
        self
    }

    /// The change is the whole file's diff, which a page marks its change from; one read in hunks is only shown as a
    /// diff.
    pub fn change_whole(mut self, whole: bool) -> CodePanel {
        self.change_whole = whole;
        self
    }

    /// Open it in the editor, and in another: the host's.
    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> CodePanel {
        self.actions.extend(actions);
        self
    }

    pub fn nav(mut self, nav: impl Into<Option<Nav>>) -> CodePanel {
        self.nav = nav.into();
        self
    }

    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CodePanel {
        self.on_back = Some(Rc::new(on));
        self
    }

    /// Narrow: the reference's count leaves the head to the file's name.
    pub fn compact(mut self, compact: bool) -> CodePanel {
        self.compact = compact;
        self
    }

    /// Hears the keys pressed inside it, before its own Escape.
    pub fn on_key_down(
        mut self,
        on: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> CodePanel {
        self.on_key = Some(Box::new(on));
        self
    }

    /// Draws a picture a markdown file names; without it, the picture's words stand in.
    pub fn image(mut self, image: DrawImage<FileImage>) -> CodePanel {
        self.image = Some(image);
        self
    }

    /// The file as the host shows it, for a kind it shows: a PDF, a picture, a workbook.
    pub fn viewer(mut self, viewer: impl IntoElement) -> CodePanel {
        self.viewer = Some(viewer.into_any_element());
        self
    }
}

impl RenderOnce for CodePanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let CodePanel {
            id,
            found,
            place,
            mode,
            on_mode,
            read,
            change,
            change_whole,
            actions,
            nav,
            on_go,
            on_back,
            on_close,
            compact,
            viewer,
            image,
            on_key,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let name: SharedString = match &found {
            FoundCode::Several { name, .. } => name.clone(),
            FoundCode::File(file) => name_of(&file.path).to_owned().into(),
            FoundCode::Missing { path, .. } => name_of(path).to_owned().into(),
        };
        let mut head_actions: Vec<AnyElement> = Vec::new();
        if let Some(nav) = nav.filter(|nav| nav.of > 1) {
            let (back, on) = (nav.on_step.clone(), nav.on_step.clone());
            let mut steps = el(&STYLES, "nav").tag("span").element(
                IconButton::new(child("before"), IconName::ChevronU, t.before)
                    .kbd("⌥↑")
                    .size(IconButtonSize::Small)
                    .tooltip(Some(Placement::Below))
                    .on_click(move |_, window, cx| back(-1, window, cx)),
            );
            if !compact {
                steps = steps.child(
                    El::new()
                        .tag("span")
                        .text(t.at(nav.at as f64, nav.of as f64)),
                );
            }
            steps = steps.element(
                IconButton::new(child("next"), IconName::ChevronD, t.next)
                    .kbd("⌥↓")
                    .size(IconButtonSize::Small)
                    .tooltip(Some(Placement::Below))
                    .on_click(move |_, window, cx| on(1, window, cx)),
            );
            head_actions.push(steps.into_any_element());
        }
        head_actions.extend(actions);

        // Under the head: its path to copy, where it was read from, and the ways to see it.
        let modes = modes_of(&found, &t);
        let mut meta = el(&STYLES, "meta");
        let path = match &found {
            FoundCode::Several { .. } => None,
            FoundCode::File(file) => Some(file.path.clone()),
            FoundCode::Missing { path, .. } => Some(path.clone()),
        };
        if let Some(path) = path {
            meta = meta.child(
                el(&STYLES, "pathRow")
                    .tag("span")
                    .child(
                        el(&STYLES, "path").tag("span").element(
                            // `.pathName`
                            Path::new(child("path"), path)
                                .name_color(colour(cx.theme().tokens.t_2))
                                .name_weight(FontWeight(500.)),
                        ),
                    )
                    .child(
                        el(&STYLES, "copy").element(
                            CopyButton::new(child("copy"), copy_of(&found))
                                .ghost(true)
                                .text(CopyText {
                                    copy: Some(t.copy.into()),
                                    ..CopyText::default()
                                }),
                        ),
                    )
                    .child(El::new().tag("span").attr("aria-live", "polite")),
            );
        }
        if let Some(place) = &place {
            let when = match (modes.is_empty(), place.kind, mode, &place.said) {
                (false, ..) => None,
                (true, WhereKind::Task, ..) => Some(t.in_task.to_owned()),
                (true, _, CodeMode::Then, Some(said)) => Some(t.said(said)),
                _ => Some(t.now.to_owned()),
            };
            let mut place_el = el(&STYLES, "where")
                .tag("span")
                .child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Branch).size(12.)),
                )
                .child(
                    el(&STYLES, "branch")
                        .tag("span")
                        .attr("title", place.branch.clone())
                        .text(place.branch.clone()),
                );
            if let Some(when) = when {
                place_el = place_el.child(El::new().tag("span").text(when));
            }
            meta = meta.child(place_el);
        }
        if found.file().is_some_and(|file| file.by_name) {
            meta = meta.child(el(&STYLES, "byName").tag("span").text(t.by_name));
        }
        if !modes.is_empty() {
            let options = modes
                .iter()
                .map(|mode| SegmentedOption::new(mode.mode.value(), mode.label.clone()))
                .collect();
            let on_mode = on_mode.clone();
            meta = meta.child(
                el(&STYLES, "modes").element(
                    Segmented::new(child("modes"), options, Some(mode.value().into()))
                        .label(t.show)
                        .on_change(move |value, window, cx| {
                            if let Some(mode) = CodeMode::of(&value) {
                                on_mode(mode, window, cx)
                            }
                        }),
                ),
            );
        }

        let mut inside: Vec<El> = vec![meta];
        if let Some(file) = found.file() {
            inside.extend(notes_with(
                file,
                mode,
                read.as_ref(),
                Some((&id, &on_mode)),
                &t,
            ));
        }
        let folders = colour(cx.theme().tokens.t_3);
        let shown = panel_body(
            &id,
            &found,
            place.as_ref(),
            mode,
            read.as_ref(),
            change,
            change_whole,
            viewer,
            image,
            &on_go,
            &t,
            folders,
        );
        // By a name of its own, so it is where it was scrolled to as a note over it comes.
        inside.push(
            el(&STYLES, "panelBody")
                .id(child("panel-body"))
                .child(shown),
        );

        let close = on_close.clone();
        let mut panel = SidePanel::new(id.clone(), name, move |window, cx| close(window, cx))
            .head(code_title(&id, &found, false))
            .actions(head_actions);
        if let Some(on_key) = on_key {
            panel = panel.on_key_down(move |event, window, cx| on_key(event, window, cx));
        }
        if let Some(back) = on_back {
            panel = panel
                .on_back(move |window, cx| back(window, cx))
                .text(None, Some(t.back.into()));
        }
        panel.children(inside)
    }
}

/// What the panel shows of the file in `mode`: its change, a markdown page, the host's viewer, or what the peek shows.
#[allow(clippy::too_many_arguments)]
fn panel_body(
    id: &ElementId,
    found: &FoundCode,
    place: Option<&CodeWhere>,
    mode: CodeMode,
    read: Option<&Option<CodeRead>>,
    change: Option<Option<DiffLines>>,
    change_whole: bool,
    viewer: Option<AnyElement>,
    image: Option<DrawImage<FileImage>>,
    on_go: &OnGo,
    t: &CodeViewText,
    folders: Hsla,
) -> El {
    let child = |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
    let file = found.file();
    if let (Some(viewer), Some(_)) = (viewer, file)
        && (!is_written(found) || mode == CodeMode::Rendered)
    {
        return el(&STYLES, "viewer").element(viewer);
    }
    let page = |source: SharedString, marks: Option<MarkdownMarks>, path: &SharedString| {
        let on_go = on_go.clone();
        el(&STYLES, "page").element(
            Markdown::new(child("page"), source)
                .size(MarkdownSize::Panel)
                .marks(marks.unwrap_or_default())
                .file(MarkdownFile {
                    folder: folder_of(path).trim_end_matches('/').to_owned().into(),
                    open: Some(Rc::new(
                        move |path: &str, window: &mut Window, cx: &mut App| {
                            on_go(path, window, cx)
                        },
                    )),
                    image: image.clone(),
                    ..MarkdownFile::default()
                }),
        )
    };
    let diff = |lines: DiffLines, path: &SharedString| {
        el(&STYLES, "diff").element(
            Diff::new(child("diff"), lines)
                .label(path.clone())
                .path(path.clone())
                .fold(4)
                .old_numbers(true),
        )
    };
    if let Some(file) = file.filter(|file| file.content == Content::Text) {
        // A markdown file whose change couldn't be read is the page as it is.
        if mode == CodeMode::Change && !(is_markdown(found) && matches!(change, Some(None))) {
            return match change {
                None => reading(id),
                Some(None) => el(&STYLES, "say").text(t.unchanged),
                Some(Some(lines)) if lines.is_empty() => el(&STYLES, "say").text(t.unchanged),
                // A markdown file's change is a page with it marked.
                Some(Some(lines)) => {
                    match mark_changes(&lines).filter(|_| change_whole && is_markdown(found)) {
                        Some(marked) => page(marked.source, Some(marked.marks), &file.path),
                        None => diff(lines, &file.path),
                    }
                }
            };
        }
        // A markdown file's source, where the task changed it: the change, as a diff.
        if mode == CodeMode::Source {
            match change {
                None => return reading(id),
                Some(Some(lines)) if lines.iter().any(|line| line.is_change()) => {
                    return diff(lines, &file.path);
                }
                _ => {}
            }
        }
        if let Some(Some(read)) = read
            && ((mode == CodeMode::Rendered && is_markdown(found)) || mode == CodeMode::Change)
        {
            return page(read.text.clone(), None, &file.path);
        }
    }
    body(id, found, place, mode, read, None, on_go, t, folders)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(json: &str) -> FoundCode {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_plain_file_with_one_way_shows_no_switch() {
        let t = words().kit.thread.code_view;
        let found = file(
            r#"{ "kind": "file", "name": "a.ts", "path": "a.ts", "byName": false, "bytes": 1, "lines": 1,
                 "content": "text", "changed": null, "since": null }"#,
        );
        assert!(modes_of(&found, &t).is_empty());
    }

    #[test]
    fn a_changed_file_is_itself_and_its_change() {
        let t = words().kit.thread.code_view;
        let found = file(
            r#"{ "kind": "file", "name": "a.ts", "path": "a.ts", "byName": false, "bytes": 1, "lines": 1,
                 "content": "text", "changed": { "add": 3, "del": 1 }, "since": null }"#,
        );
        let modes: Vec<CodeMode> = modes_of(&found, &t).iter().map(|mode| mode.mode).collect();
        assert_eq!(modes, vec![CodeMode::Now, CodeMode::Change]);
        assert_eq!(modes_of(&found, &t)[1].label, format!("{} +3 −1", t.change));
    }

    #[test]
    fn a_changed_markdown_file_is_a_page_its_changes_and_its_source_as_a_diff() {
        let t = words().kit.thread.code_view;
        let found = file(
            r#"{ "kind": "file", "name": "README.md", "path": "README.md", "byName": false, "bytes": 1, "lines": 1,
                 "content": "text", "changed": { "add": 2, "del": 0 }, "since": null }"#,
        );
        let modes: Vec<CodeMode> = modes_of(&found, &t).iter().map(|mode| mode.mode).collect();
        assert_eq!(
            modes,
            vec![CodeMode::Rendered, CodeMode::Change, CodeMode::Source]
        );
    }

    #[test]
    fn a_binary_file_has_no_ways() {
        let t = words().kit.thread.code_view;
        let found = file(
            r#"{ "kind": "file", "name": "a.png", "path": "a.png", "byName": false, "bytes": 1, "lines": 0,
                 "content": "binary", "changed": { "add": 1, "del": 0 }, "since": null }"#,
        );
        assert!(modes_of(&found, &t).is_empty());
        assert_eq!(
            CodeMode::of(CodeMode::Source.value()),
            Some(CodeMode::Source)
        );
    }

    #[test]
    fn a_markdown_files_page_has_the_picture_its_host_draws_and_hears_its_keys() {
        use std::cell::RefCell;

        use gpui_kit::{Styled as _, div, px};

        use crate::harness::{app, frame, keys, open};

        let mut app = app();
        let heard = Rc::new(RefCell::new(Vec::<String>::new()));
        let told = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let found = file(
                r#"{ "kind": "file", "name": "guide.md", "path": "docs/guide.md", "byName": false, "bytes": 1, "lines": 1,
                     "content": "text", "changed": null, "since": null }"#,
            );
            let (drawn, pressed) = (told.clone(), told.clone());
            let say = |to: &Rc<RefCell<Vec<String>>>, words: String| {
                if !to.borrow().contains(&words) {
                    to.borrow_mut().push(words);
                }
            };
            let panel = CodePanel::new(
                "panel",
                found,
                CodeMode::Rendered,
                |_, _, _| {},
                |_, _, _| {},
                |_, _| {},
            )
            .read(Some(
                serde_json::from_str(
                    r#"{ "text": "![flow](img/flow.png)", "from": 1, "total": 1, "cut": false }"#,
                )
                .unwrap(),
            ))
            .image(Rc::new(move |image: &FileImage, _, _| {
                say(&drawn, format!("{} {}", image.path, image.alt));
                div().into_any_element()
            }))
            .on_key_down(move |event, _, _| say(&pressed, event.keystroke.key.clone()));
            div().size(px(500.)).child(panel).into_any_element()
        });
        // Opening, it takes the keys, just after its first frame.
        frame(cx);
        assert_eq!(*heard.borrow(), ["docs/img/flow.png flow"]);
        keys("m", cx);
        assert_eq!(heard.borrow().last().map(String::as_str), Some("m"));
    }
}
