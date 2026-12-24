//! A picture that stands still, larger than an icon, as a browser keeps one: its bytes as they came, and one copy of it no larger than it
//! is drawn.
//!
//! A screenshot of 3000 by 3000 is 36 MB decoded, and as much again in the atlas, however small it is shown. It is decoded
//! off the window's thread once it is first in sight, scaled to the size it is drawn at, and let go whole.

use crate::{App, Bounds, DevicePixels, EntityId, Pixels, Size, Task, Window, WindowId, size};
use anyhow::{Context as _, Result};
use futures::{FutureExt as _, future::Shared};
use image::{
    DynamicImage, Frame, ImageDecoder as _, ImageFormat, ImageReader, RgbaImage,
    metadata::Orientation,
};
use parking_lot::Mutex;
use std::{collections::HashMap, io::Cursor, sync::Arc};

/// Pictures of more pixels than this are kept so: 256 KB decoded. A smaller one is decoded as it is read, and kept: it is
/// hardly drawn so much smaller that some of its pixels are passed over, as a window's picture in a thumbnail is.
const LARGE: u64 = 256 * 256;

/// The most a picture may take decoded, in bytes: its header says how large it is before a byte of it is read, so one that
/// claims more than there is would end the app rather than be shown.
pub(crate) const MOST: u64 = 1 << 30;

/// Whether a picture is as small as may be decoded, by what its header says.
pub(crate) fn may_be_decoded(bytes: &[u8], format: ImageFormat) -> Result<()> {
    let decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder()?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    // As it is read, and as it is drawn, four bytes a pixel.
    let most = decoder.total_bytes().max(pixels.saturating_mul(4));
    anyhow::ensure!(
        most <= MOST,
        "a picture of {width} by {height} is too large to decode"
    );
    Ok(())
}

pub(crate) struct FittedImage {
    bytes: Arc<[u8]>,
    format: ImageFormat,
    /// As large as it is, the way up it is drawn.
    size: Size<DevicePixels>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    copy: Option<Arc<Frame>>,
    /// How many copies there were before this one: what tells its tile in the atlas from the last one's.
    count: usize,
    making: Option<Shared<Task<()>>>,
    /// It can't be decoded: it isn't tried again.
    broken: bool,
    /// Who draws a view again when the copy it waits for is made: one for each view that shows it.
    wakes: HashMap<(WindowId, EntityId), Task<()>>,
}

impl FittedImage {
    /// The picture of these bytes, or `None` where it is small enough to be kept whole.
    pub(crate) fn new(bytes: &[u8], format: ImageFormat) -> Result<Option<Arc<Self>>> {
        let mut decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder()?;
        let (width, height) = decoder.dimensions();
        if u64::from(width) * u64::from(height) <= LARGE {
            return Ok(None);
        }
        let turned = matches!(
            decoder.orientation()?,
            Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH
        );
        let (width, height) = if turned {
            (height, width)
        } else {
            (width, height)
        };
        Ok(Some(Arc::new(Self {
            bytes: Arc::from(bytes),
            format,
            size: size(width.into(), height.into()),
            state: Mutex::default(),
        })))
    }

    pub(crate) fn size(&self) -> Size<DevicePixels> {
        self.size
    }

    /// The copy there is, and how many there were before it.
    pub(crate) fn copy(&self) -> Option<(Arc<Frame>, usize)> {
        let state = self.state.lock();
        state.copy.clone().map(|copy| (copy, state.count))
    }

    /// All of it, decoded for this alone.
    pub(crate) fn whole(&self) -> Option<Vec<u8>> {
        let frame = made(&self.bytes, self.format, self.size).ok()?;
        Some(frame.into_buffer().into_raw())
    }

