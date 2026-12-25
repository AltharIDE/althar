use anyhow::{Context as _, Ok, Result};
use cosmic_text::{
    Attrs, AttrsList, Ellipsize, Family, Font as CosmicTextFont,
    FontFeatures as CosmicFontFeatures, FontSystem, ShapeBuffer, ShapeLine, Stretch, Style, Weight,
};
use gpui::{
    Bounds, DevicePixels, FallbackFontClass, Font, FontFallbacks, FontFeatures, FontId,
    FontMetrics, FontRun, GlyphId, IsZero as _, LineLayout, MissingGlyph, MissingGlyphSink, Pixels,
    PlatformTextSystem, RenderGlyphParams, SUBPIXEL_VARIANTS_X, SUBPIXEL_VARIANTS_Y, ShapedGlyph,
    ShapedRun, SharedString, Size, TextRenderingMode, point, size,
};

use gpui_util::collections::FxHashMap;
use itertools::Itertools;
use parking_lot::RwLock;
use smallvec::SmallVec;
use std::{borrow::Cow, ops::Range, sync::Arc};
use swash::{
    scale::{Render, ScaleContext, Source, StrikeWith},
    zeno::{Format, Vector},
};
use unicode_segmentation::UnicodeSegmentation;

pub struct CosmicTextSystem(RwLock<CosmicTextSystemState>);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FontKey {
    family: SharedString,
    features: FontFeatures,
    fallbacks: Option<FontFallbacks>,
    letter_spacing: Pixels,
}

impl FontKey {
    fn new(
        family: SharedString,
        features: FontFeatures,
        fallbacks: Option<FontFallbacks>,
        letter_spacing: Pixels,
    ) -> Self {
        Self {
            family,
            features,
            fallbacks,
            letter_spacing,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LoadedFontKey {
    database_id: cosmic_text::fontdb::ID,
    font: FontKey,
}

struct CosmicTextSystemState {
    font_system: FontSystem,
    scratch: ShapeBuffer,
    swash_scale_context: ScaleContext,
    pending_glyph_images: FxHashMap<RenderGlyphParams, swash::scale::image::Image>,
    /// Contains all already loaded fonts, including all faces. Indexed by `FontId`.
    loaded_fonts: Vec<LoadedFont>,
    loaded_font_ids_by_key: FxHashMap<LoadedFontKey, FontId>,
    /// A variable face at a weight its default isn't: the face's `FontId` and the weight's bits.
    instance_ids: FxHashMap<(FontId, u32), FontId>,
    /// An upright face asked for in italics, which its family has none of: the same font, its
    /// glyphs slanted as they're drawn.
    slanted_ids: FxHashMap<FontId, FontId>,
    /// A face lighter than the bold it was asked for: the same font, its glyphs drawn bolder.
    bolder_ids: FxHashMap<FontId, FontId>,
    /// What a face cosmic-text fell back to is drawn as, for the font it stands in for.
    stand_ins: FxHashMap<(FontId, cosmic_text::fontdb::ID), FontId>,
    /// The family emoji are drawn in, once looked for: none where no font has them in colour.
    emoji_family: Option<Option<SharedString>>,
    /// Caches the `FontId`s associated with a specific family to avoid iterating the font database
    /// for every font face in a family.
    font_ids_by_family_cache: FxHashMap<FontKey, SmallVec<[FontId; 4]>>,
    system_font_fallback: String,
    missing_glyph_sink: Option<Arc<dyn MissingGlyphSink>>,
}

struct LoadedFont {
    font: Arc<CosmicTextFont>,
    features: CosmicFontFeatures,
    /// Added to every cluster's advance, in pixels (CSS's computed `letter-spacing`).
    letter_spacing: Pixels,
    /// For a variable face asked for at another weight: that weight, and the face's normalized
    /// coordinates there, which its metrics and its glyphs are drawn with.
    instance: Option<(Weight, SmallVec<[i16; 4]>)>,
    /// Whether its glyphs are slanted for an italic its family lacks.
    slanted: bool,
    /// Whether its glyphs are drawn bolder, for a bold its family lacks.
    bolder: bool,
    has_color_glyphs: bool,
    /// resolved at load time so `layout_line` shares one chain across faces.
    /// `Arc` keeps clone cheap on the per-run hot path.
    user_fallback_chain: Arc<[(FontId, SharedString)]>,
}

struct FontMatchProperties {
    primary_family_name: SharedString,
    stretch: Stretch,
    style: Style,
    weight: Weight,
    features: CosmicFontFeatures,
    letter_spacing: Pixels,
    fallback_chain: Arc<[(FontId, SharedString)]>,
}

impl FontMatchProperties {
    fn attributes<'a>(&'a self, font_id: FontId, family_name: &'a str) -> Attrs<'a> {
        Attrs::new()
            .metadata(font_id.0)
            .family(Family::Name(family_name))
            .stretch(self.stretch)
            .style(self.style)
            .weight(self.weight)
            .font_features(self.features.clone())
    }

    /// The attributes for shaping at `font_size`: cosmic-text takes letter-spacing in ems and
    /// adds it to every glyph's advance.
    fn shaping_attributes<'a>(
        &'a self,
        font_id: FontId,
        family_name: &'a str,
        font_size: Pixels,
    ) -> Attrs<'a> {
        let attrs = self.attributes(font_id, family_name);
        if self.letter_spacing.is_zero() || font_size.is_zero() {
            attrs
        } else {
            attrs.letter_spacing(f32::from(self.letter_spacing) / f32::from(font_size))
        }
    }
}

impl CosmicTextSystem {
    /// Returns the selected face's weight and style, which may differ from the request.
    pub fn font_weight_and_style(
        &self,
        font_id: FontId,
    ) -> Result<(gpui::FontWeight, gpui::FontStyle)> {
        let state = self.0.read();
        let font = state
            .loaded_fonts
            .get(font_id.0)
            .context("invalid font ID")?;
        let face = state
            .font_system
            .db()
            .face(font.font.id())
            .context("font face not found")?;
        let style = match face.style {
            cosmic_text::Style::Normal => gpui::FontStyle::Normal,
            cosmic_text::Style::Italic => gpui::FontStyle::Italic,
            cosmic_text::Style::Oblique => gpui::FontStyle::Oblique,
        };
        Ok((gpui::FontWeight(face.weight.0 as f32), style))
    }

    /// Builds reports for unresolved source indices after an outer text system
    /// has applied its own fallback.
    pub fn missing_glyphs(
        &self,
        text: &str,
        font_runs: &[FontRun],
        missing_text_indices: impl IntoIterator<Item = usize>,
    ) -> Vec<MissingGlyph> {
        self.0
            .read()
            .missing_glyphs(text, font_runs, missing_text_indices)
    }

    pub fn new(system_font_fallback: &str) -> Self {
        let mut font_system = FontSystem::new();
        // In English, the language of the page Chromium draws the app's words in.
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        font_system.set_fallback(crate::fontconfig_fallback::FontconfigFallback::new("en"));
        // GPUI lays lines out unwrapped and wraps them itself: shape them as a browser does,
        // kerning across spaces.
        font_system.shape_whole_spans = true;

        Self(RwLock::new(CosmicTextSystemState {
            font_system,
            scratch: ShapeBuffer::default(),
            swash_scale_context: ScaleContext::new(),
            pending_glyph_images: FxHashMap::default(),
            loaded_fonts: Vec::new(),
            loaded_font_ids_by_key: FxHashMap::default(),
            instance_ids: FxHashMap::default(),
            slanted_ids: FxHashMap::default(),
            bolder_ids: FxHashMap::default(),
            stand_ins: FxHashMap::default(),
            emoji_family: None,
            font_ids_by_family_cache: FxHashMap::default(),
            system_font_fallback: system_font_fallback.to_string(),
            missing_glyph_sink: None,
        }))
    }

