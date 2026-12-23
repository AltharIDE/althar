//! A picture in a thread saved on this computer (apps/desktop/src/main/places/savePicture.ts): its full-size original, read
//! by its address (`althar-picture://shot/<digest>`) as the window draws it. The save dialog opens in Downloads, on the
//! picture's own name with the extension its bytes say. The window names no path, and nothing but a picture is written.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_shell::places::pictures::{Asked, Kind};
use althar_web::canvases::download_files::safe_name;
use althar_window::host::PictureKept;
use althar_words::words;
use base64::Engine as _;
use futures_lite::AsyncReadExt as _;
use gpui_kit::AsyncApp;
use gpui_kit::http_client::HttpClient;

use crate::pages::{kind_of, save_as};

fn extension_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Png => "png",
        Kind::Jpeg => "jpg",
        Kind::Gif => "gif",
        Kind::Webp => "webp",
    }
}

/// What a picture is saved as: its name without an extension of a picture's, made safe for any system's files, and the
/// extension its bytes say.
fn file_name(name: &str, kind: Kind) -> String {
    let name = name.trim();
    let bare = name.rsplit_once('.').filter(|(_, extension)| {
        ["png", "jpg", "jpeg", "gif", "webp"]
            .iter()
            .any(|one| one.eq_ignore_ascii_case(extension))
    });
    let bare = bare.map_or(name, |(bare, _)| bare);
    let named = if bare.is_empty() {
        words().main.app.save_picture.name
    } else {
        bare
    };
    format!("{}.{}", safe_name(named), extension_of(kind))
}

/// The most a picture may take, its own bytes given in its address.
const LARGEST: usize = 64 * 1024 * 1024;

/// The bytes a data address of a picture's type gives; none for anything else.
fn given(address: &str) -> Option<Vec<u8>> {
    let (kind, bytes) = address
        .strip_prefix("data:image/")?
        .split_once(";base64,")?;
    if !["png", "jpeg", "gif", "webp"].contains(&kind) || address.len() > LARGEST / 3 * 4 + 64 {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(bytes).ok()
}

/// The original's bytes, by the client its window draws it with; none where it can't be had.
pub(crate) async fn original(address: &str, client: Arc<dyn HttpClient>) -> Option<Vec<u8>> {
    let answered = client.get(address, Default::default(), false).await.ok()?;
    if !answered.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    answered.into_body().read_to_end(&mut bytes).await.ok()?;
    Some(bytes)
}

/// Where the person has it go; none where they call it off.
async fn chosen(name: &str, kind: Kind, cx: &AsyncApp) -> Option<PathBuf> {
    let extension = extension_of(kind);
    let called = words()
        .main
        .app
        .save_picture
        .kind(&extension.to_uppercase());
    let folder = althar_shell::system::open::downloads();
    save_as(&folder, name, kind_of(called, extension), cx).await
}

/// Written aside in the same folder, then moved into place whole: the name chosen never holds half a picture, and a failed
/// write leaves a picture already there as it was.
fn write(bytes: &[u8], to: &Path) -> std::io::Result<()> {
    let folder = to.parent().unwrap_or(Path::new("."));
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let aside = folder.join(format!(".{name}.{}", althar_client::command_id()));
    let written = std::fs::write(&aside, bytes).and_then(|()| std::fs::rename(&aside, to));
    if written.is_err() {
        let _ = std::fs::remove_file(&aside);
    }
    written
}

pub async fn save(
    address: String,
    name: String,
    client: Arc<dyn HttpClient>,
    cx: AsyncApp,
) -> PictureKept {
    let said = &words().main.app.save_picture;
    // The whole picture, by Althar's own address for it or as its own bytes: never a smaller copy, nor anywhere else.
    let read = match Asked::of(&address) {
        Some(asked) if !asked.smaller => original(&address, client).await,
        Some(_) => return PictureKept::Failed(said.cannot.to_owned()),
        None => match cx
            .background_executor()
            .spawn(async move { given(&address) })
            .await
        {
            Some(bytes) => Some(bytes),
            None => return PictureKept::Failed(said.cannot.to_owned()),
        },
    };
    let Some((kind, bytes)) = read.and_then(|bytes| Some((Kind::of(&bytes)?, bytes))) else {
        return PictureKept::Failed(said.not_found.to_owned());
    };
    let Some(to) = chosen(&file_name(&name, kind), kind, &cx).await else {
        return PictureKept::Cancelled;
    };
    let writing = cx
        .background_executor()
        .spawn(async move { write(&bytes, &to) });
    match writing.await {
        Ok(()) => PictureKept::Kept,
        Err(_) => PictureKept::Failed(said.failed.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_named_as_the_picture_with_the_extension_its_bytes_say() {
        assert_eq!(file_name("refunds.png", Kind::Png), "refunds.png");
        assert_eq!(file_name("Before.JPEG", Kind::Webp), "Before.webp");
        assert_eq!(file_name("v1.2 report", Kind::Jpeg), "v1.2 report.jpg");
        assert_eq!(file_name(" ", Kind::Gif), "Picture.gif");
    }

    #[test]
    fn a_picture_given_as_its_own_bytes_is_read_and_nothing_else_is() {
        assert_eq!(
            given("data:image/png;base64,aGVsbG8="),
            Some(b"hello".to_vec())
        );
        assert_eq!(given("data:image/svg+xml;base64,aGVsbG8="), None);
        assert_eq!(given("data:text/html;base64,aGVsbG8="), None);
        assert_eq!(given("https://althar.ai/one.png"), None);
    }

    #[test]
    fn is_written_whole_over_what_was_there() {
        let folder = std::env::temp_dir().join(format!("althar-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let to = folder.join("one.png");
        std::fs::write(&to, "before").unwrap();
        write(b"after", &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"after");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
