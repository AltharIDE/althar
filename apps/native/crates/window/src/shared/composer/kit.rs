//! What a composer's models name, as the kit's composer takes it: a `/` command, a skill to pick, what waits in the
//! queue, the images and files waiting to go.

use std::any::Any;
use std::rc::Rc;

use althar_contract::{LineCommentSide, QuotedLine, QuotedLineKind};
use althar_kit::foundations::IconName;
use althar_kit_composer::commands as kit;
use althar_kit_composer::comments as chips;
use althar_kit_composer::composer::history::{ComposerStep, ComposerWords};
use althar_kit_composer::composer::{
    AddedFile, ComposerFile as KitFile, ComposerImage as KitImage, QueuedMessage, SharedHistory,
};
use althar_kit_outputs::{CommentSide, CommentedLines, QuotedDiffLine, QuotedKind};
use gpui_kit::{App, SharedString, Window};

use super::attachments::{Added, AttachmentProps};
use super::comments::{FactKind, GatheredComment, composer_comment};
use super::composer_commands::ComposerCommand;
use super::history::{History, Keeps, Step, Words};
use crate::host::AddedFrom;
use crate::shared::conversation::composer::Queued;
use crate::shared::conversation::picks::PickSource;
use crate::shared::items::model::attached_text;
use crate::shared::thread::kit::named;

/// A comment gathered for the message, as its chip, by its place among them.
pub fn comment(comment: &GatheredComment, n: usize) -> chips::CommentChip {
    let shown = composer_comment(comment, n);
    chips::CommentChip::new(
        SharedString::from(format!("comment-{}", shown.id)),
        chips::ComposerComment {
            id: shown.id.into(),
            n: shown.n as u32,
            note: shown.note.into(),
            place: shown.place.into(),
            status: shown.status.map(Into::into),
            crop: shown.crop.map(|crop| chips::CommentCrop {
                src: crop.src.into(),
                width: crop.width as f32,
                height: crop.height as f32,
            }),
            facts: shown
                .facts
                .into_iter()
                .map(|fact| chips::CommentFact {
                    label: fact.label.into(),
                    value: fact.value.into(),
                    kind: match fact.kind {
                        FactKind::Plain => Some(chips::FactKind::Words),
                        FactKind::Code => Some(chips::FactKind::Code),
                        FactKind::Quote => Some(chips::FactKind::Quote),
                        FactKind::Colour => Some(chips::FactKind::Colour),
                    },
                })
                .collect(),
        },
    )
}

/// A command by name, for the kit's panel: run as its presses do, whatever window they are made in.
pub fn command(command: &ComposerCommand) -> kit::ComposerCommand {
    let run = command.run.clone();
    let mut made = kit::ComposerCommand::new(
        command.name.clone(),
        command.does.clone(),
        named(command.icon).unwrap_or(IconName::Terminal),
        move |words: &str, _: &mut Window, _: &mut App| run(words),
    );
    let shared = |text: &Option<String>| text.clone().map(SharedString::from);
    made.now = shared(&command.now);
    made.takes = shared(&command.takes);
    made.options = command
        .options
        .iter()
        .flatten()
        .map(|option| kit::CommandOption {
            name: option.name.clone().into(),
            label: shared(&option.label),
            does: Some(option.does.clone().into()),
            icon: option.icon.and_then(named),
            now: shared(&option.now),
            run: option
                .run
                .clone()
                .map(|run| Rc::new(move |_: &mut Window, _: &mut App| run()) as _),
            fill: shared(&option.fill),
        })
        .collect();
    made.detail = command.detail.as_ref().map(|detail| kit::CommandDetail {
        title: detail.title.clone().into(),
        now: Some(detail.now.clone().into()),
        body: shared(&detail.body),
        note: shared(&detail.note),
    });
    made.action = command
        .action
        .clone()
        .map(|action| Rc::new(move |words: &str| action(words).map(Into::into)) as _);
    made
}

pub fn picks(source: &PickSource) -> kit::PickSource {
    kit::PickSource {
        sign: source.sign.into(),
        picks: source
            .picks
            .iter()
            .map(|pick| kit::ComposerPick {
                name: pick.name.clone().into(),
                does: pick.does.clone().map(Into::into),
                group: pick.group.clone().into(),
                icon: named(pick.icon),
            })
            .collect(),
        note: source.note.clone().map(Into::into),
    }
}

