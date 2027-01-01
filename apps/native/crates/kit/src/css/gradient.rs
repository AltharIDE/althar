//! A background's gradients, painted under what the element holds and over its colour: worked out once for a box's
//! size ([`layers::pixels`]) and kept as a picture, for as long as something draws it.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

use gpui_kit::{
    App, Bounds, ContentMask, Corners, Element, ElementId, Global, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, RenderImage, Style, Window, point, px,
};

use crate::foundations::kept::{Pictures, most};

use super::{
    Len,
    value::{
        Place,
        layers::{self, Layer},
    },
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

/// A small pattern over a large box, as the dots of a canvas: a few of its tiles worked out once, and laid side by side.
/// Where the pattern moves the same few are laid elsewhere, and where it grows only they are worked out again, rather than
/// each pixel of the box, which a pan would wait for at every frame.
struct Block {
    layer: Layer,
    /// How long it is each way, in device pixels: whole tiles.
    side: [f32; 2],
    /// Where the first of its tiles is in the box, in device pixels.
    place: [f32; 2],
}

/// How long a block is at most, in device pixels, where a tile isn't longer.
const BLOCK: f32 = 160.;

impl Block {
    /// The block `layer` is laid with over a box of `size` px, where it is a pattern that is worth it.
    fn of(
        layer: &Layer,
        size: [f32; 2],
        em: f32,
        scale: f32,
        (width, height): (u32, u32),
    ) -> Option<Block> {
        if layer.repeat != [true; 2] {
            return None;
        }
        let mut layer = layer.clone();
        let (mut side, mut place) = ([0.; 2], [0.; 2]);
        for axis in 0..2 {
            let tile = layer.size[axis]?.of(size[axis], em) * size[axis];
            // Smaller than a pixel, it is no pattern a tile at a time can show.
            if tile * scale < 1. {
                return None;
            }
            let at = layer.place[axis];
            place[axis] = (at.px + at.em * em + at.share * (size[axis] - tile)) * scale;
            side[axis] = tile * scale * (BLOCK / (tile * scale)).floor().max(1.);
            layer.size[axis] = Some(Place {
                px: tile,
                em: 0.,
                share: 0.,
            });
            layer.place[axis] = Place {
                px: 0.,
                em: 0.,
                share: 0.,
            };
        }
        let worth = 4. * side[0] * side[1] < width as f32 * height as f32;
        worth.then_some(Block { layer, side, place })
    }

    /// Lays it from `from`, the corner of the box its place is counted from, in device pixels, over what `shows`. Each
    /// starts on a whole pixel and ends where the next does.
    fn paint(
        &self,
        from: [f32; 2],
        shows: Bounds<Pixels>,
        em: f32,
        scale: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A pixel more than it is long: the next may start as much later.
        let [width, height] = self.side.map(|side| side.ceil() as u32 + 1);
        let mut hasher = DefaultHasher::new();
        ("block", &self.layer, em.to_bits(), scale.to_bits()).hash(&mut hasher);
        let work = || {
            let size = [width as f32 / scale, height as f32 / scale];
            let layers = std::slice::from_ref(&self.layer);
            layers::pixels(layers, &[], size, [0.; 2], em, scale, (width, height))
        };
        let key = (hasher.finish(), width, height);
        let Some((image, _)) = drawn(key, false, work, window, cx) else {
            return;
        };
        let start = [0, 1].map(|axis| from[axis] + self.place[axis]);
        let edge = |axis: usize, nth: i32| {
            (start[axis] + nth as f32 * self.side[axis] + 0.5).floor() / scale
        };
        let [left, top] = [shows.left(), shows.top()].map(|at| f32::from(at) * scale);
        let first = [
            ((left - start[0]) / self.side[0]).floor() as i32,
            ((top - start[1]) / self.side[1]).floor() as i32,
        ];
        window.with_content_mask(Some(ContentMask { bounds: shows }), |window| {
            for down in first[1].. {
                let (above, below) = (px(edge(1, down)), px(edge(1, down + 1)));
                if above >= shows.bottom() {
                    break;
                }
                for across in first[0].. {
                    let (starts, ends) = (px(edge(0, across)), px(edge(0, across + 1)));
                    if starts >= shows.right() {
                        break;
                    }
                    let at = point(starts, above);
                    let own = ContentMask {
                        bounds: Bounds::from_corners(at, point(ends, below)),
                    };
                    let whole = Bounds::new(
                        at,
                        gpui_kit::size(px(width as f32 / scale), px(height as f32 / scale)),
                    );
                    window.with_content_mask(Some(own), |window| {
                        let image = image.clone();
                        let _ =
                            window.paint_image(whole, whole, Corners::default(), image, 0, false);
                    });
                }
            }
        });
    }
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

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        true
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
        let block = match &self.layers[..] {
            [layer] if self.masks.is_empty() && !whole => {
                Block::of(layer, size, self.em, scale, (width, height))
            }
            _ => None,
        };
        if let Some(block) = block {
            let from = [x + border[0] * scale, y + border[1] * scale];
            let shows = Bounds::new(
                point(px(x / scale), px(y / scale)),
                gpui_kit::size(px(width as f32 / scale), px(height as f32 / scale)),
            );
            block.paint(from, shows, self.em, scale, window, cx);
            return;
        }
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

    /// The dots of a canvas 18px apart, at `place`.
    fn dots(place: f32) -> Layer {
        let ink = gpui_kit::black();
        let px = |px: f32| Place {
            px,
            em: 0.,
            share: 0.,
        };
        Layer {
            image: layers::Gradient {
                line: layers::Line::Radial {
                    circle: true,
                    extent: layers::Extent::FarthestCorner,
                    centre: [Place {
                        px: 0.,
                        em: 0.,
                        share: 0.5,
                    }; 2],
                },
                repeating: false,
                stops: vec![(ink, Some(px(1.))), (ink.opacity(0.), Some(px(1.3)))],
            },
            place: [px(place); 2],
            size: [Some(px(18.)); 2],
            repeat: [true; 2],
        }
    }

    /// A few tiles laid side by side are the pattern worked out whole, and the same few wherever it is moved to.
    #[test]
    fn a_pattern_is_laid_of_one_block_wherever_it_is() {
        const SIDE: u32 = 900;
        let size = [SIDE as f32 / 2.; 2];
        let block = |place: f32| Block::of(&dots(place), size, 13., 2., (SIDE, SIDE)).unwrap();
        let laid = block(5.);
        assert_eq!((laid.side, laid.place), ([144.; 2], [10.; 2]));
        assert_eq!(laid.layer, block(131.5).layer);
        let whole = layers::pixels(&[dots(5.)], &[], size, [0.; 2], 13., 2., (SIDE, SIDE));
        let part = layers::pixels(
            std::slice::from_ref(&laid.layer),
            &[],
            [72.; 2],
            [0.; 2],
            13.,
            2.,
            (144, 144),
        );
        let of = |pixels: &[u8], side: usize, x: usize, y: usize| {
            <[u8; 4]>::try_from(&pixels[4 * (y * side + x)..][..4]).unwrap()
        };
        for (x, y) in (0..890).flat_map(|x| [(x, 17), (x, 164), (x, 888)]) {
            let there = of(&whole, SIDE as usize, x + 10, y + 10);
            assert_eq!(there, of(&part, 144, x % 144, y % 144), "at {x}, {y}");
        }
        // What is no larger than a few blocks is worked out whole, and so is what doesn't repeat.
        assert!(Block::of(&dots(5.), [100.; 2], 13., 2., (200, 200)).is_none());
        let once = Layer {
            repeat: [true, false],
            ..dots(5.)
        };
        assert!(Block::of(&once, size, 13., 2., (SIDE, SIDE)).is_none());
    }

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
