//! `files/FileViewer/FileViewer`: a file, shown where the person is: PDF, Word, Excel, PowerPoint, a notebook, a
//! table, a picture, a film or a sound. The same wherever one opens, and only to look at: nothing in it runs, and
//! nothing it shows is changed.

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    files::{FileFormat, format_of},
    foundations::IconName,
    primitives::{ActionButton, Problem, Segmented, SegmentedOption, Skeleton, Width},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};
use serde::Deserialize;

use crate::{
    bar::{Viewed, bar},
    field,
    media::{PictureView, PlayerView},
    notebook::NotebookView,
    pages::{OnLink, PagesView, Place},
    readers::{Progress, Readers, Reading, Trouble, ViewedFile},
    rows::RowsView,
    sheet::SheetView,
};

static STYLES: Module = Module::new("files/FileViewer/FileViewer.module.css");

/// What a story's JSON gives the viewer, beside its readers and handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileViewerProps {
    /// The file; `None` where a change deleted it, and `before` is all there is.
    pub file: Option<ViewedFile>,
    /// As it was before a change, shown apart from as it is now: `None` where the change added it.
    pub before: Option<ViewedFile>,
    /// Its own app was asked for and didn't open: said over the file.
    pub unopened: bool,
}

pub type OnOpen = crate::bar::OnPlain;

/// A file, shown where the person is.
#[derive(IntoElement)]
pub struct FileViewer {
    id: ElementId,
    props: FileViewerProps,
    readers: Readers,
    on_open: Option<OnOpen>,
    on_link: Option<OnLink>,
    class: Option<(&'static Module, &'static str)>,
    style: StyleRefinement,
}

impl FileViewer {
    pub fn new(id: impl Into<ElementId>, props: FileViewerProps) -> FileViewer {
        FileViewer {
            id: id.into(),
            props,
            readers: Readers::default(),
            on_open: None,
            on_link: None,
            class: None,
            style: StyleRefinement::default(),
        }
    }

    /// A class of another module on its root, as a `className` gives it.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> FileViewer {
        self.class = Some((module, class));
        self
    }

    /// What reads each kind: a test gives its own.
    pub fn readers(mut self, readers: Readers) -> FileViewer {
        self.readers = readers;
        self
    }

    /// Opens it in the app its kind has on this computer. Without it, there is no such button.
    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> FileViewer {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// Follows a link in it out of Althar.
    pub fn on_link(mut self, link: impl Fn(&str, &mut Window, &mut App) + 'static) -> FileViewer {
        self.on_link = Some(Rc::new(link));
        self
    }
}

impl Styled for FileViewer {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Which version of a changed file is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Version {
    Before,
    After,
}

/// What the viewer hands each of its kinds.
struct Shown {
    id: ElementId,
    file: ViewedFile,
    format: FileFormat,
    place: Rc<RefCell<Place>>,
    on_open: Option<OnOpen>,
    on_link: OnLink,
    readers: Readers,
}

impl RenderOnce for FileViewer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.files.file_viewer;
        let FileViewerProps {
            file,
            before,
            unopened,
        } = self.props;
        let version: Entity<Version> =
            window.use_keyed_state((self.id.clone(), "version"), cx, |_, _| Version::After);
        let place: Entity<Rc<RefCell<Place>>> =
            window.use_keyed_state((self.id.clone(), "place"), cx, |_, _| {
                Rc::new(RefCell::new(Place::default()))
            });
        let both = file.is_some() && before.is_some();
        let is_before = both && *version.read(cx) == Version::Before;
        let (shown, of_file) = if is_before {
            (before.clone(), false)
        } else if file.is_some() {
            (file.clone(), true)
        } else {
            (before.clone(), false)
        };
        let Some(shown) = shown else {
            return div().into_any_element();
        };
        let Some(format) = format_of(&shown.name) else {
            return div().into_any_element();
        };
        let choice: Option<AnyElement> = both.then(|| {
            let kept = version.clone();
            Segmented::new(
                (self.id.clone(), "versions"),
                vec![
                    SegmentedOption::new("before", t.before),
                    SegmentedOption::new("after", t.after),
                ],
                Some(if is_before { "before" } else { "after" }.into()),
            )
            .label(t.versions)
            .on_change(move |value, window, cx| {
                kept.update(cx, |kept, _| {
                    *kept = if value.as_ref() == "before" {
                        Version::Before
                    } else {
                        Version::After
                    }
                });
                window.refresh();
            })
            .into_any_element()
        });
        // Another file, or its other version, starts afresh; a newer version of this one takes its place.
        let key = format!(
            "{} {}",
            shown.name,
            if of_file { "after" } else { "before" }
        );
        let id: ElementId = (self.id.clone(), key).into();
        let on_link: OnLink = self
            .on_link
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let one = Shown {
            id: id.clone(),
            file: shown,
            format,
            place: place.read(cx).clone(),
            on_open: self.on_open.clone(),
            on_link,
            readers: self.readers.clone(),
        };
        let (barred, body) = one.view(window, cx);
        let mut viewer = el(&STYLES, "viewer")
            .attr("data-file-viewer", format.name())
            .refine(&self.style);
        if let Some((module, class)) = self.class {
            viewer = viewer.class(module, class);
        }
        if unopened {
            viewer = viewer.child(
                el(&STYLES, "unopened").styling(
                    Problem::new(
                        (self.id.clone(), "unopened"),
                        SharedString::from(t.unopened),
                    )
                    .banner(true),
                ),
            );
        }
        if let Some(bar) = bar(choice, barred) {
            viewer = viewer.child(bar);
        }
        for body in body {
            viewer = viewer.element(body);
        }
        viewer.into_any_element()
    }
}

