//! What a browser does with an inline `<svg>`: the kit's drawings (icons, marks, the seal) are SVG documents, drawn
//! here in full colour at the box's exact size in device pixels, as Chromium rasterises an `<svg>` at its size, rather
//! than through GPUI's `svg()`, which draws a one-colour mask at twice the size and scales it down. A document's
//! `currentColor` is the colour of the text around it as it is when painted, as a browser resolves it.
//!
//! Each document is drawn once per colour and size and kept, as a page's set of drawings is small; a document is told
//! apart by its text, so one made again the same is the same picture.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    panic::Location,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AvailableSpace, Bounds, Corners, DevicePixels, Element, ElementId, Global,
    GlobalElementId, Hsla, ImageCacheError, ImageCacheItem, InspectorElementId, LayoutId, Pixels,
    RenderImage, Resource, Rgba, SharedString, Size, Style, SvgSize, Window, point, px, relative,
    size,
};

use super::kept::{Pictures, most};
use crate::noted::noted;

/// How many addressed pictures are kept, however long ago each was drawn, and for how long more are.
const READ: usize = 64;
const READ_FOR: Duration = Duration::from_secs(5 * 60);

/// The pictures read by their address, and when each was last drawn. GPUI would keep each it read until Althar quits.
#[derive(Default)]
struct Read(
    HashMap<SharedString, (ImageCacheItem, Instant)>,
    /// The stills of those that move ([`still`]), by the same address, for as long.
    HashMap<SharedString, Arc<RenderImage>>,
);

impl Global for Read {}

impl Read {
    /// Makes room for one more: those not drawn for a while go, where there are many.
    fn make_room(&mut self, now: Instant) {
        if self.0.len() >= READ {
            self.0
                .retain(|_, (_, last)| now.saturating_duration_since(*last) < READ_FOR);
            self.1.retain(|src, _| self.0.contains_key(src));
        }
    }
}

/// A picture by its address of Althar's own (`althar-picture://shot/<digest>`), read and decoded off the thread that
/// answers the person, from what the app serves there, and kept while it is drawn; none for any other source, which
/// isn't loaded. Its box and how it fills it (`object_fit`) are the caller's.
pub fn addressed(src: &str) -> Option<gpui_kit::Img> {
    drawn(src, false)
}

/// [`addressed`], but of one that moves its first frame alone, as the web makes a poster of a recording that comes with
/// none: motion is the person's to start.
pub fn still(src: &str) -> Option<gpui_kit::Img> {
    drawn(src, true)
}

fn drawn(src: &str, still: bool) -> Option<gpui_kit::Img> {
    if !src.starts_with("althar-picture://") {
        return None;
    }
    let taken = taking(src, still);
    Some(gpui_kit::img(taken))
}

/// The picture at an address of Althar's own as [`addressed`] draws it, for what draws its pixels itself: none until it is
/// read.
pub fn of_address(src: &str, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    src.starts_with("althar-picture://")
        .then(|| taking(src, false)(window, cx)?.ok())
        .flatten()
}

/// What reads the picture at `src`, each time it is drawn.
fn taking(
    src: &str,
    still: bool,
) -> impl Fn(&mut Window, &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> + 'static {
    let src = SharedString::from(src.to_owned());
    move |window: &mut Window, cx: &mut App| -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let now = cx.background_executor().now();
        if !cx.default_global::<Read>().0.contains_key(&src) {
            let item = ImageCacheItem::new(&Resource::Uri(src.clone().into()), cx);
            let read = cx.default_global::<Read>();
            read.make_room(now);
            read.0.insert(src.clone(), (item, now));
        }
        let (item, last) = cx.default_global::<Read>().0.get_mut(&src)?;
        *last = now;
        let picture = item.use_image(window)?;
        if !still {
            return Some(picture);
        }
        Some(picture.map(|picture| {
            let stills = &mut cx.default_global::<Read>().1;
            (stills.entry(src.clone()))
                .or_insert_with(|| first_frame(&picture).unwrap_or(picture))
                .clone()
        }))
    }
}

/// The frame a picture stands at, by itself: its first, where it hasn't been played.
fn first_frame(picture: &RenderImage) -> Option<Arc<RenderImage>> {
    let size = picture.size(0).map(u32::from);
    let pixels = picture.as_bytes(0)?.into_owned();
    let frame = image::RgbaImage::from_raw(size.width, size.height, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(frame)])))
}

/// The picture at an address of Althar's own, where it has been drawn and read.
pub fn read(src: &str, cx: &App) -> Option<Arc<RenderImage>> {
    let (item, _) = cx.try_global::<Read>()?.0.get(src)?;
    item.get()?.ok()
}