    pub fn new_without_system_fonts(system_font_fallback: &str) -> Self {
        let mut font_system = FontSystem::new_with_locale_and_db(
            "en-US".to_string(),
            cosmic_text::fontdb::Database::new(),
        );
        font_system.shape_whole_spans = true;

        Self(RwLock::new(CosmicTextSystemState {
            font_system,
            scratch: ShapeBuffer::default(),
            swash_scale_context: ScaleContext::new(),
            pending_glyph_images: FxHashMap::default(),
            loaded_fonts: Vec::new(),
            loaded_font_ids_by_key: FxHashMap::default(),
            instance_ids: FxHashMap::default(),
            slanted_ids: FxHashMap::default(),
            bolder_ids: FxHashMap::default(),
            stand_ins: FxHashMap::default(),
            emoji_family: None,
            font_ids_by_family_cache: FxHashMap::default(),
            system_font_fallback: system_font_fallback.to_string(),
            missing_glyph_sink: None,
        }))
    }
}

impl PlatformTextSystem for CosmicTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.0.write().add_fonts(fonts)
    }

    fn set_missing_glyph_sink(&self, sink: Option<Arc<dyn MissingGlyphSink>>) {
        self.0.write().missing_glyph_sink = sink;
    }

    fn all_font_names(&self) -> Vec<String> {
        let mut result = self
            .0
            .read()
            .font_system
            .db()
            .faces()
            .filter_map(|face| face.families.first().map(|family| family.0.clone()))
            .collect_vec();
        result.sort_unstable();
        result.dedup();
        result
    }

    fn font_id(&self, font: &Font) -> Result<FontId> {
        let mut state = self.0.write();
        let key = FontKey::new(
            font.family.clone(),
            font.features.clone(),
            font.fallbacks.clone(),
            font.letter_spacing,
        );
        let candidates = if let Some(font_ids) = state.font_ids_by_family_cache.get(&key) {
            font_ids.as_slice()
        } else {
            let font_ids = state.load_family(
                &font.family,
                &font.features,
                font.fallbacks.as_ref(),
                font.letter_spacing,
            )?;
            state.font_ids_by_family_cache.insert(key.clone(), font_ids);
            state.font_ids_by_family_cache[&key].as_ref()
        };

        let ix = find_best_match(font, candidates, &state)?;
        let font_id = candidates[ix];
        let font_id = state.instance_at_weight(font_id, font.weight)?;
        Ok(match font.style {
            gpui::FontStyle::Normal => font_id,
            gpui::FontStyle::Italic | gpui::FontStyle::Oblique => state.slanted(font_id),
        })
    }

    fn prewarm_fonts(&self, font_ids: &[FontId]) {
        self.0.write().prewarm_fonts(font_ids);
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        let state = self.0.read();
        let metrics = state
            .loaded_font(font_id)
            .font
            .as_swash()
            .metrics(state.coords(font_id));

        FontMetrics {
            units_per_em: metrics.units_per_em as u32,
            ascent: metrics.ascent,
            descent: -metrics.descent,
            line_gap: metrics.leading,
            underline_position: metrics.underline_offset,
            underline_thickness: metrics.stroke_size,
            cap_height: metrics.cap_height,
            x_height: metrics.x_height,
            bounding_box: Bounds {
                origin: point(0.0, 0.0),
                size: size(metrics.max_width, metrics.ascent + metrics.descent),
            },
        }
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Bounds<f32>> {
        let lock = self.0.read();
        let glyph_metrics = lock
            .loaded_font(font_id)
            .font
            .as_swash()
            .glyph_metrics(lock.coords(font_id));
        let glyph_id = glyph_id.0 as u16;
        Ok(Bounds {
            origin: point(0.0, 0.0),
            size: size(
                glyph_metrics.advance_width(glyph_id),
                glyph_metrics.advance_height(glyph_id),
            ),
        })
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        self.0.read().advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        self.0.read().glyph_for_char(font_id, ch)
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.0.write().raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.0.write().rasterize_glyph(params, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.0.write().layout_line(text, font_size, runs)
    }

    /// Skia cuts a size to the 64ths of a pixel that fonts are scaled by on Linux.
    fn scaled_font_size(&self, device_size: f32) -> f32 {
        (device_size * 64.).trunc() / 64.
    }

    fn recommended_rendering_mode(
        &self,
        _font_id: FontId,
        _font_size: Pixels,
    ) -> TextRenderingMode {
        TextRenderingMode::Subpixel
    }
}

impl CosmicTextSystemState {
    fn loaded_font(&self, font_id: FontId) -> &LoadedFont {
        &self.loaded_fonts[font_id.0]
    }

    fn font_match_properties(&self, font_id: FontId) -> Option<FontMatchProperties> {
        let loaded_font = self.loaded_font(font_id);
        let Some(face) = self.font_system.db().face(loaded_font.font.id()) else {
            log::warn!("font face not found in database for font_id {:?}", font_id);
            return None;
        };
        let Some(first_family) = face.families.first() else {
            log::warn!("font face has no family names for font_id {:?}", font_id);
            return None;
        };

        Some(FontMatchProperties {
            primary_family_name: first_family.0.clone().into(),
            stretch: face.stretch,
            style: face.style,
            // A variable face shapes at the weight asked for: cosmic-text instances the face at
            // the attributes' weight on its `wght` axis.
            weight: loaded_font
                .instance
                .as_ref()
                .map_or(face.weight, |(weight, _)| *weight),
            features: loaded_font.features.clone(),
            letter_spacing: loaded_font.letter_spacing,
            fallback_chain: Arc::clone(&loaded_font.user_fallback_chain),
        })
    }

    fn prewarm_fonts(&mut self, font_ids: &[FontId]) {
        for &font_id in font_ids {
            let Some(properties) = self.font_match_properties(font_id) else {
                continue;
            };
            let primary_attributes =
                properties.attributes(font_id, &properties.primary_family_name);
            self.font_system.get_font_matches(&primary_attributes);

            for (fallback_id, fallback_name) in &*properties.fallback_chain {
                let fallback_attributes = properties.attributes(*fallback_id, fallback_name);
                self.font_system.get_font_matches(&fallback_attributes);
            }
        }
    }

    #[profiling::function]
    fn add_fonts(&mut self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.font_ids_by_family_cache.clear();
        self.stand_ins.clear();
        self.emoji_family = None;
        let db = self.font_system.db_mut();
        for bytes in fonts {
            db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(bytes)));
        }
        Ok(())
    }

    #[profiling::function]
    fn load_family(
        &mut self,
        name: &str,
        features: &FontFeatures,
        fallbacks: Option<&FontFallbacks>,
        letter_spacing: Pixels,
    ) -> Result<SmallVec<[FontId; 4]>> {
        let loaded_font_key = FontKey::new(
            SharedString::from(name.to_owned()),
            features.clone(),
            fallbacks.cloned(),
            letter_spacing,
        );

        // recurse with `fallbacks = None` so a fallback family cannot pull in
        // another chain. missing fallback families are dropped so a typo in
        // settings still lets the primary family load.
        let user_fallback_chain: Arc<[(FontId, SharedString)]> = match fallbacks {
            Some(fallbacks) if !fallbacks.fallback_list().is_empty() => {
                let mut chain: Vec<(FontId, SharedString)> = Vec::new();
                for fallback_name in fallbacks.fallback_list() {
                    let fb_key = FontKey::new(
                        SharedString::from(fallback_name.clone()),
                        features.clone(),
                        None,
                        letter_spacing,
                    );
                    let fb_ids = if let Some(cached) = self.font_ids_by_family_cache.get(&fb_key) {
                        cached.clone()
                    } else {
                        let loaded =
                            self.load_family(fallback_name, features, None, letter_spacing)?;
                        self.font_ids_by_family_cache.insert(fb_key, loaded.clone());
                        loaded
                    };
                    let Some(&fb_id) = fb_ids.first() else {
                        continue;
                    };
                    let db_id = self.loaded_fonts[fb_id.0].font.id();
                    if let Some(face) = self.font_system.db().face(db_id)
                        && let Some(family) = face.families.first()
                    {
                        chain.push((fb_id, SharedString::from(family.0.clone())));
                    }
                }
                Arc::from(chain)
            }
            _ => Arc::from(Vec::new()),
        };

        let name = gpui::font_name_with_fallbacks(name, &self.system_font_fallback);

        let families = self
            .font_system
            .db()
            .faces()
            .filter(|face| face.families.iter().any(|family| *name == family.0))
            .map(|face| (face.id, face.post_script_name.clone()))
            .collect::<SmallVec<[_; 4]>>();

        let cosmic_features = cosmic_font_features(features)?;

        let mut loaded_font_ids = SmallVec::new();
        for (database_id, postscript_name) in families {
            let key = LoadedFontKey {
                database_id,
                font: loaded_font_key.clone(),
            };
            if let Some(&font_id) = self.loaded_font_ids_by_key.get(&key) {
                self.loaded_fonts[font_id.0].user_fallback_chain = Arc::clone(&user_fallback_chain);
                loaded_font_ids.push(font_id);
                continue;
            }

            let font = self
                .font_system
                .get_font(database_id, cosmic_text::Weight::NORMAL)
                .context("Could not load font")?;

            // HACK: To let the storybook run and render Windows caption icons. We should actually do better font fallback.
            let allowed_bad_font_names = [
                "SegoeFluentIcons", // NOTE: Segoe fluent icons postscript name is inconsistent
                "Segoe Fluent Icons",
            ];

            // This only decides whether a face can be a primary font. The
            // editor measures layout with the width of 'm' and would panic
            // without it.
            //
            // Don't remove the face from the font database. Arabic, Devanagari
            // and emoji fonts often have no Latin glyphs, and they are exactly
            // what cosmic-text falls back to when the primary font lacks a
            // glyph.
            if font.as_swash().charmap().map('m') == 0
                && !allowed_bad_font_names.contains(&postscript_name.as_str())
            {
                continue;
            };

            let font_id = FontId(self.loaded_fonts.len());
            loaded_font_ids.push(font_id);
            self.loaded_fonts.push(LoadedFont {
                font,
                features: cosmic_features.clone(),
                letter_spacing,
                instance: None,
                slanted: false,
                bolder: false,
                has_color_glyphs: has_color_glyphs(self.font_system.db(), database_id),
                user_fallback_chain: Arc::clone(&user_fallback_chain),
            });
            self.loaded_font_ids_by_key.insert(key, font_id);
        }

        Ok(loaded_font_ids)
    }

    /// The font to use for `font_id` at `weight`: itself, unless its face is variable on `wght`
    /// and the weight isn't the face's own, when it's an instance of the face at that weight.
    /// GPUI's `FontId`s name faces; without this a variable font is shaped and drawn at its
    /// default instance whatever weight is asked for.
    fn instance_at_weight(&mut self, font_id: FontId, weight: gpui::FontWeight) -> Result<FontId> {
        let loaded = &self.loaded_fonts[font_id.0];
        if loaded.instance.is_some() {
            return Ok(font_id);
        }
        let wght = swash::Tag::from_be_bytes(*b"wght");
        let Some(axis) = loaded.font.as_swash().variations().find_by_tag(wght) else {
            return Ok(font_id);
        };
        let value = weight.0.clamp(axis.min_value(), axis.max_value());
        let database_id = loaded.font.id();
        let face_weight = self
            .font_system
            .db()
            .face(database_id)
            .map_or(400.0, |face| face.weight.0 as f32);
        if value == face_weight || value == axis.default_value() {
            return Ok(font_id);
        }
        let key = (font_id, value.to_bits());
        if let Some(&id) = self.instance_ids.get(&key) {
            return Ok(id);
        }
        let cosmic_weight = Weight(value.round() as u16);
        let font = self
            .font_system
            .get_font(database_id, cosmic_weight)
            .context("Could not load a variable font's instance")?;
        let coords: SmallVec<[i16; 4]> = font
            .as_swash()
            .variations()
            .normalized_coords([(wght, value)])
            .collect();
        let loaded = &self.loaded_fonts[font_id.0];
        let instance = LoadedFont {
            font,
            features: loaded.features.clone(),
            letter_spacing: loaded.letter_spacing,
            instance: Some((cosmic_weight, coords)),
            slanted: false,
            bolder: false,
            has_color_glyphs: loaded.has_color_glyphs,
            user_fallback_chain: Arc::clone(&loaded.user_fallback_chain),
        };
        let id = FontId(self.loaded_fonts.len());
        self.loaded_fonts.push(instance);
        self.instance_ids.insert(key, id);
        Ok(id)
    }

    /// The font to use for `font_id` in italics: itself where its face is one, else the same face slanted as its
    /// glyphs are drawn (CSS's `font-synthesis`), its advances its own.
    fn slanted(&mut self, font_id: FontId) -> FontId {
        let loaded = &self.loaded_fonts[font_id.0];
        let face = self.font_system.db().face(loaded.font.id());
        if loaded.slanted || face.is_none_or(|face| face.style != Style::Normal) {
            return font_id;
        }
        if let Some(&id) = self.slanted_ids.get(&font_id) {
            return id;
        }
        let slanted = LoadedFont {
            font: Arc::clone(&loaded.font),
            features: loaded.features.clone(),
            letter_spacing: loaded.letter_spacing,
            instance: loaded.instance.clone(),
            slanted: true,
            bolder: loaded.bolder,
            has_color_glyphs: loaded.has_color_glyphs,
            user_fallback_chain: Arc::clone(&loaded.user_fallback_chain),
        };
        let id = FontId(self.loaded_fonts.len());
        self.loaded_fonts.push(slanted);
        self.slanted_ids.insert(font_id, id);
        id
    }

    /// The font to use for `font_id` in a bold it has none of: the same face, its glyphs drawn bolder.
    fn bolder(&mut self, font_id: FontId) -> FontId {
        if let Some(&id) = self.bolder_ids.get(&font_id) {
            return id;
        }
        let loaded = &self.loaded_fonts[font_id.0];
        let bolder = LoadedFont {
            font: Arc::clone(&loaded.font),
            features: loaded.features.clone(),
            letter_spacing: loaded.letter_spacing,
            instance: loaded.instance.clone(),
            slanted: loaded.slanted,
            bolder: true,
            has_color_glyphs: loaded.has_color_glyphs,
            user_fallback_chain: Arc::clone(&loaded.user_fallback_chain),
        };
        let id = FontId(self.loaded_fonts.len());
        self.loaded_fonts.push(bolder);
        self.bolder_ids.insert(font_id, id);
        id
    }

    /// The font glyphs of the face `id` are drawn with where cosmic-text fell back to it for `font_id`: at the weight
    /// and in the slant of what they stand among, which the face may have (a variable one), or is drawn with (CSS's
    /// `font-synthesis`).
    fn stand_in(&mut self, font_id: FontId, id: cosmic_text::fontdb::ID) -> Result<FontId> {
        if let Some(&found) = self.stand_ins.get(&(font_id, id)) {
            return Ok(found);
        }
        let mut found = self.font_id_for_cosmic_id(id)?;
        if !self.loaded_fonts[found.0].has_color_glyphs
            && let Some(wanted) = self.font_match_properties(font_id)
        {
            let slants = wanted.style != Style::Normal || self.loaded_fonts[font_id.0].slanted;
            let weight = gpui::FontWeight(wanted.weight.0 as f32);
            found = self.instance_at_weight(found, weight)?;
            let face = self.font_system.db().face(id);
            let bold = |weight: Weight| weight >= Weight::SEMIBOLD;
            if bold(wanted.weight)
                && self.loaded_fonts[found.0].instance.is_none()
                && face.is_some_and(|face| !bold(face.weight))
            {
                found = self.bolder(found);
            }
            if slants {
                found = self.slanted(found);
            }
        }
        self.stand_ins.insert((font_id, id), found);
        Ok(found)
    }

    /// The family emoji are drawn in: one with their glyphs in colour.
    fn emoji_family(&mut self) -> Option<SharedString> {
        if let Some(found) = &self.emoji_family {
            return found.clone();
        }
        let db = self.font_system.db();
        let named = |face: &&cosmic_text::fontdb::FaceInfo| {
            (face.families.iter()).any(|(name, _)| name.to_lowercase().contains("emoji"))
        };
        let found = db
            .faces()
            .filter(named)
            .filter(|face| has_color_glyphs(db, face.id))
            .filter_map(|face| Some(SharedString::from(face.families.first()?.0.clone())))
            // The one most systems have, and Chromium asks for, before another.
            .max_by_key(|name| name.as_ref() == "Noto Color Emoji");
        self.emoji_family = Some(found.clone());
        found
    }

    fn coords(&self, font_id: FontId) -> &[i16] {
        self.loaded_font(font_id)
            .instance
            .as_ref()
            .map_or(&[], |(_, coords)| coords.as_slice())
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        let glyph_metrics = self
            .loaded_font(font_id)
            .font
            .as_swash()
            .glyph_metrics(self.coords(font_id));
        Ok(Size {
            width: glyph_metrics.advance_width(glyph_id.0 as u16),
            height: glyph_metrics.advance_height(glyph_id.0 as u16),
        })
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        let glyph_id = self.loaded_font(font_id).font.as_swash().charmap().map(ch);
        if glyph_id == 0 {
            None
        } else {
            Some(GlyphId(glyph_id.into()))
        }
    }

    fn raster_bounds(&mut self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        let Some(image) = self.render_glyph_image(params)? else {
            return Ok(Bounds::default());
        };
        let bounds = Bounds {
            origin: point(image.placement.left.into(), (-image.placement.top).into()),
            size: size(image.placement.width.into(), image.placement.height.into()),
        };
        if !bounds.is_zero() {
            self.pending_glyph_images.insert(params.clone(), image);
        }
        Ok(bounds)
    }

    #[profiling::function]
    fn rasterize_glyph(
        &mut self,
        params: &RenderGlyphParams,
        glyph_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        if glyph_bounds.size.width.0 == 0 || glyph_bounds.size.height.0 == 0 {
            anyhow::bail!("glyph bounds are empty");
        }

        let mut image = match self.pending_glyph_images.remove(params) {
            Some(image) => image,
            None => self
                .render_glyph_image(params)?
                .context("no glyph image for nonempty raster bounds")?,
        };
        let bitmap_size = glyph_bounds.size;
        match image.content {
            swash::scale::image::Content::Color | swash::scale::image::Content::SubpixelMask => {
                // Convert from RGBA to BGRA.
                for pixel in image.data.chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                }
                Ok((bitmap_size, image.data))
            }
            swash::scale::image::Content::Mask => {
                if params.subpixel_rendering {
                    // We must always return RGBA data when subpixel rendering is requested.
                    let expanded = image.data.iter().flat_map(|&a| [a, a, a, a]).collect();
                    Ok((bitmap_size, expanded))
                } else {
                    Ok((bitmap_size, image.data))
                }
            }
        }
    }

    fn render_glyph_image(
        &mut self,
        params: &RenderGlyphParams,
    ) -> Result<Option<swash::scale::image::Image>> {
        let loaded_font = &self.loaded_fonts[params.font_id.0];
        let font_ref = loaded_font.font.as_swash();
        let pixel_size = f32::from(params.font_size);

        let subpixel_offset = Vector::new(
            params.subpixel_variant.x as f32 / SUBPIXEL_VARIANTS_X as f32 / params.scale_factor,
            params.subpixel_variant.y as f32 / SUBPIXEL_VARIANTS_Y as f32 / params.scale_factor,
        );

        let coords = loaded_font
            .instance
            .as_ref()
            .map_or(&[][..], |(_, coords)| coords.as_slice());
        let mut scaler = self
            .swash_scale_context
            .builder(font_ref)
            .size(pixel_size * params.scale_factor)
            .normalized_coords(coords)
            .hint(true)
            .build();

        let sources: &[Source] = if params.is_emoji {
            &[
                Source::ColorOutline(0),
                Source::ColorBitmap(StrikeWith::BestFit),
                Source::Outline,
            ]
        } else {
            &[Source::Bitmap(StrikeWith::ExactSize), Source::Outline]
        };

        let mut renderer = Render::new(sources);
        // Skia thickens a face for Chromium by a stroke round its outline, half of it on either side: a 24th of its size
        // up to 9px, a 32nd from 36px, and between them in between (`SkScalerContext::MakeRecAndEffects`, "fake bold").
        // Swash moves each side out by what it is given, and the whole right and up by as much again, which is taken back.
        let half = if loaded_font.bolder && !params.is_emoji {
            let size = pixel_size * params.scale_factor;
            let along = ((size - 9.) / (36. - 9.)).clamp(0., 1.);
            size * (1. / 24. + along * (1. / 32. - 1. / 24.)) / 2.
        } else {
            0.
        };
        // A quarter across for each unit up, as Skia slants a face for Chromium.
        let slant = if loaded_font.slanted && !params.is_emoji {
            0.25
        } else {
            0.
        };
        if half > 0. {
            renderer.embolden(half);
        }
        if half > 0. || slant > 0. {
            renderer.transform(Some(swash::zeno::Transform::new(
                1.0,
                0.0,
                slant,
                1.0,
                -half * (1. + slant),
                -half,
            )));
        }
        if params.subpixel_rendering {
            // There seems to be a bug in Swash where the B and R values are swapped.
            renderer
                .format(Format::subpixel_bgra())
                .offset(subpixel_offset);
        } else {
            renderer.format(Format::Alpha).offset(subpixel_offset);
        }

        let glyph_id: u16 = params.glyph_id.0.try_into()?;
        Ok(renderer.render(&mut scaler, glyph_id))
    }

    /// This is used when cosmic_text has chosen a fallback font instead of using the requested
    /// font, typically to handle some unicode characters. When this happens, `loaded_fonts` may not
    /// yet have an entry for this fallback font, and so one is added.
    ///
    /// Note that callers shouldn't use this `FontId` somewhere that will retrieve the corresponding
    /// `LoadedFont.features`, as it will have an arbitrarily chosen or empty value. The only
    /// current use of this field is for the *input* of `layout_line`, and so it's fine to use
    /// `font_id_for_cosmic_id` when computing the *output* of `layout_line`.
    fn font_id_for_cosmic_id(&mut self, id: cosmic_text::fontdb::ID) -> Result<FontId> {
        if let Some(ix) = self
            .loaded_fonts
            .iter()
            .position(|loaded_font| loaded_font.font.id() == id)
        {
            Ok(FontId(ix))
        } else {
            let font = self
                .font_system
                .get_font(id, cosmic_text::Weight::NORMAL)
                .context("failed to get fallback font from cosmic-text font system")?;
            let font_id = FontId(self.loaded_fonts.len());
            self.loaded_fonts.push(LoadedFont {
                font,
                features: CosmicFontFeatures::new(),
                letter_spacing: Pixels::ZERO,
                instance: None,
                slanted: false,
                bolder: false,
                has_color_glyphs: has_color_glyphs(self.font_system.db(), id),
                user_fallback_chain: Arc::from(Vec::new()),
            });

            Ok(font_id)
        }
    }

    #[profiling::function]
    fn layout_line(&mut self, text: &str, font_size: Pixels, font_runs: &[FontRun]) -> LineLayout {
        if contains_paragraph_separator(text) {
            self.layout_line_with_separators(text, font_size, font_runs)
        } else {
            self.layout_line_no_separators(text, font_size, font_runs)
        }
    }

    fn layout_line_with_separators(
        &mut self,
        text: &str,
        font_size: Pixels,
        font_runs: &[FontRun],
    ) -> LineLayout {
        let mut layout = LineLayout {
            font_size,
            len: text.len(),
            ..Default::default()
        };
        let mut paragraph_start = 0;

        for (separator_start, separator) in text
            .char_indices()
            .filter(|(_, character)| is_paragraph_separator(*character))
        {
            let separator_end = separator_start + separator.len_utf8();
            self.shape_segment(
                text,
                paragraph_start..separator_start,
                font_size,
                font_runs,
                &mut layout,
            );
            self.shape_segment(
                text,
                separator_start..separator_end,
                font_size,
                font_runs,
                &mut layout,
            );
            paragraph_start = separator_end;
        }

        self.shape_segment(
            text,
            paragraph_start..text.len(),
            font_size,
            font_runs,
            &mut layout,
        );

        layout
    }

    fn shape_segment(
        &mut self,
        text: &str,
        range: Range<usize>,
        font_size: Pixels,
        font_runs: &[FontRun],
        layout: &mut LineLayout,
    ) {
        if range.is_empty() {
            return;
        }

        let segment_font_runs = clip_font_runs(font_runs, range.clone());
        let segment =
            self.layout_line_no_separators(&text[range.clone()], font_size, &segment_font_runs);

        for mut run in segment.runs {
            run.glyphs.translate(range.start, layout.width);
            if let Some(same_run) = layout
                .runs
                .last_mut()
                .filter(|last| last.font_id == run.font_id)
            {
                same_run.glyphs.append(&mut run.glyphs);
            } else {
                layout.runs.push(run);
            }
        }

        layout.width += segment.width;
        layout.ascent = layout.ascent.max(segment.ascent);
        layout.descent = layout.descent.max(segment.descent);
    }

    fn layout_line_no_separators(
        &mut self,
        text: &str,
        font_size: Pixels,
        font_runs: &[FontRun],
    ) -> LineLayout {
        let mut attrs_list = AttrsList::new(&Attrs::new());
        let emoji = emoji_clusters(text);
        let emoji_family = match emoji.is_empty() {
            true => None,
            false => self.emoji_family(),
        };
        let mut offs = 0;
        for run in font_runs {
            let run_end = offs + run.len;

            let Some(properties) = self.font_match_properties(run.font_id) else {
                offs = run_end;
                continue;
            };

            let primary_attrs = properties.shaping_attributes(
                run.font_id,
                &properties.primary_family_name,
                font_size,
            );
            let fallback_attrs: SmallVec<[Attrs<'_>; 4]> = properties
                .fallback_chain
                .iter()
                .map(|(font_id, family_name)| {
                    properties.shaping_attributes(*font_id, family_name, font_size)
                })
                .collect();

            let spans = if properties.fallback_chain.is_empty() {
                let mut spans = SmallVec::<[RunSpan; 4]>::new();
                spans.push(RunSpan {
                    start: offs,
                    end: run_end,
                    slot: None,
                    font_id: run.font_id,
                });
                spans
            } else {
                let loaded_fonts = &self.loaded_fonts;
                let covers = |id: FontId, ch: char| charmap_covers(loaded_fonts, id, ch);
                compute_run_spans(
                    text,
                    offs,
                    run.len,
                    run.font_id,
                    &properties.fallback_chain,
                    &covers,
                )
            };

            for span in spans {
                let attrs = match span.slot {
                    None => &primary_attrs,
                    Some(ix) => &fallback_attrs[ix],
                };
                attrs_list.add_span(span.start..span.end, attrs);
            }
            // An emoji is drawn as one whatever else has its characters: a text font's black sign or boxed letters are
            // what it says without its variation. It has one weight, and stands upright.
            if let Some(family) = &emoji_family {
                let attrs = properties
                    .shaping_attributes(run.font_id, family, font_size)
                    .weight(Weight::NORMAL)
                    .stretch(Stretch::Normal)
                    .style(Style::Normal);
                let clusters = emoji
                    .iter()
                    .filter(|at| at.start < run_end && at.end > offs);
                for at in clusters {
                    attrs_list.add_span(at.start.max(offs)..at.end.min(run_end), &attrs);
                }
            }
            offs = run_end;
        }

        let line = ShapeLine::new(
            &mut self.font_system,
            text,
            &attrs_list,
            cosmic_text::Shaping::Advanced,
            4,
        );
        let mut layout_lines = Vec::with_capacity(1);
        line.layout_to_buffer(
            &mut self.scratch,
            f32::from(font_size),
            None, // We do our own wrapping
            cosmic_text::Wrap::None,
            Ellipsize::None,
            None,
            &mut layout_lines,
            None,
            cosmic_text::Hinting::Disabled,
        );

        let Some(layout) = layout_lines.first_mut() else {
            return LineLayout {
                font_size,
                width: Pixels::ZERO,
                ascent: Pixels::ZERO,
                descent: Pixels::ZERO,
                runs: Vec::new(),
                len: text.len(),
                bidi: None,
            };
        };

        let missing_glyphs = self.missing_glyph_sink.as_ref().map(|_| {
            self.missing_glyphs(
                text,
                font_runs,
                layout
                    .glyphs
                    .iter()
                    .filter(|glyph| glyph.glyph_id == 0)
                    .map(|glyph| glyph.start),
            )
        });

        // A paragraph that starts at its right is laid out from there, where a line's glyphs go from its left. By
        // their middles: a mark takes no room, or a hair less than none under a tight letter-spacing.
        if gpui::has_right_to_left(text) {
            let middle = |glyph: &cosmic_text::LayoutGlyph| glyph.x + glyph.w / 2.;
            layout
                .glyphs
                .sort_by(|one, two| middle(one).total_cmp(&middle(two)));
        }

        let mut runs: Vec<ShapedRun> = Vec::new();
        for glyph in &layout.glyphs {
            let mut font_id = FontId(glyph.metadata);
            let mut loaded_font = self.loaded_font(font_id);
            // Another face than was asked for, or one of the fonts asked for after the first.
            if loaded_font.font.id() != glyph.font_id
                || !font_runs.iter().any(|run| run.font_id == font_id)
            {
                // The font of the words it is among: a family of their list is known by its first face, whatever
                // that face's weight and slant are.
                let mut end = 0;
                let words = font_runs.iter().find(|run| {
                    end += run.len;
                    glyph.start < end
                });
                let words = words.map_or(font_id, |run| run.font_id);
                match self.stand_in(words, glyph.font_id) {
                    std::result::Result::Ok(resolved_id) => {
                        font_id = resolved_id;
                        loaded_font = self.loaded_font(font_id);
                    }
                    Err(error) => {
                        log::warn!(
                            "failed to resolve cosmic font id {:?}: {error:#}",
                            glyph.font_id
                        );
                        continue;
                    }
                }
            }
            let shaped_glyph = ShapedGlyph {
                id: GlyphId(glyph.glyph_id as u32),
                position: point(
                    (glyph.x + glyph.x_offset * f32::from(font_size)).into(),
                    (glyph.y - glyph.y_offset * f32::from(font_size)).into(),
                ),
                index: glyph.start,
                is_emoji: loaded_font.has_color_glyphs,
            };

            if let Some(last_run) = runs
                .last_mut()
                .filter(|last_run| last_run.font_id == font_id)
            {
                last_run.glyphs.push(shaped_glyph);
            } else {
                runs.push(ShapedRun {
                    font_id,
                    glyphs: gpui::ShapedGlyphs::from_vec(vec![shaped_glyph]),
                });
            }
        }

        if let Some((sink, missing_glyphs)) = self.missing_glyph_sink.as_ref().zip(missing_glyphs) {
            sink.report(missing_glyphs);
        }

        // CSS sets a line on its first font's ascent and descent (the strut), not on the tallest
        // glyph a fallback font brought in.
        let (ascent, descent) = font_runs
            .first()
            .map(|run| {
                let metrics = self
                    .loaded_font(run.font_id)
                    .font
                    .as_swash()
                    .metrics(self.coords(run.font_id));
                let scale = f32::from(font_size) / metrics.units_per_em as f32;
                (metrics.ascent * scale, metrics.descent * scale)
            })
            .unwrap_or((layout.max_ascent, layout.max_descent));

        LineLayout {
            font_size,
            width: layout.w.into(),
            ascent: ascent.into(),
            descent: descent.into(),
            runs,
            len: text.len(),
            bidi: None,
        }
    }

    fn missing_glyphs(
        &self,
        text: &str,
        font_runs: &[FontRun],
        missing_text_indices: impl IntoIterator<Item = usize>,
    ) -> Vec<MissingGlyph> {
        let mut missing_text_indices = missing_text_indices.into_iter().peekable();
        if missing_text_indices.peek().is_none() {
            return Vec::new();
        }
        let mut missing_text_indices = missing_text_indices.collect::<Vec<_>>();
        missing_text_indices.sort_unstable();
        missing_text_indices.dedup();

        let mut font_run_index = 0;
        let mut font_run_end = font_runs.first().map_or(0, |font_run| font_run.len);
        let mut missing_glyphs = Vec::new();
        let mut missing_index = 0;
        for (grapheme_start, grapheme) in text.grapheme_indices(true) {
            let grapheme_end = grapheme_start + grapheme.len();
            while missing_text_indices
                .get(missing_index)
                .is_some_and(|text_index| *text_index < grapheme_start)
            {
                missing_index += 1;
            }
            let Some(&text_index) = missing_text_indices.get(missing_index) else {
                break;
            };
            if text_index >= grapheme_end {
                continue;
            }

            while font_run_end <= text_index && font_run_index + 1 < font_runs.len() {
                font_run_index += 1;
                let Some(font_run) = font_runs.get(font_run_index) else {
                    break;
                };
                font_run_end += font_run.len;
            }
            let font_class = self.fallback_font_class(
                font_runs
                    .get(font_run_index)
                    .or_else(|| font_runs.last())
                    .map(|font_run| font_run.font_id),
            );
            missing_glyphs.push(MissingGlyph::new(grapheme.into(), font_class));
            while missing_text_indices
                .get(missing_index)
                .is_some_and(|text_index| *text_index < grapheme_end)
            {
                missing_index += 1;
            }
        }
        missing_glyphs
    }

    fn fallback_font_class(&self, font_id: Option<FontId>) -> FallbackFontClass {
        let Some(font_id) = font_id else {
            return FallbackFontClass::Proportional;
        };
        let loaded_font = self.loaded_font(font_id);
        let is_monospace = self
            .font_system
            .db()
            .face(loaded_font.font.id())
            .is_some_and(|face| face.monospaced);
        if is_monospace {
            FallbackFontClass::Monospace
        } else {
            FallbackFontClass::Proportional
        }
    }
}