    /// Sees to a copy as large as it is about to be drawn in the current view, all of it in `bounds`, and has that view
    /// drawn again once it is there. Whether there is one to draw meanwhile.
    pub(crate) fn fit(
        self: &Arc<Self>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let wanted = self.wanted(bounds.size, window.scale_factor());
        let mut state = self.state.lock();
        let suits = state.copy.as_ref().is_some_and(|copy| {
            let (width, _) = copy.buffer().dimensions();
            suits(width as f32, wanted.width.0 as f32)
        });
        if suits || state.broken {
            return state.copy.is_some();
        }
        let making = match &state.making {
            Some(making) => making.clone(),
            None => {
                let (bytes, format) = (self.bytes.clone(), self.format);
                let this = Arc::downgrade(self);
                let task = cx.background_executor().spawn(async move {
                    let made = made(&bytes, format, wanted);
                    let Some(this) = this.upgrade() else { return };
                    let mut state = this.state.lock();
                    state.making = None;
                    match made {
                        Ok(copy) => {
                            state.count =
                                state.count.wrapping_add(usize::from(state.copy.is_some()));
                            state.copy = Some(Arc::new(copy));
                        }
                        Err(error) => {
                            log::error!("an image that can't be decoded: {error}");
                            state.broken = true;
                        }
                    }
                });
                let making = task.shared();
                state.making = Some(making.clone());
                making
            }
        };
        let view = window.current_view();
        let key = (window.window_handle().window_id(), view);
        let task = window.spawn(cx, async move |cx| {
            making.await;
            cx.update(|_, cx| cx.notify(view)).ok();
        });
        state.wakes.insert(key, task);
        state.copy.is_some()
    }

    /// How large a copy is wanted for one drawn `drawn` large: its own shape, and no more than it is.
    fn wanted(&self, drawn: Size<Pixels>, scale_factor: f32) -> Size<DevicePixels> {
        let (width, height) = (self.size.width.0 as f32, self.size.height.0 as f32);
        let share =
            (f32::from(drawn.width) / width).max(f32::from(drawn.height) / height) * scale_factor;
        let side = |side: f32| DevicePixels((side * share.min(1.)).ceil().max(1.) as i32);
        size(side(width), side(height))
    }
}

/// Whether a copy this wide does where one of `wanted` is: not one smaller, but for what a box is as it is moved to, nor
/// one of more than four times the pixels.
fn suits(width: f32, wanted: f32) -> bool {
    width >= wanted * 0.95 && width <= wanted * 2.
}

/// It decoded, upright, and scaled to `size`, blue first as GPUI draws.
fn made(bytes: &[u8], format: ImageFormat, size: Size<DevicePixels>) -> Result<Frame> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .context("creating image decoder")?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder).context("decoding image")?;
    image.apply_orientation(orientation);
    let mut pixels = image.into_rgba8();
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    if pixels.dimensions() != (width, height) {
        pixels = scaled(pixels, width, height);
    }
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Ok(Frame::new(pixels))
}

