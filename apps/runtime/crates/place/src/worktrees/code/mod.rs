//! The code an agent names in what it says, for the window to show: a path, a path and its lines, a file's name, a name in
//! code (packages/runtime/src/workspace/worktrees/code.ts). Read where the thread's agent works: a task's from its
//! worktrees as they are now, what isn't committed and its scratch notes too; the coordinator's from each repository's
//! default branch, as this device last fetched it, and from the commit it was at when the message was said, so that the
//! lines a message named are followed to where they are now. Only read; nothing is kept.

mod find;
pub mod names;

use std::io::Read as _;
use std::path::{Path, PathBuf};

use althar_git::Git;
use althar_kit::files::real_path;
use althar_kit::js::patterns;
use althar_rt_store::reads::ReadError;
use althar_wire::generated::{CodeText, CodeTextImage};
use althar_wire::wire::Float;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

pub use find::{Asked, find_code};

use super::diff_lines::lines_in;
use super::file_bytes::{is_in_tree, opened_in};
use super::on_disk;
use names::{is_absolute, slashed};

/// One repository an agent works in, or reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeRoot {
    pub slug: String,
    pub name: String,
    pub branch: String,
    /// A task's worktree, read as it is; or the repository's checkout here, read at `commit`.
    pub path: PathBuf,
    pub commit: Option<String>,
    /// Where its task's change starts, to count what it changed; none on the default branch.
    pub base: Option<String>,
    /// The folder inside the repository the project is about, where it is about one.
    pub within: Option<String>,
    /// Folders the agent may name a file under, whole: its worktree, or its copy in the coordinator's folder.
    pub seen: Vec<PathBuf>,
    /// Where the person's editor opens it: the task's worktree, or their own checkout.
    pub editor: PathBuf,
}

/// Where a thread's agent works.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeRoots {
    /// Its task's own worktrees; else the repositories' default branches.
    pub in_task: bool,
    pub roots: Vec<CodeRoot>,
}

/// Past this, a file is shown by the lines around the one asked for; past [`LARGE`], not at all.
pub const CODE_WHOLE: u64 = 1024 * 1024;
const LARGE: u64 = 8 * 1024 * 1024;
/// How many lines either side of the one asked for a file past [`CODE_WHOLE`] shows.
pub const CODE_AROUND: usize = 400;
/// Past this a picture isn't sent: a page of text is no place for it.
pub const IMAGE_AT_MOST: u64 = 8 * 1024 * 1024;

patterns! {
    COMMIT = new(r"^[0-9a-f]{7,64}$");
}

/// A file of a root, read.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Read {
    bytes: u64,
    content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Content {
    Text(String),
    Binary,
    Large,
}

impl Read {
    fn of(text: String, bytes: u64) -> Self {
        // A NUL among its first 8,000 characters, as JavaScript counts them.
        let mut counted = 0;
        let early = text.chars().take_while(|c| {
            counted += c.len_utf16();
            counted <= 8_000
        });
        let binary = early.into_iter().any(|c| c == '\0');
        let content = if binary {
            Content::Binary
        } else {
            Content::Text(text)
        };
        Self { bytes, content }
    }
}

/// The bytes of a file in a worktree as it is, never by a link out of it, and never of one swapped in as it is read; none
/// past `most`, with its size. None at all where it isn't a file there.
fn bytes_in(root: &Path, path: &str, most: u64) -> Option<(u64, Option<Vec<u8>>)> {
    let folder = real_path(root).ok()?;
    let mut file = opened_in(&root.join(path), &[folder])?;
    let size = file.metadata().ok()?.len();
    if size > most {
        return Some((size, None));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some((size, Some(bytes)))
}

/// A file of a root: from the worktree as it is, or as git has it at `commit`. None where it isn't a file there.
async fn read_in(git: &Git, root: &CodeRoot, path: &str, commit: Option<&str>) -> Option<Read> {
    let large = |bytes| Read {
        bytes,
        content: Content::Large,
    };
    let Some(commit) = commit else {
        let (folder, path) = (root.path.clone(), path.to_owned());
        let (size, bytes) = on_disk(move || bytes_in(&folder, &path, LARGE)).await??;
        return Some(match bytes {
            None => large(size),
            Some(bytes) => Read::of(String::from_utf8_lossy(&bytes).into_owned(), size),
        });
    };
    let object = format!("{commit}:{path}");
    let size = blob_size(git, &root.path, &object).await?;
    if size > LARGE {
        return Some(large(size));
    }
    let text = git.exactly(&root.path, ["cat-file", "blob", &object]).await;
    Some(Read::of(text.ok()?, size))
}

/// A blob's size, by what names it; none where it names no blob.
async fn blob_size(git: &Git, root: &Path, object: &str) -> Option<u64> {
    let kind = git.git(root, ["cat-file", "-t", object]).await.ok()?;
    if kind != "blob" {
        return None;
    }
    let size = git.git(root, ["cat-file", "-s", object]).await.ok()?;
    size.parse().ok()
}

/// A root and the path inside it, for a path as a place names it; none for one that climbs out, starts at the top, or names
/// no repository.
pub fn code_root_of<'a>(place: &'a CodeRoots, path: &str) -> Option<(&'a CodeRoot, String)> {
    let climbs = path.split('/').any(|part| part == "..");
    if path.is_empty() || is_absolute(path, cfg!(windows)) || climbs {
        return None;
    }
    if let [only] = place.roots.as_slice() {
        return Some((only, path.to_owned()));
    }
    let (slug, inside) = path.split_once('/')?;
    let root = place.roots.iter().find(|root| root.slug == slug)?;
    Some((root, inside.to_owned()))
}

