//! Words seen through a blur that comes and goes, as CSS's `filter: blur()` in an animation of it draws them.
//!
//! GPUI blurs nothing it draws, but says what shape a part's letters are ([`Window::paint_letters`]). The shape is blurred
//! here, once by each of a few widths ([`WIDTHS`]), and drawn over the words themselves, each as faint as says how near its
//! width is to the blur's: between two, both show, and no more of a letter is covered by the two than by one. So a blur
//! that changes is only pictures that fade, which the scene does alone ([`super::looped`]) with nothing drawn again. A wide
//! blur has little to show, and its picture is as many times smaller.
//!
//! The pictures are kept by who holds the motion ([`Blurs`]) and go with it: at rest there are the words, and nothing else.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Corners, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Letters, LoopPose, Pixels, RenderImage, Rgba,
    Window, point, px, size,
};

use super::looped::{ByScene, Moving};

/// The blurs drawn, by their deviation in CSS px, from the words as they are. Two that follow each other are alike enough that
/// one fading into the other passes for those between.
const WIDTHS: [f32; 8] = [0., 0.6, 1.2, 2.2, 3.6, 5.4, 7.5, 10.];

/// How much of each of [`WIDTHS`] shows for a blur of `blur` as faint as `opacity`: of two, the wider is drawn over the other,
/// and where both cover a pixel whole it is covered by `opacity`.
fn shares(blur: f32, opacity: f32) -> [f32; WIDTHS.len()] {
    let mut shares = [0.; WIDTHS.len()];
    let opacity = opacity.clamp(0., 1.);
    let last = WIDTHS.len() - 1;
    let wider = (WIDTHS.iter().position(|width| *width > blur)).unwrap_or(last);
    let (from, to) = (WIDTHS[wider - 1], WIDTHS[wider]);
    let over = opacity * ((blur - from) / (to - from)).clamp(0., 1.);
    shares[wider] = over;
    shares[wider - 1] = match over < 1. {
        true => (opacity - over) / (1. - over),
        false => 0.,
    };
    shares
}

/// The blurred pictures of the words a motion moves, for as long as it does.
#[derive(Clone, Default)]
pub struct Blurs(Rc<RefCell<Made>>);

/// Each by what it is of, and its place in [`WIDTHS`].
type Made = HashMap<(u64, usize), Rc<Blur>>;

impl Blurs {
    /// The motion is over: none is needed.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// `letters` through the blur at `at` of [`WIDTHS`], `scale` pixels to a CSS px.
    fn of(&self, letters: &Letters, at: usize, scale: f32) -> Rc<Blur> {
        let mut hasher = DefaultHasher::new();
        (letters.width, &letters.coverage, scale.to_bits()).hash(&mut hasher);
        let ink = Rgba::from(letters.color);
        ([ink.r, ink.g, ink.b, ink.a].map(f32::to_bits)).hash(&mut hasher);
        let made = self.0.borrow().get(&(hasher.finish(), at)).cloned();
        made.unwrap_or_else(|| {
            let blur = Rc::new(Blur::of(letters, WIDTHS[at] * scale, ink));
            (self.0.borrow_mut()).insert((hasher.finish(), at), blur.clone());
            blur
        })
    }
}

/// Letters blurred: the picture, how many of the display's pixels each of its own is, and how many it reaches past them.
struct Blur {
    image: Arc<RenderImage>,
    size: (usize, usize),
    step: usize,
    reach: usize,
}

impl Blur {
    /// `letters` through a Gaussian of deviation `sigma`, in their own pixels, in `ink`.
    fn of(letters: &Letters, sigma: f32, ink: Rgba) -> Blur {
        // Two deviations a pixel are smooth once drawn larger.
        let step = ((sigma / 2.) as usize).clamp(1, 8);
        let reach = (3. * sigma).ceil() as usize;
        let across = |length: usize| (length + 2 * reach).div_ceil(step);
        let (width, height) = (across(letters.width), across(letters.height));
        let mut cover = vec![0f32; width * height];
        for (y, row) in letters.coverage.chunks_exact(letters.width).enumerate() {
            for (x, covered) in row.iter().enumerate() {
                let at = (y + reach) / step * width + (x + reach) / step;
                cover[at] += f32::from(*covered);
            }
        }
        let area = (step * step) as f32 * 255.;
        // What making it smaller, and drawing it larger, blur already.
        let already = match step {
            1 => 0.,
            step => ((step * step - 1) as f32) / 12. + ((step * step) as f32) / 6.,
        };
        let left = (sigma * sigma - already).max(0.).sqrt() / step as f32;
        let cover = blurred(&blurred(&cover, width, left), height, left);
        let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
        // GPUI's pictures are BGRA, unpremultiplied.
        let (blue, green, red) = (byte(ink.b), byte(ink.g), byte(ink.r));
        let pixels = (cover.iter())
            .flat_map(|cover| [blue, green, red, byte(cover / area * ink.a)])
            .collect();
        let buffer = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
            .expect("four bytes to a pixel");
        Blur {
            image: Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
            size: (width, height),
            step,
            reach,
        }
    }
}

