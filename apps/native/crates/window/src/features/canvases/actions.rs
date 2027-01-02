//! What an artifact's head offers of the version shown, in its own room (ADR-104): saving it to a repository
//! (`SaveCanvas.tsx`), and downloading it as the formats its kind offers, the one most wanted first
//! (`DownloadCanvas.tsx`). The press on Download opens where to save it at once; drawing a PNG or a PDF goes on after, the
//! button busy meanwhile. A download that failed says why, with Try again.

use std::rc::Rc;

use althar_contract::{ArtifactsHow, CanvasKind, CanvasSavedState, CanvasSummary};
use althar_kit::css::{Module, el};
use althar_kit::foundations::IconName;
use althar_kit::primitives::{
    Align, Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, IconButtonTone, Menu,
    MenuItem, Popover, Skeleton, Width,
};
use althar_kit_thread::save_to_repo::{
    SaveState, SaveToRepo, SaveToRepoPlace, SaveToRepoProps, SaveToRepoPullRequest,
    SaveToRepoRepository, SaveToRepoSaved,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, SharedString, Window};

use super::save::{SaveAt, SaveModel, rule_of};
use crate::styles;

static SAVE: Module = styles::module("renderer/features/canvases/SaveCanvas.module.css");
static DOWNLOAD: Module = styles::module("renderer/features/canvases/DownloadCanvas.module.css");

/// What a version downloads as (the contract's `CANVAS_DOWNLOADS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadFormat {
    Source,
    Svg,
    Png,
    Pdf,
    Files,
}

/// What a kind offers, the first of them the usual one.
pub fn formats_of(kind: CanvasKind) -> &'static [DownloadFormat] {
    use DownloadFormat::{Files, Pdf, Png, Source, Svg};
    match kind {
        CanvasKind::Mermaid => &[Svg, Png, Source],
        CanvasKind::Svg => &[Source, Png],
        CanvasKind::Html | CanvasKind::Boards => &[Png, Pdf, Files],
        _ => &[Source],
    }
}

/// What a format is called in the menu, and what it saves as.
pub fn format_words(kind: CanvasKind, format: DownloadFormat) -> [&'static str; 2] {
    let text = &words().app.projects.download_canvas;
    let (all, boards) = (&text.formats, kind == CanvasKind::Boards);
    match format {
        DownloadFormat::Source => match kind {
            CanvasKind::Mermaid => all.source.mermaid,
            CanvasKind::Svg => all.source.svg,
            CanvasKind::Picture => all.source.picture,
            CanvasKind::Html => all.source.html,
            CanvasKind::Boards => all.source.boards,
            _ => all.source.markdown,
        },
        DownloadFormat::Files => all.files,
        DownloadFormat::Png if boards => text.boards.png,
        DownloadFormat::Pdf if boards => text.boards.pdf,
        DownloadFormat::Png => all.png,
        DownloadFormat::Pdf => all.pdf,
        DownloadFormat::Svg => all.svg,
    }
}

/// How a download of the canvas shown stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Downloading {
    pub busy: bool,
    /// Why the last failed, and as what.
    pub failed: Option<(String, DownloadFormat)>,
}

/// What a press on Download starts, or, with none, a failure put away.
pub type OnDownload = Rc<dyn Fn(Option<DownloadFormat>, &mut Window, &mut App)>;

/// Download, as it stands; its formats open as it shows where the artifact was opened to be downloaded (`open`).
pub fn download(kind: CanvasKind, now: &Downloading, open: bool, on: OnDownload) -> AnyElement {
    let text = &words().app.projects.download_canvas;
    let button = |id: &'static str, icon, label: &'static str| {
        IconButton::new(id, icon, label).size(IconButtonSize::Small)
    };
    if now.busy {
        return button("canvas-download", IconName::Download, text.busy)
            .busy(true)
            .into_any_element();
    }
    if let Some((why, format)) = now.failed.clone() {
        let (again, put_away) = (on.clone(), on);
        return Popover::new(
            "canvas-download-failed",
            button("canvas-download-why", IconName::Problem, text.failed)
                .tone(IconButtonTone::Danger),
            text.failed,
        )
        .default_open(true)
        .on_open_change(move |open, window, cx| {
            if !open {
                put_away(None, window, cx);
            }
        })
        .align(Align::End)
        .child(
            el(&DOWNLOAD, "failed")
                .child(althar_kit::css::El::new().tag("p").text(why))
                .element(
                    Button::new("canvas-download-again", text.again)
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| again(Some(format), window, cx)),
                ),
        )
        .into_any_element();
    }
    let mut menu = Menu::new(
        "canvas-download-menu",
        button("canvas-download", IconName::Download, text.label),
        text.label,
    )
    .align(Align::End)
    .width(220.)
    .default_open(open);
    for format in formats_of(kind) {
        let [name, hint] = format_words(kind, *format);
        let (on, format) = (on.clone(), *format);
        let mut item =
            MenuItem::new(name).on_select(move |_, window, cx| on(Some(format), window, cx));
        if !hint.is_empty() {
            item = item.hint(hint);
        }
        menu = menu.child(item);
    }
    menu.into_any_element()
}