/// A path as its place names it, where it is given whole, as a file an agent handed back is: from its repository's folder,
/// under the repository's name where there are several. Any other is as it was given.
pub fn named_in(place: &CodeRoots, path: &str) -> String {
    let windows = cfg!(windows);
    if !is_absolute(path, windows) {
        return path.to_owned();
    }
    let here = slashed(path, windows);
    for root in &place.roots {
        for folder in std::iter::once(&root.editor).chain(&root.seen) {
            let folder = format!("{}/", slashed(&folder.to_string_lossy(), windows));
            if let Some(within) = here.strip_prefix(&folder) {
                return match place.roots.len() {
                    1 => within.to_owned(),
                    _ => format!("{}/{within}", root.slug),
                };
            }
        }
    }
    path.to_owned()
}

fn gone(path: &str) -> ReadError {
    ReadError::not_found("file", path)
}

/// A file as FindCode named it, for the window to show: as it is now, or at a commit of its default branch, when a message
/// was said. Whole up to [`CODE_WHOLE`]; past it, the lines around `line`. Only text.
pub async fn read_code(
    git: &Git,
    place: &CodeRoots,
    path: &str,
    commit: Option<&str>,
    line: Option<i64>,
) -> Result<CodeText, ReadError> {
    let (root, inside) = code_root_of(place, path).ok_or_else(|| gone(path))?;
    if let Some(commit) = commit {
        // Only a commit the default branch has had: what it was when a message was said.
        let had = match &root.commit {
            Some(now) if COMMIT.test(commit) => {
                let args = ["merge-base", "--is-ancestor", commit, now];
                git.git(&root.path, args).await.is_ok()
            }
            _ => false,
        };
        if !had {
            return Err(gone(path));
        }
    }
    let read = read_in(git, root, &inside, commit.or(root.commit.as_deref())).await;
    let Some(Read {
        bytes,
        content: Content::Text(text),
    }) = read
    else {
        return Err(gone(path));
    };
    let total = lines_in(&text);
    let shown = |text: String, from: usize, cut| CodeText {
        path: path.to_owned(),
        text,
        from: i64::try_from(from).unwrap_or(i64::MAX),
        total: Float(total as f64),
        cut,
        ..Default::default()
    };
    if bytes <= CODE_WHOLE {
        return Ok(shown(text, 1, false));
    }
    let line = usize::try_from(line.unwrap_or(1)).unwrap_or(0);
    let last = (total + 1).saturating_sub(CODE_AROUND * 2);
    let from = line.saturating_sub(CODE_AROUND).min(last).max(1);
    let lines = text.split('\n').skip(from - 1).take(CODE_AROUND * 2);
    let around: Vec<&str> = lines.collect();
    Ok(shown(around.join("\n"), from, true))
}

/// The pictures a markdown file names beside it, by what their names end in.
fn image_type(path: &str) -> Option<&'static str> {
    let (_, kind) = path.rsplit_once('.')?;
    Some(match kind.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// A picture a markdown file names beside it: only an image by its name, and not past [`IMAGE_AT_MOST`]. A task's is as it
/// is now in its folder, only from inside the folders the agent works in (a link out of them is no picture); the
/// coordinator's is read at the commit of its default branch its documents are read at, from the repository's own objects.
pub async fn read_code_image(
    git: &Git,
    place: &CodeRoots,
    path: &str,
) -> Result<CodeText, ReadError> {
    let found = code_root_of(place, path).zip(image_type(path));
    let ((root, inside), kind) = found.ok_or_else(|| gone(path))?;
    let data = match &root.commit {
        Some(commit) if is_in_tree(&inside) => {
            let object = format!("{commit}:{inside}");
            match blob_size(git, &root.path, &object).await {
                Some(size) if size <= IMAGE_AT_MOST => {
                    git.blob_base64(&root.path, &object, None).await.ok()
                }
                _ => None,
            }
        }
        Some(_) => None,
        None => {
            let folder = root.path.clone();
            let read = on_disk(move || bytes_in(&folder, &inside, IMAGE_AT_MOST));
            let bytes = read.await.flatten().and_then(|(_, bytes)| bytes);
            bytes.map(|bytes| STANDARD.encode(bytes))
        }
    };
    Ok(CodeText {
        path: path.to_owned(),
        from: 1,
        image: Some(CodeTextImage {
            r#type: kind.to_owned(),
            data: data.ok_or_else(|| gone(path))?,
            ..Default::default()
        }),
        ..Default::default()
    })
}