/// A picture in pixels, whose size is known as it is drawn; one that moves (a GIF, a WebP) is decoded a frame at a time as it
/// plays, as a browser does. None where it can't be read. Not for the thread that answers the person.
pub fn raster(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    RenderImage::read(bytes).ok().map(Arc::new)
}

/// The SVG document a `data:image/svg+xml` address holds, percent-encoded as the web writes one; none for any other
/// source.
pub fn data_svg(src: &str) -> Option<String> {
    let (head, body) = src.strip_prefix("data:image/svg+xml")?.split_once(',')?;
    if head.contains(";base64") {
        return None;
    }
    let raw = body.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        if raw[at] == b'%' && at + 3 <= raw.len() {
            let hex = std::str::from_utf8(&raw[at + 1..at + 3]).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            bytes.push(raw[at]);
            at += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

/// What of a picture that covers its box is kept, as `object-position` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kept {
    Center,
    /// `top` and `top center`.
    Top,
    /// `top left`.
    TopLeft,
}

impl Kept {
    /// As `preserveAspectRatio` says it.
    fn align(self) -> &'static str {
        match self {
            Kept::Center => "xMidYMid slice",
            Kept::Top => "xMidYMin slice",
            Kept::TopLeft => "xMinYMin slice",
        }
    }
}

/// `svg` laid to cover a box `width` by `height`, its shape kept and what `kept` says in view (`object-fit: cover`).
fn covering(svg: &str, width: i32, height: i32, kept: Kept) -> Option<String> {
    let at = Bounds {
        origin: point(0., 0.),
        size: size(width as f32, height as f32),
    };
    placed(svg, at, Some(kept.align()))
}

/// `svg` at a place in a document `width` by `height`, stretched to it, or covering it.
fn laid(
    svg: &str,
    at: Bounds<f32>,
    (width, height): (i32, i32),
    ratio: Option<&str>,
) -> Option<String> {
    let start = svg.find("<svg")?;
    let inner = placed(&svg[start..], at, ratio)?;
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{width}\" \
         height=\"{height}\">{inner}</svg>"
    ))
}

/// `svg` with its root at `at`, its shape kept in it as `ratio` (`preserveAspectRatio`) says, or as its own does.
fn placed(svg: &str, at: Bounds<f32>, ratio: Option<&str>) -> Option<String> {
    let (natural_width, natural_height) = natural(svg)?;
    let start = svg.find("<svg")?;
    let end = start + svg[start..].find('>')?;
    let root = &svg[start + 4..end];
    let root = root.strip_suffix('/').unwrap_or(root);
    let mut view_box = None;
    let mut own_ratio = "xMidYMid";
    let mut rest = String::new();
    // The root's own attributes, less those that say how it is laid.
    let mut left = root;
    while let Some(equals) = left.find("=\"") {
        let name = left[..equals].trim();
        let value_end = equals + 2 + left[equals + 2..].find('"')?;
        let value = &left[equals + 2..value_end];
        match name {
            "viewBox" => view_box = Some(value.to_owned()),
            "preserveAspectRatio" => own_ratio = value,
            "x" | "y" | "width" | "height" => {}
            _ => rest.push_str(&format!(" {name}=\"{value}\"")),
        }
        left = &left[value_end + 1..];
    }
    let view_box = view_box.unwrap_or_else(|| format!("0 0 {natural_width} {natural_height}"));
    let place = match (at.origin.x, at.origin.y) {
        (0., 0.) => String::new(),
        (x, y) => format!(" x=\"{x}\" y=\"{y}\""),
    };
    let (width, height) = (at.size.width, at.size.height);
    let ratio = ratio.unwrap_or(own_ratio);
    Some(format!(
        "{}<svg{rest}{place} width=\"{width}\" height=\"{height}\" viewBox=\"{view_box}\" preserveAspectRatio=\"{ratio}\"{}",
        &svg[..start],
        &svg[end..]
    ))
}

#[cfg(test)]
mod covering_tests {
    use gpui_kit::{Bounds, point, size};

    use super::{Kept, covering, data_svg, laid};

