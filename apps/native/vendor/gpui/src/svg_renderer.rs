use crate::{
    AssetSource, DevicePixels, IsZero, RenderImage, Result, SharedString, Size,
    fitted_image::may_be_decoded, swap_rgba_pa_to_bgra,
};
use gpui_util::collections::FxHashMap;
use image::Frame;
use parking_lot::Mutex;
use resvg::tiny_skia::Pixmap;
use smallvec::SmallVec;
use std::{
    borrow::Cow,
    hash::Hash,
    path::Path,
    sync::{Arc, LazyLock, OnceLock},
};

#[cfg(target_os = "macos")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Apple Color Emoji", ".AppleColorEmojiUI"];

#[cfg(target_os = "windows")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Segoe UI Emoji", "Segoe UI Symbol"];

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const EMOJI_FONT_FAMILIES: &[&str] = &[
    "Noto Color Emoji",
    "Emoji One",
    "Twitter Color Emoji",
    "JoyPixels",
];

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux",
    target_os = "freebsd",
)))]
const EMOJI_FONT_FAMILIES: &[&str] = &[];

fn is_emoji_presentation(c: char) -> bool {
    static EMOJI_PRESENTATION_REGEX: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new("\\p{Emoji_Presentation}").unwrap());
    let mut buf = [0u8; 4];
    EMOJI_PRESENTATION_REGEX.is_match(c.encode_utf8(&mut buf))
}

fn font_has_char(db: &usvg::fontdb::Database, id: usvg::fontdb::ID, ch: char) -> bool {
    db.with_face_data(id, |font_data, face_index| {
        ttf_parser::Face::parse(font_data, face_index)
            .ok()
            .and_then(|face| face.glyph_index(ch))
            .is_some()
    })
    .unwrap_or(false)
}

fn select_emoji_font(
    ch: char,
    fonts: &[usvg::fontdb::ID],
    db: &usvg::fontdb::Database,
    families: &[&str],
) -> Option<usvg::fontdb::ID> {
    for family_name in families {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(family_name)],
            weight: usvg::fontdb::Weight(400),
            stretch: usvg::fontdb::Stretch::Normal,
            style: usvg::fontdb::Style::Normal,
        };

        let Some(id) = db.query(&query) else {
            continue;
        };

        if fonts.contains(&id) || !font_has_char(db, id, ch) {
            continue;
        }

        return Some(id);
    }

    None
}

/// When rendering SVGs, we render them at twice the size to get a higher-quality result.
pub const SMOOTH_SVG_SCALE_FACTOR: f32 = 2.;

#[derive(Clone, PartialEq, Hash, Eq)]
#[expect(missing_docs)]
pub struct RenderSvgParams {
    pub path: SharedString,
    pub size: Size<DevicePixels>,
}

#[derive(Clone)]
/// A struct holding everything necessary to render SVGs.
pub struct SvgRenderer {
    asset_source: Arc<dyn AssetSource>,
    usvg_options: Arc<usvg::Options<'static>>,
    app_fonts: Arc<Mutex<AppFonts>>,
}

/// What the app has said of the fonts SVG text is drawn in, beyond the system's.
#[derive(Default)]
struct AppFonts {
    /// Fonts added since the font database last took them in: it is built on the first SVG text.
    added: Vec<Cow<'static, [u8]>>,
    /// The families each aliased `font-family` name may resolve to, by the name in lower case.
    aliases: FxHashMap<String, Vec<String>>,
}

/// A parsed SVG document that can be rasterized at any scale.
///
/// Produced by [`SvgRenderer::parse_svg`] and rasterized by
/// [`SvgRenderer::render_parsed`]. Parsing resolves fonts and converts text
/// to paths, so callers that need to rasterize the same SVG at multiple
/// scales should retain this value to avoid re-paying the parse cost.
pub struct ParsedSvg(usvg::Tree);

/// The font of an SVG `<text>` element, as the values of its presentation attributes.
#[derive(Clone, Copy, Debug)]
pub struct SvgTextFont<'a> {
    /// The `font-family` list.
    pub family: &'a str,
    /// The `font-size`, in pixels.
    pub size: f32,
    /// The `font-weight`.
    pub weight: &'a str,
    /// The `font-style`.
    pub style: &'a str,
}

/// The size in which to rasterize the SVG.
#[derive(Clone, Copy)]
pub enum SvgSize {
    /// A width in device pixels. The SVG retains its aspect ratio.
    Size(Size<DevicePixels>),
    /// An exact width and height in device pixels.
    ExactSize(Size<DevicePixels>),
    /// A logical scaling factor to apply to the size provided by the SVG.
    ScaleFactor(f32),
}

impl From<f32> for SvgSize {
    fn from(scale_factor: f32) -> Self {
        Self::ScaleFactor(scale_factor)
    }
}

/// What an SVG's `<image>` may show: a picture written in the document itself, as a browser has it of an SVG drawn as a
/// picture. Never one it names: usvg would read a file by its path, whoever wrote the SVG, and wait on a pipe for ever.
fn pictures_within() -> usvg::ImageHrefResolver<'static> {
    let within = usvg::ImageHrefResolver::default_data_resolver();
    usvg::ImageHrefResolver {
        resolve_data: Box::new(move |mime, data, options| {
            may_be_unpacked(&data).ok()?;
            let kind = within(mime, data, options)?;
            let (bytes, format) = match &kind {
                usvg::ImageKind::JPEG(bytes) => (bytes, image::ImageFormat::Jpeg),
                usvg::ImageKind::PNG(bytes) => (bytes, image::ImageFormat::Png),
                usvg::ImageKind::GIF(bytes) => (bytes, image::ImageFormat::Gif),
                usvg::ImageKind::WEBP(bytes) => (bytes, image::ImageFormat::WebP),
                usvg::ImageKind::SVG(_) => return Some(kind),
            };
            may_be_decoded(bytes, format).ok()?;
            Some(kind)
        }),
        resolve_string: Box::new(|_, _| None),
    }
}

