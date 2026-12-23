//! Files and folders the person sends with a message, as the window shows them (the renderer's `shared/items/files.ts`):
//! a chip with its name and size, waiting in the composer and on the sent message. The host measures each as it is
//! added and grants it, so the window never has its path; the runtime copies it where the agent reads as the message
//! goes.

use althar_contract::{AttachedFile, AttachedFileKind};
use althar_words::words;

use super::handed::bytes_text;
use super::images::{AttachmentKind, MessageAttachment};

const MB: f64 = 1024.0 * 1024.0;

/// Bytes in one file or folder sent with a message (the contract's `MESSAGE_FILES.bytes`).
pub const MESSAGE_FILES_BYTES: f64 = 50.0 * MB;
/// Entries in one folder (the contract's `MESSAGE_FILES.entries`).
pub const MESSAGE_FILES_ENTRIES: f64 = 2000.0;
/// Files and folders in one message (the contract's `MESSAGE_FILES.count`).
pub const MESSAGE_FILES_COUNT: f64 = 10.0;

/// What the host says of a file or folder added to a message: its grant, name and size; or why it can't go.
#[derive(Clone, Debug, PartialEq)]
pub enum Attached {
    Ok {
        grant: String,
        name: String,
        folder: bool,
        bytes: f64,
        entries: Option<f64>,
    },
    Refused {
        name: String,
        why: Why,
    },
}

/// Why a file or folder can't go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    TooLarge,
    TooManyFiles,
    Unreadable,
    /// The window is on another computer's workspace, which files and folders don't reach yet; pictures do.
    Elsewhere,
}

/// Why the host refused one, in a line over the field.
pub fn refused_text(name: &str, why: Why) -> String {
    let text = &words().app.conversation.files;
    match why {
        Why::TooLarge => text.too_large(name, MESSAGE_FILES_BYTES / MB),
        Why::TooManyFiles => text.too_many_files(name, MESSAGE_FILES_ENTRIES),
        Why::Elsewhere => text.elsewhere(name),
        Why::Unreadable => text.unreadable(name),
    }
}

pub fn too_many() -> String {
    words().app.conversation.files.too_many(MESSAGE_FILES_COUNT)
}

pub fn no_room() -> String {
    words().app.conversation.files.no_room(MESSAGE_FILES_COUNT)
}

/// What a chip says beside a file's name: its size, or a folder's files and size.
pub fn meta_of(folder: bool, bytes: f64, entries: Option<f64>) -> String {
    match entries {
        Some(entries) if folder => format!(
            "{} · {}",
            words().app.conversation.files.entries(entries),
            bytes_text(bytes)
        ),
        _ => bytes_text(bytes),
    }
}

/// Whether Althar shows a file by its name (the renderer's `files/shown.ts`' `showsFile`) is told by the caller.
/// The files and folders a message was sent with, as the kit's You draws them: a chip each, which opens one Althar
/// shows, once the message is `stored`: until then the file has no copy to open, and goes by an id of the window's own.
pub fn file_attachments(
    files: &[AttachedFile],
    stored: bool,
    shows_file: impl Fn(&str) -> bool,
) -> Vec<MessageAttachment> {
    files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let folder = file.kind == AttachedFileKind::Folder;
            MessageAttachment {
                id: format!("{}:{index}", file.id),
                kind: if folder {
                    AttachmentKind::Folder
                } else {
                    AttachmentKind::File
                },
                name: file.name.clone(),
                meta: meta_of(
                    folder,
                    file.bytes.get(),
                    file.entries.map(|entries| entries.get()),
                ),
                failed: false,
                src: None,
                thumb: None,
                original: None,
                opens: stored && !folder && shows_file(&file.name),
                width: None,
                height: None,
            }
        })
        .collect()
}

/// A file sent with a message, as the thread's host opens it: by its copy, which its chip's id names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownFile {
    pub path: String,
    pub source: String,
    pub sent: bool,
}

pub fn sent_file(chip: &str, name: &str) -> ShownFile {
    ShownFile {
        path: name.to_owned(),
        source: chip[..chip.rfind(':').unwrap_or(chip.len())].to_owned(),
        sent: true,
    }
}
