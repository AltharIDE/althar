//! A background's gradients, painted under what the element holds and over its colour: worked out once for a box's
//! size ([`layers::pixels`]) and kept as a picture, for as long as something draws it.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

use gpui_kit::{
    App, Bounds, Corners, Element, ElementId, Global, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, RenderImage, Style, Window, point, px,
};

use crate::foundations::kept::{Pictures, most};

use super::{
    Len,
    value::layers::{self, Layer},
};

/// The layers of a box, laid in its padding box and painted to the edge of its border.
pub struct Layers {
    pub layers: Vec<Layer>,
    pub masks: Vec<Layer>,
    /// Its border's widths: top, right, bottom, left.
    pub border: [f32; 4],
    /// Its corners: top left, top right, bottom right, bottom left.
    pub radius: [Option<Len>; 4],
    pub em: f32,
}

/// The pictures worked out so far, by what they are and their box's size in device pixels, each with where in its box it
/// starts: what is clear round it isn't kept.
#[derive(Default)]
struct Drawn(Pictures<(u64, u32, u32), (u32, u32)>);

impl Global for Drawn {}

/// The picture for `key` and where it starts, kept or worked out now: all of it, or as `cut`, only what shows.
fn drawn(
    key: (u64, u32, u32),
    cut: bool,
    work: impl FnOnce() -> Vec<u8>,
    window: &Window,
    cx: &mut App,
) -> Option<(Arc<RenderImage>, (u32, u32))> {
    let kept = &mut cx.default_global::<Drawn>().0;
    if let Some(found) = kept.drawn_with(&key) {
        return Some(found);
    }
    let (_, width, height) = key;
    let whole = image::RgbaImage::from_raw(width, height, work())?;
    let (buffer, start) = match cut {
        true => shown(whole),
        false => (whole, (0, 0)),
    };
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
    kept.keep_with(key, image.clone(), start, most(window));
    Some((image, start))
}

/// The part of a picture that isn't clear, and where in it that starts: a line at the head of a tall box is a line. Of one
/// all clear, a pixel.
fn shown(whole: image::RgbaImage) -> (image::RgbaImage, (u32, u32)) {
    let (width, height) = whole.dimensions();
    let (mut left, mut right, mut top, mut bottom) = (width, 0, height, 0);
    for (y, row) in (0..).zip(whole.as_raw().chunks_exact(4 * width as usize)) {
        let shows = |pixel: &[u8; 4]| pixel[3] != 0;
        let (pixels, _) = row.as_chunks::<4>();
        if let Some(first) = pixels.iter().position(shows) {
            let last = pixels.iter().rposition(shows).unwrap_or(first);
            (left, right) = (left.min(first as u32), right.max(last as u32 + 1));
            (top, bottom) = (top.min(y), y + 1);
        }
    }
    if right == 0 {
        (left, right, top, bottom) = (0, 1, 0, 1);
    }
    if (right - left, bottom - top) == (width, height) {
        return (whole, (0, 0));
    }
    let part = image::imageops::crop_imm(&whole, left, top, right - left, bottom - top);
    (part.to_image(), (left, top))
}

/// How many pictures are kept.
#[cfg(all(test, feature = "test-support"))]
pub(super) fn kept(cx: &mut App) -> usize {
    cx.default_global::<Drawn>().0.len()
}

impl Element for Layers {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            position: gpui_kit::Position::Absolute,
            ..Style::default()
        };
        style.inset = gpui_kit::Edges::all(px(0.).into());
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let [top, right, bottom, left] = self.border.map(px);
        let scale = window.scale_factor();
        // The box as its colour is painted: on the device's pixels.
        let snap = |at: Pixels| (f32::from(at) * scale + 0.5).floor();
        let (x, y) = (snap(bounds.left() - left), snap(bounds.top() - top));
        let (width, height) = (
            (snap(bounds.right() + right) - x).max(0.) as u32,
            (snap(bounds.bottom() + bottom) - y).max(0.) as u32,
        );
        if width == 0 || height == 0 || self.layers.is_empty() {
            return;
        }
        let border = [f32::from(left), f32::from(top)];
        let size = [
            width as f32 / scale - border[0] - f32::from(right),
            height as f32 / scale - border[1] - f32::from(bottom),
        ];
        let mut hasher = DefaultHasher::new();
        (&self.layers, &self.masks).hash(&mut hasher);
        // Round corners are its box's, so one that has them is kept whole.
        let whole = self.radius.iter().any(Option::is_some);
        (
            border.map(f32::to_bits),
            self.em.to_bits(),
            scale.to_bits(),
            whole,
        )
            .hash(&mut hasher);
        let work = || {
            let area = (width, height);
            layers::pixels(
                &self.layers,
                &self.masks,
                size,
                border,
                self.em,
                scale,
                area,
            )
        };
        let key = (hasher.finish(), width, height);
        let Some((image, (left, top))) = drawn(key, !whole, work, window, cx) else {
            return;
        };
        let part = image.size(0).map(|side| i32::from(side) as f32);
        let at = Bounds::new(
            point(px((x + left as f32) / scale), px((y + top as f32) / scale)),
            gpui_kit::size(px(part.width / scale), px(part.height / scale)),
        );
        let side = px(width.min(height) as f32 / scale);
        let [top_left, top_right, bottom_right, bottom_left] = self.radius.map(|radius| {
            match radius {
                Some(Len::Percent(share)) => side * share,
                Some(len) => px(len.px(self.em).unwrap_or(0.)),
                None => px(0.),
            }
            .min(side / 2.)
        });
        let corners = Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        };
        let _ = window.paint_image(at, at, corners, image, 0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_shows_of_a_picture() {
        let picture = |shows: &[(u32, u32)]| {
            let mut picture = image::RgbaImage::new(40, 30);
            for (x, y) in shows {
                picture.put_pixel(*x, *y, image::Rgba([9, 8, 7, 1]));
            }
            picture
        };
        let (part, start) = shown(picture(&[(4, 2), (30, 2), (12, 5)]));
        assert_eq!((part.dimensions(), start), ((27, 4), (4, 2)));
        assert_eq!(part.get_pixel(8, 3).0, [9, 8, 7, 1]);
        assert_eq!(part.get_pixel(0, 1).0, [0; 4]);
        let (part, start) = shown(picture(&[(0, 0), (39, 29)]));
        assert_eq!((part.dimensions(), start), ((40, 30), (0, 0)));
        let (part, start) = shown(picture(&[]));
        assert_eq!((part.dimensions(), start), ((1, 1), (0, 0)));
    }
}
