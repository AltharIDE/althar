//! How the window's viewer asks for a file a thread shows (the renderer's `main/files/fileAddress.ts`, its builders): at
//! an address of Althar's own that the main process answers from the window's workspace, a piece at a time. It names the
//! thread and the path as the window knows them, or a canvas's version; the workspace says whether there is such a file.

use althar_contract::FileSide;

/// The scheme the window's viewer reads files by: `althar-file://thread/<threadId>/<path>`.
pub const FILE_SCHEME: &str = "althar-file";

/// A file as the viewer asks for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileAsked {
    pub thread_id: String,
    /// Its whole path, or as FindCode and the task's changes name it; a sent file's, its copy's id.
    pub path: String,
    /// As it was before the task changed it, or one sent with a message; without it, as it is now.
    pub side: Option<FileSide>,
    /// What it was last changed by: a new one is a new address, so it is read again.
    pub version: Option<String>,
    /// As a JPEG, for a photo only the system can read.
    pub jpeg: bool,
    /// What it is called, where its path doesn't say: a sent file's, which is what says what it is.
    pub name: Option<String>,
}

/// What `encodeURIComponent` writes.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn query(more: &[(&str, Option<&str>)]) -> String {
    let said: Vec<String> = more
        .iter()
        .filter_map(|(key, value)| match value {
            Some(value) if !value.is_empty() => Some(format!("{key}={}", encode(value))),
            _ => None,
        })
        .collect();
    if said.is_empty() {
        String::new()
    } else {
        format!("?{}", said.join("&"))
    }
}

/// A file's address, for the window's viewer.
pub fn file_url(asked: &FileAsked) -> String {
    let query = query(&[
        ("side", asked.side.map(FileSide::as_str)),
        ("v", asked.version.as_deref()),
        ("as", asked.jpeg.then_some("jpeg")),
        ("name", asked.name.as_deref()),
    ]);
    format!(
        "{FILE_SCHEME}://thread/{}/{}{query}",
        asked.thread_id,
        encode(&asked.path)
    )
}

/// A canvas version's entry's address, where a viewer draws it.
pub fn canvas_file_url(canvas_id: &str, number: u32, entry: &str, jpeg: bool) -> String {
    let query = query(&[("as", jpeg.then_some("jpeg"))]);
    format!(
        "{FILE_SCHEME}://canvas/{canvas_id}/{number}/{}{query}",
        encode(entry)
    )
}