    /// Laid at its own size, a document keeps its shape as it says it does: one that stretches still does.
    #[test]
    fn a_document_says_how_its_shape_is_kept() {
        let at = Bounds::new(point(0., 0.), size(17.5, 9.));
        let ratio = |own: &str| {
            let svg = format!(r#"<svg width="1" height="1" viewBox="0 0 1 1"{own}><path/></svg>"#);
            let laid = laid(&svg, at, (18, 9), None).unwrap();
            let (_, after) = laid.split_once("preserveAspectRatio=\"").unwrap();
            after.split('"').next().unwrap().to_owned()
        };
        assert_eq!(ratio(r#" preserveAspectRatio="none""#), "none");
        assert_eq!(ratio(""), "xMidYMid");
    }

    /// A recording's still is its first frame, and one picture that doesn't move.
    #[test]
    fn a_still_is_the_first_frame() {
        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            for ink in [[250, 0, 0, 255], [0, 0, 250, 255]] {
                let frame = image::RgbaImage::from_pixel(4, 2, image::Rgba(ink));
                encoder.encode_frame(image::Frame::new(frame)).unwrap();
            }
        }
        let moves = super::raster(&gif).unwrap();
        let still = super::first_frame(&moves).unwrap();
        assert_eq!(still.size(0), moves.size(0));
        assert_eq!(still.frame_count(), 1);
        assert_eq!(still.as_bytes(0), moves.as_bytes(0));
        // GPUI's pixels are blue first.
        assert_eq!(still.as_bytes(0).unwrap()[..4], [0, 0, 250, 255]);
    }

    /// In its place in a larger document, its own root's size and place replaced, and only those.
    #[test]
    fn lays_a_document_at_a_place() {
        let svg =
            "<svg width=\"16\" height=\"16\" viewBox=\"0 0 24 24\" fill=\"none\"><path/></svg>";
        let at = Bounds {
            origin: point(0.5, 0.25),
            size: size(15.5, 15.5),
        };
        let laid = laid(svg, at, (16, 17), Some("none")).expect("a document");
        assert!(laid.contains(
            "<svg fill=\"none\" x=\"0.5\" y=\"0.25\" width=\"15.5\" height=\"15.5\" viewBox=\"0 0 24 24\" \
             preserveAspectRatio=\"none\"><path/></svg></svg>"
        ), "{laid}");
        assert!(laid.contains("width=\"16\" height=\"17\">"), "{laid}");
    }

    #[test]
    fn reads_a_document_from_its_address() {
        assert_eq!(
            data_svg("data:image/svg+xml,%3Csvg%2F%3E").as_deref(),
            Some("<svg/>")
        );
        assert_eq!(data_svg("data:image/png;base64,AA"), None);
    }

    #[test]
    fn a_cover_takes_the_boxs_shape_and_keeps_the_top() {
        let laid = covering(r#"<svg width="20" height="10"><g/></svg>"#, 4, 3, Kept::Top).unwrap();
        assert_eq!(
            laid,
            r#"<svg width="4" height="3" viewBox="0 0 20 10" preserveAspectRatio="xMidYMin slice"><g/></svg>"#
        );
    }
}

/// An SVG document filling its box: `Picture::new(svg)`, where `svg` is a whole document whose root says its
/// `width` and `height` in CSS px (its `viewBox` is laid into them as a browser lays it, `xMidYMid meet`).
pub struct Picture {
    svg: SharedString,
    kept: bool,
    /// Drawn at this many pixels whatever its box, and stretched to it, as a `<canvas>` of that size is.
    pixels: Option<(i32, i32)>,
    /// Its own size in CSS px, where that is what lays it out ([`Picture::contained`]).
    natural: Option<(f32, f32)>,
    intrinsic: Option<(f32, f32)>,
    image: bool,
    /// Laid to cover its box, rather than fit inside it.
    cover: Option<Kept>,
    /// Kept a square in the middle of its box.
    square: bool,
    /// How round its corners are drawn.
    corners: Corners<Pixels>,
}

/// `svg` as pixels, as large as a square of `room` CSS px holds it, its shape kept (`object-fit: contain`), at `scale`
/// device pixels to each: for what takes a decoded picture, as a filter does.
pub fn pixels(svg: &str, room: f32, scale: f32, cx: &App) -> Option<Arc<RenderImage>> {
    let (width, height) = natural(svg).filter(|(width, height)| *width > 0. && *height > 0.)?;
    let fit = room * scale / width.max(height);
    let side = |own: f32| DevicePixels(((own * fit).round() as i32).max(1));
    let renderer = cx.svg_renderer();
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    (renderer.render_parsed(&parsed, SvgSize::ExactSize(size(side(width), side(height))))).ok()
}

/// A document's own size: its root's `width` and `height`, or its `viewBox`'s.
fn natural(svg: &str) -> Option<(f32, f32)> {
    let root = &svg[svg.find("<svg")?..];
    let root = &root[..root.find('>')?];
    let attr = |name: &str| {
        let from = root.find(&format!(" {name}=\""))? + name.len() + 3;
        root[from..].split('"').next()
    };
    let length = |name: &str| attr(name)?.trim_end_matches("px").parse::<f32>().ok();
    if let (Some(width), Some(height)) = (length("width"), length("height")) {
        return Some((width, height));
    }
    let sides: Vec<f32> = attr("viewBox")?
        .split([' ', ','])
        .filter_map(|side| side.parse().ok())
        .collect();
    match sides.as_slice() {
        [_, _, width, height] => Some((*width, *height)),
        _ => None,
    }
}

/// What a document is told apart by.
fn document(svg: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    svg.hash(&mut hasher);
    hasher.finish()
}

impl Picture {
    /// Lets what was drawn of `documents` go, in every colour and size: something shown once, which nothing else pushes
    /// out. One still painted goes once it isn't.
    pub fn let_go<'a>(documents: impl IntoIterator<Item = &'a str>, cx: &mut App) {
        let gone: Vec<u64> = documents.into_iter().map(document).collect();
        let drawn = &mut cx.default_global::<Drawn>().0;
        drawn.let_go(|(document, ..)| gone.contains(document));
    }

    pub fn new(svg: impl Into<SharedString>) -> Picture {
        Picture {
            svg: svg.into(),
            kept: true,
            pixels: None,
            natural: None,
            intrinsic: None,
            image: false,
            cover: None,
            square: false,
            corners: Corners::default(),
        }
    }

    /// A frame of something that moves: drawn each time it is painted, and let go once it has been shown, since the
    /// next frame is another picture.
    pub fn moving(svg: impl Into<SharedString>) -> Picture {
        Picture {
            svg: svg.into(),
            kept: false,
            pixels: None,
            natural: None,
            intrinsic: None,
            image: false,
            cover: None,
            square: false,
            corners: Corners::default(),
        }
    }

    /// As an `<img>`: it fills its box as that is snapped to pixels, where an `<svg>` stays as large as it is laid out.
    pub fn image(mut self) -> Picture {
        self.image = true;
        self
    }

    /// As an `<img>` with `object-fit: cover`, at the `object-position` `kept` says.
    pub fn covering(mut self, kept: Kept) -> Picture {
        self.cover = Some(kept);
        self
    }

    /// A square drawing that stays one, in the middle of its box, whatever box its style gives it: an icon 12px wide in
    /// a line of 18, as a browser keeps the shape of an `<svg>`'s `viewBox`.
    pub fn square(mut self) -> Picture {
        self.square = true;
        self
    }

    /// As an `<img>` with `max-width: 100%; max-height: 100%`: the document's own size, or as much of it as its room
    /// takes, its shape kept.
    pub fn contained(mut self) -> Picture {
        self.natural = natural(&self.svg);
        self
    }

    /// As an `<img>` at a share of its box (`width: 100%`): it fills the box it is given, and where what holds it is
    /// as wide as what is in it, it asks for the document's own width.
    pub fn intrinsic(mut self) -> Picture {
        self.intrinsic = natural(&self.svg);
        self
    }

    /// Its corners rounded, as those of a rounded box that clips it are.
    pub fn corners(mut self, corners: Corners<Pixels>) -> Picture {
        self.corners = corners;
        self
    }

    /// What a `<canvas>` `width` by `height` pixels shows: the document drawn once at that size, whatever the scale,
    /// and stretched to its box, smoothed, as a browser stretches a canvas.
    pub fn canvas(svg: impl Into<SharedString>, width: i32, height: i32) -> Picture {
        Picture {
            svg: svg.into(),
            kept: true,
            pixels: Some((width, height)),
            natural: None,
            intrinsic: None,
            image: false,
            cover: None,
            square: false,
            corners: Corners::default(),
        }
    }
}

/// The pictures drawn so far, by their document, how it is laid, its colour and size in device pixels.
#[derive(Default)]
struct Drawn(Pictures<(u64, u64, u32, i32, i32)>);

impl Global for Drawn {}

/// A picture in pixels ([`raster`]) as a browser sets an `<img>`: as wide as it is, or as `wide` says, no wider than its
/// room, and as tall as its width then makes it.
pub struct Raster {
    image: Arc<RenderImage>,
    wide: Option<f32>,
    corner: Pixels,
}

impl Raster {
    pub fn new(image: Arc<RenderImage>) -> Raster {
        Raster {
            image,
            wide: None,
            corner: px(0.),
        }
    }

    pub fn wide(mut self, wide: Option<f32>) -> Raster {
        self.wide = wide;
        self
    }

    pub fn corner(mut self, corner: Pixels) -> Raster {
        self.corner = corner;
        self
    }
}

impl Element for Raster {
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
        _: &mut App,
    ) -> (LayoutId, ()) {
        let pixels = self.image.size(0);
        let (width, height) = (
            i32::from(pixels.width).max(1) as f32,
            i32::from(pixels.height).max(1) as f32,
        );
        let wide = self.wide.unwrap_or(width);
        let laid = window.request_measured_layout(Style::default(), move |known, room, _, _| {
            let across = match (known.width, room.width) {
                (Some(known), _) => f32::from(known),
                (None, AvailableSpace::Definite(room)) => wide.min(f32::from(room)),
                (None, _) => wide,
            };
            let laid = size(px(across), px(across * height / width));
            crate::text::inline::keeps_its_shape(laid);
            laid
        });
        (laid, ())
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
        if !self.image.play(bounds, window, cx) {
            return;
        }
        let corners = Corners::all(self.corner);
        let _ = window.paint_image(bounds, bounds, corners, self.image.clone(), 0, false);
    }
}

impl Element for Picture {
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
        if let Some((width, height)) = self.natural {
            let laid =
                window.request_measured_layout(Style::default(), move |known, room, _, _| {
                    // Down, it is as tall as its width makes it where nothing says how tall its room is; across, a share
                    // of a room not known yet is nothing.
                    let across = match room.width {
                        AvailableSpace::Definite(room) => f32::from(room),
                        AvailableSpace::MinContent => 0.,
                        AvailableSpace::MaxContent => f32::MAX,
                    };
                    let down = match room.height {
                        AvailableSpace::Definite(room) => f32::from(room),
                        _ => f32::MAX,
                    };
                    let across = known.width.map_or(across, f32::from);
                    let down = known.height.map_or(down, f32::from);
                    let fit = (across / width).min(down / height).min(1.);
                    size(px(width * fit), px(height * fit))
                });
            return (laid, ());
        }
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        let Some((width, height)) = self.intrinsic else {
            return (window.request_layout(style, None, cx), ());
        };
        let laid = window.request_measured_layout(style, move |known, room, _, _| {
            let across = known.width.map_or_else(
                || match room.width {
                    AvailableSpace::Definite(room) => f32::from(room),
                    AvailableSpace::MinContent => 0.,
                    AvailableSpace::MaxContent => width,
                },
                f32::from,
            );
            let down = known.height.map_or(across * height / width, f32::from);
            size(px(across), px(down))
        });
        (laid, ())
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
        self.draw(bounds, window, cx);
    }
}

