use crate::{
    App, Bounds, DevicePixels, Pixels, Point, Result, SharedString, Size, Window,
    animated_image::AnimatedImage, decode_image, fitted_image::FittedImage, size,
};
use smallvec::SmallVec;

use image::{Delay, Frame};
use std::{
    borrow::Cow,
    fmt,
    hash::Hash,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};

/// A source of assets for this app to use.
pub trait AssetSource: 'static + Send + Sync {
    /// Load the given asset from the source path.
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>>;

    /// List the assets at the given path.
    fn list(&self, path: &str) -> Result<Vec<SharedString>>;
}

impl AssetSource for () {
    fn load(&self, _path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// A unique identifier for the image cache
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ImageId(pub usize);

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
#[expect(missing_docs)]
pub struct RenderImageParams {
    pub image_id: ImageId,
    pub frame_index: usize,
}

/// A cached and processed image, in BGRA format
pub struct RenderImage {
    /// The ID associated with this image
    pub id: ImageId,
    /// The scale factor of this image on render.
    pub(crate) scale_factor: f32,
    data: SmallVec<[Frame; 1]>,
    /// One whose pixels aren't in `data`, but made from its bytes as they are drawn.
    source: Option<Source>,
    /// It at half its size, to be drawn small ([`Self::nearest`]).
    half: OnceLock<Option<Arc<RenderImage>>>,
}

enum Source {
    /// One that moves.
    Animated(Arc<AnimatedImage>),
    /// A large one that stands still.
    Fitted(Arc<FittedImage>),
}

impl PartialEq for RenderImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for RenderImage {}

impl RenderImage {
    /// Create a new image from the given data.
    pub fn new(data: impl Into<SmallVec<[Frame; 1]>>) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        Self {
            id: ImageId(NEXT_ID.fetch_add(1, SeqCst)),
            scale_factor: 1.0,
            data: data.into(),
            source: None,
            half: OnceLock::new(),
        }
    }

    pub(crate) fn animated(image: Arc<AnimatedImage>) -> Self {
        Self {
            source: Some(Source::Animated(image)),
            ..Self::new(SmallVec::new())
        }
    }

    pub(crate) fn fitted(image: Arc<FittedImage>) -> Self {
        Self {
            source: Some(Source::Fitted(image)),
            ..Self::new(SmallVec::new())
        }
    }

    /// Whether its pixels are made as they are drawn: the frame it stands at, or a copy of the size it is drawn at.
    pub(crate) fn is_made(&self) -> bool {
        self.source.is_some()
    }

    pub(crate) fn is_animated(&self) -> bool {
        matches!(self.source, Some(Source::Animated(_)))
    }

    /// The pixels made of it, and how many were made before them; none yet of one that hasn't been drawn.
    pub(crate) fn held(&self) -> Option<(Arc<Frame>, usize)> {
        match self.source.as_ref()? {
            Source::Animated(image) => Some(image.shown()),
            Source::Fitted(image) => image.copy(),
        }
    }

    /// Reads a picture in pixels, of any format GPUI reads: one that moves decodes its frames as it shows them, and a large
    /// one a copy as large as it is drawn. Not for the thread that draws.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        decode_image(bytes, image::guess_format(bytes)?)
    }