/// A reader's answer, kept while the file it is of stays: one already open stays while a newer version of it opens.
struct Held<T> {
    key: String,
    /// What was last asked for: a file is opened a frame after it is asked for, as a reader's promise settles.
    asked: String,
    reading: Option<Reading<T>>,
    value: Option<T>,
    /// How often it had been tried again as it was last asked for.
    tried: u32,
}

impl<T> Default for Held<T> {
    fn default() -> Held<T> {
        Held {
            key: String::new(),
            asked: String::new(),
            reading: None,
            value: None,
            tried: 0,
        }
    }
}

pub type Retry = Rc<dyn Fn(&mut Window, &mut App)>;

/// What `useOpened` gives: the file once it is open, why it isn't, and a way to try again.
fn opened<T: Clone + 'static>(
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
    key: String,
    read: impl FnOnce() -> Reading<T>,
) -> (Reading<T>, Retry) {
    let attempt: Entity<u32> = window.use_keyed_state((id.clone(), "attempt"), cx, |_, _| 0);
    let held: Entity<Held<T>> =
        window.use_keyed_state((id.clone(), "held"), cx, |_, _| Held::default());
    let tries = *attempt.read(cx);
    let key = format!("{key} {tries}");
    let settled = {
        let held = held.read(cx);
        held.key == key && matches!(held.reading, Some(Reading::Ready(_) | Reading::Failed(_)))
    };
    let first = !settled && held.read(cx).asked != key;
    if first {
        // The file is asked for; what answers does so on the frame after, and until then the one there stands.
        held.update(cx, |held, _| {
            let tried = held.tried != tries;
            held.asked = key.clone();
            held.reading = match (&held.value, held.reading.take()) {
                (Some(value), _) => Some(Reading::Ready(value.clone())),
                // Asked with a password, the one that failed stands too: its form stays, with what is typed in it.
                (None, Some(failed @ Reading::Failed(_))) if !tried => Some(failed),
                (None, _) => Some(Reading::Pending(None)),
            };
            held.tried = tries;
        });
        window.request_animation_frame();
    } else if !settled {
        let reading = read();
        held.update(cx, |held, _| {
            held.key = key;
            match &reading {
                Reading::Ready(value) => {
                    held.value = Some(value.clone());
                    held.reading = Some(reading);
                }
                Reading::Failed(_) => {
                    held.value = None;
                    held.reading = Some(reading);
                }
                Reading::Pending(_) | Reading::Coming => {
                    // The one there stands, until the newer has come.
                    held.reading = match (&held.value, held.reading.take()) {
                        (Some(value), _) => Some(Reading::Ready(value.clone())),
                        (None, Some(failed @ Reading::Failed(_))) => Some(failed),
                        (None, _) => Some(reading),
                    };
                    held.key = String::new();
                }
            }
        });
    }
    let reading = held
        .read(cx)
        .reading
        .clone()
        .unwrap_or(Reading::Pending(None));
    let retry: Retry = Rc::new(move |window, cx| {
        attempt.update(cx, |attempt, _| *attempt += 1);
        window.refresh();
    });
    (reading, retry)
}

/// Its words for a trouble: an Office file that is locked is opened by its own app alone.
pub fn said(trouble: Trouble, format: FileFormat) -> &'static str {
    let t = &words().kit.files.file_viewer;
    match trouble {
        Trouble::Password if format != FileFormat::Pdf => t.locked,
        Trouble::Password => t.trouble.password,
        Trouble::Gone => t.trouble.gone,
        Trouble::Away => t.trouble.away,
        Trouble::TooLarge => t.trouble.too_large,
        Trouble::WrongPassword => t.trouble.wrong_password,
        Trouble::Damaged => t.trouble.damaged,
        Trouble::Changed => t.trouble.changed,
        Trouble::Stopped => t.trouble.stopped,
    }
}

type Barred = Option<(Vec<AnyElement>, Vec<AnyElement>)>;
type Body = (Barred, Vec<AnyElement>);