#[inline(always)]
fn is_paragraph_separator(character: char) -> bool {
    unicode_bidi::bidi_class(character) == unicode_bidi::BidiClass::B
}

fn contains_paragraph_separator(text: &str) -> bool {
    if text
        .bytes()
        .any(|byte| matches!(byte, b'\n' | b'\r' | 0x1c | 0x1d | 0x1e))
    {
        return true;
    }

    !text.is_ascii() && text.chars().any(is_paragraph_separator)
}

fn clip_font_runs(font_runs: &[FontRun], range: Range<usize>) -> SmallVec<[FontRun; 4]> {
    let mut clipped = SmallVec::new();
    let mut offs = 0;
    for run in font_runs {
        let run_start = offs;
        offs += run.len;
        if offs <= range.start {
            continue;
        }
        if run_start >= range.end {
            break;
        }
        let start = run_start.max(range.start);
        let end = offs.min(range.end);
        if start < end {
            clipped.push(FontRun {
                len: end - start,
                font_id: run.font_id,
            });
        }
    }
    clipped
}

#[cfg(feature = "font-kit")]
fn find_best_match(
    font: &Font,
    candidates: &[FontId],
    state: &CosmicTextSystemState,
) -> Result<usize> {
    let candidate_properties = candidates
        .iter()
        .map(|font_id| {
            let database_id = state.loaded_font(*font_id).font.id();
            let face_info = state
                .font_system
                .db()
                .face(database_id)
                .context("font face not found in database")?;
            Ok(face_info_into_properties(face_info))
        })
        .collect::<Result<SmallVec<[_; 4]>>>()?;

    let ix =
        font_kit::matching::find_best_match(&candidate_properties, &font_into_properties(font))
            .context("requested font family contains no font matching the other parameters")?;

    Ok(ix)
}

