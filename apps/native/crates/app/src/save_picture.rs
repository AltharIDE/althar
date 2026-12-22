//! A picture in a thread saved on this computer (apps/desktop/src/main/places/savePicture.ts): its full-size original, read
//! by its address (`althar-picture://shot/<digest>`) as the window draws it. The save dialog opens in Downloads, on the
//! picture's own name with the extension its bytes say. The window names no path, and nothing but a picture is written.

use std::path::{Path, PathBuf};

use althar_shell::places::pictures::{Asked, Kind};
use althar_web::canvases::download_files::safe_name;
use althar_window::host::PictureKept;
use althar_words::words;
use futures_lite::AsyncReadExt as _;
use gpui_kit::AsyncApp;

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

/// The original's bytes; none where it can't be had.
pub(crate) async fn original(address: &str, cx: &AsyncApp) -> Option<Vec<u8>> {
    let client = cx.update(|cx| cx.http_client());
    let answered = client.get(address, Default::default(), false).await.ok()?;
    if !answered.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    answered.into_body().read_to_end(&mut bytes).await.ok()?;
    Some(bytes)
}

/// Where the person has it go; none where they call it off.
async fn chosen(name: &str, cx: &AsyncApp) -> Option<PathBuf> {
    let folder = althar_shell::system::open::downloads();
    #[cfg(feature = "test-hooks")]
    if let Some(into) = crate::hooks::saved_into(&folder.join(name)) {
        return Some(into.join(name));
    }
    let asked = cx.update(|cx| cx.prompt_for_new_path(&folder, Some(name)));
    asked.await.ok()?.ok()?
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

pub async fn save(address: String, name: String, cx: AsyncApp) -> PictureKept {
    let said = &words().main.app.save_picture;
    // The whole picture, by Althar's own address for it: never a smaller copy, nor anywhere else.
    if !Asked::of(&address).is_some_and(|asked| !asked.smaller) {
        return PictureKept::Failed(said.cannot.to_owned());
    }
    let read = original(&address, &cx).await;
    let Some((kind, bytes)) = read.and_then(|bytes| Some((Kind::of(&bytes)?, bytes))) else {
        return PictureKept::Failed(said.not_found.to_owned());
    };
    let Some(to) = chosen(&file_name(&name, kind), &cx).await else {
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