/// The most of an SVG packed with gzip that is unpacked: gzip makes at most a thousandth of what it packs, and usvg unpacks
/// it whole, however much that is.
const MOST_PACKED: usize = 128 * 1024;

/// Whether an SVG is one that can be held once unpacked, where it is packed.
fn may_be_unpacked(bytes: &[u8]) -> Result<(), usvg::Error> {
    if bytes.starts_with(&[0x1f, 0x8b]) && bytes.len() > MOST_PACKED {
        return Err(usvg::Error::MalformedGZip);
    }
    Ok(())
}

impl SvgRenderer {
    /// Creates a new SVG renderer with the provided asset source.
    pub fn new(asset_source: Arc<dyn AssetSource>) -> Self {
        static SYSTEM_FONT_DB: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            Arc::new(db)
        });

        // Build the enriched font DB lazily on first SVG render rather than
        // eagerly at construction time. This avoids the expensive deep-clone
        // of the system font database for code paths that never render SVGs
        // (e.g. tests).
        let enriched_fontdb = Arc::new(OnceLock::<Mutex<FontDatabase>>::new());
        let app_fonts = Arc::new(Mutex::new(AppFonts::default()));

        let font_resolver = Box::new({
            let asset_source = asset_source.clone();
            let enriched_fontdb = enriched_fontdb.clone();
            let app_fonts = app_fonts.clone();
            move |font: &usvg::Font, db: &mut Arc<usvg::fontdb::Database>| {
                let fontdb = enriched_fontdb.get_or_init(|| {
                    let mut db = (**SYSTEM_FONT_DB).clone();
                    load_bundled_fonts(&*asset_source, &mut db);
                    fix_generic_font_families(&mut db);
                    Mutex::new(FontDatabase {
                        database: Arc::new(db),
                        owned_faces: FxHashMap::default(),
                        remaining_owned_bytes: MAX_OWNED_FONT_BYTES,
                        fallback_faces: FxHashMap::default(),
                    })
                });
                let mut app_fonts = app_fonts.lock();
                let added = std::mem::take(&mut app_fonts.added);
                if !added.is_empty() || db.is_empty() {
                    let mut fontdb = fontdb.lock();
                    if !added.is_empty() {
                        let database = Arc::make_mut(&mut fontdb.database);
                        for font in added {
                            database.load_font_source(usvg::fontdb::Source::Binary(Arc::new(font)));
                        }
                        // A character no font had may have one now.
                        fontdb.fallback_faces.clear();
                    }
                    *db = fontdb.database.clone();
                }
                let id = select_font(font, db, &app_fonts.aliases).or_else(|| {
                    // fontdb doesn't recognize CSS system font keywords like "system-ui"
                    // or "ui-sans-serif", so fall back to sans-serif before any face.
                    let sans_query = usvg::fontdb::Query {
                        families: &[usvg::fontdb::Family::SansSerif],
                        ..Default::default()
                    };
                    db.query(&sans_query)
                        .or_else(|| db.faces().next().map(|f| f.id))
                })?;
                Some(fontdb.lock().owned_face(db, id))
            }
        });
        let default_fallback_selection = usvg::FontResolver::default_fallback_selector();
        let fallback_selection = Box::new(
            move |ch: char, fonts: &[usvg::fontdb::ID], db: &mut Arc<usvg::fontdb::Database>| {
                let mut select = |fonts: &[usvg::fontdb::ID]| {
                    if is_emoji_presentation(ch) {
                        if let Some(id) =
                            select_emoji_font(ch, fonts, db.as_ref(), EMOJI_FONT_FAMILIES)
                        {
                            return Some(id);
                        }
                    }

                    default_fallback_selection(ch, fonts, db)
                };
                let Some(fontdb) = enriched_fontdb.get() else {
                    return select(fonts);
                };
                let face = cached_fallback_face(fontdb, ch, fonts, select)?;
                let owned_face = fontdb.lock().owned_face(db, face);
                Some(if fonts.contains(&owned_face) {
                    face
                } else {
                    owned_face
                })
            },
        );
        let options = usvg::Options {
            font_resolver: usvg::FontResolver {
                select_font: font_resolver,
                select_fallback: fallback_selection,
            },
            image_href_resolver: pictures_within(),
            ..Default::default()
        };
        Self {
            asset_source,
            usvg_options: Arc::new(options),
            app_fonts,
        }
    }

    /// Adds fonts for SVG text to be drawn in, beside the system's. SVG text is resolved against a font
    /// database of its own, which knows nothing of the fonts an app loads from memory with
    /// [`TextSystem::add_fonts`](crate::TextSystem::add_fonts) until they are added here too.
    pub fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) {
        self.app_fonts.lock().added.extend(fonts);
    }

    /// Makes `name` in an SVG's `font-family` resolve to the first of `families` the font database has.
    /// `name`, read without regard to case, is a generic family (`sans-serif`, `monospace`, …), which is then
    /// one of `families` rather than the system's choice, or a name the database may have no family by,
    /// such as a CSS system font keyword (`system-ui`, …) or a font this system substitutes another for
    /// (`Arial`): a family that is there by that name is still itself. `serif` is also what a `font-family`
    /// none of whose families is found falls back to.
    pub fn alias_font_family(
        &self,
        name: &str,
        families: impl IntoIterator<Item = impl Into<String>>,
    ) {
        self.app_fonts.lock().aliases.insert(
            name.to_ascii_lowercase(),
            families.into_iter().map(Into::into).collect(),
        );
    }

    /// Parses SVG data into a [`ParsedSvg`] that can be rasterized at any scale.
    pub fn parse_svg(&self, bytes: &[u8]) -> Result<ParsedSvg, usvg::Error> {
        may_be_unpacked(bytes)?;
        usvg::Tree::from_data(bytes, &self.usvg_options).map(ParsedSvg)
    }

    /// Returns the advance of `text` drawn by this renderer as a single line of SVG `<text>`.
    pub fn measure_text_width(
        &self,
        text: &str,
        font: &SvgTextFont<'_>,
    ) -> Result<f32, usvg::Error> {
        let mut svg = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><text xml:space="preserve" text-decoration="underline" font-family=""#,
        );
        push_xml_escaped(&mut svg, font.family);
        svg.push_str(r#"" font-weight=""#);
        push_xml_escaped(&mut svg, font.weight);
        svg.push_str(r#"" font-style=""#);
        push_xml_escaped(&mut svg, font.style);
        let size = font.size;
        svg.push_str(&format!(r#"" font-size="{size}">"#));
        push_xml_escaped(&mut svg, text);
        svg.push_str("</text></svg>");

        let tree = usvg::Tree::from_str(&svg, &self.usvg_options)?;
        Ok(underline_width(tree.root()))
    }

    /// Rasterizes a previously parsed SVG into an image buffer.
    pub fn render_parsed(
        &self,
        svg: &ParsedSvg,
        size: impl Into<SvgSize>,
    ) -> Result<Arc<RenderImage>, usvg::Error> {
        let (size, image_scale_factor) = match size.into() {
            SvgSize::Size(size) => (SvgSize::Size(size), 1.0),
            SvgSize::ExactSize(size) => (SvgSize::ExactSize(size), 1.0),
            SvgSize::ScaleFactor(scale_factor) => (
                SvgSize::ScaleFactor(scale_factor * SMOOTH_SVG_SCALE_FACTOR),
                SMOOTH_SVG_SCALE_FACTOR,
            ),
        };
        let pixmap = rasterize_tree(&svg.0, size)?;
        let mut buffer =
            image::ImageBuffer::from_raw(pixmap.width(), pixmap.height(), pixmap.take()).unwrap();

        for pixel in buffer.chunks_exact_mut(4) {
            swap_rgba_pa_to_bgra(pixel);
        }

        let mut image = RenderImage::new(SmallVec::from_const([Frame::new(buffer)]));
        image.scale_factor = image_scale_factor;
        Ok(Arc::new(image))
    }

    /// Renders the given bytes into an image buffer.
    pub fn render_single_frame(
        &self,
        bytes: &[u8],
        scale_factor: f32,
    ) -> Result<Arc<RenderImage>, usvg::Error> {
        let svg = self.parse_svg(bytes)?;
        self.render_parsed(&svg, scale_factor)
    }

    pub(crate) fn render_alpha_mask(
        &self,
        params: &RenderSvgParams,
        bytes: Option<&[u8]>,
    ) -> Result<Option<(Size<DevicePixels>, Vec<u8>)>> {
        anyhow::ensure!(!params.size.is_zero(), "can't render at a zero size");

        let render_pixmap = |bytes| {
            let pixmap = self.render_pixmap(bytes, SvgSize::Size(params.size))?;

            // Convert the pixmap's pixels into an alpha mask.
            let size = Size::new(
                DevicePixels(pixmap.width() as i32),
                DevicePixels(pixmap.height() as i32),
            );
            let alpha_mask = pixmap
                .pixels()
                .iter()
                .map(|p| p.alpha())
                .collect::<Vec<_>>();

            Ok(Some((size, alpha_mask)))
        };

        if let Some(bytes) = bytes {
            render_pixmap(bytes)
        } else if let Some(bytes) = self.asset_source.load(&params.path)? {
            render_pixmap(&bytes)
        } else {
            Ok(None)
        }
    }

    fn render_pixmap(&self, bytes: &[u8], size: SvgSize) -> Result<Pixmap, usvg::Error> {
        let tree = self.parse_svg(bytes)?.0;
        rasterize_tree(&tree, size)
    }
}

fn rasterize_tree(tree: &usvg::Tree, size: SvgSize) -> Result<Pixmap, usvg::Error> {
    let began = std::time::Instant::now();
    let done = rasterize_tree_timed(tree, size);
    crate::profiler::trial("svg raster ms", began.elapsed().as_secs_f64() * 1000.);
    if let Ok(drawn) = &done {
        crate::profiler::trial("svg raster px", f64::from(drawn.width()) * f64::from(drawn.height()));
    }
    done
}

fn rasterize_tree_timed(tree: &usvg::Tree, size: SvgSize) -> Result<Pixmap, usvg::Error> {
    // Cap the size of the rendered pixmap to avoid texture allocation panics
    // Related issue: #56466
    const MAX_SIZE: f32 = 8192.0;

    let svg_size = tree.size();
    let (mut width, mut height) = match size {
        SvgSize::Size(size) => {
            let scale = i32::from(size.width) as f32 / svg_size.width();
            (svg_size.width() * scale, svg_size.height() * scale)
        }
        SvgSize::ExactSize(size) => (i32::from(size.width) as f32, i32::from(size.height) as f32),
        SvgSize::ScaleFactor(scale) => (svg_size.width() * scale, svg_size.height() * scale),
    };

    if width > MAX_SIZE {
        log::warn!("Attempted to render pixmap where width ({width}) > MAX_SIZE ({MAX_SIZE})");
    }
    if height > MAX_SIZE {
        log::warn!("Attempted to render pixmap where height ({height}) > MAX_SIZE ({MAX_SIZE})");
    }
    let scale = (MAX_SIZE / width).min(MAX_SIZE / height).min(1.0);
    width *= scale;
    height *= scale;

    // Render the SVG to a pixmap with the specified width and height: a small one with strokes several times wider, for how
    // much of each pixel their edges cover. Not where one is a pixel wide or less, which both Skia and tiny-skia draw as a
    // hairline.
    let (wide, tall) = (width as u32, height as u32);
    let larger = (width / svg_size.width()).min(height / svg_size.height());
    let wider = || thinnest_stroke(tree.root()).is_some_and(|thinnest| thinnest * larger > 1.);
    let (finer, down) = match wide.saturating_mul(tall) <= SMALL_AREA && wider() {
        true => (FINER, HALVES_DOWN),
        false => (1, 0.),
    };
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(wide * finer, tall).ok_or(usvg::Error::InvalidSize)?;

    let transform = resvg::tiny_skia::Transform::from_scale(
        width * finer as f32 / svg_size.width(),
        height / svg_size.height(),
    )
    .post_translate(0., down);

    resvg::render(tree, transform, &mut pixmap.as_mut());

    match finer {
        1 => Ok(pixmap),
        _ => averaged(&pixmap, finer).ok_or(usvg::Error::InvalidSize),
    }
}

/// The width of the thinnest stroke in `group`, as large as it says it is; `None` where nothing in it is stroked.
fn thinnest_stroke(group: &usvg::Group) -> Option<f32> {
    let width = |node: &usvg::Node| match node {
        usvg::Node::Group(group) => thinnest_stroke(group),
        usvg::Node::Path(path) => {
            let (across, down) = path.abs_transform().get_scale();
            path.stroke()
                .map(|stroke| stroke.width().get() * across.min(down))
        }
        _ => None,
    };
    group.children().iter().filter_map(width).reduce(f32::min)
}

/// How many times wider a stroked SVG no larger than [`SMALL_AREA`] is drawn, then averaged. tiny-skia puts an edge to a
/// quarter of a pixel each way, where Skia's analytic rasterizer does so down alone (`SkAnalyticEdge::SnapY`) and works
/// out what an edge covers across: an icon's stroke 1.25 pixels wide, its edges at eighths, was drawn as 1.
const FINER: u32 = 4;
/// How far down, in pixels, such a drawing is moved: an edge halfway between two quarters goes to the lower, as Skia's
/// does.
const HALVES_DOWN: f32 = 1. / 64.;
/// In pixels: an icon's, not a picture's, whose drawing it would make dear.
const SMALL_AREA: u32 = 96 * 96;

/// `pixmap` a `by`th as wide, each pixel the average of those it is made of.
fn averaged(pixmap: &Pixmap, by: u32) -> Option<Pixmap> {
    let mut narrow = Pixmap::new(pixmap.width() / by, pixmap.height())?;
    let wide = pixmap.data().chunks_exact(by as usize * 4);
    for (pixel, from) in narrow.data_mut().chunks_exact_mut(4).zip(wide) {
        for (channel, value) in pixel.iter_mut().enumerate() {
            let sum: u32 = (from.iter().skip(channel).step_by(4))
                .map(|&one| u32::from(one))
                .sum();
            *value = ((sum + by / 2) / by) as u8;
        }
    }
    Some(narrow)
}

const MAX_OWNED_FONT_BYTES: u64 = 64 * 1024 * 1024;

struct FontDatabase {
    database: Arc<usvg::fontdb::Database>,
    owned_faces: FxHashMap<usvg::fontdb::ID, usvg::fontdb::ID>,
    remaining_owned_bytes: u64,
    fallback_faces: FxHashMap<(usvg::fontdb::ID, char), Option<usvg::fontdb::ID>>,
}

impl FontDatabase {
    fn owned_face(
        &mut self,
        db: &mut Arc<usvg::fontdb::Database>,
        id: usvg::fontdb::ID,
    ) -> usvg::fontdb::ID {
        let Some(usvg::fontdb::Source::File(path)) = db.face(id).map(|face| face.source.clone())
        else {
            return id;
        };
        if !self.owned_faces.contains_key(&id) {
            self.own_font_file(&path);
        }
        *db = self.database.clone();
        self.owned_faces.get(&id).copied().unwrap_or(id)
    }

    fn own_font_file(&mut self, path: &Path) {
        let file_faces = self
            .database
            .faces()
            .filter(|face| {
                matches!(&face.source, usvg::fontdb::Source::File(face_path) if face_path == path)
            })
            .map(|face| (face.id, face.index))
            .collect::<Vec<_>>();
        let remaining_owned_bytes = self.remaining_owned_bytes;
        let data = std::fs::metadata(path).and_then(|metadata| {
            (metadata.len() <= remaining_owned_bytes)
                .then(|| std::fs::read(path))
                .transpose()
        });
        let owned_ids = match data {
            Ok(Some(data)) if data.len() as u64 <= remaining_owned_bytes => {
                let size = data.len() as u64;
                let owned_ids = Arc::make_mut(&mut self.database)
                    .load_font_source(usvg::fontdb::Source::Binary(Arc::new(data)));
                if !owned_ids.is_empty() {
                    self.remaining_owned_bytes -= size;
                }
                owned_ids
            }
            Ok(_) => Default::default(),
            Err(error) => {
                log::warn!("Failed to read font {path:?}: {error}");
                Default::default()
            }
        };
        for (id, index) in file_faces {
            let owned_id = owned_ids
                .iter()
                .copied()
                .find(|owned_id| {
                    self.database
                        .face(*owned_id)
                        .is_some_and(|face| face.index == index)
                })
                .unwrap_or(id);
            self.owned_faces.insert(id, owned_id);
        }
    }
}

const MAX_CACHED_FALLBACK_FACES: usize = 16 * 1024;

fn cached_fallback_face(
    fontdb: &Mutex<FontDatabase>,
    ch: char,
    fonts: &[usvg::fontdb::ID],
    mut select: impl FnMut(&[usvg::fontdb::ID]) -> Option<usvg::fontdb::ID>,
) -> Option<usvg::fontdb::ID> {
    let Some(base) = fonts.first() else {
        return select(fonts);
    };
    let key = (*base, ch);
    let cached_face = fontdb.lock().fallback_faces.get(&key).copied();
    let face = match cached_face {
        Some(face) => face,
        None => {
            let face = select(&fonts[..1]);
            let fallback_faces = &mut fontdb.lock().fallback_faces;
            if fallback_faces.len() < MAX_CACHED_FALLBACK_FACES {
                fallback_faces.insert(key, face);
            }
            face
        }
    };
    match face {
        Some(face) if fonts.contains(&face) => select(fonts),
        face => face,
    }
}

/// The face an SVG text's font resolves to: what [`usvg::FontResolver::default_font_selector`] finds, with
/// each family the app has aliased tried as its aliases too.
fn select_font(
    font: &usvg::Font,
    db: &usvg::fontdb::Database,
    aliases: &FxHashMap<String, Vec<String>>,
) -> Option<usvg::fontdb::ID> {
    use usvg::{FontFamily, fontdb::Family};

    // usvg's default font is the last resort, as in its own selector.
    let last_resort = FontFamily::Serif;
    let mut families = Vec::new();
    for family in font.families().iter().chain([&last_resort]) {
        let (name, family) = match family {
            FontFamily::Serif => ("serif", Family::Serif),
            FontFamily::SansSerif => ("sans-serif", Family::SansSerif),
            FontFamily::Cursive => ("cursive", Family::Cursive),
            FontFamily::Fantasy => ("fantasy", Family::Fantasy),
            FontFamily::Monospace => ("monospace", Family::Monospace),
            FontFamily::Named(name) => (name.as_str(), Family::Name(name)),
        };
        let aliased = aliases
            .get(&name.to_ascii_lowercase())
            .into_iter()
            .flatten()
            .map(|alias| Family::Name(alias.as_str()));
        // A generic family names no font, so its aliases stand for it. A name is first the family called
        // that, and its aliases only where there is none.
        if matches!(family, Family::Name(_)) {
            families.push(family);
            families.extend(aliased);
        } else {
            families.extend(aliased);
            families.push(family);
        }
    }
    db.query(&usvg::fontdb::Query {
        families: &families,
        weight: usvg::fontdb::Weight(font.weight()),
        stretch: font.stretch().into(),
        style: font.style().into(),
    })
}

fn underline_width(group: &usvg::Group) -> f32 {
    group.children().iter().fold(0., |width, node| {
        width
            + match node {
                usvg::Node::Text(text) => text
                    .layouted()
                    .iter()
                    .filter_map(|span| span.underline.as_ref())
                    .fold(0., |width, underline| {
                        width + underline.data().bounds().width()
                    }),
                usvg::Node::Group(group) => underline_width(group),
                usvg::Node::Path(_) | usvg::Node::Image(_) => 0.,
            }
    })
}

fn push_xml_escaped(xml: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\t' | '\n' | '\r' => xml.push(character),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            _ => xml.push(character),
        }
    }
}