impl Picture {
    /// Draws it in `bounds`, while something is painted.
    pub(super) fn draw(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let bounds = match self.square {
            true => squared(bounds),
            false => bounds,
        };
        // The box snapped to device pixels as Chromium snaps one (each edge to the nearest, a half going up), so the
        // picture is drawn one pixel for one where a browser draws it. An `<img>` fills it; an `<svg>` starts at its corner
        // as large as it is laid out, and is cut where the box ends ([`Self::own_size`]). A canvas's picture is stretched to
        // its box unsnapped, as a browser stretches one.
        // Under a `transform: scale()` it is drawn again where that puts it, as a browser draws an `<svg>` ([`Self::scaled`]).
        if self.scaled(bounds, window, cx) {
            return;
        }
        let scale = window.scale_factor();
        let edge = |logical: Pixels| (f32::from(logical) * scale + 0.5).floor();
        let (left, top) = (edge(bounds.left()), edge(bounds.top()));
        let (right, bottom) = (edge(bounds.right()), edge(bounds.bottom()));
        let (width, height) = self
            .pixels
            .unwrap_or(((right - left) as i32, (bottom - top) as i32));
        let laid = bounds.size.map(|length| f32::from(length) * scale);
        let own = self.own_size(laid, (width, height));
        let bounds = match self.pixels {
            Some(_) => bounds,
            // What is moved round it is put on a pixel first, and it is where that leaves it: GPUI rounds the two as one.
            None if !window.paint_scale().is_identity() => bounds,
            None => {
                let corner = |x: f32, y: f32| point(px(x / scale), px(y / scale));
                Bounds::from_corners(corner(left, top), corner(right, bottom))
            }
        };
        if width <= 0
            || height <= 0
            || bounds.size.width <= Pixels::ZERO
            || bounds.size.height <= Pixels::ZERO
        {
            return;
        }
        let Some(picture) = self.drawing(own.map(|own| (own, None)), (width, height), window, cx)
        else {
            return;
        };
        let _ = window.paint_image(bounds, bounds, self.corners, picture, 0, false);
    }