/// `cover`, rows of `width`, blurred along them by `sigma`, and turned: a column to each row. Twice, it is whole again.
fn blurred(cover: &[f32], width: usize, sigma: f32) -> Vec<f32> {
    let reach = (3. * sigma).ceil() as usize;
    let weight = |at: usize| match (sigma > 0., at.abs_diff(reach) as f32) {
        (true, off) => (-(off * off) / (2. * sigma * sigma)).exp(),
        (false, _) => 1.,
    };
    let mut weights: Vec<f32> = (0..=2 * reach).map(weight).collect();
    let total: f32 = weights.iter().sum();
    weights.iter_mut().for_each(|weight| *weight /= total);
    let height = cover.len() / width;
    let mut turned = vec![0f32; cover.len()];
    // A row and what it reaches past its ends, which is let go.
    let mut spread = vec![0f32; width + 2 * reach];
    for (y, row) in cover.chunks_exact(width).enumerate() {
        spread.fill(0.);
        for (x, covered) in row.iter().enumerate().filter(|(_, covered)| **covered > 0.) {
            let around = &mut spread[x..][..weights.len()];
            for (to, weight) in around.iter_mut().zip(&weights) {
                *to += covered * weight;
            }
        }
        for (x, covered) in spread[reach..][..width].iter().enumerate() {
            turned[x * height + y] = *covered;
        }
    }
    turned
}

/// How the scene moves words, their blur with them.
pub struct Blurring(Vec<Moving>);

impl Blurring {
    /// Once, as [`Moving::once`]: `pose` gives, at each share of `length`, where they are and how wide their blur is.
    pub fn once(
        by: &ByScene,
        first: Instant,
        length: Duration,
        pose: impl Fn(f32) -> (LoopPose, f32) + 'static,
        window: &Window,
    ) -> Blurring {
        let pose = Rc::new(pose);
        let moving = (0..WIDTHS.len()).map(|at| {
            let pose = pose.clone();
            let one = move |share| {
                let (pose, blur) = pose(share);
                let opacity = shares(blur, pose.opacity)[at];
                LoopPose { opacity, ..pose }
            };
            let moving = Moving::once(by, first, length, one, window);
            match at {
                0 => moving,
                _ => moving.hidden_at_rest(),
            }
        });
        Blurring(moving.collect())
    }

    /// `child` moved so about its middle.
    pub fn draw(self, child: impl IntoElement, blurs: &Blurs) -> Blurred {
        Blurred {
            child: child.into_any_element(),
            blurs: blurs.clone(),
            how: How::Moved(self),
        }
    }
}

enum How {
    Held { blur: f32, opacity: f32 },
    Moved(Blurring),
}

/// Words through a blur. What they are drawn with that is no letter, as an emoji, is as the words themselves are: it shows
/// as the blur ends.
pub struct Blurred {
    child: AnyElement,
    blurs: Blurs,
    how: How,
}

impl Blurred {
    /// `child` through `blur`, a deviation in px, as faint as `opacity`, in this frame.
    pub fn held(child: impl IntoElement, blur: f32, opacity: f32, blurs: &Blurs) -> Blurred {
        Blurred {
            child: child.into_any_element(),
            blurs: blurs.clone(),
            how: How::Held { blur, opacity },
        }
    }