impl Shown {
    /// Its parts of the bar and what it shows.
    fn view(self, window: &mut Window, cx: &mut App) -> Body {
        match self.format {
            FileFormat::Pdf | FileFormat::Word | FileFormat::Slides => self.paged(window, cx),
            FileFormat::Sheet => {
                let (reading, retry) = {
                    let (file, readers) = (self.file.clone(), self.readers.clone());
                    opened(&self.id, window, cx, self.file.key(), move || {
                        (readers.sheet)(&file, None)
                    })
                };
                self.waited(reading, retry, window, cx, |this, workbook, window, cx| {
                    SheetView {
                        id: this.id.clone(),
                        workbook,
                        on_link: this.on_link.clone(),
                    }
                    .view(window, cx)
                })
            }
            FileFormat::Notebook => {
                let (reading, retry) = {
                    let (file, readers) = (self.file.clone(), self.readers.clone());
                    opened(&self.id, window, cx, self.file.key(), move || {
                        (readers.notebook)(&file, None)
                    })
                };
                self.waited(reading, retry, window, cx, |this, notebook, window, cx| {
                    NotebookView {
                        id: this.id.clone(),
                        notebook,
                    }
                    .view(window, cx)
                })
            }
            FileFormat::Table => {
                let (reading, retry) = {
                    let (file, readers) = (self.file.clone(), self.readers.clone());
                    opened(&self.id, window, cx, self.file.key(), move || {
                        (readers.table)(&file, None)
                    })
                };
                self.waited(reading, retry, window, cx, |this, table, _, _| {
                    RowsView {
                        id: this.id.clone(),
                        table,
                        name: this.file.name.clone(),
                    }
                    .view()
                })
            }
            FileFormat::Picture | FileFormat::Photo | FileFormat::Video | FileFormat::Audio => {
                self.media(window, cx)
            }
        }
    }

    fn paged(self, window: &mut Window, cx: &mut App) -> Body {
        let t = &words().kit.files.file_viewer;
        let password: Entity<Option<String>> =
            window.use_keyed_state((self.id.clone(), "password"), cx, |_, _| None);
        let typed = password.read(cx).clone();
        let key = format!("{} {}", self.file.key(), typed.as_deref().unwrap_or(""));
        let (reading, retry) = {
            let (file, readers, format, typed) = (
                self.file.clone(),
                self.readers.clone(),
                self.format,
                typed.clone(),
            );
            opened(&self.id, window, cx, key, move || match format {
                FileFormat::Pdf => (readers.pdf)(&file, typed.as_deref()),
                FileFormat::Word => (readers.word)(&file, None),
                _ => (readers.slides)(&file, None),
            })
        };
        if self.format == FileFormat::Pdf
            && matches!(
                reading,
                Reading::Failed(Trouble::Password | Trouble::WrongPassword)
            )
        {
            let wrong = matches!(reading, Reading::Failed(Trouble::WrongPassword));
            return (
                None,
                vec![locked(
                    &self.id,
                    wrong,
                    move |word, window, cx| {
                        password.update(cx, |password, _| *password = Some(word.to_owned()));
                        window.refresh();
                    },
                    window,
                    cx,
                )],
            );
        }
        let _ = t;
        self.waited(reading, retry, window, cx, |this, pages, window, cx| {
            PagesView {
                id: this.id.clone(),
                pages,
                place: this.place.clone(),
                on_link: this.on_link.clone(),
            }
            .view(window, cx)
        })
    }

    /// The file once it is open, and until then where it will be, or why it isn't.
    fn waited<T: Clone + 'static>(
        self,
        reading: Reading<T>,
        retry: Retry,
        window: &mut Window,
        cx: &mut App,
        view: impl FnOnce(&Shown, T, &mut Window, &mut App) -> Viewed,
    ) -> Body {
        match reading {
            Reading::Failed(trouble) => {
                let may_retry = !matches!(trouble, Trouble::TooLarge | Trouble::Password);
                (
                    None,
                    vec![failed(
                        &self.id,
                        said(trouble, self.format),
                        may_retry.then_some(retry),
                        self.on_open.clone(),
                    )],
                )
            }
            Reading::Pending(progress) => waiting(&self.id, self.format, progress),
            Reading::Coming => {
                window.request_animation_frame();
                waiting(&self.id, self.format, None)
            }
            Reading::Ready(value) => {
                let viewed = view(&self, value, window, cx);
                // A view that puts nothing in the bar leaves it out, as a bar with nothing in it takes no room.
                let bare = viewed.start.is_empty() && viewed.end.is_empty();
                let mut body = vec![viewed.body];
                body.extend(viewed.tail);
                ((!bare).then_some((viewed.start, viewed.end)), body)
            }
        }
    }

    /// A picture, a film or a sound.
    fn media(self, window: &mut Window, cx: &mut App) -> Body {
        let playing = matches!(self.format, FileFormat::Video | FileFormat::Audio);
        let viewed = if playing {
            PlayerView {
                id: self.id.clone(),
                video: self.format == FileFormat::Video,
                name: self.file.name.clone(),
            }
            .view()
        } else {
            PictureView {
                id: self.id.clone(),
                url: self.file.url.clone(),
                name: self.file.name.clone(),
            }
            .view(window, cx)
        };
        {
            let mut body = vec![viewed.body];
            body.extend(viewed.tail);
            (Some((viewed.start, viewed.end)), body)
        }
    }
}