/// Save to repo, as the canvas is saved: `version` is the one it is at, `settings` goes to the project's place.
pub fn save(
    model: &Rc<SaveModel>,
    summary: &CanvasSummary,
    version: u32,
    settings: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let text = &words().app.projects.save_canvas;
    let saved = summary.saved.as_ref();
    let button = |label: &'static str| {
        Button::new("canvas-save", label)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
    };
    let trigger = match saved {
        None => button(text.save).icon(IconName::Branch),
        Some(saved) => match saved.state {
            CanvasSavedState::Saving => button(text.saving).busy(true),
            CanvasSavedState::Failed => {
                let failed = button(text.failed).icon(IconName::Problem);
                match &saved.problem {
                    Some(why) => failed.title(why.clone()),
                    None => failed,
                }
            }
            _ => button(text.in_git)
                .icon(IconName::Commit)
                .title(format!("{}/{}", saved.repository, saved.path)),
        },
    };
    let opens = model.clone();
    let mut popover = Popover::new("canvas-save-popover", trigger, text.label)
        .open(model.is_open())
        .on_open_change(move |open, _, _| opens.set_open(open))
        .align(Align::End)
        .padded(false);
    if !model.is_open() {
        // Read ahead all the same, so it opens on its place at once.
        let _ = model.shown(summary);
        return popover.into_any_element();
    }
    let Some(shown) = model.shown(summary) else {
        let waiting = Skeleton::new("canvas-save-waiting").width(Width::Share(0.7));
        popover = popover.child(el(&SAVE, "waiting").styling(waiting));
        return popover.into_any_element();
    };
    let shared = |text: &str| SharedString::from(text.to_owned());
    let home = shown.home.as_ref();
    let props = SaveToRepoProps {
        title: shared(&summary.latest.title),
        name: shared(&summary.name),
        version,
        repositories: (shown.repositories.iter())
            .map(|one| SaveToRepoRepository {
                id: shared(&one.id),
                name: shared(&one.name),
            })
            .collect(),
        place: home.map(|home| SaveToRepoPlace {
            repository_id: shared(&home.repository_id),
            repository: shared(&home.repository),
            folder: shared(&home.folder),
            why: home.why.as_deref().map(shared),
        }),
        first: shown.first,
        rule: rule_of(
            home.map_or(ArtifactsHow::Pr, |home| home.how),
            home.is_none_or(|home| home.follow),
        )
        .into(),
        saved: saved.map(|saved| SaveToRepoSaved {
            repository_id: shared(&saved.repository_id),
            repository: shared(&saved.repository),
            path: shared(&saved.path),
            version: saved.version.map(|version| version.get() as u32),
            commit: saved.commit.as_deref().map(shared),
            pull_request: (saved.pull_request.as_ref()).map(|one| SaveToRepoPullRequest {
                number: one.number.get() as u32,
                url: shared(&one.url),
            }),
            state: match saved.state {
                CanvasSavedState::Saving => SaveState::Saving,
                CanvasSavedState::Failed => SaveState::Failed,
                _ => SaveState::Saved,
            },
            problem: saved.problem.as_deref().map(shared),
        }),
        folders: (shown.folders)
            .map(|read| read.folders.iter().map(|folder| shared(folder)).collect()),
    };
    let (trees, saves, stops, closes) =
        (model.clone(), model.clone(), model.clone(), model.clone());
    popover
        .child(
            SaveToRepo::new("canvas-save-to-repo", props)
                .on_repository(move |id, _, _| trees.show_tree(id))
                .on_save(move |to, _, _| {
                    saves.save(&SaveAt {
                        repository_id: to.repository_id.to_string(),
                        path: to.path.to_string(),
                        make_home: to.make_home,
                    })
                })
                .on_stop(move |_, _| stops.stop())
                .on_settings(move |window, cx| {
                    closes.set_open(false);
                    settings(window, cx);
                }),
        )
        .into_any_element()
}
