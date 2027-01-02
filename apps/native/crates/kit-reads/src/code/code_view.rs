//! `thread/Code/CodeView`: a file an agent named, read-only, as the peek over the name shows it: what it is, a word
//! where what shows isn't simply the file as it is, its lines, where it was read from, and the ways on.
//!
//! The panel beside the conversation (`CodePanel`) stands on the thread's Workbench, which isn't ported yet; its
//! title, notes and body are these.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, CopyButton, CopyText, Path, Problem, Skeleton, Tooltip,
        Width,
    },
    theme::colour,
};
use althar_words::{types::CodeViewText, words};
use gpui_kit::{
    AnyElement, App, ElementId, Hsla, InteractiveElement as _, IntoElement, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Window, div,
};

use super::{
    CodeLines, CodeMode, CodeRead, CodeWhere, Content, FoundCode, FoundFile, WhereKind, copy_of,
    folder_of, lines_of, mark_of, name_of, size_of, without_lines,
};

static STYLES: Module = Module::new("thread/Code/Code.module.css");

/// Something done, told nothing more.
pub type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// Opens another file in the panel, by its path.
pub type OnGo = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What a name names, as a title: the file's name and its lines, or the name in code; with its folder after, where
/// asked.
pub fn code_title(id: &ElementId, found: &FoundCode, folder: bool) -> El {
    let name: SharedString = match found {
        FoundCode::Several { name, .. } => without_lines(name).to_owned().into(),
        FoundCode::File(FoundFile { path, .. }) | FoundCode::Missing { path, .. } => {
            name_of(path).to_owned().into()
        }
    };
    let symbol = found.file().and_then(|file| file.symbol.clone());
    let lines = match found {
        FoundCode::Missing { .. } => String::new(),
        FoundCode::File(file) if file.symbol.is_some() => String::new(),
        FoundCode::File(file) => lines_of(file.line, file.end),
        FoundCode::Several { line, end, .. } => lines_of(*line, *end),
    };
    let mut title_name = el(&STYLES, "titleName")
        .tag("span")
        .text(symbol.clone().unwrap_or(name));
    if !lines.is_empty() {
        title_name = title_name.child(el(&STYLES, "titleLines").tag("span").text(lines));
    }
    let mut title = el(&STYLES, "title")
        .tag("span")
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::File).size(13.)),
        )
        .child(title_name);
    if folder {
        match found {
            FoundCode::Several { .. } => {}
            FoundCode::File(file) if file.symbol.is_some() => {
                title = title.child(
                    el(&STYLES, "titleFolder")
                        .tag("span")
                        .text(name_of(&file.path).to_owned()),
                );
            }
            FoundCode::File(FoundFile { path, .. }) | FoundCode::Missing { path, .. } => {
                let folder = folder_of(path).trim_end_matches('/').to_owned();
                if !folder.is_empty() {
                    title = title.child(el(&STYLES, "titleFolder").tag("span").element(Path::new(
                        ElementId::NamedChild(Arc::new(id.clone()), "folder".into()),
                        folder,
                    )));
                }
            }
        }
    }
    title
}

/// A word over the lines, where what shows isn't simply the file as it is.
pub(super) fn notes(
    found: &FoundFile,
    mode: CodeMode,
    read: Option<&Option<CodeRead>>,
    t: &CodeViewText,
) -> Vec<El> {
    notes_with(found, mode, read, None, t)
}

/// Shows another way of the file: the panel's.
pub type OnMode = Rc<dyn Fn(CodeMode, &mut Window, &mut App)>;