/// Each pixel the mean of those it covers, by how much of them shows: what is clear has no colour to give.
fn scaled(mut pixels: RgbaImage, width: u32, height: u32) -> RgbaImage {
    let clear = pixels.pixels().any(|pixel| pixel[3] != 255);
    if clear {
        for pixel in pixels.pixels_mut() {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }
    let mut scaled = image::imageops::resize(
        &pixels,
        width,
        height,
        image::imageops::FilterType::Triangle,
    );
    if clear {
        for pixel in scaled.pixels_mut().filter(|pixel| pixel[3] != 0) {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    scaled
}

/// A PNG of a few bytes whose header says it is 60,000 pixels a side: 14 GB decoded.
#[cfg(test)]
pub(crate) fn vast_png() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        let said = [kind, data].concat();
        let crc = said.iter().fold(u32::MAX, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| match crc & 1 {
                1 => (crc >> 1) ^ 0xedb8_8320,
                _ => crc >> 1,
            })
        });
        png.extend((data.len() as u32).to_be_bytes());
        png.extend(said);
        png.extend((!crc).to_be_bytes());
    };
    let side = 60_000u32.to_be_bytes();
    chunk(b"IHDR", &[&side[..], &side, &[8, 6, 0, 0, 0]].concat());
    chunk(b"IDAT", &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]);
    chunk(b"IEND", &[]);
    png
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, RenderImage,
        Styled as _, TestAppContext, div, img, px,
    };
    use image::{ImageBuffer, Rgba};

    /// Left half red, right half blue.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let image = ImageBuffer::from_fn(width, height, |x, _| match x < width / 2 {
            true => Rgba([255, 0, 0, 255]),
            false => Rgba([0, 0, 255, 255]),
        });
        DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    struct Shows {
        image: Arc<RenderImage>,
        left: Pixels,
        width: Pixels,
    }

    impl Render for Shows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let image = img(self.image.clone()).absolute().top_0();
            div()
                .size_full()
                .relative()
                .child(image.left(self.left).w(self.width))
        }
    }

    /// It is decoded once it is in sight, at the size it is drawn at the window's scale, and again as it is drawn larger;
    /// the atlas has the copy alone.
    #[gpui::test]
    fn a_large_one_holds_a_copy_as_large_as_it_is_drawn(cx: &mut TestAppContext) {
        let image = Arc::new(RenderImage::read(&png(2000, 1000)).unwrap());
        assert_eq!(image.size(0), size(DevicePixels(2000), DevicePixels(1000)));
        let shows = image.clone();
        let window = cx.add_window(move |_, _| Shows {
            image: shows,
            left: px(-3000.),
            width: px(200.),
        });
        cx.run_until_parked();
        let copy = || {
            let (copy, count) = image.held()?;
            Some((copy.buffer().dimensions(), count))
        };
        assert_eq!(copy(), None, "nothing is decoded out of sight");
        let scale = cx
            .update_window(window.into(), |_, window, _| window.scale_factor())
            .unwrap();
        let wide = |width: f32| {
            let side = |side: f32| (side * scale).ceil() as u32;
            (side(width), side(width / 2.))
        };
        let put = |left: f32, width: f32, cx: &mut TestAppContext| {
            window
                .update(cx, |shows, _, cx| {
                    (shows.left, shows.width) = (px(left), px(width));
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
        };
        let drawn = |cx: &mut TestAppContext| -> Vec<usize> {
            let id = image.id;
            cx.update_window(window.into(), |_, window, _| {
                (0..9)
                    .filter(|at| window.has_image_frame_atlas_entry(id, *at))
                    .collect()
            })
            .unwrap()
        };
        put(0., 200., cx);
        assert_eq!((copy(), drawn(cx)), (Some((wide(200.), 0)), vec![0]));
        // A little larger or smaller, the copy does; much, another is made, and never one larger than it is.
        put(0., 205., cx);
        put(0., 120., cx);
        assert_eq!(copy(), Some((wide(200.), 0)));
        put(0., 600., cx);
        assert_eq!((copy(), drawn(cx)), (Some((wide(600.), 1)), vec![1]));
        put(0., 4000., cx);
        assert_eq!(copy(), Some(((2000, 1000), 2)));
        put(0., 100., cx);
        assert_eq!(copy(), Some((wide(100.), 3)));
        let (copy, _) = image.held().unwrap();
        assert_eq!(
            copy.buffer().get_pixel(5, 5).0,
            [0, 0, 255, 255],
            "red, blue first"
        );
        // What asks for its bytes has them all.
        assert_eq!(image.as_bytes(0).unwrap().len(), 2000 * 1000 * 4);
    }

    #[test]
    fn a_small_one_is_kept_whole_and_a_broken_one_is_an_error() {
        assert!(
            FittedImage::new(&png(256, 256), ImageFormat::Png)
                .unwrap()
                .is_none()
        );
        assert!(
            FittedImage::new(&png(257, 256), ImageFormat::Png)
                .unwrap()
                .is_some()
        );
        assert!(RenderImage::read(b"not a picture").is_err());
    }

    /// What is clear gives no colour to what it is scaled with.
    #[test]
    fn one_that_says_it_is_larger_than_can_be_held_is_an_error_before_it_is_read() {
        let refused = |bytes: &[u8], format| match crate::platform::decode_image(bytes, format) {
            Ok(_) => panic!("it was taken"),
            Err(error) => error.to_string(),
        };
        let said = refused(&vast_png(), ImageFormat::Png);
        assert!(said.contains("60000 by 60000"), "{said}");
        // A GIF of one pixel on a screen as large as a GIF may say it has.
        let mut gif = b"GIF89a\xff\xff\xff\xff\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        gif.extend(b",\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;");
        let said = refused(&gif, ImageFormat::Gif);
        assert!(said.contains("65535 by 65535"), "{said}");
        // One that says a frame of its is as large.
        let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        gif.extend(b",\0\0\0\0\xff\xff\xff\xff\0\x02\x02D\x01\0;");
        assert!(crate::platform::decode_image(&gif, ImageFormat::Gif).is_err());
    }

    #[test]
    fn a_clear_pixel_has_no_colour() {
        let pixels = ImageBuffer::from_fn(8, 8, |x, _| match x % 2 {
            0 => Rgba([200, 100, 50, 255]),
            _ => Rgba([0, 255, 0, 0]),
        });
        for pixel in scaled(pixels, 2, 2).pixels() {
            let [red, green, blue, alpha] = pixel.0;
            assert!(
                (198..=202).contains(&red) && (98..=102).contains(&green),
                "{pixel:?}"
            );
            assert!(
                (47..=53).contains(&blue) && (90..=165).contains(&alpha),
                "{pixel:?}"
            );
        }
    }
}
