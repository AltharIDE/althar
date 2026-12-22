//! An artifact in the thread that started it (the renderer's `features/canvases/ArtifactInThread.tsx`), read live: its chat
//! from the project's board (at work, or asking, while it is open), its canvas from the project's canvases, and a picture of
//! its latest version. Beside opens it beside the conversation; Open takes the person to it in its room. The newest of its
//! items in the thread shows it; the earlier fold to a line.

use std::collections::HashMap;

use althar_contract::{
    ArtifactItemContent, BoardTask, CanvasByRole, CanvasKind as WireKind, CanvasSummary, TaskPhase,
};
use althar_kit_reads::shell::{CanvasRef, thread_shell};
use althar_kit_thread::artifact_picture::{ArtifactPicture, ArtifactPictureProps, Folded};
use gpui_kit::{App, IntoElement, RenderOnce, SharedString, Window};

use super::blocks::Block;
use super::parts::Part;
use super::rounds::RoundBlock;
use super::view::{Draws, ThreadAct, canvas_kind, id_of};
use crate::shared::items::images::{picture_url, still_url};
use crate::shared::words::ago;

/// Each artifact's newest item in the thread, by its chat's task: the others fold.
pub type Newest = HashMap<String, String>;

fn newest<'a>(shown: impl Iterator<Item = (&'a str, &'a ArtifactItemContent)>) -> Newest {
    shown
        .map(|(id, artifact)| (artifact.task_id.clone(), id.to_owned()))
        .collect()
}

fn in_parts(parts: &[Part]) -> Vec<(&str, &ArtifactItemContent)> {
    parts
        .iter()
        .filter_map(|part| match part {
            Part::Artifact { id, artifact } => Some((id.as_str(), artifact)),
            _ => None,
        })
        .collect()
}

fn in_block(block: &Block) -> Vec<(&str, &ArtifactItemContent)> {
    match block {
        Block::Artifact { id, artifact } => vec![(id, artifact)],
        Block::Turn(turn) => in_parts(&turn.parts),
        _ => Vec::new(),
    }
}

/// The artifacts a thread's blocks show, started in a turn, or arrived later.
pub fn newest_in_blocks(blocks: &[Block]) -> Newest {
    newest(blocks.iter().flat_map(in_block))
}

/// The artifacts a lead's thread shows, started in a round, or arrived later as a block of their own.
pub fn newest_in_rounds(rounds: &[RoundBlock]) -> Newest {
    newest(rounds.iter().flat_map(|block| match block {
        RoundBlock::Round(round) => in_parts(&round.drawn),
        RoundBlock::Block(block) => in_block(block),
        _ => Vec::new(),
    }))
}

/// Its canvas among the project's: the one its chat is about, or that its chat last published.
pub fn canvas_of<'a>(
    canvases: &'a [CanvasSummary],
    task_id: &str,
    chat: Option<&BoardTask>,
) -> Option<&'a CanvasSummary> {
    let about = chat
        .and_then(|chat| chat.artifact.as_ref())
        .and_then(|artifact| artifact.canvas_id.as_deref());
    canvases.iter().find(|one| {
        one.chat
            .as_ref()
            .is_some_and(|chat| chat.task_id == task_id)
            || about == Some(one.id.as_str())
            || (one.latest.by.role == CanvasByRole::Chat
                && one.latest.by.task_id.as_deref() == Some(task_id))
    })
}

/// What it looks like, worked out from what is read of it.
#[derive(IntoElement)]
struct InThread {
    id: SharedString,
    props: ArtifactPictureProps,
    canvas: Option<CanvasRef>,
    open: ThreadAct,
    on: super::view::OnAct,
}

impl RenderOnce for InThread {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (on, open) = (self.on, self.open);
        let mut picture = ArtifactPicture::new(self.id, self.props)
            .on_open(move |window, cx| on(open.clone(), window, cx));
        let beside = thread_shell().open_canvas.clone();
        if let Some((canvas, beside)) = self.canvas.zip(beside) {
            picture = picture.on_beside(move |window, cx| beside(canvas.clone(), window, cx));
        }
        picture
    }
}

impl Draws {
    /// An artifact started in the thread, as it is now.
    pub(super) fn artifact(
        &self,
        id: &str,
        artifact: &ArtifactItemContent,
    ) -> impl IntoElement + use<> {
        let chat = self.reads.on_board(&artifact.task_id);
        let canvases = self.reads.canvases(&artifact.project_id).data();
        let summary = canvases
            .as_ref()
            .and_then(|all| canvas_of(all, &artifact.task_id, chat.as_ref()));
        let latest = summary.map(|summary| &summary.latest);
        let folded = self
            .newest_artifacts
            .get(&artifact.task_id)
            .is_some_and(|newest| newest != id);
        let phase = chat.as_ref().map(|chat| chat.phase);
        let kind = latest.map(|latest| canvas_kind(latest.kind.as_str(), Some(&latest.entry)));
        let props = ArtifactPictureProps {
            title: latest
                .map_or(&artifact.title, |latest| &latest.title)
                .clone()
                .into(),
            // The item posted as it started stood for its first version: folded, it says that one, with the later below.
            version: if folded {
                Some(artifact.version.unwrap_or(1) as f64)
            } else {
                latest.map(|latest| latest.number.get())
            },
            // Asking or at work, as its chat is on the board; stopped, finished or gone, it stands still.
            drawing: matches!(
                phase,
                Some(TaskPhase::Running | TaskPhase::Planned | TaskPhase::Drafting)
            ),
            asks: phase == Some(TaskPhase::Waiting),
            when: latest.map(|latest| ago(&latest.at, self.now).into()),
            // A drawn page's picture is the app's to keep: until it says one, its kind's glyph stands for it.
            picture: latest.and_then(|latest| match latest.kind {
                WireKind::Picture => Some(picture_url(&latest.entry_sha256, true).into()),
                WireKind::Html | WireKind::Boards => still_url(&latest.manifest).map(Into::into),
                _ => None,
            }),
            note: latest
                .and_then(|latest| latest.note.clone())
                .map(Into::into),
            arrived: artifact
                .version
                .filter(|_| !folded)
                .map(|version| version as f64),
            folded: latest.filter(|_| folded).map(|latest| Folded {
                latest: latest.number.get(),
            }),
            ..ArtifactPictureProps::default()
        };
        let props = match &kind {
            Some(kind) => ArtifactPictureProps {
                kind: *kind,
                ..props
            },
            None => props,
        };
        let canvas = summary.zip(kind).map(|(summary, kind)| CanvasRef {
            canvas_id: summary.id.clone().into(),
            name: summary.name.clone().into(),
            title: summary.latest.title.clone().into(),
            kind,
            version: None,
        });
        InThread {
            id: id_of("artifact", id),
            props,
            canvas,
            open: ThreadAct::OpenArtifact {
                project_id: artifact.project_id.clone(),
                // Drawing its first version, it opens by its chat's task; once drawn, as its canvas.
                artifact: summary
                    .map_or(&artifact.task_id, |summary| &summary.id)
                    .clone(),
            },
            on: self.on.clone(),
        }
    }
}