fn megabytes(bytes: f64) -> String {
    format!("{:.1} MB", bytes / 1e6)
}

/// Its place while it opens: in the shape of what is coming.
fn waiting(id: &ElementId, format: FileFormat, progress: Option<Progress>) -> Body {
    let t = &words().kit.files.file_viewer;
    let line = |name: &'static str, width: &str, height: Option<f32>| {
        let mut skeleton = Skeleton::new((id.clone(), name)).width(Width::parse(width).unwrap());
        if let Some(height) = height {
            skeleton = skeleton.height(height);
        }
        skeleton
    };
    let status = match progress {
        None => el(&STYLES, "slow").tag("span").text(t.opening),
        Some(progress) => el(&STYLES, "progress")
            .tag("span")
            .text(t.read(&megabytes(progress.read), &megabytes(progress.total))),
    };
    let body = el(&STYLES, "waiting")
        .attr("data-format", format.name())
        .on(div()
            .id((id.clone(), "waiting"))
            .role(Role::Status)
            .aria_label(t.opening))
        .finish(|host| {
            use althar_kit::{
                aria::{Aria, AriaExt as _, Live},
                observe::{Observe as _, ObservePart as _},
            };
            host.aria(Aria {
                live: Some(Live::Polite),
                ..Aria::default()
            })
            .observe()
            .part("waiting")
            .into_any_element()
        })
        .child(
            el(&STYLES, "shape")
                .tag("span")
                .element(line("a", "46%", Some(14.)))
                .element(line("b", "92%", None))
                .element(line("c", "88%", None))
                .element(line("d", "64%", None)),
        )
        .child(status);
    (
        Some((Vec::new(), Vec::new())),
        vec![body.into_any_element()],
    )
}

/// Why a file didn't open, and what can be done about it: another try, where one can help, and its own app, where its
/// kind has one here.
pub fn failed(
    id: &ElementId,
    words_of: &'static str,
    retry: Option<Retry>,
    open: Option<OnOpen>,
) -> AnyElement {
    let t = &words().kit.files.file_viewer;
    let mut actions = el(&STYLES, "actions").tag("span");
    if let Some(retry) = retry {
        actions = actions.element(
            ActionButton::new((id.clone(), "retry"), t.retry)
                .icon(IconName::Reload)
                .on_click(move |_, window, cx| retry(window, cx)),
        );
    }
    if let Some(open) = open {
        actions = actions.element(
            ActionButton::new((id.clone(), "open"), t.open_app)
                .icon(IconName::External)
                .on_click(move |_, window, cx| open(window, cx)),
        );
    }
    el(&STYLES, "failed")
        .element(Problem::new(
            (id.clone(), "problem"),
            SharedString::from(words_of),
        ))
        .child(actions)
        .into_any_element()
}

