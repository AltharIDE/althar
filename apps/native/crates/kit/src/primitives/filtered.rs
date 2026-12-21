//! A decoded picture seen through a CSS `filter` list as the theme gives one (`--icon-edge`). GPUI draws through no
//! filter, so the picture's own pixels are filtered instead: once for each picture, list and size, and kept, and drawn
//! with the room the filter takes round it (a shadow's blur), as a browser draws a filtered `<img>`.

use std::{collections::HashMap, panic::Location, sync::Arc};

use althar_tokens::Filter;
use gpui_kit::{
    App, Bounds, Corners, Element, ElementId, Global, GlobalElementId, ImageId, InspectorElementId,
    LayoutId, Pixels, RenderImage, Style, Window, point, px,
};

/// A picture through its filters, and how far they reach past its edge, in its pixels.
pub(crate) struct Filtered {
    pub image: Arc<RenderImage>,
    pub reach: usize,
}

/// The pictures filtered so far, by picture, filter list and pixels to a CSS px.
#[derive(Default)]
struct Kept {
    filtered: HashMap<(ImageId, usize, u32), Arc<Filtered>>,
}

impl Global for Kept {}

/// How many filtered pictures are kept before they are all let go: far more than a screen of choices shows.
const KEPT: usize = 256;

/// `image` through `filters`, where a CSS px is `per_px` of its pixels: made once and kept.
pub(crate) fn filtered(
    image: &Arc<RenderImage>,
    filters: &'static [Filter],
    per_px: f32,
    cx: &mut App,
) -> Option<Arc<Filtered>> {
    let key = (image.id, filters.as_ptr() as usize, per_px.to_bits());
    if let Some(kept) = cx.default_global::<Kept>().filtered.get(&key) {
        return Some(kept.clone());
    }
    let made = Arc::new(filter(image, filters, per_px)?);
    let kept = &mut cx.default_global::<Kept>().filtered;
    if kept.len() >= KEPT {
        kept.clear();
    }
    kept.insert(key, made.clone());
    Some(made)
}

/// A picture's pixels, premultiplied, as red, green, blue and alpha from 0 to 1.
struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

/// How far a blur of deviation `sigma` reaches, in whole pixels: three deviations, past which nothing shows.
fn reach_of(sigma: f32) -> usize {
    if sigma > 0. {
        (3. * sigma).ceil() as usize
    } else {
        0
    }
}