/// The notes, each with a press to the other version where `on_mode` is given and the note offers one.
pub(super) fn notes_with(
    found: &FoundFile,
    mode: CodeMode,
    read: Option<&Option<CodeRead>>,
    on_mode: Option<(&ElementId, &OnMode)>,
    t: &CodeViewText,
) -> Vec<El> {
    let note = |said: String| el(&STYLES, "note").child(El::new().tag("span").text(said));
    let way = |note: El, label: &'static str, to: CodeMode| match on_mode {
        None => note,
        Some((id, on_mode)) => {
            let on_mode = on_mode.clone();
            let press = ElementId::NamedChild(Arc::new(id.clone()), format!("note-{label}").into());
            note.child(
                El::new()
                    .tag("button")
                    .id(press.clone())
                    .on(div()
                        .id(press)
                        .role(gpui_kit::Role::Button)
                        .aria_label(SharedString::from(label))
                        .on_click(move |_, window, cx| on_mode(to, window, cx)))
                    .observed()
                    .text(label),
            )
        }
    };
    let mut out = Vec::new();
    let rewritten = matches!(
        found.since.as_ref().and_then(|since| since.now.as_ref()),
        Some(None)
    );
    let now_line = found
        .since
        .as_ref()
        .and_then(|since| since.now.flatten())
        .map(|now| now.line);
    if rewritten && mode == CodeMode::Then {
        out.push(way(note(t.rewritten.to_owned()), t.see_now, CodeMode::Now));
    } else if rewritten && mode == CodeMode::Now && found.line.is_some() {
        out.push(way(note(t.gone.to_owned()), t.as_they, CodeMode::Then));
    } else if let (CodeMode::Now, Some(line), Some(now)) = (mode, found.line, now_line)
        && now != line
    {
        out.push(note(t.moved(f64::from(line), f64::from(now))));
    }
    if let (None, Some(line), Content::Text) = (&found.since, found.line, found.content)
        && line > found.lines
    {
        out.push(note(t.past(
            f64::from(line),
            name_of(&found.path),
            f64::from(found.lines),
        )));
    }
    if let (true, Some(Some(read))) = (mode != CodeMode::Change, read)
        && read.cut
    {
        let to = read.from + read.text.split('\n').count() as u32 - 1;
        out.push(note(t.cut(
            name_of(&found.path),
            &size_of(found.bytes),
            f64::from(read.from),
            f64::from(to),
            f64::from(read.total),
        )));
    }
    out
}

/// Files of a name, or of nearly the name of one that isn't there, each a press away in the panel.
pub(super) fn choices(
    id: &ElementId,
    paths: &[SharedString],
    suffix: &str,
    on_go: &OnGo,
    folders: Hsla,
) -> El {
    let mut list = el(&STYLES, "choices")
        .tag("ul")
        .on(div()
            .id(ElementId::NamedChild(
                Arc::new(id.clone()),
                "choices".into(),
            ))
            .role(gpui_kit::Role::List))
        .observed();
    for (i, path) in paths.iter().enumerate() {
        let shown = format!("{path}{suffix}");
        let to = format!("{path}{}", suffix.replace('–', "-"));
        let on_go = on_go.clone();
        let press = ElementId::NamedChild(Arc::new(id.clone()), format!("choice-{i}").into());
        list = list.child(
            El::new()
                .tag("li")
                .on(div()
                    .id(ElementId::NamedChild(
                        Arc::new(id.clone()),
                        format!("choice-item-{i}").into(),
                    ))
                    .role(gpui_kit::Role::ListItem))
                .observed()
                .child(
                    el(&STYLES, "choice")
                        .tag("button")
                        .id(press.clone())
                        .on(div()
                            .id(press.clone())
                            .role(gpui_kit::Role::Button)
                            .aria_label(SharedString::from(shown.clone()))
                            .on_click(move |_, window, cx| on_go(&to, window, cx)))
                        .observed()
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::File).size(12.)),
                        )
                        // its folders in `.choiceFolder`'s ink
                        .element(
                            Path::new(ElementId::NamedChild(Arc::new(press), "path".into()), shown)
                                .dir_color(folders),
                        ),
                ),
        );
    }
    list
}

/// Lines still being read.
pub(super) fn reading(id: &ElementId) -> El {
    let mut reading = el(&STYLES, "reading").attr("aria-busy", "true");
    for (i, share) in [0.62, 0.48, 0.71, 0.30, 0.55].into_iter().enumerate() {
        reading = reading.element(
            Skeleton::new(ElementId::NamedChild(
                Arc::new(id.clone()),
                format!("reading-{i}").into(),
            ))
            .width(Width::Share(share)),
        );
    }
    reading
}

