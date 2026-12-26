//! A picture of each version of an artifact's page or boards as it was drawn (`keepStill` in
//! apps/desktop/src/main/canvases/views.ts), kept once a version in the profile's `canvas-stills`, for its card.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use althar_web_view::CanvasPage;
use althar_window::shared::items::drawn;
use gpui_kit::{App, RenderImage, WeakEntity};
use image::codecs::jpeg::JpegEncoder;
use image::{ImageBuffer, Rgb, RgbImage, imageops};

/// How long after it is drawn its picture is taken: what plays as it opens has played.
const AFTER: Duration = Duration::from_millis(1_800);
/// How wide a picture is kept.
const WIDE: u32 = 640;
const QUALITY: u8 = 80;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Finds those kept already, off the window's thread.
pub fn set_up(profile: &Path, cx: &mut App) {
    let folder = FOLDER.get_or_init(|| profile.join("canvas-stills"));
    cx.background_executor()
        .spawn(async move {
            let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
            drawn::keeps(files.filter_map(|file| {
                let name = file.file_name().into_string().ok()?;
                Some(name.strip_suffix(".jpg")?.to_owned()).filter(|one| is_manifest(one))
            }));
        })
        .detach();
}

fn is_manifest(word: &str) -> bool {
    word.len() == 64 && (word.bytes()).all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The picture at an address of one (`althar-picture://still/<manifest>`): none where the address is another's, and no
/// bytes where none is kept.
pub fn at(address: &str) -> Option<Option<Vec<u8>>> {
    let (_, manifest) = address.split_once("://still/")?;
    let read = |folder: &PathBuf| std::fs::read(folder.join(format!("{manifest}.jpg"))).ok();
    Some(
        FOLDER
            .get()
            .filter(|_| is_manifest(manifest))
            .and_then(read),
    )
}

/// Keeps a picture of a version as `page` shows it, a moment after it is drawn, unless one is kept or it has gone.
pub fn keep(page: WeakEntity<CanvasPage>, manifest: String, cx: &mut App) {
    if drawn::is_kept(&manifest) || !is_manifest(&manifest) {
        return;
    }
    cx.spawn(async move |cx| {
        let Ok(load) = page.read_with(cx, |page, _| page.loads()) else {
            return;
        };
        cx.background_executor().timer(AFTER).await;
        // Loaded again meanwhile, it isn't what was drawn: the next load asks for its own.
        let read = page.read_with(cx, |page, cx| {
            let same = page.loads() == load;
            page.page().filter(|_| same)?.read(cx).picture()
        });
        let (Ok(Some(picture)), Some(folder)) = (read, FOLDER.get()) else {
            return;
        };
        cx.background_executor()
            .spawn(async move {
                if write(folder, &manifest, &picture).is_some() {
                    drawn::keeps([manifest]);
                }
            })
            .await;
    })
    .detach();
}

/// Written whole beside where it goes, then put there: one half written is never shown.
fn write(folder: &Path, manifest: &str, picture: &Arc<RenderImage>) -> Option<()> {
    let small = small(picture)?;
    std::fs::create_dir_all(folder).ok()?;
    let part = folder.join(format!("{manifest}.part"));
    let file = std::fs::File::create(&part).ok()?;
    JpegEncoder::new_with_quality(std::io::BufWriter::new(file), QUALITY)
        .encode_image(&small)
        .ok()?;
    std::fs::rename(part, folder.join(format!("{manifest}.jpg"))).ok()
}

/// The page's pixels, blue first, as a picture no wider than one is kept.
fn small(picture: &RenderImage) -> Option<RgbImage> {
    let (bytes, size) = (picture.as_bytes(0)?, picture.size(0));
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    let pixels = (bytes.as_chunks::<4>().0.iter()).flat_map(|pixel| [pixel[2], pixel[1], pixel[0]]);
    let whole: RgbImage = ImageBuffer::<Rgb<u8>, _>::from_raw(width, height, pixels.collect())?;
    if width <= WIDE {
        return Some(whole);
    }
    let tall = (u64::from(height) * u64::from(WIDE) / u64::from(width)).max(1) as u32;
    let filter = imageops::FilterType::Triangle;
    Some(imageops::resize(&whole, WIDE, tall, filter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_kept_small_in_its_own_colours_and_read_by_its_address_alone() {
        let folder = std::env::temp_dir().join(format!("althar-stills-{}", std::process::id()));
        let manifest = "0a".repeat(32);
        // Orange, blue first as the page is painted.
        let page = image::RgbaImage::from_pixel(1280, 800, image::Rgba([20, 120, 240, 255]));
        let picture = Arc::new(RenderImage::new(vec![image::Frame::new(page)]));
        write(&folder, &manifest, &picture).unwrap();
        let kept = std::fs::read(folder.join(format!("{manifest}.jpg"))).unwrap();
        let read = image::load_from_memory(&kept).unwrap().to_rgb8();
        assert_eq!(read.dimensions(), (640, 400));
        let [red, green, blue] = read.get_pixel(300, 200).0;
        assert!(red.abs_diff(240) < 6 && green.abs_diff(120) < 6 && blue.abs_diff(20) < 6);

        FOLDER.set(folder.clone()).unwrap();
        assert_eq!(
            at(&format!("althar-picture://still/{manifest}")),
            Some(Some(kept))
        );
        assert_eq!(at("althar-picture://still/../../secret"), Some(None));
        assert_eq!(at(&format!("althar-picture://shot/{manifest}")), None);
        let _ = std::fs::remove_dir_all(folder);
    }
}