    /// Readies it to be painted with [`Window::paint_image`], all of it in `bounds`: one that moves goes on to the frame due
    /// now, and a large one is decoded at the size it is drawn; its view is drawn again once there is more to show. Returns
    /// whether there is anything to paint: of these, there isn't out of sight, where they are neither decoded nor held for
    /// it, nor until a large one is first decoded.
    pub fn play(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> bool {
        let Some(source) = &self.source else {
            return true;
        };
        let viewport = Bounds::new(Point::default(), window.viewport_size());
        let sight = window.content_mask().bounds.intersect(&viewport);
        if bounds.intersect(&sight).is_empty() {
            return false;
        }
        match source {
            Source::Animated(image) if cx.reduce_motion() => image.stay(),
            Source::Animated(image) => image.play(window, cx),
            Source::Fitted(image) => return image.fit(bounds, window, cx),
        }
        true
    }

    /// It halved as often as brings it nearest to `drawn`, the pixels it is drawn over: `None` for itself. Drawn at under
    /// half its size, a picture read at four texels to a pixel leaves out most of what is there: letters lose their stems.
    /// Chromium reads one from its nearest mip level, and so does this. Each half is made as it is first asked for.
    pub(crate) fn nearest(&self, drawn: Size<f32>) -> Option<Arc<RenderImage>> {
        if self.source.is_some() || self.data.len() != 1 {
            return None;
        }
        let whole = self.size(0).map(|side| i32::from(side) as f32);
        let times = (whole.width / drawn.width).min(whole.height / drawn.height);
        if times < std::f32::consts::SQRT_2 || !times.is_finite() {
            return None;
        }
        let half = (self.half.get_or_init(|| self.halved())).clone()?;
        Some(half.nearest(drawn).unwrap_or(half))
    }

    /// The halves made of it so far, the largest first.
    pub(crate) fn halves(&self) -> Vec<Arc<RenderImage>> {
        let next = |image: &RenderImage| image.half.get().cloned().flatten();
        std::iter::successors(next(self), |half| next(half)).collect()
    }

    /// It at half its size, each pixel the average of the four it is made of, a clear one's colour left out.
    fn halved(&self) -> Option<Arc<RenderImage>> {
        let whole = self.data.first()?.buffer();
        let (wide, tall) = (whole.width() / 2, whole.height() / 2);
        if wide == 0 || tall == 0 {
            return None;
        }
        let row = whole.width() as usize * 4;
        let bytes = whole.as_raw();
        let mut half = Vec::with_capacity(wide as usize * tall as usize * 4);
        for lines in bytes.chunks_exact(row * 2).take(tall as usize) {
            let (over, under) = lines.split_at(row);
            for (over, under) in over.chunks_exact(8).zip(under.chunks_exact(8)) {
                let four = [&over[..4], &over[4..], &under[..4], &under[4..]];
                let opaque: u32 = four.iter().map(|texel| u32::from(texel[3])).sum();
                let colour = |channel: usize| {
                    let sum: u32 = (four.iter())
                        .map(|texel| u32::from(texel[channel]) * u32::from(texel[3]))
                        .sum();
                    ((sum + opaque / 2) / opaque.max(1)) as u8
                };
                half.extend([colour(0), colour(1), colour(2), ((opaque + 2) / 4) as u8]);
            }
        }
        let half = image::RgbaImage::from_raw(wide, tall, half)?;
        Some(Arc::new(Self {
            scale_factor: self.scale_factor / 2.,
            ..Self::new(SmallVec::from_elem(Frame::new(half), 1))
        }))
    }

    /// Convert this image into a byte slice. One that moves has the frame it stands at, whichever is asked for, and a large
    /// one is decoded for it, on the thread that asks.
    pub fn as_bytes(&self, frame_index: usize) -> Option<Cow<'_, [u8]>> {
        match &self.source {
            Some(Source::Animated(image)) => {
                Some(Cow::Owned(image.shown().0.buffer().as_raw().clone()))
            }
            Some(Source::Fitted(image)) => image.whole().map(Cow::Owned),
            None => self
                .data
                .get(frame_index)
                .map(|frame| Cow::Borrowed(frame.buffer().as_raw().as_slice())),
        }
    }

    /// Get the size of this image, in pixels.
    pub fn size(&self, frame_index: usize) -> Size<DevicePixels> {
        match &self.source {
            Some(Source::Animated(image)) => return image.size(),
            Some(Source::Fitted(image)) => return image.size(),
            None => {}
        }
        self.data
            .get(frame_index)
            .map(|frame| {
                let (width, height) = frame.buffer().dimensions();
                size(width.into(), height.into())
            })
            .unwrap_or_default()
    }

    /// Get the size of this image, in pixels for display, adjusted for the scale factor.
    pub(crate) fn render_size(&self, frame_index: usize) -> Size<Pixels> {
        self.size(frame_index)
            .map(|v| (v.0 as f32 / self.scale_factor).into())
    }

    /// Get the delay of this frame from the previous
    pub fn delay(&self, frame_index: usize) -> Delay {
        if let Some(Source::Animated(image)) = &self.source {
            return image.shown().0.delay();
        }
        self.data
            .get(frame_index)
            .map(|frame| frame.delay())
            .unwrap_or(Delay::from_numer_denom_ms(100, 1))
    }

    /// Get the number of frames for this image: one, for one that moves, whose frames aren't kept.
    pub fn frame_count(&self) -> usize {
        match self.source {
            Some(_) => 1,
            None => self.data.len(),
        }
    }
}

impl fmt::Debug for RenderImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageData")
            .field("id", &self.id)
            .field("size", &self.size(0))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smallvec::SmallVec;

    /// Drawn small, a picture is read from the half nearest its size, whose pixels are what they are made of together.
    #[test]
    fn a_picture_drawn_small_is_read_from_a_half() {
        // Black and white by columns, and a clear corner whose colour doesn't count.
        let mut whole = image::RgbaImage::from_fn(16, 8, |x, _| {
            image::Rgba(if x % 2 == 0 { [0, 0, 0, 255] } else { [255; 4] })
        });
        whole.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        let image = RenderImage::new(SmallVec::from_elem(Frame::new(whole), 1));
        let drawn = |width: f32| {
            image
                .nearest(size(width, width / 2.))
                .map(|half| half.size(0).width.0)
        };
        assert_eq!(
            [16., 12., 8., 6., 4., 1.].map(drawn),
            [None, None, Some(8), Some(8), Some(4), Some(2)]
        );
        let half = image.nearest(size(8., 4.)).unwrap();
        let bytes = half.as_bytes(0).unwrap();
        assert_eq!(bytes[4..8], [128, 128, 128, 255]);
        assert_eq!(bytes[..4], [170, 170, 170, 191]);
        assert_eq!(image.halves().len(), 3);
    }

    #[test]
    fn empty_render_image_does_not_panic() {
        let image = RenderImage::new(SmallVec::new());
        assert_eq!(image.frame_count(), 0);
        assert_eq!(image.size(0), Size::default());
        assert_eq!(image.as_bytes(0), None);
        assert_eq!(image.render_size(0), Size::default());
        assert_eq!(image.delay(0), Delay::from_numer_denom_ms(100, 1));
        let _ = format!("{image:?}");
    }
}
