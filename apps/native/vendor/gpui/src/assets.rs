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
        Arc,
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