fn load_bundled_fonts(asset_source: &dyn AssetSource, db: &mut usvg::fontdb::Database) {
    let font_paths = [
        "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf",
        "fonts/lilex/Lilex-Regular.ttf",
    ];
    for path in font_paths {
        match asset_source.load(path) {
            Ok(Some(data)) => db.load_font_data(data.into_owned()),
            Ok(None) => log::warn!("Bundled font not found: {path}"),
            Err(error) => log::warn!("Failed to load bundled font {path}: {error}"),
        }
    }
}

// fontdb defaults generic families to Microsoft fonts ("Arial", "Times New Roman")
// which aren't installed on most Linux systems. fontconfig normally overrides these,
// but when it fails the defaults remain and all generic family queries return None.
fn fix_generic_font_families(db: &mut usvg::fontdb::Database) {
    use usvg::fontdb::{Family, Query};

    let families_and_fallbacks: &[(Family<'_>, &str)] = &[
        (Family::SansSerif, "IBM Plex Sans"),
        // No serif font bundled; use sans-serif as best available fallback.
        (Family::Serif, "IBM Plex Sans"),
        (Family::Monospace, "Lilex"),
        (Family::Cursive, "IBM Plex Sans"),
        (Family::Fantasy, "IBM Plex Sans"),
    ];

    for (family, fallback_name) in families_and_fallbacks {
        let query = Query {
            families: &[*family],
            ..Default::default()
        };
        if db.query(&query).is_none() {
            match family {
                Family::SansSerif => db.set_sans_serif_family(*fallback_name),
                Family::Serif => db.set_serif_family(*fallback_name),
                Family::Monospace => db.set_monospace_family(*fallback_name),
                Family::Cursive => db.set_cursive_family(*fallback_name),
                Family::Fantasy => db.set_fantasy_family(*fallback_name),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{borrow::Cow, cell::Cell};
    use usvg::fontdb::{Database, Family, Query};

    const IBM_PLEX_REGULAR: &[u8] =
        include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
    const LILEX_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf");

    #[test]
    fn renders_parsed_svg_at_requested_size() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24pt" height="12pt"></svg>"#,
        )?;
        let requested_size = Size::new(DevicePixels(24), DevicePixels(12));
        let image = renderer.render_parsed(&svg, SvgSize::ExactSize(requested_size))?;

        assert_eq!(image.size(0), requested_size);
        Ok(())
    }

    #[test]
    fn preserves_aspect_ratio_for_width_constrained_size() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24pt" height="12pt"></svg>"#,
        )?;
        let image = renderer.render_parsed(
            &svg,
            SvgSize::Size(Size::new(DevicePixels(24), DevicePixels(24))),
        )?;

        assert_eq!(image.size(0), Size::new(DevicePixels(24), DevicePixels(12)));
        Ok(())
    }

    #[test]
    fn displacement_map_with_layer_wider_than_filter_region_does_not_panic() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let image = renderer.render_single_frame(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="533.333"><filter id="f" x="-5" y="-5" width="100%" height="100%" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB"><feFlood flood-color="#808080" result="map"/><feDisplacementMap in="SourceGraphic" in2="map" scale="5" xChannelSelector="R" yChannelSelector="G"/></filter><rect width="8" height="8" transform="translate(557.05 436.333)" filter="url(#f)"/></svg>"##,
            1.,
        )?;

        let size = image.size(0);
        assert_eq!(size, Size::new(DevicePixels(1600), DevicePixels(1066)));
        let rect_center_alpha = (880 * size.width.0 as usize + 1122) * 4 + 3;
        assert_eq!(
            image.as_bytes(0).map(|bytes| bytes[rect_center_alpha]),
            Some(255)
        );
        Ok(())
    }

    #[test]
    fn an_svg_shows_the_pictures_written_in_it_and_reads_no_file_it_names() -> Result<()> {
        let written = |bytes: &[u8]| -> String {
            let bytes = bytes.iter().map(|byte| format!("%{byte:02x}"));
            format!("data:image/png,{}", bytes.collect::<String>())
        };
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
        let file = std::env::temp_dir().join(format!("gpui-named-{}.png", std::process::id()));
        std::fs::write(&file, &png)?;
        let renderer = SvgRenderer::new(Arc::new(()));
        let drawn = |href: &str| -> Result<bool> {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image width="8" height="8" href="{href}"/></svg>"#
            );
            let image = renderer.render_single_frame(svg.as_bytes(), 1.)?;
            let shown = (image.as_bytes(0)).is_some_and(|bytes| bytes.iter().any(|&one| one != 0));
            Ok(shown)
        };
        let path = drawn(&file.to_string_lossy());
        let uri = drawn(&format!("file://{}", file.display()));
        std::fs::remove_file(&file)?;
        assert!(!path?);
        assert!(!uri?);
        assert!(drawn(&written(&png))?);
        // One written in it that says it is larger than can be held isn't drawn either.
        assert!(!drawn(&written(&crate::fitted_image::vast_png()))?);
        Ok(())
    }

    #[test]
    fn a_packed_svg_too_large_to_be_unpacked_is_refused() {
        let renderer = SvgRenderer::new(Arc::new(()));
        let mut packed = vec![0x1f, 0x8b, 0x08];
        packed.resize(MOST_PACKED + 1, 0);
        let refused = renderer.parse_svg(&packed);
        assert!(matches!(refused, Err(usvg::Error::MalformedGZip)));
    }

    #[test]
    fn renders_gzip_compressed_svg() -> Result<()> {
        let svgz = [
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xb3, 0x29, 0x2e, 0x4b,
            0x57, 0xa8, 0xc8, 0xcd, 0xc9, 0x2b, 0xb6, 0x55, 0xca, 0x28, 0x29, 0x29, 0xb0, 0xd2,
            0xd7, 0x2f, 0x2f, 0x2f, 0xd7, 0x2b, 0x37, 0xd6, 0xcb, 0x2f, 0x4a, 0xd7, 0x37, 0x32,
            0x30, 0x30, 0xd0, 0x07, 0xaa, 0x50, 0x52, 0x28, 0xcf, 0x4c, 0x29, 0xc9, 0xb0, 0x55,
            0x32, 0x56, 0x52, 0xc8, 0x48, 0xcd, 0x4c, 0xcf, 0x28, 0xb1, 0x55, 0x32, 0x52, 0xd2,
            0xb7, 0x03, 0x00, 0x25, 0x08, 0xdc, 0x66, 0x3e, 0x00, 0x00, 0x00,
        ];
        let image = SvgRenderer::new(Arc::new(())).render_single_frame(&svgz, 1.)?;

        assert_eq!(image.size(0), Size::new(DevicePixels(6), DevicePixels(4)));
        Ok(())
    }

    #[test]
    fn measured_text_width_matches_rasterized_advance() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(BundledFonts));
        let font = SvgTextFont {
            family: "IBM Plex Sans",
            size: 40.,
            weight: "normal",
            style: "normal",
        };
        let frame_width = rasterized_text_width(&renderer, "MM")?;
        assert!(frame_width > 0.);

        for text in ["MMMM", " ", "   ", "\u{a0}", "\u{200b}", "M\u{200b}"] {
            let measured = renderer.measure_text_width(text, &font)?;
            let rasterized = rasterized_text_width(&renderer, &format!("M{text}M"))? - frame_width;
            assert!(
                (measured - rasterized).abs() <= 1.,
                "{text:?} measured {measured}px, rasterized {rasterized}px"
            );
        }
        assert_eq!(
            renderer.measure_text_width("M\u{200b}", &font)?,
            renderer.measure_text_width("M", &font)?
        );
        assert!(renderer.measure_text_width("<&\"\u{1}>", &font)? > 0.);
        Ok(())
    }

    #[test]
    fn owns_font_bytes_within_budget() -> Result<()> {
        let font_path = |name| {
            std::env::temp_dir().join(format!(
                "gpui-svg-renderer-{}-{name}.ttf",
                std::process::id()
            ))
        };
        let (plex_path, lilex_path) = (font_path("plex"), font_path("lilex"));
        std::fs::write(&plex_path, IBM_PLEX_REGULAR)?;
        std::fs::write(&lilex_path, LILEX_REGULAR)?;
        let mut database = Database::new();
        database.load_font_file(&plex_path)?;
        database.load_font_file(&lilex_path)?;
        let mut fonts = FontDatabase {
            database: Arc::new(database),
            owned_faces: FxHashMap::default(),
            remaining_owned_bytes: IBM_PLEX_REGULAR.len() as u64,
            fallback_faces: FxHashMap::default(),
        };
        let mut db = fonts.database.clone();
        let face_ids = db.faces().map(|face| face.id).collect::<Vec<_>>();
        let (plex_id, lilex_id) = (face_ids[0], face_ids[1]);

        let owned_plex_id = fonts.owned_face(&mut db, plex_id);
        let owned_lilex_id = fonts.owned_face(&mut db, lilex_id);
        std::fs::write(&plex_path, b"changed")?;
        let data_len = |id| db.with_face_data(id, |data, _| data.len());
        let data_lens = (data_len(plex_id), data_len(owned_plex_id));
        std::fs::remove_file(&plex_path)?;
        std::fs::remove_file(&lilex_path)?;

        assert_eq!(data_lens, (Some(7), Some(IBM_PLEX_REGULAR.len())));
        assert_eq!(owned_lilex_id, lilex_id);
        assert_eq!(fonts.remaining_owned_bytes, 0);
        assert_eq!(fonts.owned_face(&mut db, plex_id), owned_plex_id);
        Ok(())
    }

    #[test]
    fn fallback_faces_are_remembered_until_excluded() {
        let database = db_with_bundled_fonts();
        let face_ids = database.faces().map(|face| face.id).collect::<Vec<_>>();
        let (base, fallback) = (face_ids[0], face_ids[1]);
        let fontdb = Mutex::new(FontDatabase {
            database: Arc::new(database),
            owned_faces: FxHashMap::default(),
            remaining_owned_bytes: 0,
            fallback_faces: FxHashMap::default(),
        });
        let selections = Cell::new(0);
        let fallback_face = |ch, fonts: &[usvg::fontdb::ID]| {
            cached_fallback_face(&fontdb, ch, fonts, |excluded| {
                selections.set(selections.get() + 1);
                (!excluded.contains(&fallback)).then_some(fallback)
            })
        };

        assert_eq!(fallback_face('x', &[base]), Some(fallback));
        assert_eq!(fallback_face('x', &[base]), Some(fallback));
        assert_eq!(selections.get(), 1);
        assert_eq!(fallback_face('x', &[base, fallback]), None);
        assert_eq!(selections.get(), 2);
        assert_eq!(fallback_face('y', &[base, fallback]), None);
        assert_eq!(selections.get(), 4);
        assert_eq!(fallback_face('y', &[base]), Some(fallback));
        assert_eq!(selections.get(), 4);
    }

    fn db_with_bundled_fonts() -> Database {
        let mut db = Database::new();
        db.load_font_data(IBM_PLEX_REGULAR.to_vec());
        db.load_font_data(LILEX_REGULAR.to_vec());
        db
    }

    #[test]
    fn text_with_split_glyph_clusters_in_mixed_fonts_does_not_panic() {
        let mut db = Database::new();
        db.load_font_data(IBM_PLEX_REGULAR.to_vec());
        db.load_font_data(LILEX_REGULAR.to_vec());
        let options = usvg::Options {
            fontdb: std::sync::Arc::new(db),
            ..Default::default()
        };

        // A base letter followed by a stack of combining marks. Under HarfBuzz's
        // default cluster merging every mark glyph shares the base's byte index,
        // which is the "glyph splitting" condition that triggered the panic. The
        // chunk must use two different fonts so the buggy merge path runs.
        let zalgo = "e\u{0301}\u{0302}\u{0303}\u{0304}\u{0306}\u{0307}\u{0308}\u{030a}";
        let svg = format!(
            r#"<svg viewBox="0 0 200 200" xmlns="http://www.w3.org/2000/svg"><text font-family="Lilex" font-size="32">{zalgo}<tspan font-family="IBM Plex Sans">{zalgo}</tspan></text></svg>"#
        );

        // Before the fix this aborts via panic with a message like
        // "removal index (is 5) should be < len (is 5)".
        usvg::Tree::from_data(svg.as_bytes(), &options)
            .expect("SVG with mixed-font text should parse");
    }

    /// A stroke covers as much of the pixels it falls between as it is wide, as Skia draws one.
    #[test]
    fn a_thin_stroke_is_as_wide_as_it_is() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        for (left, wide) in [(1.125, 1.25), (4., 1.25), (4.3, 1.25)] {
            // On an icon's grid of 24.
            let svg = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='14' height='14' viewBox='0 0 24 24'>\
                 <path d='M{} 0V24' stroke='black' stroke-width='{}'/></svg>",
                (left + wide / 2.) * 24. / 14.,
                wide * 24. / 14.
            );
            let pixmap = renderer.render_pixmap(svg.as_bytes(), SvgSize::ScaleFactor(1.))?;
            let row = &pixmap.pixels()[7 * 14..8 * 14];
            let ink: f32 = row
                .iter()
                .map(|pixel| f32::from(pixel.alpha()) / 255.)
                .sum();
            assert!(
                (ink - wide).abs() < 0.07,
                "{ink} pixels of {wide} at {left}"
            );
        }
        Ok(())
    }

    /// Down, a stroke's edges are at quarters of a pixel, one halfway between two at the lower: a stop button's sides, 1.25
    /// pixels thick, as Chromium draws them.
    #[test]
    fn a_stroke_across_is_at_quarters() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        for (top, rows) in [(1.125, [0., 0.75, 0.5]), (0.625, [0.25, 1., 0.])] {
            let svg = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='14' height='14'>\
                 <path d='M0 {}H14' stroke='black' stroke-width='1.25'/></svg>",
                top + 0.625
            );
            let pixmap = renderer.render_pixmap(svg.as_bytes(), SvgSize::ScaleFactor(1.))?;
            for (row, share) in rows.into_iter().enumerate() {
                let shown = f32::from(pixmap.pixels()[row * 14 + 7].alpha()) / 255.;
                assert!(
                    (shown - share).abs() < 0.02,
                    "{shown} of row {row}, not {share}"
                );
            }
        }
        Ok(())
    }

    /// A stroke no wider than a pixel stays a hairline: along a diagonal, one pixel to a row, as Skia draws it.
    #[test]
    fn a_hairline_stays_one() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>\
                   <path d='M0 0L10 10' stroke='black'/></svg>";
        let pixmap = renderer.render_pixmap(svg.as_bytes(), SvgSize::ScaleFactor(1.))?;
        let row = &pixmap.pixels()[5 * 10..6 * 10];
        assert_eq!(row.iter().filter(|pixel| pixel.alpha() > 0).count(), 1);
        Ok(())
    }

    #[test]
    fn test_is_emoji_presentation() {
        let cases = [
            ("a", false),
            ("Z", false),
            ("1", false),
            ("#", false),
            ("*", false),
            ("漢", false),
            ("中", false),
            ("カ", false),
            ("©", false),
            ("♥", false),
            ("😀", true),
            ("✅", true),
            ("🇺🇸", true),
            // SVG fallback is not cluster-aware yet
            ("©️", false),
            ("♥️", false),
            ("1️⃣", false),
        ];
        for (s, expected) in cases {
            assert_eq!(
                is_emoji_presentation(s.chars().next().unwrap()),
                expected,
                "for char {:?}",
                s
            );
        }
    }

    #[test]
    fn fix_generic_font_families_sets_all_families() {
        let mut db = db_with_bundled_fonts();
        fix_generic_font_families(&mut db);

        let families = [
            Family::SansSerif,
            Family::Serif,
            Family::Monospace,
            Family::Cursive,
            Family::Fantasy,
        ];

        for family in families {
            let query = Query {
                families: &[family],
                ..Default::default()
            };
            assert!(
                db.query(&query).is_some(),
                "Expected generic family {family:?} to resolve after fix_generic_font_families"
            );
        }
    }

    #[test]
    fn test_select_emoji_font_skips_family_without_glyph() {
        let db = db_with_bundled_fonts();

        let ibm_plex_sans = db
            .query(&usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::Name("IBM Plex Sans")],
                weight: usvg::fontdb::Weight(400),
                stretch: usvg::fontdb::Stretch::Normal,
                style: usvg::fontdb::Style::Normal,
            })
            .unwrap();
        let lilex = db
            .query(&usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::Name("Lilex")],
                weight: usvg::fontdb::Weight(400),
                stretch: usvg::fontdb::Stretch::Normal,
                style: usvg::fontdb::Style::Normal,
            })
            .unwrap();
        let selected = select_emoji_font('│', &[], &db, &["IBM Plex Sans", "Lilex"]).unwrap();

        assert_eq!(selected, lilex);
        assert!(!font_has_char(&db, ibm_plex_sans, '│'));
        assert!(font_has_char(&db, selected, '│'));
    }

    #[test]
    fn fix_generic_font_families_monospace_resolves_to_lilex() {
        let mut db = db_with_bundled_fonts();
        fix_generic_font_families(&mut db);

        let query = Query {
            families: &[Family::Monospace],
            ..Default::default()
        };
        let id = db.query(&query).expect("Monospace should resolve");
        let face = db.face(id).expect("Face should exist");
        assert!(
            face.families.iter().any(|(name, _)| name.contains("Lilex")),
            "Monospace should map to Lilex, got {:?}",
            face.families
        );
    }

    struct BundledFonts;

    impl AssetSource for BundledFonts {
        fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
            Ok(match path {
                "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" => {
                    Some(Cow::Borrowed(IBM_PLEX_REGULAR))
                }
                "fonts/lilex/Lilex-Regular.ttf" => Some(Cow::Borrowed(LILEX_REGULAR)),
                _ => None,
            })
        }

        fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
            Ok(Vec::new())
        }
    }

    fn rasterized_text_width(renderer: &SvgRenderer, text: &str) -> Result<f32> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="60"><text xml:space="preserve" x="10" y="45" font-family="IBM Plex Sans" font-size="40">{text}</text></svg>"#
        );
        let pixmap = renderer.render_pixmap(svg.as_bytes(), SvgSize::ScaleFactor(1.))?;
        let width = pixmap.width() as usize;
        let inked_columns = (0..width)
            .filter(|column| {
                pixmap
                    .pixels()
                    .iter()
                    .skip(*column)
                    .step_by(width)
                    .any(|pixel| pixel.alpha() > 0)
            })
            .collect::<Vec<_>>();
        Ok(match (inked_columns.first(), inked_columns.last()) {
            (Some(first), Some(last)) => (last - first + 1) as f32,
            _ => 0.,
        })
    }
}
