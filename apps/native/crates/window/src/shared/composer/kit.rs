//! What a composer's models name, as the kit's composer takes it: a `/` command, a skill to pick, what waits in the
//! queue, the images and files waiting to go.

use std::rc::Rc;

use althar_kit::foundations::IconName;
use althar_kit_composer::commands as kit;
use althar_kit_composer::composer::{
    ComposerFile as KitFile, ComposerImage as KitImage, QueuedMessage,
};
use gpui_kit::{App, SharedString, Window};

use super::attachments::AttachmentProps;
use super::composer_commands::ComposerCommand;
use crate::shared::conversation::composer::Queued;
use crate::shared::conversation::picks::PickSource;
use crate::shared::items::model::attached_text;
use crate::shared::thread::kit::named;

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