fn filter(image: &RenderImage, filters: &[Filter], per_px: f32) -> Option<Filtered> {
    let size = image.size(0);
    let (width, height) = (size.width.0 as usize, size.height.0 as usize);
    let bytes = image.as_bytes(0)?;
    // Room round it for what spreads past its edge.
    let reach: usize = filters
        .iter()
        .map(|filter| match filter {
            Filter::Blur(sigma) => reach_of(sigma * per_px),
            Filter::DropShadow(shadow) => {
                reach_of(shadow.sigma() * per_px)
                    + (shadow.x.abs().max(shadow.y.abs()) * per_px).ceil() as usize
            }
            Filter::Saturate(_) | Filter::Opacity(_) => 0,
        })
        .sum();
    let mut canvas = Canvas {
        width: width + 2 * reach,
        height: height + 2 * reach,
        pixels: vec![[0.; 4]; (width + 2 * reach) * (height + 2 * reach)],
    };
    // GPUI's pictures are BGRA, unpremultiplied.
    for y in 0..height {
        for x in 0..width {
            let at = (y * width + x) * 4;
            let alpha = f32::from(bytes[at + 3]) / 255.;
            let channel = |byte: u8| f32::from(byte) / 255. * alpha;
            canvas.pixels[(y + reach) * canvas.width + x + reach] = [
                channel(bytes[at + 2]),
                channel(bytes[at + 1]),
                channel(bytes[at]),
                alpha,
            ];
        }
    }
    for filter in filters {
        match *filter {
            Filter::Opacity(amount) => {
                for pixel in &mut canvas.pixels {
                    for channel in pixel.iter_mut() {
                        *channel *= amount;
                    }
                }
            }
            Filter::Saturate(amount) => {
                // CSS's `saturate()` matrix, which is linear, so it holds on premultiplied colour.
                for pixel in &mut canvas.pixels {
                    let [r, g, b, a] = *pixel;
                    let mixed = |rw: f32, gw: f32, bw: f32| (r * rw + g * gw + b * bw).clamp(0., a);
                    let (keep, take) = (amount, 1. - amount);
                    *pixel = [
                        mixed(0.213 + 0.787 * keep, 0.715 * take, 0.072 * take),
                        mixed(0.213 * take, 0.715 + 0.285 * keep, 0.072 * take),
                        mixed(0.213 * take, 0.715 * take, 0.072 + 0.928 * keep),
                        a,
                    ];
                }
            }
            Filter::Blur(sigma) => {
                canvas.pixels = blurred(&canvas, sigma * per_px, |pixel| *pixel);
            }
            Filter::DropShadow(shadow) => {
                // The shape's alpha, blurred and moved, in the shadow's colour, under what is drawn.
                let blur = blurred(&canvas, shadow.sigma() * per_px, |pixel| {
                    [0., 0., 0., pixel[3]]
                });
                let (dx, dy) = (
                    (shadow.x * per_px).round() as isize,
                    (shadow.y * per_px).round() as isize,
                );
                let colour = shadow.colour;
                for y in 0..canvas.height {
                    for x in 0..canvas.width {
                        let (from_x, from_y) = (x as isize - dx, y as isize - dy);
                        let cover = if from_x < 0
                            || from_y < 0
                            || from_x as usize >= canvas.width
                            || from_y as usize >= canvas.height
                        {
                            0.
                        } else {
                            blur[from_y as usize * canvas.width + from_x as usize][3]
                        };
                        let shade = cover * colour.a;
                        let pixel = &mut canvas.pixels[y * canvas.width + x];
                        let under = 1. - pixel[3];
                        *pixel = [
                            pixel[0] + colour.r * shade * under,
                            pixel[1] + colour.g * shade * under,
                            pixel[2] + colour.b * shade * under,
                            pixel[3] + shade * under,
                        ];
                    }
                }
            }
        }
    }
    let mut out = Vec::with_capacity(canvas.pixels.len() * 4);
    for [r, g, b, a] in canvas.pixels {
        let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
        let straight = |channel: f32| if a > 0. { channel / a } else { 0. };
        out.extend_from_slice(&[
            byte(straight(b)),
            byte(straight(g)),
            byte(straight(r)),
            byte(a),
        ]);
    }
    let buffer = image::RgbaImage::from_raw(canvas.width as u32, canvas.height as u32, out)?;
    Some(Filtered {
        image: Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
        reach,
    })
}

/// `canvas` with a Gaussian blur of deviation `sigma`, across then down, of what `take` takes of each pixel; nothing
/// past its edge.
fn blurred(canvas: &Canvas, sigma: f32, take: impl Fn(&[f32; 4]) -> [f32; 4]) -> Vec<[f32; 4]> {
    let taken: Vec<[f32; 4]> = canvas.pixels.iter().map(take).collect();
    let reach = reach_of(sigma);
    if reach == 0 {
        return taken;
    }
    let weights: Vec<f32> = (0..=reach)
        .map(|at| (-((at * at) as f32) / (2. * sigma * sigma)).exp())
        .collect();
    let total = weights[0] + 2. * weights[1..].iter().sum::<f32>();
    let weights: Vec<f32> = weights.iter().map(|weight| weight / total).collect();
    let (width, height) = (canvas.width, canvas.height);
    let pass = |from: &[[f32; 4]], across: bool| {
        let mut to = vec![[0.; 4]; from.len()];
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0.; 4];
                for offset in -(reach as isize)..=reach as isize {
                    let (sx, sy) = match across {
                        true => (x as isize + offset, y as isize),
                        false => (x as isize, y as isize + offset),
                    };
                    if sx < 0 || sy < 0 || sx as usize >= width || sy as usize >= height {
                        continue;
                    }
                    let weight = weights[offset.unsigned_abs()];
                    let pixel = from[sy as usize * width + sx as usize];
                    for channel in 0..4 {
                        sum[channel] += pixel[channel] * weight;
                    }
                }
                to[y * width + x] = sum;
            }
        }
        to
    };
    let across = pass(&taken, true);
    pass(&across, false)
}