#[cfg(not(feature = "font-kit"))]
fn find_best_match(
    font: &Font,
    candidates: &[FontId],
    state: &CosmicTextSystemState,
) -> Result<usize> {
    if candidates.is_empty() {
        anyhow::bail!("requested font family contains no font matching the other parameters");
    }
    if candidates.len() == 1 {
        return Ok(0);
    }

    let target_weight = font.weight.0;
    let target_italic = matches!(
        font.style,
        gpui::FontStyle::Italic | gpui::FontStyle::Oblique
    );

    let mut best_index = 0;
    let mut best_score = u32::MAX;

    for (index, font_id) in candidates.iter().enumerate() {
        let database_id = state.loaded_font(*font_id).font.id();
        let face_info = state
            .font_system
            .db()
            .face(database_id)
            .context("font face not found in database")?;

        let is_italic = matches!(
            face_info.style,
            cosmic_text::Style::Italic | cosmic_text::Style::Oblique
        );
        let style_penalty: u32 = if is_italic == target_italic { 0 } else { 1000 };
        let weight_diff = (face_info.weight.0 as i32 - target_weight as i32).unsigned_abs();
        let score = style_penalty + weight_diff;

        if score < best_score {
            best_score = score;
            best_index = index;
        }
    }

    Ok(best_index)
}