/// What shows in place of a file's lines, or its lines.
#[allow(clippy::too_many_arguments)]
pub(super) fn body(
    id: &ElementId,
    found: &FoundCode,
    place: Option<&CodeWhere>,
    mode: CodeMode,
    read: Option<&Option<CodeRead>>,
    around: Option<u32>,
    on_go: &OnGo,
    t: &CodeViewText,
    folders: Hsla,
) -> El {
    let say = |head: String| {
        let name = SharedString::from(head);
        el(&STYLES, "say").child(
            El::new()
                .tag("h3")
                .on(div()
                    .id(ElementId::NamedChild(Arc::new(id.clone()), "say".into()))
                    .role(gpui_kit::Role::Heading)
                    .aria_level(3)
                    .aria_label(name.clone()))
                .observed()
                .text(name),
        )
    };
    match found {
        FoundCode::Missing { path, near, .. } => {
            let place = match place {
                Some(CodeWhere {
                    kind: WhereKind::Default,
                    branch,
                    ..
                }) => t.missing_where.default(branch),
                _ => t.missing_where.task.to_owned(),
            };
            let mut said = say(t.missing_title.to_owned())
                .child(
                    El::new()
                        .tag("p")
                        .child(El::new().tag("code").text(path.clone())),
                )
                .child(El::new().tag("p").text(t.missing(&place)));
            if !near.is_empty() {
                said = said
                    .child(El::new().tag("p").text(t.near))
                    .child(choices(id, near, "", on_go, folders));
            }
            said
        }
        FoundCode::Several {
            name,
            paths,
            line,
            end,
        } => say(t.several_title(paths.len() as f64, name_of(without_lines(name))))
            .child(El::new().tag("p").text(t.several))
            .child(choices(id, paths, &lines_of(*line, *end), on_go, folders)),
        FoundCode::File(file) if file.content != Content::Text => {
            let size = size_of(file.bytes);
            match file.content {
                Content::Binary => {
                    say(t.binary_title.to_owned()).child(El::new().tag("p").text(t.binary(&size)))
                }
                _ => say(t.large_title.to_owned()).child(El::new().tag("p").text(t.large(&size))),
            }
        }
        FoundCode::File(file) => match read {
            None => reading(id),
            Some(None) => el(&STYLES, "say").element(Problem::new(
                ElementId::NamedChild(Arc::new(id.clone()), "unreadable".into()),
                t.unreadable,
            )),
            Some(Some(read)) => {
                let mut lines = CodeLines::new(
                    ElementId::NamedChild(Arc::new(id.clone()), "lines".into()),
                    file.path.clone(),
                    read.clone(),
                )
                .mark(mark_of(file, mode));
                if let Some(around) = around {
                    lines = lines.around(around);
                }
                El::new().style("display", "contents").element(lines)
            }
        },
    }
}

/// What a press does, given the window it was made in.
pub type Pressed = Rc<dyn Fn(&mut Window, &mut App)>;

/// The person's editor, which opens a file at its line.
#[derive(Clone)]
pub struct Editor {
    pub name: SharedString,
    /// What its button says, where that isn't "Open in" its name: a file manager shows a file.
    pub label: Option<SharedString>,
    pub on_open: Pressed,
}

/// What shows over a name in what an agent wrote, while it is pointed at: the lines it named and a few around them,
/// and the ways on.
#[derive(IntoElement)]
pub struct CodePeek {
    id: ElementId,
    found: FoundCode,
    place: Option<CodeWhere>,
    /// Its lines: none while read, `Some(None)` where they couldn't be.
    read: Option<Option<CodeRead>>,
    on_beside: Option<Pressed>,
    editor: Option<Editor>,
    on_go: OnGo,
    text: CodeViewText,
}