/// A decoded picture `width` by `height` CSS px, drawn through `filters` (none draws it as it is).
pub(crate) struct FilteredImage {
    pub image: Arc<RenderImage>,
    pub filters: &'static [Filter],
    pub width: f32,
    pub height: f32,
}

impl Element for FilteredImage {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(self.width).into();
        style.size.height = px(self.height).into();
        style.flex_shrink = 0.;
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
        if self.width <= 0. || self.height <= 0. {
            return;
        }
        let pixels = self.image.size(0).width.0 as f32;
        let per_px = pixels / self.width;
        let (image, bounds) = match self.filters.is_empty() {
            true => (self.image.clone(), bounds),
            false => {
                let Some(filtered) = filtered(&self.image, self.filters, per_px, cx) else {
                    return;
                };
                let reach = px(filtered.reach as f32 / per_px);
                let bounds = Bounds::from_corners(
                    point(bounds.left() - reach, bounds.top() - reach),
                    point(bounds.right() + reach, bounds.bottom() + reach),
                );
                (filtered.image.clone(), bounds)
            }
        };
        let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use althar_tokens::{Filter, Rgba, Shadow};
    use gpui_kit::RenderImage;

    use super::filter;

    /// A square of `side` pixels of opaque ink.
    fn ink(side: u32) -> Arc<RenderImage> {
        let pixels = [20u8, 20, 20, 255].repeat((side * side) as usize);
        let buffer = image::RgbaImage::from_raw(side, side, pixels).unwrap();
        Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
    }

    fn pixel(image: &RenderImage, width: usize, x: usize, y: usize) -> [u8; 4] {
        let bytes = image.as_bytes(0).unwrap();
        let at = (y * width + x) * 4;
        [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]
    }

    /// `--icon-edge` on dark: a faint light round the shape, and the shape itself as it was.
    #[test]
    fn a_drop_shadow_rings_the_shape_and_leaves_it_be() {
        static EDGE: [Filter; 1] = [Filter::DropShadow(Shadow {
            x: 0.,
            y: 0.,
            blur: 0.6,
            spread: 0.,
            colour: Rgba {
                r: 1.,
                g: 240. / 255.,
                b: 215. / 255.,
                a: 0.5,
                legacy: true,
            },
            inset: false,
        })];
        // At 2 pixels to a CSS px, the blur's deviation is 0.6 px, reaching 2 px past the edge.
        let filtered = filter(&ink(8), &EDGE, 2.).unwrap();
        assert_eq!(filtered.reach, 2);
        let width = 8 + 4;
        assert_eq!(filtered.image.size(0).width.0 as usize, width);
        // Inside, the ink as it was.
        assert_eq!(pixel(&filtered.image, width, 6, 6), [20, 20, 20, 255]);
        // Just past the edge, the light's colour, faint; further out, fainter; at the corner of the room, nothing.
        let near = pixel(&filtered.image, width, 1, 6);
        let far = pixel(&filtered.image, width, 0, 6);
        assert_eq!(&near[..3], &[215, 240, 255]);
        assert!(0 < near[3] && near[3] < 128, "{near:?}");
        assert!(far[3] < near[3], "{far:?} {near:?}");
    }

    #[test]
    fn opacity_and_no_filters_change_only_what_they_say() {
        static HALF: [Filter; 1] = [Filter::Opacity(0.5)];
        let filtered = filter(&ink(4), &HALF, 1.).unwrap();
        assert_eq!(filtered.reach, 0);
        assert_eq!(pixel(&filtered.image, 4, 1, 1), [20, 20, 20, 128]);
        let same = filter(&ink(4), &[], 1.).unwrap();
        assert_eq!(pixel(&same.image, 4, 0, 0), [20, 20, 20, 255]);
    }
}