/// one contiguous slice of a `FontRun` that maps to a single slot. `slot` is
/// `None` for the primary font and `Some(ix)` for `fallback_chain[ix]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RunSpan {
    start: usize,
    end: usize,
    slot: Option<usize>,
    font_id: FontId,
}

/// walks `text[run_offset..run_offset + run_len]` and groups codepoints into
/// spans. inheriting codepoints stay in the current span so shaping clusters
/// like emoji zwj sequences and combining marks are not torn apart.
fn compute_run_spans(
    text: &str,
    run_offset: usize,
    run_len: usize,
    primary: FontId,
    fallback_chain: &[(FontId, SharedString)],
    covers: &impl Fn(FontId, char) -> bool,
) -> SmallVec<[RunSpan; 4]> {
    let mut spans = SmallVec::new();
    let run_end = run_offset + run_len;
    if run_end <= run_offset {
        return spans;
    }
    if fallback_chain.is_empty() {
        spans.push(RunSpan {
            start: run_offset,
            end: run_end,
            slot: None,
            font_id: primary,
        });
        return spans;
    }
    let run_text = &text[run_offset..run_end];
    let mut span_start = run_offset;
    let mut span_slot: Option<usize> = None;
    let mut span_font_id = primary;
    for (grapheme_idx, grapheme) in run_text.grapheme_indices(true) {
        let abs = run_offset + grapheme_idx;
        let ch = grapheme.chars().next().unwrap_or('\0');
        let next_slot = pick_covering_slot(ch, span_slot, primary, fallback_chain, covers);
        if next_slot == span_slot {
            continue;
        }
        if abs > span_start {
            spans.push(RunSpan {
                start: span_start,
                end: abs,
                slot: span_slot,
                font_id: span_font_id,
            });
        }
        span_start = abs;
        span_slot = next_slot;
        span_font_id = slot_font_id(next_slot, primary, fallback_chain);
    }
    if span_start < run_end {
        spans.push(RunSpan {
            start: span_start,
            end: run_end,
            slot: span_slot,
            font_id: span_font_id,
        });
    }
    spans
}

fn slot_font_id(
    slot: Option<usize>,
    primary: FontId,
    fallback_chain: &[(FontId, SharedString)],
) -> FontId {
    match slot {
        None => primary,
        Some(ix) => fallback_chain[ix].0,
    }
}

fn pick_covering_slot(
    ch: char,
    current: Option<usize>,
    primary: FontId,
    fallback_chain: &[(FontId, SharedString)],
    covers: &impl Fn(FontId, char) -> bool,
) -> Option<usize> {
    if (ch as u32) <= 0x7F {
        return None;
    }
    if covers(primary, ch) {
        return None;
    }
    let current_id = slot_font_id(current, primary, fallback_chain);
    if covers(current_id, ch) {
        return current;
    }

    fallback_chain
        .iter()
        .position(|(fb_id, _)| covers(*fb_id, ch))
}

fn charmap_covers(loaded_fonts: &[LoadedFont], id: FontId, ch: char) -> bool {
    loaded_fonts
        .get(id.0)
        .is_some_and(|loaded| loaded.font.as_swash().charmap().map(ch) != 0)
}

/// The clusters of a text that are drawn as emoji (UTS #51): a flag, a keycap, what a variation selector asks to be one,
/// what a skin tone makes one, and what is one unless it is asked not to be.
fn emoji_clusters(text: &str) -> Vec<Range<usize>> {
    let may =
        |letter: char| matches!(letter, '\u{20e3}' | '\u{fe0f}') || is_emoji_by_itself(letter);
    // The signs a skin tone may follow; after any other letter it is a swatch of its own.
    let takes_a_tone = |letter: char| {
        matches!(letter, '\u{261d}' | '\u{26f9}' | '\u{270c}'..='\u{270d}')
            || matches!(letter, '\u{1f3cb}'..='\u{1f3cc}' | '\u{1f574}'..='\u{1f575}' | '\u{1f590}')
    };
    let toned =
        |cluster: &str| cluster.contains(|letter| matches!(letter, '\u{1f3fb}'..='\u{1f3ff}'));
    if text.is_ascii() || !text.chars().any(may) {
        return Vec::new();
    }
    text.grapheme_indices(true)
        .filter(|(_, cluster)| {
            let first = cluster.chars().next();
            !cluster.contains('\u{fe0e}')
                && (cluster.contains(['\u{20e3}', '\u{fe0f}'])
                    || (first.is_some_and(takes_a_tone) && toned(cluster))
                    || first.is_some_and(is_emoji_by_itself))
        })
        .map(|(at, cluster)| at..at + cluster.len())
        .collect()
}

/// `Emoji_Presentation`, as Unicode's `emoji-data.txt` lists it, and what it leaves for later emoji.
fn is_emoji_by_itself(letter: char) -> bool {
    matches!(letter as u32,
        0x231a..=0x231b
        | 0x23e9..=0x23ec
        | 0x23f0
        | 0x23f3
        | 0x25fd..=0x25fe
        | 0x2614..=0x2615
        | 0x2648..=0x2653
        | 0x267f
        | 0x2693
        | 0x26a1
        | 0x26aa..=0x26ab
        | 0x26bd..=0x26be
        | 0x26c4..=0x26c5
        | 0x26ce
        | 0x26d4
        | 0x26ea
        | 0x26f2..=0x26f3
        | 0x26f5
        | 0x26fa
        | 0x26fd
        | 0x2705
        | 0x270a..=0x270b
        | 0x2728
        | 0x274c
        | 0x274e
        | 0x2753..=0x2755
        | 0x2757
        | 0x2795..=0x2797
        | 0x27b0
        | 0x27bf
        | 0x2b1b..=0x2b1c
        | 0x2b50
        | 0x2b55
        | 0x1f004
        | 0x1f0cf
        | 0x1f18e
        | 0x1f191..=0x1f19a
        | 0x1f1e6..=0x1f1ff
        | 0x1f201
        | 0x1f21a
        | 0x1f22f
        | 0x1f232..=0x1f236
        | 0x1f238..=0x1f23a
        | 0x1f250..=0x1f251
        | 0x1f300..=0x1f320
        | 0x1f32d..=0x1f335
        | 0x1f337..=0x1f37c
        | 0x1f37e..=0x1f393
        | 0x1f3a0..=0x1f3ca
        | 0x1f3cf..=0x1f3d3
        | 0x1f3e0..=0x1f3f0
        | 0x1f3f4
        | 0x1f3f8..=0x1f43e
        | 0x1f440
        | 0x1f442..=0x1f4fc
        | 0x1f4ff..=0x1f53d
        | 0x1f54b..=0x1f54e
        | 0x1f550..=0x1f567
        | 0x1f57a
        | 0x1f595..=0x1f596
        | 0x1f5a4
        | 0x1f5fb..=0x1f64f
        | 0x1f680..=0x1f6c5
        | 0x1f6cc
        | 0x1f6d0..=0x1f6d2
        | 0x1f6d5..=0x1f6d8
        | 0x1f6dc..=0x1f6df
        | 0x1f6eb..=0x1f6ec
        | 0x1f6f4..=0x1f6fc
        | 0x1f7e0..=0x1f7eb
        | 0x1f7f0
        | 0x1f90c..=0x1f93a
        | 0x1f93c..=0x1f945
        | 0x1f947..=0x1f9ff
        | 0x1fa70..=0x1faff)
}

fn cosmic_font_features(features: &FontFeatures) -> Result<CosmicFontFeatures> {
    let mut result = CosmicFontFeatures::new();
    for feature in features.0.iter() {
        let name_bytes: [u8; 4] = feature
            .0
            .as_bytes()
            .try_into()
            .context("Incorrect feature flag format")?;

        let tag = cosmic_text::FeatureTag::new(&name_bytes);

        result.set(tag, feature.1);
    }
    Ok(result)
}

#[cfg(feature = "font-kit")]
fn font_into_properties(font: &gpui::Font) -> font_kit::properties::Properties {
    font_kit::properties::Properties {
        style: match font.style {
            gpui::FontStyle::Normal => font_kit::properties::Style::Normal,
            gpui::FontStyle::Italic => font_kit::properties::Style::Italic,
            gpui::FontStyle::Oblique => font_kit::properties::Style::Oblique,
        },
        weight: font_kit::properties::Weight(font.weight.0),
        stretch: Default::default(),
    }
}

#[cfg(feature = "font-kit")]
fn face_info_into_properties(
    face_info: &cosmic_text::fontdb::FaceInfo,
) -> font_kit::properties::Properties {
    font_kit::properties::Properties {
        style: match face_info.style {
            cosmic_text::Style::Normal => font_kit::properties::Style::Normal,
            cosmic_text::Style::Italic => font_kit::properties::Style::Italic,
            cosmic_text::Style::Oblique => font_kit::properties::Style::Oblique,
        },
        weight: font_kit::properties::Weight(face_info.weight.0.into()),
        stretch: match face_info.stretch {
            cosmic_text::Stretch::Condensed => font_kit::properties::Stretch::CONDENSED,
            cosmic_text::Stretch::Expanded => font_kit::properties::Stretch::EXPANDED,
            cosmic_text::Stretch::ExtraCondensed => font_kit::properties::Stretch::EXTRA_CONDENSED,
            cosmic_text::Stretch::ExtraExpanded => font_kit::properties::Stretch::EXTRA_EXPANDED,
            cosmic_text::Stretch::Normal => font_kit::properties::Stretch::NORMAL,
            cosmic_text::Stretch::SemiCondensed => font_kit::properties::Stretch::SEMI_CONDENSED,
            cosmic_text::Stretch::SemiExpanded => font_kit::properties::Stretch::SEMI_EXPANDED,
            cosmic_text::Stretch::UltraCondensed => font_kit::properties::Stretch::ULTRA_CONDENSED,
            cosmic_text::Stretch::UltraExpanded => font_kit::properties::Stretch::ULTRA_EXPANDED,
        },
    }
}

