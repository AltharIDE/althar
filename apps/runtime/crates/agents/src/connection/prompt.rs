//! What a prompt is made of: its text, then what goes with it.

use std::path::{Path, absolute};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use url::Url;

use crate::paths::normalize;
use crate::system::System;

/// An image sent in a prompt, after its text: its bytes in base64, and what they are.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptImage {
    /// Its bytes, in base64.
    pub data: String,
    /// Its media type.
    pub mime_type: String,
}

impl std::fmt::Debug for PromptImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, length) = (&self.mime_type, self.data.len());
        write!(f, "PromptImage({kind}, {length} characters)")
    }
}

/// A file or folder sent in a prompt, after its text, by its path on this computer: the agent opens it with its own
/// tools. A text file's words, where the caller read them, go in the prompt too, to an agent that takes them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptFile {
    /// Where it is.
    pub path: String,
    /// What it is called.
    pub name: String,
    /// Its media type, where it is known.
    pub mime_type: Option<String>,
    /// How big it is.
    pub bytes: u64,
    /// Whether it is a folder.
    pub folder: bool,
    /// Its words, for a small text file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What goes after a prompt's text, in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PromptPart {
    /// A file or a folder.
    File(PromptFile),
    /// An image.
    Image(PromptImage),
}

/// What an agent takes in a prompt beside text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Takes {
    /// Images.
    pub images: bool,
    /// A file's words.
    pub embedded_context: bool,
}

/// A folder's media type, as a link to it says.
const FOLDER_TYPE: &str = "inode/directory";

/// What Node writes otherwise in a `file://` address than the URL standard does by itself.
const WRITTEN: [(char, &str); 4] = [('[', "%5B"), (']', "%5D"), ('|', "%7C"), ('~', "%7E")];

/// A path's `file://` address, as Node's `pathToFileURL` has it.
fn file_url(path: &str) -> String {
    let whole = absolute(Path::new(path));
    let whole = whole.map_or_else(
        |_| path.to_owned(),
        |whole| whole.to_string_lossy().into_owned(),
    );
    let whole = normalize(System::here(), &whole);
    let Ok(address) = Url::from_file_path(&whole) else {
        return format!("file://{path}");
    };
    let mut address = String::from(address);
    for (from, to) in WRITTEN {
        address = address.replace(from, to);
    }
    // A path said as a folder's stays one.
    if whole.ends_with(std::path::is_separator) && !address.ends_with('/') {
        address.push('/');
    }
    address
}

/// A prompt's blocks: its text, then what goes with it, in order. An image goes only to an agent that takes images
/// (ACP's baseline is text), and the caller says what became of it otherwise. A file or folder goes to every agent as a
/// `resource_link` to its `file://` address, which ACP has every agent take, for it to open: Claude Code and Codex both
/// show it to the model as `[@name](file:///…)`. A small text file goes as a `resource` with its words instead, to an
/// agent that takes them: Claude Code puts the words at the end of the message, and Codex under the link, each as a
/// `<context>` with the address. Never a file's bytes as a `blob`: Claude Code drops one, and Codex pastes it in as
/// base64.
pub fn prompt_blocks(text: &str, parts: &[PromptPart], takes: Takes) -> Vec<Value> {
    let mut blocks = vec![json!({ "type": "text", "text": text })];
    for part in parts {
        let file = match part {
            PromptPart::Image(image) => {
                if takes.images {
                    let (data, kind) = (&image.data, &image.mime_type);
                    blocks.push(json!({ "type": "image", "data": data, "mimeType": kind }));
                }
                continue;
            }
            PromptPart::File(file) => file,
        };
        let uri = file_url(&file.path);
        let kind = if file.folder {
            Some(FOLDER_TYPE)
        } else {
            file.mime_type.as_deref()
        };
        let mut block = Map::new();
        let words = file
            .text
            .as_ref()
            .filter(|_| !file.folder && takes.embedded_context);
        if let Some(words) = words {
            block.insert("uri".to_owned(), uri.into());
            block.insert("text".to_owned(), words.as_str().into());
            if let Some(kind) = kind {
                block.insert("mimeType".to_owned(), kind.into());
            }
            blocks.push(json!({ "type": "resource", "resource": block }));
            continue;
        }
        block.insert("type".to_owned(), "resource_link".into());
        block.insert("uri".to_owned(), uri.into());
        block.insert("name".to_owned(), file.name.as_str().into());
        if let Some(kind) = kind {
            block.insert("mimeType".to_owned(), kind.into());
        }
        if !file.folder {
            block.insert("size".to_owned(), file.bytes.into());
        }
        blocks.push(Value::Object(block));
    }
    blocks
}

/// A refusal kept for the next prompt, as it goes before that prompt's text.
pub fn carried_refusal(said: &str, text: &str) -> String {
    format!("(From Althar, about your last turn: {said})\n\n{text}")
}
