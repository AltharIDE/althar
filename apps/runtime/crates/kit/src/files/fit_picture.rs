//! A picture made to fit what a code host takes (packages/runtime/src/kit/files/fitPicture.ts): the original stays as it is,
//! and only the copy sent is changed. It decodes and draws the picture: never on a thread that answers.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder as _, ImageReader, Limits, Rgba, RgbaImage};

/// How wide or high it may be, at most, tried in turn until it is small enough.
const WIDTHS: [u32; 9] = [2560, 1920, 1280, 800, 400, 160, 64, 16, 1];

const QUALITY: u8 = 80;

/// The most memory decoding one may take: a small file can name a picture of any size.
const MOST_MEMORY: u64 = 512 * 1024 * 1024;

/// As a person sees it, its orientation applied: of an animation, its first frame, preferable to losing the picture whole.
fn read(bytes: &[u8]) -> image::ImageResult<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// On white, as a JPEG has no way to say see-through.
fn on_white(picture: &RgbaImage) -> DynamicImage {
    let mut drawn = RgbaImage::from_pixel(picture.width(), picture.height(), Rgba([255; 4]));
    image::imageops::overlay(&mut drawn, picture, 0, 0);
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(drawn).to_rgb8())
}

/// The picture as a JPEG of fewer than `limit` bytes, as large as that lets it be: none where no size is small enough.
pub fn fit_picture(bytes: &[u8], limit: usize) -> image::ImageResult<Option<Vec<u8>>> {
    let picture = read(bytes)?;
    for width in WIDTHS {
        let fits = picture.width() <= width && picture.height() <= width;
        let sized = match fits {
            true => picture.to_rgba8(),
            false => picture
                .resize(width, width, FilterType::Lanczos3)
                .to_rgba8(),
        };
        let mut fitted = Vec::new();
        on_white(&sized).write_with_encoder(JpegEncoder::new_with_quality(&mut fitted, QUALITY))?;
        if fitted.len() < limit {
            return Ok(Some(fitted));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use image::ImageFormat;

    use super::*;

    #[test]
    fn a_picture_is_made_smaller_until_it_fits_and_see_through_is_white() {
        let noise = |x: u32, y: u32| {
            let seed = x.wrapping_mul(7919) ^ y.wrapping_mul(104_729);
            Rgba([(seed >> 3) as u8, (seed >> 5) as u8, (seed >> 7) as u8, 255])
        };
        let mut large = RgbaImage::from_fn(900, 300, noise);
        large.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        let mut png = Vec::new();
        large
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let limit = 60_000;
        assert!(png.len() > limit);
        let fitted = fit_picture(&png, limit).unwrap().unwrap();
        assert!(fitted.len() < limit);
        let read = image::load_from_memory(&fitted).unwrap();
        // Its shape is kept, to the nearest pixel.
        assert_eq!((read.width(), read.height()), (400, 133));
        assert_eq!(fit_picture(&png, 10).unwrap(), None);
        assert!(fit_picture(b"no picture", limit).is_err());
        let clear = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0]));
        assert_eq!(on_white(&clear).to_rgb8().get_pixel(3, 3).0, [255; 3]);
    }
}
