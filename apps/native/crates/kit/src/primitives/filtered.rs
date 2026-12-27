//! A decoded picture seen through a CSS `filter` list as the theme gives one (`--icon-edge`). GPUI draws through no
//! filter, so the picture's own pixels are filtered instead: once for each picture, list and size, and kept, and drawn
//! with the room the filter takes round it (a shadow's blur), as a browser draws a filtered `<img>`.

use std::{collections::HashMap, panic::Location, sync::Arc};

use althar_tokens::Filter;
use gpui_kit::{
    App, Bounds, Corners, Element, ElementId, Global, GlobalElementId, ImageId, InspectorElementId,
    LayoutId, Pixels, RenderImage, Style, Window, point, px,
};

/// A picture through its filters, and how far they reach past its edge, in its pixels, `per_px` of them to a CSS px.
pub(crate) struct Filtered {
    pub image: Arc<RenderImage>,
    pub reach: usize,
    pub per_px: f32,
}

/// The pictures filtered so far, by picture, filter list and pixels to a CSS px; none yet of one that is being made.
#[derive(Default)]
struct Kept {
    filtered: HashMap<(ImageId, usize, u32), Option<Arc<Filtered>>>,
}

impl Global for Kept {}

/// How many filtered pictures are kept before they are all let go: far more than a screen of choices shows.
const KEPT: usize = 256;

/// How many of its pixels a picture has where it is filtered as it is drawn; a larger one is decoded, shrunk and filtered
/// off the window's thread.
const AT_ONCE: usize = 128 * 128;
/// How many pixels to a CSS px a large picture is shrunk to: as many as the densest displays have.
const DENSE: f32 = 3.;

/// `image` through `filters`, where a CSS px is `per_px` of its pixels: made once and kept. None while a large one is made,
/// and what draws it is drawn again once it is.
pub(crate) fn filtered(
    image: &Arc<RenderImage>,
    filters: &'static [Filter],
    per_px: f32,
    window: &Window,
    cx: &mut App,
) -> Option<Arc<Filtered>> {
    let key = (image.id, filters.as_ptr() as usize, per_px.to_bits());
    if let Some(kept) = cx.default_global::<Kept>().filtered.get(&key) {
        return kept.clone();
    }
    let size = image.size(0);
    let large = size.width.0 as usize * size.height.0 as usize > AT_ONCE;
    let made = if large {
        let (image, view) = (image.clone(), window.current_view());
        cx.spawn(async move |cx| {
            let made = (cx.background_executor())
                .spawn(async move { shrunk(&image, filters, per_px).map(Arc::new) })
                .await;
            cx.update(|cx| {
                cx.default_global::<Kept>().filtered.insert(key, made);
                cx.notify(view);
            });
        })
        .detach();
        None
    } else {
        Some(Arc::new(filter(image, filters, per_px)?))
    };
    let kept = &mut cx.default_global::<Kept>().filtered;
    if kept.len() >= KEPT {
        kept.clear();
    }
    kept.insert(key, made.clone());
    made
}

/// A large picture through its filters, at [`DENSE`] pixels to a CSS px where it has more.
fn shrunk(image: &RenderImage, filters: &[Filter], per_px: f32) -> Option<Filtered> {
    if per_px <= DENSE {
        return filter(image, filters, per_px);
    }
    let size = image.size(0).map(|side| side.0 as u32);
    let whole = image::RgbaImage::from_raw(size.width, size.height, image.as_bytes(0)?.into())?;
    let fit = |side: u32| ((side as f32 * DENSE / per_px).round() as u32).max(1);
    let small = image::imageops::thumbnail(&whole, fit(size.width), fit(size.height));
    let small = RenderImage::new(vec![image::Frame::new(small)]);
    filter(&small, filters, DENSE)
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
        per_px,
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
            true => {
                // A large one is decoded at the size it is drawn, and there is nothing of it before.
                if !self.image.play(bounds, window, cx) {
                    return;
                }
                (self.image.clone(), bounds)
            }
            false => {
                let Some(filtered) = filtered(&self.image, self.filters, per_px, window, cx) else {
                    return;
                };
                let reach = px(filtered.reach as f32 / filtered.per_px);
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
    use gpui_kit::{
        Context, Image, ImageFormat, IntoElement, ParentElement as _, Render, RenderImage,
        TestAppContext, Window, div,
    };

    use crate::primitives::AppPicture;

    use super::{DENSE, Kept, filter, shrunk};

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

    /// A large picture is shrunk before it is filtered, its shadow as far as it was.
    #[test]
    fn a_large_picture_is_filtered_small() {
        static HALF: [Filter; 1] = [Filter::Opacity(0.5)];
        let small = shrunk(&ink(512), &HALF, 8.).unwrap();
        assert_eq!(small.image.size(0).width.0, 192);
        assert_eq!(small.per_px, DENSE);
        assert_eq!(pixel(&small.image, 192, 90, 90), [20, 20, 20, 128]);
    }

    /// An app's icon in a tile and in the Dock.
    struct Icons(Arc<Image>);

    impl Render for Icons {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let picture = || {
                let icon = self.0.clone();
                AppPicture::new(56., move |window, cx| {
                    icon.clone().use_render_image(window, cx)
                })
            };
            div().child(picture()).child(picture().lifted())
        }
    }

    /// An icon as an app has it, 512 pixels wide, is on screen in a tile and in the Dock.
    #[gpui_kit::test]
    fn a_large_picture_is_drawn(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(512, 512, image::Rgba([20, 20, 20, 255]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let icon = Arc::new(Image::from_bytes(ImageFormat::Png, bytes.into_inner()));
        let (_, cx) = cx.add_window_view(|_, _| Icons(icon.clone()));
        cx.run_until_parked();
        cx.update(|window, cx| {
            // By the copies made of it, the size it is drawn at.
            let whole = icon.clone().get_render_image(window, cx).unwrap();
            let drawn = (0..4).any(|copy| window.has_image_frame_atlas_entry(whole.id, copy));
            assert!(drawn, "in a tile");
            let kept = &cx.global::<Kept>().filtered;
            assert!(
                kept.len() == 1 && kept.values().all(Option::is_some),
                "in the Dock"
            );
        });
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