pub fn queued(message: &Queued) -> QueuedMessage {
    let (pictures, files) = (message.said.pictures.len(), message.said.files.len());
    QueuedMessage {
        id: message.id.clone().into(),
        r#move: Some(message.r#move.clone().into()),
        text: message.text.clone().into(),
        attached: (pictures + files > 0).then(|| attached_text(pictures, files).into()),
    }
}

/// The images and files waiting, and the line about one that can't go yet.
pub fn attachments(props: &AttachmentProps) -> (Vec<KitImage>, Vec<KitFile>, Option<SharedString>) {
    (
        props
            .images
            .iter()
            .map(|image| KitImage {
                id: image.id.clone().into(),
                name: image.name.clone().into(),
                src: image.src.clone().map(Into::into),
                reading: image.reading,
            })
            .collect(),
        props
            .files
            .iter()
            .map(|file| KitFile {
                id: file.id.clone().into(),
                name: file.name.clone().into(),
                meta: file.meta.clone().map(Into::into),
                folder: file.folder,
                reading: file.reading,
            })
            .collect(),
        props.file_note.clone().map(Into::into),
    )
}

/// What was added to a composer, as its draft takes it.
pub fn added(files: Vec<AddedFile>) -> Vec<Added> {
    files
        .into_iter()
        .filter_map(|file| {
            let picture = file.is_picture() && !file.folder;
            let from = match (file.path, file.image) {
                (Some(path), _) => AddedFrom::Path(path),
                (None, Some(image)) => AddedFrom::Bytes(image.bytes.as_slice().into()),
                (None, None) => return None,
            };
            Some(Added {
                name: file.name.to_string(),
                from,
                picture,
            })
        })
        .collect()
}

/// Words as the kit's history has them, their places counted in bytes: a draft's are counted in characters.
fn in_bytes(words: Words) -> ComposerWords {
    let bytes = |at: usize| {
        words
            .text
            .char_indices()
            .nth(at)
            .map_or(words.text.len(), |(at, _)| at)
    };
    ComposerWords {
        start: bytes(words.start),
        end: bytes(words.end),
        text: words.text,
    }
}

/// A drawn composer's history, which its draft's stands behind.
struct Kept(SharedHistory);

impl Keeps for Kept {
    fn push(&self, step: Step) {
        let Step { undo, redo } = step;
        self.0.borrow_mut().push(ComposerStep {
            undo: Rc::new(move |_| undo()),
            redo: Rc::new(move |_| redo()),
        });
    }

    fn wrote(&self, before: Words, after: Words) {
        self.0
            .borrow_mut()
            .wrote(in_bytes(before), in_bytes(after), None);
    }

    fn known(&self) -> Option<Words> {
        self.0.borrow().known().map(|words| {
            let chars = |at: usize| {
                words
                    .text
                    .get(..at)
                    .map_or(0, |before| before.chars().count())
            };
            Words {
                text: words.text.clone(),
                start: chars(words.start),
                end: chars(words.end),
            }
        })
    }

    fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    fn any(self: Rc<Self>) -> Rc<dyn Any> {
        self
    }
}

/// The history the kit's composer keeps its words' steps in, for the draft whose own `history` is.
pub fn history(history: &History) -> SharedHistory {
    history.kept_by(|| Kept(SharedHistory::default())).0.clone()
}

/// The lines a comment quotes.
fn quoted(code: &[QuotedLine]) -> Vec<QuotedDiffLine> {
    code.iter()
        .map(|line| QuotedDiffLine {
            kind: match line.kind {
                QuotedLineKind::Added => QuotedKind::Added,
                QuotedLineKind::Removed => QuotedKind::Removed,
                _ => QuotedKind::Context,
            },
            text: line.text.clone().into(),
        })
        .collect()
}

/// The lines a comment is on, as the kit has them.
pub fn commented_lines(
    side: LineCommentSide,
    start: i64,
    end: i64,
    under: Option<i64>,
    code: &[QuotedLine],
) -> CommentedLines {
    CommentedLines {
        side: match side {
            LineCommentSide::Old => CommentSide::Old,
            _ => CommentSide::New,
        },
        start: start as u32,
        end: end as u32,
        under: under.map(|under| under as u32),
        code: quoted(code),
    }
}