impl CodePeek {
    pub fn new(
        id: impl Into<ElementId>,
        found: FoundCode,
        on_go: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> CodePeek {
        CodePeek {
            id: id.into(),
            found,
            place: None,
            read: None,
            on_beside: None,
            editor: None,
            on_go: Rc::new(on_go),
            text: words().kit.thread.code_view,
        }
    }

    /// Where it was read from.
    pub fn place(mut self, place: Option<CodeWhere>) -> CodePeek {
        self.place = place;
        self
    }

    /// Its lines as it first shows: `None` where they couldn't be read.
    pub fn read(mut self, read: Option<CodeRead>) -> CodePeek {
        self.read = Some(read);
        self
    }

    pub fn on_beside(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CodePeek {
        self.on_beside = Some(Rc::new(on));
        self
    }

    pub fn editor(mut self, editor: Editor) -> CodePeek {
        self.editor = Some(editor);
        self
    }
}

impl RenderOnce for CodePeek {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let CodePeek {
            id,
            found,
            place,
            read,
            on_beside,
            editor,
            on_go,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let file = found.file().cloned();
        let rewritten = file.as_ref().is_some_and(|file| {
            matches!(
                file.since.as_ref().and_then(|since| since.now.as_ref()),
                Some(None)
            )
        });
        let mode = if rewritten {
            CodeMode::Then
        } else {
            CodeMode::Now
        };
        // A range taller than the peek shows from its start, with fewer lines around it.
        let long = file.as_ref().is_some_and(
            |file| matches!((file.line, file.end), (Some(line), Some(end)) if end - line > 14),
        );

        let mut head = el(&STYLES, "peekHead").child(code_title(&id, &found, true));
        if !matches!(found, FoundCode::Several { .. }) {
            head = head.child(
                // the copy button's own wrapper takes `.copy`'s place in the row
                el(&STYLES, "copy").element(
                    CopyButton::new(child("copy"), copy_of(&found))
                        .ghost(true)
                        .text(CopyText {
                            copy: Some(t.copy.into()),
                            ..CopyText::default()
                        }),
                ),
            );
            // the web's CopyButton says what it did in a span beside it, which the head's gap spaces
            head = head.child(El::new().tag("span").attr("aria-live", "polite"));
        }
        let mut peek: Vec<El> = vec![head];
        if let Some(file) = &file {
            peek.extend(notes(file, mode, read.as_ref(), &t));
        }
        peek.push(el(&STYLES, "peekBody").child(body(
            &id,
            &found,
            place.as_ref(),
            mode,
            read.as_ref(),
            Some(if long { 2 } else { 5 }),
            &on_go,
            &t,
            colour(cx.theme().tokens.t_3),
        )));

        let mut from = el(&STYLES, "from").tag("span");
        if let Some(place) = &place {
            from = from
                .child(
                    el(&STYLES, "fromBranch")
                        .tag("span")
                        .attr("title", place.branch.clone())
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Branch).size(12.)),
                        )
                        .text(match place.kind {
                            WhereKind::Task => SharedString::from(t.task),
                            WhereKind::Default => place.branch.clone(),
                        }),
                )
                .child(El::new().tag("span").text(match (mode, &place.said) {
                    (CodeMode::Then, Some(said)) => t.said(said),
                    _ => t.now.to_owned(),
                }));
        }
        if let Some(changed) = file.as_ref().and_then(|file| file.changed) {
            from = from.child(
                El::new()
                    .tag("span")
                    .text(format!("{} ", t.changed_here))
                    .child(
                        el(&STYLES, "add")
                            .tag("span")
                            .text(format!("+{}", changed.add)),
                    )
                    .text(" ")
                    .child(
                        el(&STYLES, "del")
                            .tag("span")
                            .text(format!("−{}", changed.del)),
                    ),
            );
        }
        let mut actions = el(&STYLES, "peekActions").tag("span");
        let has_near = !matches!(&found, FoundCode::Missing { near, .. } if near.is_empty());
        if let (Some(beside), true) = (on_beside, has_near) {
            actions = actions.element(
                Button::new(child("beside"), t.beside)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| beside(window, cx)),
            );
        }
        if let (Some(_), Some(editor)) = (&file, editor) {
            let open = editor.on_open.clone();
            let button: AnyElement = Button::new(
                child("editor"),
                (editor.label).unwrap_or_else(|| t.in_editor(&editor.name).into()),
            )
            .size(ButtonSize::Small)
            .on_click(move |_, window, cx| open(window, cx))
            .into_any_element();
            actions = actions.element(Tooltip::new(child("editor-tip"), button, t.or_click));
        }
        peek.push(el(&STYLES, "peekFoot").child(from).child(actions));
        El::new().style("display", "contents").children(peek)
    }
}