    /// Paints `letters` through the blur at `at` of [`WIDTHS`].
    fn paint_at(&self, letters: &Letters, at: usize, window: &mut Window) {
        // How much of the element's space one of the letters' pixels is.
        let pixel = letters.bounds.size.width / letters.width as f32;
        let blur = self.blurs.of(letters, at, 1. / f32::from(pixel));
        let side = |pixels: usize| pixel * (pixels * blur.step) as f32;
        let reach = pixel * blur.reach as f32;
        let bounds = Bounds::new(
            letters.bounds.origin - point(reach, reach),
            size(side(blur.size.0), side(blur.size.1)),
        );
        let (image, square) = (blur.image.clone(), Corners::all(px(0.)));
        let _ = window.paint_image(bounds, bounds, square, image, 0, false);
    }
}

impl Element for Blurred {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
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
        let child = &mut self.child;
        match &self.how {
            How::Held { blur, opacity } => {
                let shares = shares(*blur, *opacity);
                let letters = window.paint_letters(|window| {
                    // All of it blurred, the words themselves are only asked for their shape.
                    let shown = match shares[0] > 0. {
                        true => None,
                        false => Some(ContentMask::default()),
                    };
                    window.with_content_mask(shown, |window| {
                        window.paint_faded(shares[0], |window| child.paint(window, cx));
                    });
                });
                let shown = (shares.iter().enumerate().skip(1)).filter(|(_, share)| **share > 0.);
                for (at, share) in shown {
                    if let Some(letters) = &letters {
                        window.paint_faded(*share, |window| self.paint_at(letters, at, window));
                    }
                }
            }
            How::Moved(Blurring(moving)) => {
                let middle = bounds.center();
                let mut moves = true;
                let letters = window.paint_letters(|window| {
                    moves = moving[0].paint(bounds, middle, window, |window| {
                        child.paint(window, cx);
                    });
                });
                if let Some(letters) = letters.filter(|_| moves) {
                    for (at, moving) in moving.iter().enumerate().skip(1) {
                        moving.paint(bounds, middle, window, |window| {
                            self.paint_at(&letters, at, window);
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, Letters, black, point, px, size};

    use super::{Blur, WIDTHS, shares};

    /// A bar `width` by `height`, all covered.
    fn bar(width: usize, height: usize) -> Letters {
        Letters {
            bounds: Bounds::new(
                point(px(0.), px(0.)),
                size(px(width as f32), px(height as f32)),
            ),
            width,
            height,
            coverage: vec![255; width * height],
            color: black(),
        }
    }

    #[test]
    fn a_blur_is_the_two_widths_beside_it_and_covers_no_less() {
        for (blur, opacity) in [
            (0., 1.),
            (0.3, 0.97),
            (1.7, 0.8),
            (5., 0.5),
            (9.9, 0.01),
            (12., 0.4),
        ] {
            let shares = shares(blur, opacity);
            assert!(shares.iter().filter(|share| **share > 0.).count() <= 2);
            let clear: f32 = shares.iter().map(|share| 1. - share).product();
            assert!((1. - clear - opacity).abs() < 1e-5, "{blur}: {shares:?}");
        }
        assert_eq!(shares(0., 1.)[0], 1.);
        assert_eq!(shares(10., 0.5)[WIDTHS.len() - 1], 0.5);
    }

    /// What it covers is spread and none of it lost, however small its picture; and it is as wide as was asked.
    #[test]
    fn a_blur_spreads_what_the_letters_cover() {
        for sigma in [1.2, 3., 4.4, 7.2, 20.] {
            let blur = Blur::of(&bar(40, 24), sigma, black().into());
            let bytes = blur.image.as_bytes(0).unwrap();
            let alpha = |x: usize, y: usize| f32::from(bytes[(y * blur.size.0 + x) * 4 + 3]) / 255.;
            let at = |x: usize, y: usize| alpha(x, y) * (blur.step * blur.step) as f32;
            let (mut all, mut spread) = (0., 0.);
            for y in 0..blur.size.1 {
                for x in 0..blur.size.0 {
                    let from = ((x as f32 + 0.5) * blur.step as f32) - blur.reach as f32 - 20.;
                    all += at(x, y);
                    spread += at(x, y) * from * from;
                }
            }
            assert!((all / 960. - 1.).abs() < 0.03, "{sigma}: {all}");
            // A bar's own spread, and the blur's; drawing it larger adds a sixth of a step's square.
            let drawn = match blur.step {
                1 => 0.,
                step => (step * step) as f32 / 6.,
            };
            let deviation = (spread / all + drawn - 40. * 40. / 12.).sqrt();
            assert!(
                (deviation / sigma - 1.).abs() < 0.08,
                "{sigma}: {deviation}"
            );
        }
    }
}