    /// Whether the scale it is under isn't one a picture was under as it was last drawn there ([`Scales`]).
    fn passes(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> bool {
        let mut hasher = DefaultHasher::new();
        window
            .window_handle()
            .window_id()
            .as_u64()
            .hash(&mut hasher);
        [bounds.origin.x, bounds.origin.y, bounds.size.width]
            .map(|at| f32::from(at).to_bits())
            .hash(&mut hasher);
        let (place, scale) = (hasher.finish(), window.paint_scale().scale);
        let passes = noted::<Scales, _>(cx, |scales| scales.passes(place, scale));
        if passes {
            // Drawn once more, to find it stays.
            window.request_animation_frame();
        }
        passes
    }

    /// The place of an `<svg>` laid out over `laid` device pixels in the whole ones its box is snapped to, where it isn't
    /// as large as they are: at their corner, its own size. `None` for one that fills them, and for an `<img>`.
    fn own_size(&self, laid: Size<f32>, whole: (i32, i32)) -> Option<Bounds<f32>> {
        let fills = self.image
            || self.pixels.is_some()
            || self.natural.is_some()
            || self.intrinsic.is_some()
            || self.cover.is_some();
        // To the 64th of a pixel that a length is laid out by.
        let laid = laid.map(|length| (length * 64.).round() / 64.);
        let same = laid == size(whole.0 as f32, whole.1 as f32);
        (!fills && !same).then_some(Bounds::new(point(0., 0.), laid))
    }

    /// Draws it under a scale, over the whole pixels it touches and in them where the scale puts it, to an eighth of one.
    /// Whether it did: not where nothing is scaled, nor for a canvas's, which is stretched, nor for a large one near its
    /// own size, as what pops open passes through, where one drawing stretched does.
    fn scaled(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> bool {
        const LARGE: f32 = 256. * 256.;
        let scaled = window.paint_scale();
        if scaled.is_identity() || self.pixels.is_some() {
            return false;
        }
        let shown = window.drawn_bounds(bounds);
        let eighth = |edge: f32| (edge * 8.).round() / 8.;
        let (left, top) = (eighth(shown.left().0), eighth(shown.top().0));
        let (right, bottom) = (eighth(shown.right().0), eighth(shown.bottom().0));
        let near = (0.9..=1.1).contains(&scaled.scale);
        // One that a scale goes through, as a dialog that opens has it, is stretched: drawn at each, a few cost the frame.
        // Where the scale is as it was, it stays, and it is drawn there.
        if near && ((right - left) * (bottom - top) > LARGE || Self::passes(bounds, window, cx)) {
            return false;
        }
        if right <= left || bottom <= top {
            return true;
        }
        let (x, y) = (left.floor(), top.floor());
        let whole = (
            (right.ceil() - x).max(1.) as i32,
            (bottom.ceil() - y).max(1.) as i32,
        );
        let at = Bounds {
            origin: point(left - x, top - y),
            size: size(right - left, bottom - top),
        };
        let Some(picture) = self.drawing(Some((at, Some("none"))), whole, window, cx) else {
            return true;
        };
        let device = window.scale_factor();
        let over = Bounds {
            origin: point(px(x / device), px(y / device)),
            size: size(px(whole.0 as f32 / device), px(whole.1 as f32 / device)),
        };
        let corners = self.corners.map(|radius| *radius * scaled.scale);
        window.without_paint_scale(|window| {
            let _ = window.paint_image(over, over, corners, picture, 0, false);
        });
        true
    }

    /// It drawn in `width` by `height` pixels: over all of them, or `at` a place in them, its shape kept there as is said
    /// (`preserveAspectRatio`), or as its document says, where it doesn't cover it.
    fn drawing(
        &self,
        at: Option<(Bounds<f32>, Option<&'static str>)>,
        (width, height): (i32, i32),
        window: &Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let current = window.text_style().color;
        let cover = self.cover;
        let draw = |cx: &App| {
            let svg = with_current_colour(&self.svg, current);
            let svg = match (at, cover) {
                (Some((at, ratio)), _) => {
                    let ratio = cover.map(Kept::align).or(ratio);
                    laid(&svg, at, (width, height), ratio).unwrap_or(svg)
                }
                (None, Some(kept)) => covering(&svg, width, height, kept).unwrap_or(svg),
                (None, None) => svg,
            };
            let renderer = cx.svg_renderer();
            // The kit's own documents, made by its code: one that doesn't parse leaves its box empty, as a browser
            // leaves a broken `<svg>`.
            renderer
                .parse_svg(svg.as_bytes())
                .and_then(|parsed| {
                    renderer.render_parsed(
                        &parsed,
                        SvgSize::ExactSize(size(DevicePixels(width), DevicePixels(height))),
                    )
                })
                .ok()
        };
        // Held by the frame that shows it alone: the window lets its pixels go once a frame no longer paints it.
        if !self.kept {
            return draw(cx);
        }
        let mut hasher = DefaultHasher::new();
        cover.hash(&mut hasher);
        if let Some((at, ratio)) = at {
            ratio.hash(&mut hasher);
            [at.origin.x, at.origin.y, at.size.width, at.size.height]
                .map(f32::to_bits)
                .hash(&mut hasher);
        }
        let laid = hasher.finish();
        let key = (document(&self.svg), laid, packed(current), width, height);
        if let Some(picture) = cx.default_global::<Drawn>().0.drawn(&key) {
            return Some(picture);
        }
        let picture = draw(cx)?;
        let drawn = &mut cx.default_global::<Drawn>().0;
        drawn.keep(key, picture.clone(), most(window));
        Some(picture)
    }
}

/// The last two scales the pictures of each place were drawn under, the newer last. By the place and not by the picture: one
/// that turns is another picture in each frame, always new, and would ask for the next for ever to find that it stays. Two,
/// as an icon fades into another that stands over it at a scale of its own.
#[derive(Default)]
struct Scales(HashMap<u64, [f32; 2]>);

impl Scales {
    const MOST: usize = 256;

    /// Whether `scale` is one that pictures at `place` go through, and not one they were drawn under already. What is new and
    /// as large as it is laid out goes through none.
    fn passes(&mut self, place: u64, scale: f32) -> bool {
        if let Some(last) = self.0.get_mut(&place) {
            let passes = !last.contains(&scale);
            if passes {
                *last = [last[1], scale];
            }
            return passes;
        }
        if self.0.len() >= Self::MOST {
            self.0.clear();
        }
        self.0.insert(place, [scale; 2]);
        scale != 1.
    }
}

/// The largest square in the middle of `bounds`.
fn squared(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let side = bounds.size.width.min(bounds.size.height);
    let room = |whole: Pixels| (whole - side) / 2.;
    Bounds {
        origin: bounds.origin + point(room(bounds.size.width), room(bounds.size.height)),
        size: size(side, side),
    }
}

/// A colour as one number, for telling pictures apart.
fn packed(colour: Hsla) -> u32 {
    let Rgba { r, g, b, a } = colour.to_rgb();
    let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u32;
    byte(r) << 24 | byte(g) << 16 | byte(b) << 8 | byte(a)
}

/// A colour as a document writes it, `rgba(…)`, its channels as the 8 bits a browser keeps of them.
pub fn css(colour: Hsla) -> String {
    let Rgba { r, g, b, a } = colour.to_rgb();
    let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
    format!(
        "rgba({},{},{},{})",
        byte(r),
        byte(g),
        byte(b),
        a.clamp(0., 1.)
    )
}

/// The document with its root's `color` set, which `currentColor` reads: each fill and stroke in it, so one that isn't
/// opaque fades each, as a browser draws it. A root that says `color="currentColor"` itself (Iconoir's) is given the
/// colour in its place, as the browser inherits it there.
fn with_current_colour(svg: &str, current: Hsla) -> String {
    let Some(open) = svg.find("<svg") else {
        return svg.to_string();
    };
    let at = open + "<svg".len();
    let root = &svg[at..at + svg[at..].find('>').unwrap_or(0)];
    if let Some(own) = root.find(r#" color=""#) {
        let value = at + own + r#" color=""#.len();
        if let Some(length) = svg[value..].find('"') {
            return format!(
                "{}{}{}",
                &svg[..value],
                css(current),
                &svg[value + length..]
            );
        }
    }
    format!(r#"{} color="{}"{}"#, &svg[..at], css(current), &svg[at..])
}

#[cfg(test)]
mod square_tests {
    use super::{Bounds, Picture, Scales, point, px, size, squared};

    /// Where nothing moves on, no frame is asked for: whatever is drawn there, and however many at once.
    #[test]
    fn a_picture_that_stays_goes_through_no_scale() {
        let mut scales = Scales::default();
        assert!(!scales.passes(1, 1.), "new, and at its size");
        // A dialog that opens takes it through some, and it stays at the last.
        assert!(scales.passes(2, 0.95));
        assert!(scales.passes(2, 0.98));
        assert!(scales.passes(2, 1.));
        assert!(!scales.passes(2, 1.));
        // Two over each other, each at its own.
        let mut frame = || [scales.passes(3, 1.), scales.passes(3, 0.6)];
        frame();
        assert_eq!([frame(), frame()], [[false; 2]; 2]);
    }

    /// Read from Chromium at a scale of 1.25, with a picture that fills its box: an `<svg>` 14px wide is 17.5 pixels of
    /// the 18 or 17 its box is snapped to, and an `<img>` all of them.
    #[test]
    fn an_svg_is_as_large_as_it_is_laid_out_and_an_image_as_its_box_is_drawn() {
        const SVG: &str = r#"<svg width="14" height="14"></svg>"#;
        let laid = size(17.5, 17.5);
        let own = Bounds::new(point(0., 0.), laid);
        assert_eq!(Picture::new(SVG).own_size(laid, (18, 18)), Some(own));
        assert_eq!(Picture::new(SVG).own_size(laid, (17, 17)), Some(own));
        assert_eq!(Picture::new(SVG).own_size(size(18., 18.), (18, 18)), None);
        let image = Picture::new(SVG).contained();
        assert_eq!(image.own_size(laid, (18, 18)), None);
        assert_eq!(Picture::new(SVG).image().own_size(laid, (18, 18)), None);
    }

    #[test]
    fn an_icon_keeps_its_shape_in_a_box_that_is_none() {
        let tall = Bounds::new(point(px(10.), px(20.)), size(px(12.), px(18.)));
        let kept = Bounds::new(point(px(10.), px(23.)), size(px(12.), px(12.)));
        assert_eq!(squared(tall), kept);
        assert_eq!(squared(kept), kept);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{DevicePixels, SvgRenderer, SvgSize, hsla, size};

    use super::with_current_colour;

    /// What resvg draws of a document, as RGBA pixels, at `side` device pixels square.
    fn drawn(svg: &str, side: i32) -> Vec<[u8; 4]> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let parsed = renderer.parse_svg(svg.as_bytes()).unwrap();
        let image = renderer
            .render_parsed(
                &parsed,
                SvgSize::ExactSize(size(DevicePixels(side), DevicePixels(side))),
            )
            .unwrap();
        image
            .as_bytes(0)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[b, g, r, a]| [*r, *g, *b, *a])
            .collect()
    }

    /// Many pictures read, those drawn a while ago go as another is; few, or drawn since, they stay.
    #[test]
    fn a_picture_not_drawn_for_a_while_is_let_go_among_many() {
        use super::{READ, READ_FOR, Read};
        use crate::harness::app;
        use gpui_kit::{ImageCacheItem, Resource, SharedUri};
        let mut read = Read::default();
        app().update(|cx| {
            let start = cx.background_executor().now();
            for at in 0..READ {
                let src = format!("althar-picture://shot/{at}");
                let item = ImageCacheItem::new(&Resource::Uri(SharedUri::from(src.clone())), cx);
                read.make_room(start + READ_FOR * 2);
                read.0.insert(src.into(), (item, start));
            }
            assert_eq!(read.0.len(), READ);
            read.make_room(start + READ_FOR / 2);
            assert_eq!(read.0.len(), READ);
            read.0.values_mut().next().unwrap().1 = start + READ_FOR;
            read.make_room(start + READ_FOR + READ_FOR / 2);
            assert_eq!(read.0.len(), 1);
        });
    }

    #[test]
    fn current_colour_is_the_text_s() {
        let svg = with_current_colour(
            r#"<svg width="4" height="4" viewBox="0 0 4 4" xmlns="http://www.w3.org/2000/svg"><rect width="4" height="4" fill="currentColor"/></svg>"#,
            hsla(0., 1., 0.5, 1.),
        );
        assert!(
            drawn(&svg, 4)
                .iter()
                .all(|pixel| *pixel == [255, 0, 0, 255])
        );
    }

    /// Each fill in a colour that isn't opaque is faded, so where two meet they're darker, as a browser draws them.
    #[test]
    fn a_colour_that_is_not_opaque_fades_each_fill() {
        let svg = with_current_colour(
            r#"<svg width="4" height="4" viewBox="0 0 4 4" xmlns="http://www.w3.org/2000/svg"><rect width="4" height="4" fill="currentColor"/><rect width="2" height="4" fill="currentColor"/></svg>"#,
            hsla(0., 0., 0., 0.5),
        );
        let pixels = drawn(&svg, 4);
        assert_eq!(pixels[0][3], 192);
        assert_eq!(pixels[3][3], 128);
    }

    /// A root that names its own colour `currentColor`, as Iconoir's do, takes the text's in its place.
    #[test]
    fn a_root_s_own_current_colour_is_the_text_s() {
        let svg = with_current_colour(
            r#"<svg width="4" height="4" viewBox="0 0 4 4" xmlns="http://www.w3.org/2000/svg" color="currentColor"><rect width="4" height="4" fill="currentColor"/></svg>"#,
            hsla(0., 1., 0.5, 1.),
        );
        assert_eq!(svg.matches("color=").count(), 1);
        assert!(
            drawn(&svg, 4)
                .iter()
                .all(|pixel| *pixel == [255, 0, 0, 255])
        );
    }

    /// A `viewBox` that isn't square sits in the middle of a square box, as `xMidYMid meet` sets it.
    #[test]
    fn lays_the_view_box_in_as_a_browser_does() {
        let svg = r#"<svg width="4" height="4" viewBox="0 0 4 2" xmlns="http://www.w3.org/2000/svg"><rect width="4" height="2" fill="black"/></svg>"#;
        let pixels = drawn(svg, 4);
        let alpha = |x: usize, y: usize| pixels[y * 4 + x][3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(0, 1), 255);
        assert_eq!(alpha(3, 2), 255);
        assert_eq!(alpha(3, 3), 0);
    }

    #[test]
    fn a_documents_own_size_is_its_roots() {
        let size = super::natural;
        assert_eq!(
            size(r#"<svg width="480" height="280px"><rect/></svg>"#),
            Some((480., 280.))
        );
        assert_eq!(size(r#"<svg viewBox="0 0 24 12"></svg>"#), Some((24., 12.)));
        assert_eq!(size("<svg></svg>"), None);
    }
}