fn has_color_glyphs(db: &cosmic_text::fontdb::Database, id: cosmic_text::fontdb::ID) -> bool {
    db.with_face_data(id, |data, face_index| {
        ttf_parser::Face::parse(data, face_index)
            .map(|face| {
                let tables = face.tables();
                tables.colr.is_some() || tables.cbdt.is_some() || tables.sbix.is_some()
            })
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "test-support")]
    use std::{cell::RefCell, rc::Rc};
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn all_font_names_tracks_available_families() -> Result<()> {
        let text_system = gpui::TextSystem::new(Arc::new(
            CosmicTextSystem::new_without_system_fonts("IBM Plex Sans"),
        ));
        assert!(text_system.all_font_names().is_empty());

        text_system.add_fonts(vec![Cow::Borrowed(include_bytes!(
            "../../../assets/fonts/lilex/Lilex-Regular.ttf"
        ))])?;
        assert_eq!(text_system.all_font_names(), ["Lilex"]);

        text_system.add_fonts(vec![
            Cow::Borrowed(IBM_PLEX),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/lilex/Lilex-Bold.ttf")),
        ])?;
        assert_eq!(text_system.all_font_names(), ["IBM Plex Sans", "Lilex"]);
        Ok(())
    }

    #[test]
    fn color_glyph_support_is_detected_from_tables() -> Result<()> {
        let platform_text_system = Arc::new(CosmicTextSystem::new_without_system_fonts("Lilex"));
        let text_system = Arc::new(gpui::TextSystem::new(platform_text_system.clone()));
        text_system.add_fonts(vec![
            Cow::Borrowed(LILEX),
            Cow::Borrowed(include_bytes!("../../gpui/test_fonts/GpuiTestColor.ttf")),
        ])?;

        let monochrome_id = platform_text_system.font_id(&gpui::font("Lilex"))?;
        let color_id = platform_text_system.font_id(&gpui::font("GpuiTestColor"))?;
        assert!(
            !platform_text_system
                .0
                .read()
                .loaded_font(monochrome_id)
                .has_color_glyphs
        );
        assert!(
            platform_text_system
                .0
                .read()
                .loaded_font(color_id)
                .has_color_glyphs
        );

        let layout = platform_text_system.layout_line(
            "Am",
            gpui::px(16.0),
            &[gpui::FontRun {
                font_id: color_id,
                len: 2,
            }],
        );
        let glyphs = layout
            .runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .collect::<Vec<_>>();
        // The fixture maps 'm' to glyph 3, not to a variation selector.
        assert_eq!(
            glyphs.iter().map(|glyph| glyph.id.0).collect::<Vec<_>>(),
            [1, 3]
        );
        assert!(glyphs.iter().all(|glyph| glyph.is_emoji));

        let bounds = |glyph_id| {
            platform_text_system.glyph_raster_bounds(&RenderGlyphParams {
                font_id: color_id,
                glyph_id: GlyphId(glyph_id),
                font_size: gpui::px(16.0),
                subpixel_variant: Default::default(),
                scale_factor: 1.0,
                is_emoji: true,
                subpixel_rendering: false,
                dilation: 0,
            })
        };
        assert!(!bounds(1)?.is_zero());
        assert!(bounds(3)?.is_zero());

        Ok(())
    }

    fn fid(i: usize) -> FontId {
        FontId(i)
    }

    fn chain(ids: &[usize]) -> SmallVec<[(FontId, SharedString); 4]> {
        ids.iter()
            .map(|&i| (fid(i), SharedString::from(format!("fb{i}"))))
            .collect()
    }

    fn span(start: usize, end: usize, slot: Option<usize>, font_id: FontId) -> RunSpan {
        RunSpan {
            start,
            end,
            slot,
            font_id,
        }
    }

    const IBM_PLEX: &[u8] =
        include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
    const LILEX: &[u8] = include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf");

    /// Every code point of `Bidi_Class=B`, each of which starts a new bidi
    /// paragraph and so can split one line into mixed-direction paragraphs.
    const SEPARATORS: &[char] = &[
        '\u{000a}', '\u{000d}', '\u{001c}', '\u{001d}', '\u{001e}', '\u{0085}', '\u{2029}',
    ];

    fn text_system() -> Result<CosmicTextSystem> {
        let text_system = CosmicTextSystem::new_without_system_fonts("IBM Plex Sans");
        text_system.add_fonts(vec![Cow::Borrowed(IBM_PLEX)])?;
        Ok(text_system)
    }

    #[test]
    fn cached_font_resolution_does_not_wait_for_cold_lookups() -> Result<()> {
        for family in [".ZedSans", "Missing Font"] {
            let platform_text_system = Arc::new(text_system()?);
            let text_system = gpui::TextSystem::new(platform_text_system.clone());
            let cached = gpui::font(family);
            let expected = platform_text_system.font_id(&gpui::font(".ZedSans"))?;
            assert_eq!(text_system.resolve_font(&cached), expected);
            let (sender, receiver) = mpsc::channel();

            thread::scope(|scope| {
                let backend = platform_text_system.0.read();
                let deadline = Instant::now() + Duration::from_secs(5);
                let cold = scope.spawn(|| text_system.resolve_font(&cached.clone().bold()));
                while !platform_text_system.0.is_locked_exclusive() && Instant::now() < deadline {
                    thread::yield_now();
                }
                let cold_waiting = platform_text_system.0.is_locked_exclusive();
                let warm = scope.spawn(|| sender.send(text_system.resolve_font(&cached)));
                let result =
                    receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()));
                drop(backend);
                let cold_result = cold.join();
                let warm_result = warm.join();

                assert!(cold_waiting);
                assert_eq!(result.expect("cached lookup blocked"), expected);
                assert_eq!(cold_result.expect("cold lookup panicked"), expected);
                warm_result
                    .expect("warm lookup panicked")
                    .expect("receiver dropped");
            });
        }
        Ok(())
    }

    #[test]
    fn adding_fonts_retries_cached_font_failures() -> Result<()> {
        let platform_text_system = Arc::new(CosmicTextSystem::new_without_system_fonts("Lilex"));
        let text_system = gpui::TextSystem::new(platform_text_system.clone());
        text_system.add_fonts(vec![Cow::Borrowed(IBM_PLEX)])?;
        let original_fallback = platform_text_system.font_id(&gpui::font(".ZedSans"))?;
        let requests = [
            gpui::Font::default(),
            gpui::font("Lilex"),
            gpui::font("Missing Font"),
        ];
        for requested in &requests {
            assert_eq!(text_system.resolve_font(requested), original_fallback);
        }
        assert_eq!(
            text_system.get_font_for_id(original_fallback),
            Some(gpui::font(".ZedSans"))
        );

        text_system.add_fonts(vec![Cow::Borrowed(LILEX)])?;
        for (requested, resolved) in requests.iter().zip([".SystemUIFont", "Lilex", ".ZedMono"]) {
            let installed = platform_text_system.font_id(&gpui::font(resolved))?;
            assert_ne!(installed, original_fallback);
            assert_eq!(text_system.resolve_font(requested), installed);
        }
        Ok(())
    }

    #[test]
    fn font_properties_describe_the_selected_face() -> Result<()> {
        let text_system = text_system()?;
        let regular = gpui::font("IBM Plex Sans");
        let regular_id = text_system.font_id(&regular)?;
        for (weight, style) in [
            (gpui::FontWeight::MEDIUM, gpui::FontStyle::Normal),
            (gpui::FontWeight::BOLD, gpui::FontStyle::Italic),
            (gpui::FontWeight::NORMAL, gpui::FontStyle::Oblique),
        ] {
            let requested = Font {
                weight,
                style,
                ..regular.clone()
            };
            let font_id = text_system.font_id(&requested)?;
            // An italic the family has none of is another font: the same face, slanted as it's drawn.
            assert_eq!(font_id == regular_id, style == gpui::FontStyle::Normal);
            let state = text_system.0.read();
            let (loaded, regular) = (state.loaded_font(font_id), state.loaded_font(regular_id));
            assert_eq!(loaded.slanted, style != gpui::FontStyle::Normal);
            assert_eq!(loaded.font.id(), regular.font.id());
            drop(state);
            assert_eq!(
                text_system.font_weight_and_style(font_id)?,
                (gpui::FontWeight::NORMAL, gpui::FontStyle::Normal)
            );
        }
        Ok(())
    }

    fn layout_text(text_system: &CosmicTextSystem, text: &str) -> Result<LineLayout> {
        let font_id = text_system.font_id(&gpui::font("IBM Plex Sans"))?;
        let runs = [FontRun {
            len: text.len(),
            font_id,
        }];
        Ok(text_system.layout_line(text, gpui::px(14.0), &runs))
    }

    /// Letters are set apart once a cluster, and not at all where they join, as Chromium sets them.
    #[test]
    fn letters_are_set_apart_by_clusters_and_not_where_they_join() -> Result<()> {
        let platform_text_system = text_system()?;
        let width = |words: &str, spacing: f32| -> Result<f32> {
            let mut font = gpui::font("IBM Plex Sans");
            font.letter_spacing = gpui::px(spacing);
            let run = FontRun {
                len: words.len(),
                font_id: platform_text_system.font_id(&font)?,
            };
            let line = platform_text_system.layout_line(words, gpui::px(10.), &[run]);
            Ok(f32::from(line.width))
        };
        for (words, times) in [
            ("abcde", 5.),
            // An accent of its own, and a Thai tone and vowel, stay on their letter.
            ("e\u{301}\u{302}e", 2.),
            ("\u{e17}\u{e31}\u{e48}\u{e27}", 2.),
            // Arabic, its figures and its marks; the space after it is one.
            ("\u{62a}\u{62d}\u{62f}\u{64a}\u{62f}", 0.),
            ("\u{62a}\u{62d} 10", 1.),
            ("\u{5de}\u{5db}\u{5d9}", 3.),
        ] {
            let wider = width(words, 1.)? - width(words, 0.)?;
            assert!((wider - times).abs() < 0.01, "{words:?}: {wider}");
        }
        Ok(())
    }

    /// A face with no bold is thickened by a 24th to a 32nd of its size in all, as much on either side.
    #[test]
    fn a_face_drawn_bolder_grows_as_much_on_either_side() -> Result<()> {
        let platform_text_system = text_system()?;
        let font_id = platform_text_system.font_id(&gpui::font("IBM Plex Sans"))?;
        let bolder = platform_text_system.0.write().bolder(font_id);
        let glyph_id = platform_text_system
            .glyph_for_char(font_id, 'l')
            .context("an l")?;
        let bounds = |font_id| {
            platform_text_system.glyph_raster_bounds(&RenderGlyphParams {
                font_id,
                glyph_id,
                font_size: gpui::px(640.),
                subpixel_variant: gpui::Point::default(),
                scale_factor: 1.,
                is_emoji: false,
                subpixel_rendering: false,
                dilation: 0,
            })
        };
        let (plain, bold) = (bounds(font_id)?, bounds(bolder)?);
        // 640 / 32 is 20, half of it each way.
        assert!(
            (plain.left().0 - bold.left().0 - 10).abs() <= 1,
            "{plain:?} {bold:?}"
        );
        assert!(
            (bold.right().0 - plain.right().0 - 10).abs() <= 1,
            "{plain:?} {bold:?}"
        );
        assert!(
            (plain.top().0 - bold.top().0 - 10).abs() <= 1,
            "{plain:?} {bold:?}"
        );
        assert!(
            (bold.bottom().0 - plain.bottom().0 - 10).abs() <= 1,
            "{plain:?} {bold:?}"
        );
        Ok(())
    }

    #[test]
    fn a_fallback_is_drawn_as_the_words_it_is_among() -> Result<()> {
        let text_system = text_system()?;
        text_system.add_fonts(vec![Cow::Borrowed(LILEX)])?;
        let glyph_font = |style: gpui::FontStyle| -> Result<bool> {
            let mut font = gpui::font("IBM Plex Sans");
            font.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec!["Lilex".into()]));
            font.style = style;
            let font_id = text_system.font_id(&font)?;
            // A sign only Lilex has.
            let text = "a\u{e0b0}";
            let runs = [FontRun {
                len: text.len(),
                font_id,
            }];
            let line = text_system.layout_line(text, gpui::px(14.), &runs);
            let state = text_system.0.read();
            let last = line.runs.last().context("a run")?;
            let loaded = state.loaded_font(last.font_id);
            assert_ne!(loaded.font.id(), state.loaded_font(font_id).font.id());
            Ok(loaded.slanted)
        };
        assert!(!glyph_font(gpui::FontStyle::Normal)?);
        assert!(glyph_font(gpui::FontStyle::Italic)?);
        Ok(())
    }

    #[test]
    fn a_fallback_named_is_drawn_at_its_nearest_weight() -> Result<()> {
        // With the system's fonts, one of which has the character too.
        let text_system = CosmicTextSystem::new("Lilex");
        text_system.add_fonts(vec![Cow::Borrowed(LILEX)])?;
        let mut state = text_system.0.write();
        // Lilex is here at 400 alone; a variable font's words ask for any weight there is.
        let attrs = Attrs::new()
            .family(Family::Name("Lilex"))
            .weight(Weight(550));
        let line = ShapeLine::new(
            &mut state.font_system,
            "\u{2500}",
            &AttrsList::new(&attrs),
            cosmic_text::Shaping::Advanced,
            4,
        );
        let laid = line.layout(
            14.,
            None,
            cosmic_text::Wrap::None,
            None,
            None,
            cosmic_text::Hinting::Disabled,
        );
        let drawn = laid[0].glyphs[0].font_id;
        let family = &state
            .font_system
            .db()
            .face(drawn)
            .context("a face")?
            .families[0]
            .0;
        assert_eq!(family, "Lilex");
        Ok(())
    }

    #[test]
    fn a_monospaced_font_added_is_known_as_one() -> Result<()> {
        let text_system = text_system()?;
        text_system.add_fonts(vec![Cow::Borrowed(LILEX)])?;
        let monospaced = |family: &str| -> Result<bool> {
            let font_id = text_system.font_id(&gpui::font(family.to_owned()))?;
            let state = text_system.0.read();
            Ok(state
                .font_system
                .is_monospace(state.loaded_font(font_id).font.id()))
        };
        assert!(monospaced("Lilex")?);
        assert!(!monospaced("IBM Plex Sans")?);
        Ok(())
    }

    #[test]
    fn emoji_are_the_clusters_drawn_as_one() {
        let found = |text: &'static str| -> Vec<&'static str> {
            let clusters = emoji_clusters(text).into_iter();
            clusters.map(|at| &text[at]).collect()
        };
        // What is one by itself, and what a selector or a keycap makes one; a flag is two letters.
        assert_eq!(found("a🇭🇺b 1️⃣ ❤️ 👩🏽‍💻 ✅."), ["🇭🇺", "1️⃣", "❤️", "👩🏽‍💻", "✅"]);
        // A sign with a skin tone, as the hand that writes.
        assert_eq!(found("✍ ✍🏾 ☝🏿"), ["✍🏾", "☝🏿"]);
        // What is a sign unless it is asked to be one, one asked not to be, and words.
        assert!(found("❤ ☎ ✔ ™ → ✅\u{fe0e} 1 #").is_empty());
        assert!(found("plain, “quoted” — 日本語 हिन्दी").is_empty());
    }

    #[test]
    fn combining_marks_are_positioned_over_their_base() -> Result<()> {
        let text_system = text_system()?;
        let layout = layout_text(&text_system, "v\u{0304}v")?;
        let glyphs = layout
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .collect::<Vec<_>>();
        assert_eq!(glyphs.len(), 3);
        let base = glyphs[0].position;
        let mark = glyphs[1].position;
        let next = glyphs[2].position;
        assert!(mark.x > base.x);
        assert!(
            mark.x < next.x,
            "combining mark positioned after its base: mark.x={:?}, next.x={:?}",
            mark.x,
            next.x
        );
        Ok(())
    }

    /// Mirrors the original crash: mixed-direction text reaching the shaper
    /// through `shape_text`, which only splits lines on `\n`.
    #[test]
    fn shape_text_with_mixed_direction_paragraphs() -> Result<()> {
        let platform_text_system = Arc::new(text_system()?);
        let text_system = Arc::new(gpui::TextSystem::new(platform_text_system));
        let window_text_system = gpui::WindowTextSystem::new(text_system);

        let text: SharedString = "first line\n\u{05d0}\u{001c}A".into();
        let runs = [gpui::TextRun {
            len: text.len(),
            font: gpui::font("IBM Plex Sans"),
            ..Default::default()
        }];

        let lines = window_text_system.shape_text(text, gpui::px(14.0), &runs, None, None)?;

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].len(), "\u{05d0}\u{001c}A".len());
        assert!(lines[1].width() > Pixels::ZERO);
        Ok(())
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn reports_graphemes_that_exhaust_font_fallback() -> Result<()> {
        let platform_text_system = Arc::new(text_system()?);
        let dispatcher = gpui::TestDispatcher::new(0);
        let cx =
            gpui::TestAppContext::build_with_text_system(dispatcher, None, platform_text_system);
        let observed = Rc::new(RefCell::new(Vec::new()));
        let _subscription = cx.update(|cx| {
            let observed = observed.clone();
            cx.on_missing_glyphs(move |missing_glyphs, _| {
                observed.borrow_mut().extend_from_slice(missing_glyphs);
            })
        });
        let text: SharedString = "界".into();

        cx.update(|cx| {
            let text_system = gpui::WindowTextSystem::new(cx.text_system().clone());
            let runs = [gpui::TextRun {
                len: text.len(),
                font: gpui::font("IBM Plex Sans"),
                ..Default::default()
            }];
            text_system.shape_line(text, gpui::px(14.0), &runs, None);
        });
        cx.run_until_parked();

        let observed = observed.borrow();
        assert_eq!(observed.len(), 1);
        assert_eq!(observed[0].grapheme(), "界");
        assert_eq!(
            observed[0].font_class(),
            gpui::FallbackFontClass::Proportional
        );
        Ok(())
    }

    #[test]
    fn combines_missing_glyphs_from_one_grapheme() -> Result<()> {
        let text_system = text_system()?;
        let font_id = text_system.font_id(&gpui::font("IBM Plex Sans"))?;
        let text = "x\u{0301}";
        let runs = [FontRun {
            len: text.len(),
            font_id,
        }];

        let missing_glyphs = text_system
            .0
            .read()
            .missing_glyphs(text, &runs, [0, "x".len()]);

        assert_eq!(missing_glyphs.len(), 1);
        assert_eq!(missing_glyphs[0].grapheme(), text);
        Ok(())
    }

    #[test]
    fn adding_fonts_invalidates_cached_line_layouts() -> Result<()> {
        let platform_text_system = Arc::new(text_system()?);
        let text_system = Arc::new(gpui::TextSystem::new(platform_text_system.clone()));
        let window_text_system = gpui::WindowTextSystem::new(text_system.clone());
        let text: SharedString = "cached text".into();
        let runs = [gpui::TextRun {
            len: text.len(),
            font: gpui::font("IBM Plex Sans"),
            ..Default::default()
        }];

        let first_layout = window_text_system.shape_line(text.clone(), gpui::px(14.0), &runs, None);
        let cached_layout =
            window_text_system.shape_line(text.clone(), gpui::px(14.0), &runs, None);
        assert!(std::ptr::eq::<LineLayout>(
            &**first_layout,
            &**cached_layout
        ));
        let loaded_font_count = platform_text_system.0.read().loaded_fonts.len();

        text_system.add_fonts(vec![Cow::Borrowed(LILEX)])?;

        let refreshed_layout = window_text_system.shape_line(text, gpui::px(14.0), &runs, None);
        assert!(!std::ptr::eq::<LineLayout>(
            &**first_layout,
            &**refreshed_layout
        ));
        assert_eq!(
            platform_text_system.0.read().loaded_fonts.len(),
            loaded_font_count
        );
        Ok(())
    }

    #[test]
    fn layout_line_with_mixed_direction_paragraphs() -> Result<()> {
        let text_system = text_system()?;

        for separator in SEPARATORS {
            for text in [
                format!("\u{05d0}{separator}A"),
                format!("A{separator}\u{05d0}"),
            ] {
                let layout = layout_text(&text_system, &text)?;

                assert_eq!(layout.len, text.len(), "{text:?}");
                assert!(layout.width > Pixels::ZERO, "{text:?}");
                assert!(
                    layout.runs.iter().any(|run| !run.glyphs.is_empty()),
                    "{text:?}"
                );
            }
        }

        Ok(())
    }

    #[test]
    fn layout_line_with_separators_at_line_edges() -> Result<()> {
        let text_system = text_system()?;

        for text in [
            "\u{001c}",
            "\u{001c}\u{001c}",
            "\u{001c}\u{05d0}",
            "\u{05d0}\u{001c}",
            "\u{05d0}\u{001c}\u{001c}A",
            "\u{001c}\u{05d0}\u{001c}A\u{001c}",
        ] {
            let layout = layout_text(&text_system, text)?;
            assert_eq!(layout.len, text.len(), "{text:?}");
        }

        Ok(())
    }

    /// Glyph indices must stay absolute and positions ordered across segment
    /// boundaries, otherwise cursor placement and hit testing desync. Uses
    /// single-direction text so visual order matches logical order.
    #[test]
    fn layout_line_keeps_indices_and_positions_ordered_across_paragraphs() -> Result<()> {
        let text_system = text_system()?;
        let text = "ab\u{001c}cd\u{2029}ef";
        let layout = layout_text(&text_system, text)?;

        let glyphs: Vec<_> = layout.runs.iter().flat_map(|run| &run.glyphs).collect();
        assert!(!glyphs.is_empty());

        for glyph in &glyphs {
            assert!(glyph.index < text.len(), "{:?}", glyph.index);
            assert!(text.is_char_boundary(glyph.index), "{:?}", glyph.index);
        }
        for pair in glyphs.windows(2) {
            assert!(pair[0].index < pair[1].index);
            assert!(pair[0].position.x <= pair[1].position.x);
        }

        // Every segment contributes width, so the whole line is wider than its
        // leading paragraph alone.
        assert!(layout.width > layout_text(&text_system, "ab")?.width);
        Ok(())
    }

    /// A font run boundary that does not line up with a paragraph boundary must
    /// still be clipped to the right segments.
    #[test]
    fn layout_line_with_font_run_straddling_a_separator() -> Result<()> {
        let text_system = text_system()?;
        let font_id = text_system.font_id(&gpui::font("IBM Plex Sans"))?;
        let text = "ab\u{001c}\u{05d0}\u{05d1}";

        // The run boundary falls inside the trailing RTL paragraph.
        let runs = [
            FontRun {
                len: "ab\u{001c}\u{05d0}".len(),
                font_id,
            },
            FontRun {
                len: "\u{05d1}".len(),
                font_id,
            },
        ];
        let layout = text_system.layout_line(text, gpui::px(14.0), &runs);

        assert_eq!(layout.len, text.len());
        assert!(layout.width > Pixels::ZERO);
        Ok(())
    }

    /// Lines with no separator take the fast path and must be shaped exactly as
    /// they were before paragraph splitting existed.
    #[test]
    fn layout_line_without_separators_takes_fast_path() -> Result<()> {
        let text_system = text_system()?;

        for text in [
            "hello world",
            "\u{05d0}\u{05d1}\u{05d2}",
            "mixed \u{05d0}\u{05d1}",
        ] {
            assert!(!contains_paragraph_separator(text), "{text:?}");
            let layout = layout_text(&text_system, text)?;
            assert_eq!(layout.len, text.len(), "{text:?}");
            assert!(layout.width > Pixels::ZERO, "{text:?}");
        }

        Ok(())
    }

    /// cosmic-text sums word widths to get a line's width but accumulates glyph
    /// advances to position glyphs, so a trailing zero-advance glyph (here a
    /// zero-width space) can land a few ulps past the width. When that glyph is a
    /// wrap boundary, the row before it extends past the line's width, and hit
    /// testing in that sliver used to panic (ZED-BW8, ZED-75K, ZED-81Z). Shaped word by
    /// word, as cosmic-text shapes by default: shaped whole, this line is one word, and its
    /// last glyph lands on its width.
    #[test]
    fn index_for_position_past_line_width() -> Result<()> {
        let platform_text_system = text_system()?;
        platform_text_system.0.write().font_system.shape_whole_spans = false;
        let text_system = Arc::new(gpui::TextSystem::new(Arc::new(platform_text_system)));
        let window_text_system = gpui::WindowTextSystem::new(text_system);
        let text: SharedString = "Warning: this will delete files\u{200b}".into();
        let runs = [gpui::TextRun {
            len: text.len(),
            font: gpui::font("IBM Plex Sans"),
            ..Default::default()
        }];
        let lines =
            window_text_system.shape_text(text, gpui::px(14.), &runs, Some(gpui::px(4.)), None)?;
        let line = &lines[0];
        let width = line.unwrapped_layout.width;
        let boundary_glyph = |row: usize| {
            let boundary = line.wrap_boundaries()[row];
            &line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix]
        };
        let row = (1..line.wrap_boundaries().len())
            .find(|row| boundary_glyph(*row).position.x > width)
            .expect("trailing zero-width space should be a wrap boundary past the line width");
        let row_start_x = f32::from(boundary_glyph(row - 1).position.x);
        let row_end = boundary_glyph(row);

        let mut x = f32::from(width) - row_start_x;
        while x + row_start_x < f32::from(width) {
            x = x.next_up();
        }
        assert!(gpui::px(x + row_start_x) < row_end.position.x);

        let line_height = gpui::px(20.);
        let position = gpui::point(gpui::px(x), line_height * row as f32 + gpui::px(1.));
        assert_eq!(
            line.index_for_position(position, line_height),
            Err(row_end.index)
        );
        Ok(())
    }

    #[test]
    fn paragraph_separator_detection() {
        for separator in SEPARATORS {
            assert!(is_paragraph_separator(*separator), "{separator:?}");
            assert!(contains_paragraph_separator(&format!("a{separator}b")));
        }

        for text in [
            "",
            "plain ascii",
            "\u{05d0}",
            "tab\there",
            "emoji \u{1f600}",
        ] {
            assert!(!contains_paragraph_separator(text), "{text:?}");
        }
    }

    #[test]
    fn font_runs_are_clipped_to_segment() {
        let runs = [
            FontRun {
                len: 3,
                font_id: fid(1),
            },
            FontRun {
                len: 4,
                font_id: fid(2),
            },
        ];

        assert_eq!(clip_font_runs(&runs, 0..7).as_slice(), &runs);
        assert_eq!(
            clip_font_runs(&runs, 2..5).as_slice(),
            &[
                FontRun {
                    len: 1,
                    font_id: fid(1)
                },
                FontRun {
                    len: 2,
                    font_id: fid(2)
                },
            ]
        );
        assert_eq!(
            clip_font_runs(&runs, 3..7).as_slice(),
            &[FontRun {
                len: 4,
                font_id: fid(2)
            }]
        );
        assert!(clip_font_runs(&runs, 5..5).is_empty());
    }

    #[test]
    fn primary_wins_over_current_fallback_when_primary_covers() {
        let primary = fid(0);
        let fb = chain(&[1, 2]);
        let covers = |id: FontId, _: char| id == fid(0) || id == fid(1);
        assert_eq!(
            pick_covering_slot('a', Some(0), primary, &fb, &covers),
            None
        );
    }

    #[test]
    fn primary_preferred_over_fallback_when_both_cover() {
        let primary = fid(0);
        let fb = chain(&[1]);
        let covers = |_: FontId, _: char| true;
        assert_eq!(pick_covering_slot('a', None, primary, &fb, &covers), None);
    }

    #[test]
    fn falls_through_chain_in_order() {
        let primary = fid(0);
        let fb = chain(&[1, 2, 3]);
        // only fallback 2 at index 1 covers.
        let covers = |id: FontId, _: char| id == fid(2);
        assert_eq!(
            pick_covering_slot('字', None, primary, &fb, &covers),
            Some(1)
        );
    }

    #[test]
    fn no_coverage_returns_primary() {
        let primary = fid(0);
        let fb = chain(&[1, 2]);
        let covers = |_: FontId, _: char| false;
        // nothing covers. return `None` so the `cosmic-text` built in script
        // fallback can take over during shaping.
        assert_eq!(
            pick_covering_slot('\u{1F600}', Some(1), primary, &fb, &covers),
            None
        );
    }

    #[test]
    fn empty_chain_always_returns_primary() {
        let primary = fid(0);
        let fb: SmallVec<[(FontId, SharedString); 4]> = SmallVec::new();
        let covers = |_: FontId, _: char| false;
        assert_eq!(pick_covering_slot('a', None, primary, &fb, &covers), None);
    }

    #[test]
    fn slot_font_id_resolution() {
        let primary = fid(7);
        let fb = chain(&[10, 20]);
        assert_eq!(slot_font_id(None, primary, &fb), fid(7));
        assert_eq!(slot_font_id(Some(0), primary, &fb), fid(10));
        assert_eq!(slot_font_id(Some(1), primary, &fb), fid(20));
    }

    #[test]
    fn run_spans_with_no_chain_emit_one_primary_span() {
        let primary = fid(0);
        let fb: SmallVec<[(FontId, SharedString); 4]> = SmallVec::new();
        let covers = |_: FontId, _: char| false;
        let text = "hello";
        let spans = compute_run_spans(text, 0, text.len(), primary, &fb, &covers);
        assert_eq!(spans.as_slice(), &[span(0, text.len(), None, primary)]);
    }

    #[test]
    fn run_spans_use_byte_offsets_for_multibyte_chars() {
        let primary = fid(0);
        let fb = chain(&[1]);
        // primary covers ascii. fallback covers cjk.
        let covers = |id: FontId, ch: char| {
            if id == primary {
                ch.is_ascii()
            } else {
                !ch.is_ascii()
            }
        };
        let text = "a字b";
        let spans = compute_run_spans(text, 0, text.len(), primary, &fb, &covers);
        // '字' is 3 bytes so split is at 1 then 4.
        assert_eq!(
            spans.as_slice(),
            &[
                span(0, 1, None, primary),
                span(1, 4, Some(0), fid(1)),
                span(4, 5, None, primary),
            ]
        );
    }

    #[test]
    fn run_spans_respect_run_offset() {
        let primary = fid(0);
        let fb = chain(&[1]);
        let covers = |id: FontId, ch: char| {
            if id == primary {
                ch.is_ascii()
            } else {
                !ch.is_ascii()
            }
        };
        // outer text has a prefix that is not part of this run.
        let text = "xx字y";
        let run_offset = 2;
        let run_len = text.len() - run_offset;
        let spans = compute_run_spans(text, run_offset, run_len, primary, &fb, &covers);
        assert_eq!(
            spans.as_slice(),
            &[span(2, 5, Some(0), fid(1)), span(5, 6, None, primary)]
        );
    }

    #[test]
    fn run_spans_keep_combining_marks_with_base_in_fallback() {
        let primary = fid(0);
        let fb = chain(&[1]);
        // primary covers ascii only. fallback covers the base char.
        // combining mark must stay in the fallback span even when fallback
        // does not advertise coverage of it.
        let covers = |id: FontId, ch: char| {
            if id == primary {
                ch.is_ascii()
            } else {
                ch == '\u{0905}'
            }
        };
        // \u{0905} devanagari short a + \u{0902} candrabindu mark.
        let text = "\u{0905}\u{0902}";
        let spans = compute_run_spans(text, 0, text.len(), primary, &fb, &covers);
        assert_eq!(spans.as_slice(), &[span(0, text.len(), Some(0), fid(1))]);
    }

    #[test]
    fn run_spans_keep_zwj_inside_emoji_cluster() {
        let primary = fid(0);
        let fb = chain(&[1]);
        // only fallback covers the emoji codepoints. zwj must not split.
        let covers = |id: FontId, ch: char| id == fid(1) && ch != '\u{200D}';
        // family zwj sequence woman zwj girl.
        let text = "\u{1F469}\u{200D}\u{1F467}";
        let spans = compute_run_spans(text, 0, text.len(), primary, &fb, &covers);
        assert_eq!(spans.as_slice(), &[span(0, text.len(), Some(0), fid(1))]);
    }

    #[test]
    fn run_spans_collapse_adjacent_same_slot() {
        let primary = fid(0);
        let fb = chain(&[1]);
        let covers = |id: FontId, ch: char| {
            if id == primary {
                ch.is_ascii()
            } else {
                !ch.is_ascii()
            }
        };
        let text = "字字字";
        let spans = compute_run_spans(text, 0, text.len(), primary, &fb, &covers);
        assert_eq!(spans.as_slice(), &[span(0, text.len(), Some(0), fid(1))]);
    }

    #[test]
    fn run_spans_empty_run_returns_no_spans() {
        let primary = fid(0);
        let fb = chain(&[1]);
        let covers = |_: FontId, _: char| true;
        let spans = compute_run_spans("anything", 3, 0, primary, &fb, &covers);
        assert!(spans.is_empty());
    }
}