/// A locked PDF asks for its password, which is kept no longer than it is open.
fn locked(
    id: &ElementId,
    wrong: bool,
    on_password: impl Fn(&str, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = &words().kit.files.file_viewer;
    let typed: Entity<String> =
        window.use_keyed_state((id.clone(), "typed"), cx, |_, _| String::new());
    let on_password: crate::field::OnWords = Rc::new(on_password);
    let value = typed.read(cx).clone();
    // Said to be wrong, it is chosen whole, so the next typed takes its place.
    let was = window.use_keyed_state((id.clone(), "was-wrong"), cx, |_, _| false);
    if was.update(cx, |was, _| std::mem::replace(was, wrong)) != wrong && wrong {
        field::state_of(
            &(id.clone(), "password").into(),
            &value,
            t.password,
            true,
            window,
            cx,
        )
        .update(cx, |line, cx| line.select_all(window, cx));
    }
    let field = {
        let (typing, submit) = (typed.clone(), on_password.clone());
        field::line(
            el(&STYLES, "password")
                .tag("input")
                .attr("aria-invalid", if wrong { "true" } else { "false" }),
            (id.clone(), "password"),
            &value,
            t.password,
            t.password,
            field::Line {
                masked: true,
                invalid: wrong,
                plain_placeholder: true,
                description: Some(
                    if wrong {
                        t.trouble.wrong_password
                    } else {
                        t.trouble.password
                    }
                    .to_owned(),
                ),
                on_change: Some(Rc::new(move |word, window, cx| {
                    typing.update(cx, |typed, _| *typed = word.to_owned());
                    window.refresh();
                })),
                on_enter: Some(Rc::new(move |word, window, cx| {
                    if !word.is_empty() {
                        submit(word, window, cx);
                    }
                })),
                ..field::Line::default()
            },
            window,
            cx,
        )
    };
    let unlock = {
        let (typed, submit) = (typed.clone(), on_password);
        ActionButton::new((id.clone(), "unlock"), t.unlock)
            .disabled(value.is_empty())
            .on_click(move |_, window, cx| {
                let word = typed.read(cx).clone();
                if !word.is_empty() {
                    submit(&word, window, cx);
                }
            })
    };
    el(&STYLES, "failed")
        .tag("div")
        .child(if wrong {
            El::new().tag("div").element(Problem::new(
                (id.clone(), "wrong"),
                SharedString::from(t.trouble.wrong_password),
            ))
        } else {
            El::new().tag("p").text(t.trouble.password)
        })
        .child(
            el(&STYLES, "actions")
                .tag("span")
                .child(field)
                .element(unlock),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    use althar_kit::files::{format_of, is_shown_format, is_written_format, name_of};
    use gpui_kit::{IntoElement, Role};

    use super::{FileViewer, FileViewerProps};
    use crate::{
        harness::{all, app, find, frame, open, painted, press, room, says},
        readers::{
            Notebook, NotebookCell, OpenTable, PageLink, PageSize, Pages, Progress, Readers,
            Reading, Sheet, TextSpan, Trouble, ViewedFile, Workbook,
        },
    };

    pub(crate) fn pages_of(text: &str) -> Rc<Pages> {
        Rc::new(Pages {
            sizes: vec![PageSize::new(600., 800.)],
            text: vec![vec![TextSpan::new(text, 0.1)]],
        })
    }

    pub(crate) fn file(name: &str) -> ViewedFile {
        ViewedFile::new(name, format!("althar-file://{name}"))
    }

    fn props(file: Option<ViewedFile>, before: Option<ViewedFile>) -> FileViewerProps {
        FileViewerProps {
            file,
            before,
            unopened: false,
        }
    }

    /// Readers that open nothing but what the test gives them.
    fn readers_of(given: impl FnOnce(&mut Readers)) -> Readers {
        let mut readers = Readers::troubled(Trouble::Damaged);
        given(&mut readers);
        readers
    }

    fn ready<T: 'static>(value: T) -> crate::readers::Reader<Rc<T>> {
        let value = Rc::new(value);
        Rc::new(move |_, _| Reading::Ready(value.clone()))
    }

    fn failing<T: 'static>(trouble: Trouble) -> crate::readers::Reader<T> {
        Rc::new(move |_, _| Reading::Failed(trouble))
    }

    fn viewer(
        viewed: FileViewerProps,
        readers: Readers,
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        move |_, _| {
            room(
                FileViewer::new("viewer", viewed.clone())
                    .readers(readers.clone())
                    .into_any_element(),
            )
        }
    }

    #[test]
    fn goes_by_its_name_in_any_case_and_is_nothing_for_one_althar_doesnt_show() {
        let shown: Vec<_> = [
            "a/Form.PDF",
            "b.docx",
            "b.xlsx",
            "b.pptx",
            "b.ipynb",
            "b.tsv",
            "b.avif",
            "b.HEIC",
            "b.mov",
            "b.wav",
        ]
        .iter()
        .map(|name| format_of(name).map(|format| format.name()))
        .collect();
        assert_eq!(
            shown,
            [
                "pdf", "word", "sheet", "slides", "notebook", "table", "picture", "photo", "video",
                "audio"
            ]
            .map(Some)
        );
        for name in [
            "a.doc",
            "a.xlsm",
            "Makefile",
            "a.pdf.zip",
            "a.constructor",
            "",
        ] {
            assert!(format_of(name).is_none(), "{name}");
        }
    }

    #[test]
    fn says_which_are_text_too() {
        assert!(
            ["a.svg", "a.csv", "a.ipynb"]
                .iter()
                .all(|name| is_written_format(name))
        );
        assert!(
            !["a.svg", "a.ts", "a.md"]
                .iter()
                .any(|name| is_shown_format(name))
        );
        assert!(is_shown_format("a.pdf"));
        assert_eq!(name_of("reports/q3/refunds.pdf"), "refunds.pdf");
    }

    #[test]
    fn reads_an_unknown_failure_as_a_damaged_file() {
        let read: Vec<_> = ["", "x", "ENOENT", "gone"]
            .iter()
            .map(|code| Trouble::of(code))
            .collect();
        assert_eq!(
            read,
            [
                Trouble::Damaged,
                Trouble::Damaged,
                Trouble::Damaged,
                Trouble::Gone
            ]
        );
    }

    #[test]
    fn shows_each_kind_as_what_it_is() {
        let book = Workbook {
            sheets: vec![Sheet {
                name: "Refunds".into(),
                rows: Vec::new(),
            }],
        };
        let readers = readers_of(|readers| {
            readers.pdf = ready(Pages::clone(&pages_of("A form")));
            readers.word = ready(Pages::clone(&pages_of("A letter")));
            readers.slides = ready(Pages::clone(&pages_of("A plan")));
            readers.sheet = ready(book.clone());
            readers.notebook = ready(Notebook {
                language: "python".into(),
                cells: vec![NotebookCell::Raw("A cell".into())],
            });
            readers.table = ready(OpenTable {
                head: vec!["partner".into()],
                rows: vec![vec!["Globex".into()]],
            });
        });
        for (name, words) in [
            ("a.pdf", "A form"),
            ("a.docx", "A letter"),
            ("a.pptx", "A plan"),
            ("a.xlsx", "Refunds"),
            ("a.ipynb", "A cell"),
            ("a.csv", "Globex"),
        ] {
            let mut app = app();
            let cx = open(
                &mut app,
                viewer(props(Some(file(name)), None), readers.clone()),
            );
            assert!(says(cx, words), "{name} says {words}: {:?}", painted(cx));
        }
    }

    #[test]
    fn shows_nothing_for_a_kind_it_doesnt_nor_for_no_file() {
        let mut app = app();
        let cx = open(
            &mut app,
            viewer(props(Some(file("a.zip")), None), Readers::default()),
        );
        assert!(painted(cx).is_empty());
        let mut other = crate::harness::app();
        let cx = open(&mut other, viewer(props(None, None), Readers::default()));
        assert!(painted(cx).is_empty());
    }

    #[test]
    fn holds_its_place_while_it_opens_and_says_how_far_a_slow_one_is() {
        let progress = Rc::new(Cell::new(None::<Progress>));
        let readers = readers_of(|readers| {
            let progress = progress.clone();
            readers.word = Rc::new(move |_, _| Reading::Pending(progress.get()));
        });
        let mut app = app();
        let cx = open(&mut app, viewer(props(Some(file("a.docx")), None), readers));
        assert!(find(cx, Role::Status, "Opening…").is_some());
        assert!(!says(cx, "MB"));
        progress.set(Some(Progress {
            read: 3_000_000.,
            total: 8_000_000.,
        }));
        frame(cx);
        assert!(says(cx, "3.0 MB of 8.0 MB"));
    }

    #[test]
    fn says_why_one_didnt_open_with_a_way_to_try_again_and_into_its_own_app() {
        let away = Rc::new(Cell::new(true));
        let opened = Rc::new(Cell::new(0));
        let readers = readers_of(|readers| {
            let away = away.clone();
            readers.pdf = Rc::new(move |_, _| {
                if away.get() {
                    Reading::Failed(Trouble::Away)
                } else {
                    Reading::Ready(pages_of("A form"))
                }
            });
        });
        let mut app = app();
        let counted = opened.clone();
        let viewed = props(Some(file("a.pdf")), None);
        let cx = open(&mut app, move |_, _| {
            let counted = counted.clone();
            room(
                FileViewer::new("viewer", viewed.clone())
                    .readers(readers.clone())
                    .on_open(move |_, _| counted.set(counted.get() + 1))
                    .into_any_element(),
            )
        });
        assert!(says(cx, "The computer it’s on can’t be reached."));
        assert!(press(cx, Role::Button, "Open in its app"));
        assert_eq!(opened.get(), 1);
        away.set(false);
        assert!(press(cx, Role::Button, "Try again"));
        assert!(says(cx, "A form"));
    }

    #[test]
    fn offers_no_second_try_where_one_cant_help_and_no_app_where_there_is_none() {
        let mut app = app();
        let readers = readers_of(|readers| readers.word = failing(Trouble::Password));
        let cx = open(&mut app, viewer(props(Some(file("a.docx")), None), readers));
        assert!(says(
            cx,
            "It’s locked with a password, which only its own app can ask for."
        ));
        assert!(all(cx, Role::Button).is_empty());
        let mut other = crate::harness::app();
        let readers = readers_of(|readers| readers.sheet = failing(Trouble::TooLarge));
        let cx = open(
            &mut other,
            viewer(props(Some(file("b.xlsx")), None), readers),
        );
        assert!(says(cx, "It’s too large to show here."));
        assert!(all(cx, Role::Button).is_empty());
    }

    #[test]
    fn asks_for_a_locked_pdfs_password_and_says_where_it_wasnt_the_one() {
        let readers = readers_of(|readers| {
            readers.pdf = Rc::new(|_, password| match password {
                None => Reading::Failed(Trouble::Password),
                Some("spring") => Reading::Ready(pages_of("A locked form")),
                Some(_) => Reading::Failed(Trouble::WrongPassword),
            });
        });
        let mut app = app();
        let cx = open(&mut app, viewer(props(Some(file("a.pdf")), None), readers));
        assert!(find(cx, Role::TextInput, "Password").is_some());
        assert!(says(cx, "It’s locked with a password."));
        let open_button = find(cx, Role::Button, "Open").expect("the button");
        assert!(open_button.node.is_disabled());
        // Typed and sent: said not to be it, and asked again; the right one opens it.
        assert!(press(cx, Role::TextInput, "Password"));
        cx.simulate_input("winter");
        frame(cx);
        crate::harness::keys("enter", cx);
        assert!(says(cx, "That isn’t its password."));
        let field = find(cx, Role::TextInput, "Password").expect("the field");
        assert!(field.node.invalid().is_some(), "it is said to be invalid");
        assert_eq!(field.node.value(), Some("••••••"), "never read aloud");
        // Chosen whole: what is typed next takes its place.
        cx.simulate_input("spring");
        frame(cx);
        crate::harness::keys("enter", cx);
        assert!(says(cx, "A locked form"));
    }

    #[test]
    fn reads_a_newer_version_in_the_place_of_the_one_there_which_stays_until_it_has_come() {
        let coming = Rc::new(Cell::new(false));
        let version = Rc::new(RefCell::new("1".to_owned()));
        let readers = readers_of(|readers| {
            let coming = coming.clone();
            readers.pdf = Rc::new(move |file, _| match file.version.as_deref() {
                Some("1") => Reading::Ready(pages_of("As it was")),
                _ if coming.get() => Reading::Ready(pages_of("As it is")),
                _ => Reading::Pending(None),
            });
        });
        let mut app = app();
        let shown = version.clone();
        let cx = open(&mut app, move |_, _| {
            room(
                FileViewer::new(
                    "viewer",
                    props(Some(file("a.pdf").version(shown.borrow().clone())), None),
                )
                .readers(readers.clone())
                .into_any_element(),
            )
        });
        assert!(says(cx, "As it was"));
        *version.borrow_mut() = "2".into();
        frame(cx);
        assert!(says(cx, "As it was"));
        assert!(find(cx, Role::Status, "Opening…").is_none());
        coming.set(true);
        frame(cx);
        assert!(says(cx, "As it is"));
        assert!(!says(cx, "As it was"));
    }

    #[test]
    fn lets_go_of_the_one_there_where_the_newer_cant_be_read() {
        let version = Rc::new(RefCell::new("1".to_owned()));
        let readers = readers_of(|readers| {
            readers.pdf = Rc::new(|file, _| match file.version.as_deref() {
                Some("1") => Reading::Ready(pages_of("As it was")),
                _ => Reading::Failed(Trouble::Gone),
            });
        });
        let mut app = app();
        let shown = version.clone();
        let cx = open(&mut app, move |_, _| {
            room(
                FileViewer::new(
                    "viewer",
                    props(Some(file("a.pdf").version(shown.borrow().clone())), None),
                )
                .readers(readers.clone())
                .into_any_element(),
            )
        });
        assert!(says(cx, "As it was"));
        *version.borrow_mut() = "2".into();
        frame(cx);
        assert!(says(cx, "This file isn’t there any more."));
        assert!(!says(cx, "As it was"));
    }

    fn by_url() -> Readers {
        readers_of(|readers| {
            readers.pdf = Rc::new(|file, _| {
                Reading::Ready(pages_of(if file.url.contains("old") {
                    "Last year"
                } else {
                    "This year"
                }))
            })
        })
    }

    #[test]
    fn shows_a_changed_file_as_it_was_and_as_it_is() {
        let before = ViewedFile::new("a.pdf", "althar-file://old");
        let mut app = app();
        let cx = open(
            &mut app,
            viewer(props(Some(file("a.pdf")), Some(before.clone())), by_url()),
        );
        assert!(says(cx, "This year"));
        assert!(press(cx, Role::RadioButton, "Before"));
        assert!(says(cx, "Last year"));
        assert!(!says(cx, "This year"));
        // One the change deleted is only as it was, and one it added only as it is.
        let mut other = crate::harness::app();
        let cx = open(
            &mut other,
            viewer(props(None, Some(before.clone())), by_url()),
        );
        assert!(says(cx, "Last year"));
        assert!(all(cx, Role::RadioButton).is_empty());
        let mut added = crate::harness::app();
        let cx = open(
            &mut added,
            viewer(props(Some(file("a.pdf")), None), by_url()),
        );
        assert!(says(cx, "This year"));
        assert!(all(cx, Role::RadioButton).is_empty());
    }

    #[test]
    fn reads_a_file_once_where_what_it_was_before_is_known_only_later() {
        let read = Rc::new(Cell::new(0));
        let before = Rc::new(RefCell::new(None::<ViewedFile>));
        let readers = readers_of(|readers| {
            let read = read.clone();
            readers.pdf = Rc::new(move |_, _| {
                read.set(read.get() + 1);
                Reading::Ready(pages_of("This year"))
            });
        });
        let mut app = app();
        let known = before.clone();
        let cx = open(&mut app, move |_, _| {
            room(
                FileViewer::new("viewer", props(Some(file("a.pdf")), known.borrow().clone()))
                    .readers(readers.clone())
                    .into_any_element(),
            )
        });
        assert!(says(cx, "This year"));
        *before.borrow_mut() = Some(ViewedFile::new("a.pdf", "althar-file://old"));
        frame(cx);
        let after = find(cx, Role::RadioButton, "After").expect("the choice");
        assert!(after.node.toggled().is_some() || after.node.is_selected().is_some());
        assert!(says(cx, "This year"));
        assert_eq!(read.get(), 1);
    }

    #[test]
    fn keeps_the_choice_of_version_over_every_kind_and_where_one_cant_be_read() {
        let before = |name: &str| Some(ViewedFile::new(name, "althar-file://old"));
        let cases: Vec<(&str, Readers)> = vec![
            ("a.docx", Readers::default()),
            ("a.pdf", readers_of(|r| r.pdf = failing(Trouble::Password))),
            (
                "a.ipynb",
                readers_of(|r| {
                    r.notebook = ready(Notebook {
                        language: "r".into(),
                        cells: Vec::new(),
                    })
                }),
            ),
            ("a.mp4", Readers::default()),
        ];
        for (name, readers) in cases {
            let mut app = app();
            let cx = open(
                &mut app,
                viewer(props(Some(file(name)), before(name)), readers),
            );
            assert!(find(cx, Role::RadioButton, "After").is_some(), "{name}");
        }
    }

    #[test]
    fn opens_a_link_out_of_althar() {
        let pages = Rc::new(Pages {
            sizes: vec![PageSize::new(600., 800.)],
            text: vec![vec![TextSpan {
                link: Some(PageLink::External("https://example.com/".into())),
                ..TextSpan::new("Terms", 0.1)
            }]],
        });
        let readers = readers_of(|readers| readers.pdf = ready(Pages::clone(&pages)));
        let followed = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut app = app();
        let seen = followed.clone();
        let viewed = props(Some(file("a.pdf")), None);
        let cx = open(&mut app, move |_, _| {
            let seen = seen.clone();
            room(
                FileViewer::new("viewer", viewed.clone())
                    .readers(readers.clone())
                    .on_link(move |url, _, _| seen.borrow_mut().push(url.to_owned()))
                    .into_any_element(),
            )
        });
        assert!(press(cx, Role::Link, "Terms"));
        assert_eq!(*followed.borrow(), ["https://example.com/"]);
    }

    fn drawing(width: u32, height: u32) -> ViewedFile {
        let svg = format!(
            "%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20width%3D%22{width}%22%20height%3D%22{height}%22%3E%3Crect%20width%3D%22{width}%22%20height%3D%22{height}%22%2F%3E%3C%2Fsvg%3E"
        );
        ViewedFile::new("a.svg", format!("data:image/svg+xml,{svg}"))
    }

    #[test]
    fn shows_a_picture_whole_says_its_size_and_zooms_it() {
        let mut app = app();
        let cx = open(
            &mut app,
            viewer(props(Some(drawing(1200, 800)), None), Readers::default()),
        );
        assert!(says(cx, "1200 × 800"));
        let width = |cx: &mut gpui_kit::VisualTestContext| {
            f32::from(
                find(cx, Role::Image, "a.svg")
                    .expect("the picture")
                    .bounds
                    .size
                    .width,
            )
        };
        assert_eq!(width(cx).round(), 600.);
        assert!(press(cx, Role::Button, "Zoom in"));
        assert_eq!(width(cx).round(), 804.);
        assert!(press(cx, Role::Button, "Fit the width, 67%"));
        assert_eq!(width(cx).round(), 600.);
    }

    #[test]
    fn shows_a_picture_the_host_read_as_one_by_its_address() {
        use gpui_kit::{ParentElement as _, Styled as _};
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800"><rect width="1200" height="800"/></svg>"#;
        let image = std::sync::Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Svg,
            svg.as_bytes().to_vec(),
        ));
        let mut app = app();
        let cx = open(&mut app, move |window, cx| {
            let shown = crate::media::ImageView {
                id: "picture".into(),
                image: image.clone(),
                name: "a.svg".into(),
            }
            .view(window, cx);
            let bar = crate::bar::bar(None, Some((shown.start, shown.end)));
            room(
                gpui_kit::div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .children(bar)
                    .child(shown.body)
                    .into_any_element(),
            )
        });
        cx.run_until_parked();
        assert!(says(cx, "1200 × 800"));
        assert!(find(cx, Role::Image, "a.svg").is_some());
        assert!(press(cx, Role::Button, "Zoom in"));
    }

    #[test]
    fn gives_a_drawing_with_no_size_of_its_own_the_one_a_browser_does() {
        let sized = crate::media::Drawing::of("data:image/svg+xml,%3Csvg%20xmlns%3D%22x%22%2F%3E")
            .expect("a drawing");
        assert_eq!((sized.width, sized.height), (300., 150.));
        // A line's width in it is no size of its own.
        let lined = crate::media::Drawing::of(
            "data:image/svg+xml,%3Csvg stroke-width=\"2\" height='40px'%3E%3Crect width=\"9\"/%3E%3C/svg%3E",
        )
        .expect("a drawing");
        assert_eq!((lined.width, lined.height), (300., 40.));
    }
}
