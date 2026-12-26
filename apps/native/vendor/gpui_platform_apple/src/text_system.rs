use anyhow::anyhow;
use core_foundation::{
    array::{CFArray, CFArrayRef},
    attributed_string::CFMutableAttributedString,
    base::{CFRange, CFType, TCFType},
    dictionary::CFDictionary,
    number::CFNumber,
    string::CFString,
};
use core_graphics::{
    base::{CGFloat, CGGlyph, kCGImageAlphaPremultipliedLast},
    color_space::CGColorSpace,
    context::{CGContext, CGTextDrawingMode},
    geometry::CGPoint,
};
use core_text::{
    font::CTFont,
    font_collection::CTFontCollectionRef,
    font_descriptor::{
        CTFontDescriptor, TraitAccessors, kCTFontColorGlyphsTrait, kCTFontFamilyNameAttribute, kCTFontSlantTrait,
        kCTFontSymbolicTrait, kCTFontTraitsAttribute, kCTFontVariationAttribute, kCTFontWeightTrait,
        kCTFontWidthTrait,
    },
    line::CTLine,
    string_attributes::{kCTFontAttributeName, kCTParagraphStyleAttributeName},
};
use font_kit::{
    font::Font as FontKitFont,
    handle::Handle,
    hinting::HintingOptions,
    metrics::Metrics,
    properties::{Style as FontkitStyle, Weight as FontkitWeight},
    source::SystemSource,
    sources::mem::MemSource,
};
use gpui::{
    Bounds, DevicePixels, Font, FontFallbacks, FontFeatures, FontId, FontMetrics, FontRun,
    FontStyle, FontWeight, GlyphId, LineLayout, Pixels, PlatformTextSystem, RenderGlyphParams,
    Result, SUBPIXEL_VARIANTS_X, ShapedGlyph, ShapedGlyphs, ShapedRun, SharedString, Size,
    TextRenderingMode, letter_start, letters_join, places_as_drawn, point, px, size, swap_rgba_pa_to_bgra,
};
use gpui_util::collections::{FxHashMap, FxHashSet};
use objc2_core_text::{CTParagraphStyle, CTParagraphStyleSetting, CTParagraphStyleSpecifier};
use parking_lot::{RwLock, RwLockUpgradableReadGuard};
use pathfinder_geometry::{
    rect::{RectF, RectI},
    transform2d::Transform2F,
    vector::Vector2F,
};
use smallvec::SmallVec;
use unicode_segmentation::UnicodeSegmentation;
use std::{borrow::Cow, char, convert::TryFrom, ptr::NonNull, sync::Arc};

use crate::open_type::apply_features_and_fallbacks;

#[allow(non_upper_case_globals)]
const kCGImageAlphaOnly: u32 = 7;

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontVariationAxisIdentifierKey: core_foundation::string::CFStringRef;
}

/// Apple text system using CoreText for font shaping.
pub struct AppleTextSystem(RwLock<AppleTextSystemState>);

#[derive(Clone, PartialEq, Eq, Hash)]
struct FontKey {
    font_family: SharedString,
    font_features: FontFeatures,
    font_fallbacks: Option<FontFallbacks>,
    letter_spacing: Pixels,
}

struct TabParagraphStyle(CFType);

// This contains only immutable CTParagraphStyle objects, which Core Text permits
// sharing across threads.
unsafe impl Send for TabParagraphStyle {}
unsafe impl Sync for TabParagraphStyle {}

struct AppleTextSystemState {
    memory_source: MemSource,
    system_source: SystemSource,
    fonts: Vec<FontKitFont>,
    /// Each font's letter spacing, parallel to `fonts`.
    letter_spacings: Vec<Pixels>,
    /// A variable font's face made at an exact `wght`, by the face it was made from.
    weight_variants: FxHashMap<(FontId, u32), FontId>,
    /// The scale a line was last set for.
    scale_factor: f32,
    /// Each font's `trak` table with its units to the em, where it has one that CoreText doesn't heed: it does the
    /// system's own fonts', whose names start with a dot.
    tracks: FxHashMap<FontId, Option<(Vec<u8>, f32)>>,
    /// The fonts whose words' stack names the system's own.
    before_system: FxHashSet<FontId>,
    /// The faces of the system's own font, once one was asked for.
    system_faces: Option<SmallVec<[FontId; 4]>>,
    /// The weight a face made at an exact one was asked at.
    asked_weights: FxHashMap<FontId, f32>,
    /// The face of a fallback's family nearest the weight of the words it stands among, by the fallback's name, the
    /// words' font and the size; none where the fallback is that face.
    weighed_fallbacks: FxHashMap<(String, FontId, u32), Option<CTFont>>,
    font_selections: FxHashMap<Font, FontId>,
    font_ids_by_postscript_name: FxHashMap<String, FontId>,
    font_ids_by_font_key: FxHashMap<FontKey, SmallVec<[FontId; 4]>>,
    has_color_glyphs: Vec<bool>,
    tab_paragraph_styles: FxHashMap<(FontId, Pixels), TabParagraphStyle>,
    /// CoreText rebuilds its glyph advance cache for every new `CTFont`, so `layout_line`
    /// keeps the fonts it sets instead of making a fresh one for each run of each line.
    sized_fonts: FxHashMap<(FontId, u32), CTFont>,
}

/// Font sizes can animate, so the cache is cleared rather than left to grow.
const MAX_SIZED_FONTS: usize = 256;

impl AppleTextSystem {
    /// Create a new AppleTextSystem.
    pub fn new() -> Self {
        Self(RwLock::new(AppleTextSystemState {
            memory_source: MemSource::empty(),
            system_source: SystemSource::new(),
            fonts: Vec::new(),
            font_selections: FxHashMap::default(),
            letter_spacings: Vec::new(),
            weight_variants: FxHashMap::default(),
            scale_factor: 1.0,
            tracks: FxHashMap::default(),
            before_system: FxHashSet::default(),
            system_faces: None,
            asked_weights: FxHashMap::default(),
            weighed_fallbacks: FxHashMap::default(),
            font_ids_by_postscript_name: FxHashMap::default(),
            font_ids_by_font_key: FxHashMap::default(),
            has_color_glyphs: Vec::new(),
            tab_paragraph_styles: FxHashMap::default(),
            sized_fonts: FxHashMap::default(),
        }))
    }
}

impl Default for AppleTextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformTextSystem for AppleTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.0.write().add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        let collection = core_text::font_collection::create_for_all_families();
        // NOTE: We intentionally avoid using `collection.get_descriptors()` here because
        // it has a memory leak bug in core-text v21.0.0. The upstream code uses
        // `wrap_under_get_rule` but `CTFontCollectionCreateMatchingFontDescriptors`
        // follows the Create Rule (caller owns the result), so it should use
        // `wrap_under_create_rule`. We call the function directly with correct memory management.
        unsafe extern "C" {
            fn CTFontCollectionCreateMatchingFontDescriptors(
                collection: CTFontCollectionRef,
            ) -> CFArrayRef;
        }
        let descriptors: Option<CFArray<CTFontDescriptor>> = unsafe {
            let array_ref =
                CTFontCollectionCreateMatchingFontDescriptors(collection.as_concrete_TypeRef());
            if array_ref.is_null() {
                None
            } else {
                Some(CFArray::wrap_under_create_rule(array_ref))
            }
        };
        let Some(descriptors) = descriptors else {
            return names;
        };
        for descriptor in descriptors.into_iter() {
            names.extend(lenient_font_attributes::family_name(&descriptor));
        }
        if let Ok(fonts_in_memory) = self.0.read().memory_source.all_families() {
            names.extend(fonts_in_memory);
        }
        names
    }

    fn font_id(&self, font: &Font) -> Result<FontId> {
        let lock = self.0.upgradable_read();
        if let Some(font_id) = lock.font_selections.get(font) {
            Ok(*font_id)
        } else {
            let mut lock = RwLockUpgradableReadGuard::upgrade(lock);
            let font_key = FontKey {
                font_family: font.family.clone(),
                font_features: font.features.clone(),
                font_fallbacks: font.fallbacks.clone(),
                letter_spacing: font.letter_spacing,
            };
            let candidates = if let Some(font_ids) = lock.font_ids_by_font_key.get(&font_key) {
                font_ids.as_slice()
            } else {
                let font_ids = lock.load_family(
                    &font.family,
                    &font.features,
                    font.fallbacks.as_ref(),
                    font.letter_spacing,
                )?;
                lock.font_ids_by_font_key.insert(font_key.clone(), font_ids);
                lock.font_ids_by_font_key[&font_key].as_ref()
            };

            let candidate_properties = candidates
                .iter()
                .map(|font_id| lock.fonts[font_id.0].properties())
                .collect::<SmallVec<[_; 4]>>();

            let ix = font_kit::matching::find_best_match(
                &candidate_properties,
                &font_kit::properties::Properties {
                    style: fontkit_style(font.style),
                    weight: fontkit_weight(font.weight),
                    stretch: Default::default(),
                },
            )?;

            let font_id = candidates[ix];
            let font_id = lock.variable_weight_font(font_id, font.weight);
            lock.font_selections.insert(font.clone(), font_id);
            Ok(font_id)
        }
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        font_kit_metrics_to_metrics(self.0.read().fonts[font_id.0].metrics())
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Bounds<f32>> {
        Ok(bounds_from_rect(
            self.0.read().fonts[font_id.0].typographic_bounds(glyph_id.0)?,
        ))
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        self.0.read().advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        self.0.read().glyph_for_char(font_id, ch)
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.0.read().raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        glyph_id: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.0.read().rasterize_glyph(glyph_id, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, font_runs: &[FontRun]) -> LineLayout {
        // Measured for no window, as where a line is broken, it is for the one that drew last.
        let scale_factor = self.0.read().scale_factor;
        self.layout_line_at(text, font_size, font_runs, scale_factor)
    }

    fn layout_line_at(
        &self,
        text: &str,
        font_size: Pixels,
        font_runs: &[FontRun],
        scale_factor: f32,
    ) -> LineLayout {
        let mut state = self.0.write();
        state.scale_factor = scale_factor;
        state.layout_line(text, font_size, font_runs, scale_factor)
    }

    fn recommended_rendering_mode(
        &self,
        _font_id: FontId,
        _font_size: Pixels,
    ) -> TextRenderingMode {
        TextRenderingMode::Grayscale
    }
}

impl AppleTextSystemState {
    fn add_fonts(&mut self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        let fonts = fonts
            .into_iter()
            .map(|bytes| match bytes {
                Cow::Borrowed(embedded_font) => {
                    let data_provider = unsafe {
                        core_graphics::data_provider::CGDataProvider::from_slice(embedded_font)
                    };
                    let font = core_graphics::font::CGFont::from_data_provider(data_provider)
                        .map_err(|()| anyhow!("Could not load an embedded font."))?;
                    let font = font_kit::loaders::core_text::Font::from_core_graphics_font(font);
                    Ok(Handle::from_native(&font))
                }
                Cow::Owned(bytes) => Ok(Handle::from_memory(Arc::new(bytes), 0)),
            })
            .collect::<Result<Vec<_>>>()?;
        self.memory_source.add_fonts(fonts.into_iter())?;
        Ok(())
    }

    fn load_family(
        &mut self,
        name: &str,
        features: &FontFeatures,
        fallbacks: Option<&FontFallbacks>,
        letter_spacing: Pixels,
    ) -> Result<SmallVec<[FontId; 4]>> {
        let name = gpui::font_name_with_fallbacks(name, ".AppleSystemUIFont");

        let mut font_ids = SmallVec::new();
        let mut postscript_names_seen = FxHashSet::default();
        let family = self
            .memory_source
            .select_family_by_name(name)
            .or_else(|_| self.system_source.select_family_by_name(name))?;
        for font in family.fonts() {
            let mut font = font.load()?;

            apply_features_and_fallbacks(&mut font, features, fallbacks)?;
            // This block contains a precautionary fix to guard against loading fonts
            // that might cause panics due to `.unwrap()`s up the chain.
            {
                // We use the 'm' character for text measurements in various spots
                // (e.g., the editor). However, at time of writing some of those usages
                // will panic if the font has no 'm' glyph.
                //
                // Therefore, we check up front that the font has the necessary glyph.
                let has_m_glyph = font.glyph_for_char('m').is_some();

                // HACK: The 'Segoe Fluent Icons' font does not have an 'm' glyph,
                // but we need to be able to load it for rendering Windows icons in
                // the Storybook (on macOS).
                let is_segoe_fluent_icons = font.full_name() == "Segoe Fluent Icons";

                if !has_m_glyph && !is_segoe_fluent_icons {
                    // I spent far too long trying to track down why a font missing the 'm'
                    // character wasn't loading. This log statement will hopefully save
                    // someone else from suffering the same fate.
                    log::warn!(
                        "font '{}' has no 'm' character and was not loaded",
                        font.full_name()
                    );
                    continue;
                }
            }

            // We've seen a number of panics in production caused by calling font.properties()
            // which unwraps a downcast to CFNumber. This is an attempt to avoid the panic,
            // and to try and identify the incalcitrant font.
            let traits = font.native_font().all_traits();
            if unsafe {
                !(traits
                    .get(kCTFontSymbolicTrait)
                    .downcast::<CFNumber>()
                    .is_some()
                    && traits
                        .get(kCTFontWidthTrait)
                        .downcast::<CFNumber>()
                        .is_some()
                    && traits
                        .get(kCTFontWeightTrait)
                        .downcast::<CFNumber>()
                        .is_some()
                    && traits
                        .get(kCTFontSlantTrait)
                        .downcast::<CFNumber>()
                        .is_some())
            } {
                log::error!(
                    "Failed to read traits for font {:?} (PostScript name {:?})",
                    font.full_name(),
                    font.postscript_name(),
                );
                continue;
            }

            let Some(postscript_name) = font.postscript_name() else {
                log::warn!(
                    "font {:?} in family {:?} has no PostScript name; skipping",
                    font.full_name(),
                    name,
                );
                continue;
            };
            // Dedup is scoped to this single `load_family` call (issue #55472).
            // The same family can be reloaded later under a different `FontKey`
            // (different features/fallbacks); a global check against
            // `font_ids_by_postscript_name` would skip every already-registered
            // font and leave the second call's `font_ids` empty.
            if !postscript_names_seen.insert(postscript_name.clone()) {
                log::warn!(
                    "skipping duplicate font {:?} with PostScript name {:?} \
                     in family {:?}",
                    font.full_name(),
                    postscript_name,
                    name,
                );
                continue;
            }
            let font_id = FontId(self.fonts.len());
            font_ids.push(font_id);
            self.font_ids_by_postscript_name
                .insert(postscript_name, font_id);
            self.has_color_glyphs.push(has_color_glyphs(&font));
            self.letter_spacings.push(letter_spacing);
            self.fonts.push(font);
            if fallbacks.is_some_and(|stack| {
                (stack.fallback_list().iter())
                    .any(|name| matches!(name.as_str(), "-apple-system" | "BlinkMacSystemFont" | "system-ui"))
            }) {
                self.before_system.insert(font_id);
            }
        }
        Ok(font_ids)
    }

    /// The face `font_id` at exactly `weight` if it is variable on `wght`, so 450 draws at 450
    /// rather than at the nearest named instance; `font_id` itself if it isn't.
    fn variable_weight_font(&mut self, font_id: FontId, weight: FontWeight) -> FontId {
        const WGHT: i64 = 0x77676874;
        let key = (font_id, weight.0.to_bits());
        if let Some(variant) = self.weight_variants.get(&key) {
            return *variant;
        }
        let native = self.fonts[font_id.0].native_font();
        let is_variable = native.get_variation_axes().is_some_and(|axes| {
            axes.iter().any(|axis| {
                axis.find(unsafe { kCTFontVariationAxisIdentifierKey })
                    .and_then(|tag| tag.downcast::<CFNumber>())
                    .and_then(|tag| tag.to_i64())
                    == Some(WGHT)
            })
        });
        if !is_variable {
            return font_id;
        }
        let variations = CFDictionary::from_CFType_pairs(&[(
            CFNumber::from(WGHT),
            CFNumber::from(f64::from(weight.0)),
        )]);
        let variation_attribute =
            unsafe { CFString::wrap_under_get_rule(kCTFontVariationAttribute) };
        let attributes = CFDictionary::from_CFType_pairs(&[(variation_attribute, variations)]);
        let Ok(descriptor) = native
            .copy_descriptor()
            .create_copy_with_attributes(attributes.to_untyped())
        else {
            return font_id;
        };
        // font-kit uses the older core-text wrappers. Borrow the same CF objects for the
        // generated API, then transfer its create-rule ownership back.
        let variant = unsafe {
            let generated_font = &*native.as_concrete_TypeRef().cast::<objc2_core_text::CTFont>();
            let descriptor = &*descriptor
                .as_concrete_TypeRef()
                .cast::<objc2_core_text::CTFontDescriptor>();
            let copy = generated_font.copy_with_attributes(
                0.0,
                std::ptr::null(),
                Some(descriptor),
            );
            CTFont::wrap_under_create_rule(
                objc2_core_foundation::CFRetained::into_raw(copy)
                    .as_ptr()
                    .cast(),
            )
        };
        let font = unsafe { FontKitFont::from_native_font(&variant) };
        let variant_id = FontId(self.fonts.len());
        self.has_color_glyphs.push(has_color_glyphs(&font));
        self.letter_spacings.push(self.letter_spacings[font_id.0]);
        self.fonts.push(font);
        self.weight_variants.insert(key, variant_id);
        self.asked_weights.insert(variant_id, weight.0);
        if self.before_system.contains(&font_id) {
            self.before_system.insert(variant_id);
        }
        variant_id
    }

    fn asked_weight(&self, font_id: FontId) -> f32 {
        (self.asked_weights.get(&font_id).copied())
            .unwrap_or_else(|| self.fonts[font_id.0].properties().weight.0)
    }

    /// The system's own font at the weight of `among`.
    fn system_font(&mut self, among: FontId) -> Option<FontId> {
        if self.system_faces.is_none() {
            let faces = self.load_family(
                ".AppleSystemUIFont",
                &FontFeatures::default(),
                None,
                Pixels::ZERO,
            );
            self.system_faces = Some(faces.unwrap_or_default());
        }
        let faces = self.system_faces.clone()?;
        let weight = self.asked_weight(among);
        let properties: SmallVec<[_; 4]> = (faces.iter())
            .map(|face| self.fonts[face.0].properties())
            .collect();
        let nearest = font_kit::matching::find_best_match(
            &properties,
            &font_kit::properties::Properties {
                style: self.fonts[among.0].properties().style,
                weight: FontkitWeight(weight),
                stretch: Default::default(),
            },
        );
        Some(self.variable_weight_font(faces[nearest.ok()?], FontWeight(weight)))
    }

    /// Sets a letter the words' font lacks in the system's own, where their stack names it and it has it: the signs of a
    /// Mac's keys, and arrows. A stack's generic name is none a cascade finds. A letter with marks on it is left to the
    /// cascade, which has them stand closer.
    fn set_in_system_font(
        &mut self,
        string: &mut CFMutableAttributedString,
        text: &str,
        font_size: Pixels,
        font_runs: &[FontRun],
    ) {
        let emoji = gpui::emoji_clusters(text);
        let (mut at, mut units) = (0, 0);
        for run in font_runs {
            let words = &text[at..at + run.len];
            let (start, units_start) = (at, units);
            at += run.len;
            units += words.encode_utf16().count();
            if words.is_ascii() || !self.before_system.contains(&run.font_id) {
                continue;
            }
            let own = self.sized_font(run.font_id, font_size);
            let mut system = None;
            let mut from = units_start;
            for (ix, cluster) in words.grapheme_indices(true) {
                let letters: SmallVec<[u16; 8]> = cluster.encode_utf16().collect();
                let place = from;
                from += letters.len();
                let is_emoji = emoji.iter().any(|one| one.contains(&(start + ix)));
                let marked = cluster.chars().nth(1).is_some();
                if cluster.is_ascii() || is_emoji || marked || has_all(&own, &letters) {
                    continue;
                }
                if system.is_none() {
                    system = Some(
                        self.system_font(run.font_id)
                            .map(|font_id| self.sized_font(font_id, font_size)),
                    );
                }
                if let Some(Some(system)) = &system
                    && has_all(system, &letters)
                {
                    unsafe {
                        string.set_attribute(
                            CFRange::init(place as isize, letters.len() as isize),
                            kCTFontAttributeName,
                            system,
                        );
                    }
                }
            }
        }
    }

    /// The room a font's own `trak` table gives each letter at `size`, as HarfBuzz reads it for a browser: PingFang's are
    /// set apart where they are small.
    fn tracking(&mut self, font_id: FontId, size: f32) -> f32 {
        const TRAK: u32 = u32::from_be_bytes(*b"trak");
        let fonts = &self.fonts;
        let known = self.tracks.entry(font_id).or_insert_with(|| {
            let font = fonts[font_id.0].native_font();
            if font.postscript_name().starts_with('.') {
                return None;
            }
            let table = font.get_font_table(TRAK)?;
            Some((table.bytes().to_vec(), font.units_per_em() as f32))
        });
        (known.as_ref())
            .and_then(|(table, units)| Some(tracking_in(table, size)? / units * size))
            .unwrap_or(0.0)
    }

    /// A fallback at the weight of the words it stands among, as Chromium has it (`GetAlternateFontPlatformData`): the
    /// cascade gives a family's regular face for words a little heavier than it, and a browser asks the family again, whose
    /// nearest may be its bold. None where that is the face there is.
    fn weighed_fallback(&mut self, fallback: &CTFont, among: FontId) -> Option<CTFont> {
        let size = fallback.pt_size();
        let key = (
            fallback.postscript_name(),
            among,
            (size as f32).to_bits(),
        );
        if let Some(known) = self.weighed_fallbacks.get(&key) {
            return known.clone();
        }
        let words = &self.fonts[among.0];
        let weight = core_text_weight(self.asked_weight(among));
        let found = (weight != fallback.all_traits().normalized_weight()).then(|| {
            let traits = CFDictionary::from_CFType_pairs(&[
                (
                    unsafe { CFString::wrap_under_get_rule(kCTFontSymbolicTrait) },
                    CFNumber::from(words.native_font().symbolic_traits() as i64).as_CFType(),
                ),
                (
                    unsafe { CFString::wrap_under_get_rule(kCTFontWeightTrait) },
                    CFNumber::from(weight).as_CFType(),
                ),
            ]);
            let attributes = CFDictionary::from_CFType_pairs(&[
                (
                    unsafe { CFString::wrap_under_get_rule(kCTFontFamilyNameAttribute) },
                    CFString::new(&fallback.family_name()).as_CFType(),
                ),
                (
                    unsafe { CFString::wrap_under_get_rule(kCTFontTraitsAttribute) },
                    traits.as_CFType(),
                ),
            ]);
            let descriptor = core_text::font_descriptor::new_from_attributes(&attributes);
            core_text::font::new_from_descriptor(&descriptor, size)
        });
        let found = found.filter(|found| {
            found.postscript_name() != key.0 && found.family_name() == fallback.family_name()
        });
        if self.weighed_fallbacks.len() >= MAX_SIZED_FONTS {
            self.weighed_fallbacks.clear();
        }
        self.weighed_fallbacks.insert(key, found.clone());
        found
    }

    /// Sets each stretch of a line that no font of its words has in its fallback's face at their weight, and says whether
    /// one changed. `run_ends` are where the words of each font end.
    fn weigh_fallbacks(
        &mut self,
        line: &CTLine,
        string: &mut CFMutableAttributedString,
        text: &str,
        run_ends: &[(usize, FontId)],
    ) -> bool {
        // Each run is of one stretch of the text, which ends where the next starts.
        let mut stretches: Vec<(usize, CTFont)> = (line.glyph_runs().into_iter())
            .filter_map(|run| {
                let start = usize::try_from(*run.string_indices().iter().min()?).ok()?;
                let attributes = run.attributes()?;
                let font = unsafe { attributes.find(kCTFontAttributeName) }?;
                Some((start, font.downcast::<CTFont>()?))
            })
            .collect();
        stretches.sort_by_key(|(start, _)| *start);
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut changed = false;
        for (ix, (start, font)) in stretches.iter().enumerate() {
            let end = (stretches.get(ix + 1)).map_or(units.len(), |(next, _)| *next);
            let run_ix = run_ends.partition_point(|&(end, _)| end <= *start);
            let (Some(&(_, among)), Some(letters)) = (run_ends.get(run_ix), units.get(*start..end))
            else {
                continue;
            };
            let words = self.fonts[among.0].native_font().postscript_name();
            if font.postscript_name() == words
                || font.postscript_name().starts_with('.')
                || font.symbolic_traits() & kCTFontColorGlyphsTrait != 0
            {
                continue;
            }
            let Some(weighed) = self.weighed_fallback(font, among) else {
                continue;
            };
            if has_all(&weighed, letters) {
                unsafe {
                    string.set_attribute(
                        CFRange::init(*start as isize, (end - start) as isize),
                        kCTFontAttributeName,
                        &weighed,
                    );
                }
                changed = true;
            }
        }
        changed
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        Ok(size_from_vector2f(
            self.fonts[font_id.0].advance(glyph_id.0)?,
        ))
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        self.fonts[font_id.0].glyph_for_char(ch).map(GlyphId)
    }

    fn id_for_native_font(&mut self, requested_font: CTFont) -> FontId {
        let postscript_name = requested_font.postscript_name();
        if let Some(font_id) = self.font_ids_by_postscript_name.get(&postscript_name) {
            *font_id
        } else {
            let font_id = FontId(self.fonts.len());
            self.font_ids_by_postscript_name
                .insert(postscript_name, font_id);
            let font =
                font_kit::font::Font::from_core_graphics_font(requested_font.copy_to_CGFont());
            self.has_color_glyphs.push(has_color_glyphs(&font));
            self.letter_spacings.push(Pixels::ZERO);
            self.fonts.push(font);
            font_id
        }
    }

    fn is_emoji(&self, font_id: FontId) -> bool {
        self.has_color_glyphs
            .get(font_id.0)
            .copied()
            .unwrap_or(false)
    }

    fn raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        let font = &self.fonts[params.font_id.0];
        let scale = Transform2F::from_scale(params.scale_factor);
        let bounds: Bounds<DevicePixels> = bounds_from_rect_i(font.raster_bounds(
            params.glyph_id.0,
            params.font_size.into(),
            scale,
            HintingOptions::None,
            font_kit::canvas::RasterizationOptions::GrayscaleAa,
        )?);

        // Expand the bounds by 1 pixel on each side to give CG room for anti-aliasing.
        Ok(bounds.dilate(DevicePixels(1)))
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        glyph_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        if glyph_bounds.size.width.0 == 0 || glyph_bounds.size.height.0 == 0 {
            anyhow::bail!("glyph bounds are empty");
        } else {
            // Add an extra pixel when the subpixel variant isn't zero to make room for anti-aliasing.
            let mut bitmap_size = glyph_bounds.size;
            if params.subpixel_variant.x > 0 {
                bitmap_size.width += DevicePixels(1);
            }
            if params.subpixel_variant.y > 0 {
                bitmap_size.height += DevicePixels(1);
            }
            let bitmap_size = bitmap_size;

            let mut bytes;
            let cx;
            if params.is_emoji {
                bytes = vec![0; bitmap_size.width.0 as usize * 4 * bitmap_size.height.0 as usize];
                cx = CGContext::create_bitmap_context(
                    Some(bytes.as_mut_ptr() as *mut _),
                    bitmap_size.width.0 as usize,
                    bitmap_size.height.0 as usize,
                    8,
                    bitmap_size.width.0 as usize * 4,
                    &CGColorSpace::create_device_rgb(),
                    kCGImageAlphaPremultipliedLast,
                );
            } else {
                bytes = vec![0; bitmap_size.width.0 as usize * bitmap_size.height.0 as usize];
                cx = CGContext::create_bitmap_context(
                    Some(bytes.as_mut_ptr() as *mut _),
                    bitmap_size.width.0 as usize,
                    bitmap_size.height.0 as usize,
                    8,
                    bitmap_size.width.0 as usize,
                    &CGColorSpace::create_device_gray(),
                    kCGImageAlphaOnly,
                );
            }

            // Move the origin to bottom left and account for scaling, this
            // makes drawing text consistent with the font-kit's raster_bounds.
            cx.translate(
                -glyph_bounds.origin.x.0 as CGFloat,
                (glyph_bounds.origin.y.0 + glyph_bounds.size.height.0) as CGFloat,
            );
            cx.scale(
                params.scale_factor as CGFloat,
                params.scale_factor as CGFloat,
            );

            let subpixel_shift = params
                .subpixel_variant
                .map(|v| v as f32 / SUBPIXEL_VARIANTS_X as f32);
            cx.set_text_drawing_mode(CGTextDrawingMode::CGTextFill);
            cx.set_allows_antialiasing(true);
            cx.set_should_antialias(true);
            cx.set_allows_font_subpixel_positioning(true);
            cx.set_should_subpixel_position_fonts(true);
            cx.set_allows_font_subpixel_quantization(false);
            cx.set_should_subpixel_quantize_fonts(false);

            // A letter covers what its outline does, whatever its colour, as Chromium draws text set `antialiased`:
            // CoreGraphics smooths unless it is told not to, which thickens black text and lighter text more.
            cx.set_should_smooth_fonts(false);
            cx.set_gray_fill_color(0.0, 1.0);
            self.fonts[params.font_id.0]
                .native_font()
                .clone_with_font_size(f32::from(params.font_size) as CGFloat)
                .draw_glyphs(
                    &[params.glyph_id.0 as CGGlyph],
                    &[CGPoint::new(
                        (subpixel_shift.x / params.scale_factor) as CGFloat,
                        (subpixel_shift.y / params.scale_factor) as CGFloat,
                    )],
                    cx,
                );

            if params.is_emoji {
                // Convert from RGBA with premultiplied alpha to BGRA with straight alpha.
                for pixel in bytes.chunks_exact_mut(4) {
                    swap_rgba_pa_to_bgra(pixel);
                }
            }

            Ok((bitmap_size, bytes))
        }
    }

    fn sized_font(&mut self, font_id: FontId, size: Pixels) -> CTFont {
        let key = (font_id, f32::from(size).to_bits());
        if let Some(font) = self.sized_fonts.get(&key) {
            return font.clone();
        }
        if self.sized_fonts.len() >= MAX_SIZED_FONTS {
            self.sized_fonts.clear();
        }
        let font = self.fonts[font_id.0]
            .native_font()
            .clone_with_font_size(size.into());
        self.sized_fonts.insert(key, font.clone());
        font
    }

    fn layout_line(
        &mut self,
        text: &str,
        font_size: Pixels,
        font_runs: &[FontRun],
        scale_factor: f32,
    ) -> LineLayout {
        // Construct the attributed string, converting UTF8 ranges to UTF16 ranges.
        let mut string = CFMutableAttributedString::new();
        let mut max_ascent = 0.0f32;
        let mut max_descent = 0.0f32;
        // Where each run's text ends in UTF-16, with the run font's letter spacing.
        let mut spacings: Vec<(usize, f32)> = Vec::new();
        let mut run_ends: Vec<(usize, FontId)> = Vec::new();

        {
            let mut text = text;
            // CoreText merges adjacent runs that end up in equal fonts, including runs of
            // different fonts that fall back to the same one, so every other run that inserts
            // text is set a hair larger to keep ligatures from forming across them. The first
            // run keeps its exact size: SF tracks by its exact point size, and a nudged size
            // draws wider or narrower than AppKit sets the same text.
            let mut break_ligature = false;
            for run in font_runs {
                let text_run;
                (text_run, text) = text.split_at(run.len);

                let utf16_start = string.char_len(); // insert at end of string
                // note: replace_str may silently ignore codepoints it dislikes (e.g., BOM at start of string)
                string.replace_str(&CFString::new(text_run), CFRange::init(utf16_start, 0));
                let utf16_end = string.char_len();

                let length = utf16_end - utf16_start;
                let cf_range = CFRange::init(utf16_start, length);
                let font = &self.fonts[run.font_id.0];
                spacings.push((
                    utf16_end as usize,
                    f32::from(self.letter_spacings[run.font_id.0]),
                ));

                run_ends.push((utf16_end as usize, run.font_id));
                let font_metrics = font.metrics();
                let font_scale = f32::from(font_size) / font_metrics.units_per_em as f32;
                max_ascent = max_ascent.max(font_metrics.ascent * font_scale);
                max_descent = max_descent.max(-font_metrics.descent * font_scale);

                let font_size = if break_ligature {
                    px(f32::from(font_size).next_up())
                } else {
                    font_size
                };
                unsafe {
                    string.set_attribute(
                        cf_range,
                        kCTFontAttributeName,
                        &self.sized_font(run.font_id, font_size),
                    );
                }
                if length > 0 {
                    break_ligature = !break_ligature;
                }
            }
        }
        if let Some(first_run) = font_runs.first() {
            let paragraph_style = self
                .tab_paragraph_styles
                .entry((first_run.font_id, font_size))
                .or_insert_with(|| {
                    let mut space = CFMutableAttributedString::new();
                    space.replace_str(&CFString::new(" "), CFRange::init(0, 0));
                    let font = &self.fonts[first_run.font_id.0];
                    unsafe {
                        space.set_attribute(
                            CFRange::init(0, 1),
                            kCTFontAttributeName,
                            &font.native_font().clone_with_font_size(font_size.into()),
                        );
                    }
                    let space = CTLine::new_with_attributed_string(space.as_concrete_TypeRef());
                    let interval = 4.0 * space.get_typographic_bounds().width;
                    let tab_stops = CFArray::<CFType>::from_CFTypes(&[]);
                    let tab_stops = tab_stops.as_concrete_TypeRef();
                    let settings = [
                        CTParagraphStyleSetting {
                            spec: CTParagraphStyleSpecifier::TabStops,
                            valueSize: std::mem::size_of_val(&tab_stops),
                            value: NonNull::from(&tab_stops).cast(),
                        },
                        CTParagraphStyleSetting {
                            spec: CTParagraphStyleSpecifier::DefaultTabInterval,
                            valueSize: std::mem::size_of_val(&interval),
                            value: NonNull::from(&interval).cast(),
                        },
                    ];
                    let paragraph_style =
                        unsafe { CTParagraphStyle::new(settings.as_ptr(), settings.len()) };
                    TabParagraphStyle(unsafe {
                        CFType::wrap_under_get_rule(
                            (&*paragraph_style as *const CTParagraphStyle).cast(),
                        )
                    })
                });
            unsafe {
                string.set_attribute(
                    CFRange::init(0, string.char_len()),
                    kCTParagraphStyleAttributeName,
                    &paragraph_style.0,
                );
            }
        }
        if !text.is_ascii() {
            self.set_in_system_font(&mut string, text, font_size, font_runs);
        }
        // Retrieve the glyphs from the shaped line, converting UTF16 offsets to UTF8 offsets.
        let mut line = CTLine::new_with_attributed_string(string.as_concrete_TypeRef());
        if !text.is_ascii() && self.weigh_fallbacks(&line, &mut string, text, &run_ends) {
            line = CTLine::new_with_attributed_string(string.as_concrete_TypeRef());
        }
        let glyph_runs = line.glyph_runs();
        let mut runs = <Vec<ShapedRun>>::with_capacity(glyph_runs.len() as usize);
        let mut ix_converter = StringIndexConverter::new(text);
        // Letter spacing follows every cluster, the last one's too: a glyph whose string index
        // is the previous glyph's is of the same cluster, and so is an accent. Letters that join are
        // left together.
        let has_spacing = spacings.iter().any(|&(_, spacing)| spacing != 0.0);
        let spacing_at = |utf16_ix: usize| {
            let run_ix = spacings.partition_point(|&(end, _)| end <= utf16_ix);
            spacings.get(run_ix).map_or(0.0, |&(_, spacing)| spacing)
        };
        let mut spacing_offset = 0.0f32;
        let mut previous_cluster: Option<(usize, f32)> = None;
        // The room given to marks nobody sees, taken back from what follows them.
        let mut unseen = 0.0f32;
        // The spaces that end a line read from its right hang at its left, before 0, though its width counts them: the
        // line starts where they do.
        let hung = glyph_runs.iter().next().map_or(0.0, |run| {
            let space = (run.string_indices().first())
                .and_then(|&ix| text.encode_utf16().nth(usize::try_from(ix).ok()?))
                .and_then(|unit| char::from_u32(unit.into()))
                .is_some_and(char::is_whitespace);
            match run.positions().first() {
                Some(first) if space && first.x < 0.0 => -first.x as f32,
                _ => 0.0,
            }
        });
        let from_left = !gpui::has_right_to_left(text);
        for run in glyph_runs.into_iter() {
            let attributes = run.attributes().unwrap();
            let font = unsafe {
                attributes
                    .get(kCTFontAttributeName)
                    .downcast::<CTFont>()
                    .unwrap()
            };
            // An emoji's room is whole pixels of the display, as Chromium has it, not CoreText's, which are those of a
            // display that isn't dense.
            let emoji_width = (font.symbolic_traits() & kCTFontColorGlyphsTrait != 0
                && font.family_name().contains("Apple Color Emoji"))
            .then(|| emoji_width(f32::from(font_size) * scale_factor) / scale_factor);
            let font_id = self.id_for_native_font(font);
            let tracking = match emoji_width {
                Some(_) => 0.0,
                None => self.tracking(font_id, f32::from(font_size)),
            };

            let glyphs = match runs.last_mut() {
                Some(run) if run.font_id == font_id => &mut run.glyphs,
                _ => {
                    runs.push(ShapedRun {
                        font_id,
                        glyphs: ShapedGlyphs::with_capacity(
                            run.glyph_count().try_into().unwrap_or(0),
                        ),
                    });
                    &mut runs.last_mut().unwrap().glyphs
                }
            };
            let positions = run.positions();
            let run_end = positions
                .first()
                .map_or(0.0, |first| first.x + run.get_typographic_bounds().width);
            // Where each glyph ends: where the next begins.
            let ends = positions
                .iter()
                .skip(1)
                .map(|next| next.x)
                .chain(std::iter::once(run_end));
            let mut places: Vec<usize> = (run.string_indices().iter())
                .map(|&place| usize::try_from(place).unwrap())
                .collect();
            if from_left {
                places_as_drawn(&mut places);
            }
            for (((&glyph_id, position), end), glyph_utf16_ix) in run
                .glyphs()
                .iter()
                .zip(positions.iter())
                .zip(ends)
                .zip(places)
            {
                if ix_converter.utf16_ix > glyph_utf16_ix {
                    // We cannot reuse current index converter, as it can only seek forward. Restart the search.
                    ix_converter = StringIndexConverter::new(text);
                }
                ix_converter.advance_to_utf16_ix(glyph_utf16_ix);
                let is_mark = text[ix_converter.utf8_ix..]
                    .chars()
                    .next()
                    .is_some_and(is_direction_mark);
                if has_spacing {
                    // An accent may be named by its own place, and then is of its letter's cluster.
                    let cluster = letter_start(text, ix_converter.utf8_ix);
                    match previous_cluster {
                        Some((ix, _)) if ix == cluster => {}
                        _ => {
                            if let Some((_, spacing)) = previous_cluster {
                                spacing_offset += spacing;
                            }
                            let spacing = if is_mark || letters_join(text, ix_converter.utf8_ix) {
                                0.0
                            } else {
                                spacing_at(glyph_utf16_ix)
                            };
                            previous_cluster = Some((cluster, spacing));
                        }
                    }
                }
                glyphs.push(ShapedGlyph {
                    id: GlyphId(glyph_id as u32),
                    position: point(
                        position.x as f32 + hung + spacing_offset - unseen,
                        position.y as f32,
                    )
                    .map(px),
                    index: ix_converter.utf8_ix,
                    is_emoji: self.is_emoji(font_id),
                });
                let room = (end - position.x) as f32;
                if let Some(width) = emoji_width.filter(|_| room > 0.0) {
                    unseen += room - width;
                } else if room > 0.0 {
                    unseen -= tracking;
                }
                if is_mark {
                    unseen += (end - position.x) as f32;
                }
            }
        }
        let typographic_bounds = line.get_typographic_bounds();
        let spacing_total = spacing_offset + previous_cluster.map_or(0.0, |(_, spacing)| spacing);
        LineLayout {
            runs,
            font_size,
            width: (typographic_bounds.width as f32 + spacing_total - unseen).into(),
            ascent: max_ascent.into(),
            descent: max_descent.into(),
            len: text.len(),
            bidi: None,
        }
    }
}

/// CSS's weight as Chromium asks CoreText for it (`ToCTFontWeight`).
fn core_text_weight(weight: f32) -> f64 {
    const WEIGHTS: [f64; 9] = [-0.8, -0.6, -0.4, 0.0, 0.23, 0.3, 0.4, 0.56, 0.62];
    if weight <= 50.0 || weight >= 950.0 {
        return 0.0;
    }
    WEIGHTS[((weight as usize - 50) / 100).min(8)]
}

/// How wide an emoji set at `size` of the display's pixels is, in them: Apple Color Emoji is drawn larger than it is asked
/// for where it is small.
fn emoji_width(size: f32) -> f32 {
    let width = match size {
        ..=16.0 => size * 1.25,
        ..=24.0 => 20.0 + (size - 16.0) / 2.0,
        _ => size,
    };
    width.round()
}

/// What a `trak` table's normal track says at `size`, in the font's units: between the sizes it names, on the line between
/// them.
fn tracking_in(table: &[u8], size: f32) -> Option<f32> {
    let u16_at = |at: usize| Some(u16::from_be_bytes(table.get(at..at + 2)?.try_into().ok()?));
    let i32_at = |at: usize| Some(i32::from_be_bytes(table.get(at..at + 4)?.try_into().ok()?));
    let across = usize::from(u16_at(6)?);
    if across == 0 {
        return None;
    }
    let (tracks, sizes) = (usize::from(u16_at(across)?), usize::from(u16_at(across + 2)?));
    let sizes_at = usize::try_from(i32_at(across + 4)?).ok()?;
    // The normal track, or the one there is.
    let track = |ix: usize| across + 8 + ix * 8;
    let normal = (0..tracks)
        .map(track)
        .find(|&at| i32_at(at) == Some(0))
        .or((tracks == 1).then_some(track(0)))?;
    let values_at = usize::from(u16_at(normal + 6)?);
    let point = |ix: usize| {
        Some((
            i32_at(sizes_at + ix * 4)? as f32 / 65536.0,
            f32::from(u16_at(values_at + ix * 2)? as i16),
        ))
    };
    let mut before = point(0)?;
    if size <= before.0 {
        return Some(before.1);
    }
    for ix in 1..sizes {
        let next = point(ix)?;
        if size <= next.0 {
            let along = (size - before.0) / (next.0 - before.0);
            return Some(before.1 + (next.1 - before.1) * along);
        }
        before = next;
    }
    Some(before.1)
}

/// Whether a font has every letter of a stretch, but for the marks nobody sees.
fn has_all(font: &CTFont, letters: &[u16]) -> bool {
    let letters: Vec<u16> = (letters.iter().copied())
        .filter(|unit| !matches!(unit, 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0xfe00..=0xfe0f))
        .collect();
    let mut glyphs = vec![0; letters.len()];
    unsafe {
        font.get_glyphs_for_characters(
            letters.as_ptr(),
            glyphs.as_mut_ptr(),
            letters.len() as isize,
        )
    }
}

/// A mark that says which way the words beside it are read, and is never seen. CoreText gives one its font
/// lacks the room of a space.
fn is_direction_mark(character: char) -> bool {
    matches!(
        character,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

#[derive(Debug, Clone)]
struct StringIndexConverter<'a> {
    text: &'a str,
    /// Index in UTF-8 bytes
    utf8_ix: usize,
    /// Index in UTF-16 code units
    utf16_ix: usize,
}

impl<'a> StringIndexConverter<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            utf8_ix: 0,
            utf16_ix: 0,
        }
    }

    fn advance_to_utf16_ix(&mut self, utf16_target: usize) {
        for (ix, c) in self.text[self.utf8_ix..].char_indices() {
            if self.utf16_ix >= utf16_target {
                self.utf8_ix += ix;
                return;
            }
            self.utf16_ix += c.len_utf16();
        }
        self.utf8_ix = self.text.len();
    }
}

fn has_color_glyphs(font: &FontKitFont) -> bool {
    const fn tag(bytes: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*bytes)
    }

    let font = font.native_font();
    font.get_font_table(tag(b"COLR")).is_some()
        || font.get_font_table(tag(b"CBDT")).is_some()
        || font.get_font_table(tag(b"sbix")).is_some()
}

fn font_kit_metrics_to_metrics(metrics: Metrics) -> FontMetrics {
    FontMetrics {
        units_per_em: metrics.units_per_em,
        ascent: metrics.ascent,
        descent: metrics.descent,
        line_gap: metrics.line_gap,
        underline_position: metrics.underline_position,
        underline_thickness: metrics.underline_thickness,
        cap_height: metrics.cap_height,
        x_height: metrics.x_height,
        bounding_box: bounds_from_rect(metrics.bounding_box),
    }
}

fn bounds_from_rect(rect: RectF) -> Bounds<f32> {
    Bounds {
        origin: point(rect.origin_x(), rect.origin_y()),
        size: size(rect.width(), rect.height()),
    }
}

fn bounds_from_rect_i(rect: RectI) -> Bounds<DevicePixels> {
    Bounds {
        origin: point(DevicePixels(rect.origin_x()), DevicePixels(rect.origin_y())),
        size: size(DevicePixels(rect.width()), DevicePixels(rect.height())),
    }
}

// impl From<Vector2I> for Size<DevicePixels> {
//     fn from(value: Vector2I) -> Self {
//         size(value.x().into(), value.y().into())
//     }
// }

// impl From<RectI> for Bounds<i32> {
//     fn from(rect: RectI) -> Self {
//         Bounds {
//             origin: point(rect.origin_x(), rect.origin_y()),
//             size: size(rect.width(), rect.height()),
//         }
//     }
// }

// impl From<Point<u32>> for Vector2I {
//     fn from(size: Point<u32>) -> Self {
//         Vector2I::new(size.x as i32, size.y as i32)
//     }
// }

fn size_from_vector2f(vec: Vector2F) -> Size<f32> {
    size(vec.x(), vec.y())
}

fn fontkit_weight(value: FontWeight) -> FontkitWeight {
    FontkitWeight(value.0)
}

fn fontkit_style(style: FontStyle) -> FontkitStyle {
    match style {
        FontStyle::Normal => FontkitStyle::Normal,
        FontStyle::Italic => FontkitStyle::Italic,
        FontStyle::Oblique => FontkitStyle::Oblique,
    }
}

// Some fonts may have no attributes despite `core_text` requiring them (and panicking).
// This is the same version as `core_text` has without `expect` calls.
mod lenient_font_attributes {
    use core_foundation::{
        base::{CFRetain, CFType, TCFType},
        string::{CFString, CFStringRef},
    };
    use core_text::font_descriptor::{
        CTFontDescriptor, CTFontDescriptorCopyAttribute, kCTFontFamilyNameAttribute,
    };

    pub fn family_name(descriptor: &CTFontDescriptor) -> Option<String> {
        unsafe { get_string_attribute(descriptor, kCTFontFamilyNameAttribute) }
    }

    fn get_string_attribute(
        descriptor: &CTFontDescriptor,
        attribute: CFStringRef,
    ) -> Option<String> {
        unsafe {
            let value = CTFontDescriptorCopyAttribute(descriptor.as_concrete_TypeRef(), attribute);
            if value.is_null() {
                return None;
            }

            let value = CFType::wrap_under_create_rule(value);
            assert!(value.instance_of::<CFString>());
            let s = wrap_under_get_rule(value.as_CFTypeRef() as CFStringRef);
            Some(s.to_string())
        }
    }

    unsafe fn wrap_under_get_rule(reference: CFStringRef) -> CFString {
        unsafe {
            assert!(!reference.is_null(), "Attempted to create a NULL object.");
            let reference = CFRetain(reference as *const ::std::os::raw::c_void) as CFStringRef;
            TCFType::wrap_under_create_rule(reference)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MAX_SIZED_FONTS;
    use crate::AppleTextSystem;
    use core_foundation::base::TCFType;
    use font_kit::{hinting::HintingOptions, outline::OutlineSink};
    use gpui::{
        FontFallbacks, FontFeatures, FontId, FontRun, GlyphId, PlatformTextSystem,
        RenderGlyphParams, font, px,
    };
    use pathfinder_geometry::{line_segment::LineSegment2F, vector::Vector2F};
    use std::sync::Arc;

    /// As Electron measured it at 1x and 2x, in the window's pixels.
    #[test]
    fn layout_line_gives_an_emoji_the_displays_whole_pixels() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica Neue")).unwrap();
        let text = "🏦🧳";
        let len = text.len();
        for (size, one, two) in [
            (9., 11., 10.5),
            (10., 13., 11.),
            (11., 14., 11.5),
            (12., 15., 12.),
            (13., 16., 13.),
            (13.5, 17., 13.5),
            (14., 18., 14.),
            (16., 20., 16.),
            (18., 21., 18.),
            (22., 23., 22.),
            (24., 24., 24.),
            (40., 40., 40.),
        ] {
            for (scale, width) in [(1., one), (2., two)] {
                let line = fonts.layout_line_at(text, px(size), &[FontRun { len, font_id }], scale);
                assert_eq!(f32::from(line.width), width * 2., "{size} at {scale}");
                let second = line.runs[0].glyphs[1].position.x;
                assert_eq!(f32::from(second), width, "{size} at {scale}");
            }
        }
    }

    /// How much a letter covers is its outline's area: no smoothing thickens it, in any colour.
    #[test]
    fn a_letter_is_as_heavy_as_its_outline() {
        #[derive(Default)]
        struct Area {
            start: Vector2F,
            at: Vector2F,
            twice: f32,
        }
        impl OutlineSink for Area {
            fn move_to(&mut self, to: Vector2F) {
                (self.start, self.at) = (to, to);
            }
            fn line_to(&mut self, to: Vector2F) {
                self.twice += self.at.x() * to.y() - to.x() * self.at.y();
                self.at = to;
            }
            fn quadratic_curve_to(&mut self, _: Vector2F, _: Vector2F) {
                panic!("a letter of straight lines");
            }
            fn cubic_curve_to(&mut self, _: LineSegment2F, _: Vector2F) {
                panic!("a letter of straight lines");
            }
            fn close(&mut self) {
                self.line_to(self.start);
            }
        }

        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();
        let glyph_id = fonts.glyph_for_char(font_id, 'H').unwrap();
        let mut outline = Area::default();
        let units = {
            let state = fonts.0.read();
            let font = &state.fonts[font_id.0];
            font.outline(glyph_id.0, HintingOptions::None, &mut outline)
                .unwrap();
            font.metrics().units_per_em as f32
        };
        for color in [gpui::black(), gpui::rgb(0x6b6b70).into(), gpui::white()] {
            for (size, scale) in [(13., 1.), (13., 2.), (32., 1.)] {
                let params = RenderGlyphParams {
                    font_id,
                    glyph_id,
                    font_size: px(size),
                    subpixel_variant: Default::default(),
                    scale_factor: scale,
                    is_emoji: false,
                    subpixel_rendering: false,
                    dilation: fonts.glyph_dilation_for_color(color),
                };
                let bounds = fonts.glyph_raster_bounds(&params).unwrap();
                let (_, bytes) = fonts.rasterize_glyph(&params, bounds).unwrap();
                let covered = bytes.iter().map(|byte| *byte as f32 / 255.).sum::<f32>();
                let area = outline.twice.abs() / 2. * (size * scale / units).powi(2);
                assert!(
                    (covered / area - 1.).abs() < 0.03,
                    "{covered} for {area}, {color:?} at {size} by {scale}"
                );
            }
        }
    }

    /// The signs of a Mac's keys are the system's own font's, which a stack names before the cascade is asked.
    #[test]
    fn layout_line_draws_a_keys_sign_in_the_systems_font() {
        let fonts = AppleTextSystem::new();
        let drawn = |text: &str, stack: &[&str]| {
            // It has none of these.
            let mut words = font("Courier New");
            let stack = stack.iter().map(|name| (*name).to_owned()).collect();
            words.fallbacks = Some(FontFallbacks(Arc::new(stack)));
            let run = FontRun {
                len: text.len(),
                font_id: fonts.font_id(&words).unwrap(),
            };
            let line = fonts.layout_line(text, px(13.), &[run]);
            let state = fonts.0.read();
            let faces = line.runs.iter().map(|run| {
                let face = state.fonts[run.font_id.0].postscript_name();
                face.unwrap_or_default()
            });
            faces.collect::<Vec<_>>()
        };
        for text in ["⌘⇧", "⏎"] {
            let faces = drawn(text, &["-apple-system"]);
            assert!(faces.iter().all(|face| face.starts_with(".SF")), "{text}: {faces:?}");
        }
        assert_eq!(drawn("D⌘", &["-apple-system"])[0], "CourierNewPSMT");
    }

    /// PingFang's letters are set apart by its own table, as Electron measured them at each size, in ems; Hiragino's, which has
    /// none, stand as they are.
    #[test]
    fn layout_line_sets_letters_apart_by_their_fonts_table() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica Neue")).unwrap();
        let width = |text: &str, size: f32| {
            let run = FontRun {
                len: text.len(),
                font_id,
            };
            f32::from(fonts.layout_line(text, px(size), &[run]).width) / size
        };
        for (size, wide) in [
            (9., 9.1984),
            (12., 9.1895),
            (13., 9.1803),
            (16., 9.1802),
            (18., 9.1710),
            (24., 9.1172),
            (32., 9.0811),
            (40., 9.0617),
        ] {
            let is = width("支付接口第一次调用", size);
            assert!((is - wide).abs() < 0.002, "{is} at {size}, not {wide}");
        }
        let is = width("できるようにして", 13.);
        assert!((is - 7.9405).abs() < 0.002, "{is}");
    }

    #[test]
    fn color_glyph_support_is_detected_from_tables() {
        let fonts = AppleTextSystem::new();
        fonts
            .add_fonts(vec![
                std::borrow::Cow::Borrowed(include_bytes!(
                    "../../../assets/fonts/lilex/Lilex-Regular.ttf"
                )),
                std::borrow::Cow::Borrowed(include_bytes!(
                    "../../gpui/test_fonts/GpuiTestColor.ttf"
                )),
            ])
            .unwrap();

        let monochrome_id = fonts.font_id(&font("Lilex")).unwrap();
        let color_id = fonts.font_id(&font("GpuiTestColor")).unwrap();
        let state = fonts.0.read();
        assert!(!state.is_emoji(monochrome_id));
        assert!(state.is_emoji(color_id));
    }

    /// Arabic beside words of 500 is Geeza Pro's bold, as in Chromium: the family has no face between it and the regular.
    #[test]
    fn layout_line_draws_a_fallback_at_its_words_weight() {
        let fonts = AppleTextSystem::new();
        let drawn = |text: &str, weight: f32| {
            let mut words = font("Helvetica Neue");
            words.weight = gpui::FontWeight(weight);
            let run = FontRun {
                len: text.len(),
                font_id: fonts.font_id(&words).unwrap(),
            };
            let line = fonts.layout_line(text, px(13.), &[run]);
            let state = fonts.0.read();
            let faces = line.runs.iter().map(|run| {
                let face = state.fonts[run.font_id.0].postscript_name();
                face.unwrap_or_default()
            });
            faces.collect::<Vec<_>>()
        };
        assert_eq!(drawn("العاسوق", 400.), ["GeezaPro"]);
        assert_eq!(drawn("العاسوق", 700.), ["GeezaPro-Bold"]);
        // A face made at a weight of its own is asked at it, as the app's are.
        let mut words = font("Helvetica Neue");
        words.weight = gpui::FontWeight(400.);
        let font_id = fonts.font_id(&words).unwrap();
        let mut state = fonts.0.write();
        state.asked_weights.insert(font_id, 500.);
        state.weighed_fallbacks.clear();
        drop(state);
        assert_eq!(drawn("العاسوق", 400.), ["GeezaPro-Bold"]);
        assert_eq!(drawn("支付接口", 400.), ["PingFangSC-Medium"]);
        // A stretch between others is found where it is.
        let faces = drawn("a العاسوق b", 400.);
        assert_eq!(faces.first(), faces.last());
        assert!(faces.contains(&"GeezaPro-Bold".to_owned()), "{faces:?}");
    }

    #[test]
    fn test_reload_family_with_features_and_fallbacks() {
        let fonts = AppleTextSystem::new();
        let mut font = font("Helvetica");
        let original_id = fonts.font_id(&font).unwrap();
        font.features = FontFeatures::disable_ligatures();
        font.fallbacks = Some(FontFallbacks(Arc::new(vec!["Times".into()])));
        let configured_id = fonts.font_id(&font).unwrap();
        assert_ne!(original_id, configured_id);
        assert_eq!(fonts.font_id(&font).unwrap(), configured_id);
        assert!(fonts.glyph_for_char(configured_id, 'm').is_some());
        let layout = fonts.layout_line(
            "office",
            px(16.),
            &[FontRun {
                font_id: configured_id,
                len: 6,
            }],
        );
        assert_eq!(layout.len, 6);
        assert!(!layout.runs.is_empty());
    }

    #[test]
    fn test_layout_line_sets_a_lone_run_at_its_exact_size() {
        use core_foundation::attributed_string::CFMutableAttributedString;
        use core_foundation::base::{CFRange, TCFType};
        use core_foundation::string::CFString;
        use core_text::line::CTLine;
        use core_text::string_attributes::kCTFontAttributeName;

        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font(".SystemUIFont")).unwrap();
        let text = "Hamburgefonstiv 0123 Wafer";
        let bom = "\u{feff}";
        let with_bom = format!("{bom}{text}");
        for size in [11., 17., 22.] {
            let exact = fonts.0.read().fonts[font_id.0]
                .native_font()
                .clone_with_font_size(size as f64);
            let mut string = CFMutableAttributedString::new();
            string.replace_str(&CFString::new(text), CFRange::init(0, 0));
            let range = CFRange::init(0, string.char_len());
            unsafe { string.set_attribute(range, kCTFontAttributeName, &exact) };
            let line = CTLine::new_with_attributed_string(string.as_concrete_TypeRef());
            let width = line.get_typographic_bounds().width as f32;

            let layout = fonts.layout_line(
                text,
                px(size),
                &[FontRun {
                    font_id,
                    len: text.len(),
                }],
            );
            assert_eq!(f32::from(layout.width), width, "{size} px");

            // replace_str drops a leading BOM, so its run must not count as the previous run.
            let layout = fonts.layout_line(
                &with_bom,
                px(size),
                &[
                    FontRun {
                        font_id,
                        len: bom.len(),
                    },
                    FontRun {
                        font_id,
                        len: text.len(),
                    },
                ],
            );
            assert_eq!(f32::from(layout.width), width, "{size} px after a BOM run");
        }
    }

    #[test]
    fn test_tab_paragraph_styles_are_cached_by_font_and_size() {
        let fonts = AppleTextSystem::new();
        let font_ids = [
            fonts.font_id(&font("Helvetica")).unwrap(),
            fonts.font_id(&font("Times")).unwrap(),
        ];
        let mut entry_count = 0;
        for font_id in font_ids {
            for font_size in [px(12.), px(24.)] {
                fonts.layout_line("abc", font_size, &[FontRun { font_id, len: 3 }]);
                entry_count += 1;
                let style = {
                    let state = fonts.0.read();
                    assert_eq!(state.tab_paragraph_styles.len(), entry_count);
                    state
                        .tab_paragraph_styles
                        .get(&(font_id, font_size))
                        .map(|style| style.0.as_CFTypeRef())
                };
                assert!(style.is_some());
                for text in ["def", "\t", "a\tb"] {
                    fonts.layout_line(
                        text,
                        font_size,
                        &[FontRun {
                            font_id,
                            len: text.len(),
                        }],
                    );
                    let state = fonts.0.read();
                    assert_eq!(state.tab_paragraph_styles.len(), entry_count);
                    assert_eq!(
                        state
                            .tab_paragraph_styles
                            .get(&(font_id, font_size))
                            .map(|style| style.0.as_CFTypeRef()),
                        style
                    );
                }
            }
        }
    }

    #[test]
    fn test_layout_line_tabs_use_four_space_intervals_at_font_size() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();
        for size in [12., 24.] {
            let space = fonts.layout_line(" ", px(size), &[FontRun { font_id, len: 1 }]);
            let interval = 4. * f32::from(space.width);
            let position_after_tabs = |text: &str| {
                let layout = fonts.layout_line(
                    text,
                    px(size),
                    &[FontRun {
                        font_id,
                        len: text.len(),
                    }],
                );
                let marker_index = text.find('X').unwrap();
                let marker = layout
                    .runs
                    .iter()
                    .flat_map(|run| &run.glyphs)
                    .find(|glyph| glyph.index == marker_index)
                    .unwrap();
                f32::from(marker.position.x)
            };
            assert!((position_after_tabs("\tX") - interval).abs() < 0.01);
            assert!((position_after_tabs("\t\tX") - 2. * interval).abs() < 0.01);
            assert!((position_after_tabs(" \tX") - interval).abs() < 0.01);

            let trailing = fonts.layout_line("\t\t", px(size), &[FontRun { font_id, len: 2 }]);
            assert!((f32::from(trailing.width) - 2. * interval).abs() < 0.01);
        }
    }

    #[test]
    fn test_layout_line_tabs_use_initial_font_across_runs() {
        let fonts = AppleTextSystem::new();
        let first = fonts.font_id(&font("Helvetica")).unwrap();
        let second = fonts.font_id(&font("Times")).unwrap();
        let size = px(18.);
        let first_space = fonts.layout_line(
            " ",
            size,
            &[FontRun {
                font_id: first,
                len: 1,
            }],
        );
        let second_space = fonts.layout_line(
            " ",
            size,
            &[FontRun {
                font_id: second,
                len: 1,
            }],
        );
        assert!((f32::from(first_space.width) - f32::from(second_space.width)).abs() > 0.01);

        let text = " \t\tX";
        let layout = fonts.layout_line(
            text,
            size,
            &[
                FontRun {
                    font_id: first,
                    len: 1,
                },
                FontRun {
                    font_id: second,
                    len: text.len() - 1,
                },
            ],
        );
        let marker = layout
            .runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .find(|glyph| glyph.index == text.find('X').unwrap())
            .unwrap();
        assert!((f32::from(marker.position.x) - 8. * f32::from(first_space.width)).abs() < 0.01);
    }

    #[test]
    fn test_layout_line_breaks_ligatures_between_runs() {
        let fonts = AppleTextSystem::new();
        fonts
            .add_fonts(vec![
                include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf")
                    .as_slice()
                    .into(),
            ])
            .unwrap();
        let glyphs = |text: &str, runs: &[(FontId, usize)]| -> Vec<GlyphId> {
            let runs = runs
                .iter()
                .map(|&(font_id, len)| FontRun { font_id, len })
                .collect::<Vec<_>>();
            fonts
                .layout_line(text, px(16.), &runs)
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.id))
                .collect()
        };

        let lilex = fonts.font_id(&font("Lilex")).unwrap();
        let gt = glyphs(">", &[(lilex, 1)])[0];
        assert_ne!(glyphs(">>>", &[(lilex, 3)]), vec![gt; 3], ">>> as one run");
        assert_eq!(
            glyphs(">>>", &[(lilex, 1), (lilex, 1), (lilex, 1)]),
            vec![gt; 3]
        );
        let mut split = glyphs(">>", &[(lilex, 2)]);
        split.push(gt);
        assert_eq!(glyphs(">>>", &[(lilex, 2), (lilex, 1)]), split);
        let mut split = vec![gt];
        split.extend(glyphs(">>", &[(lilex, 2)]));
        assert_eq!(glyphs(">>>", &[(lilex, 1), (lilex, 2)]), split);

        // Distinct font ids that resolve to the same font.
        let zed_mono = fonts.font_id(&font(".ZedMono")).unwrap();
        let mut no_fallbacks = font("Lilex");
        no_fallbacks.fallbacks = Some(FontFallbacks(Arc::new(Vec::new())));
        let no_fallbacks = fonts.font_id(&no_fallbacks).unwrap();
        for other in [zed_mono, no_fallbacks] {
            assert_ne!(lilex, other);
            assert_eq!(
                glyphs(">>>", &[(lilex, 1), (other, 1), (lilex, 1)]),
                vec![gt; 3]
            );
        }

        // Empty runs between two runs of one font.
        let times = fonts.font_id(&font("Times")).unwrap();
        let helvetica = fonts.font_id(&font("Helvetica")).unwrap();
        let system = fonts.font_id(&font(".SystemUIFont")).unwrap();
        let mut split = glyphs("f", &[(times, 1)]);
        split.extend(glyphs("i", &[(times, 1)]));
        assert_ne!(glyphs("fi", &[(times, 2)]), split, "fi as one run");
        assert_eq!(
            glyphs("fi", &[(times, 1), (helvetica, 0), (system, 0), (times, 1)]),
            split
        );

        // Runs of different fonts that both fall back to Geeza Pro for Arabic.
        assert_eq!(glyphs("لا", &[(helvetica, 4)]).len(), 1, "لا as one run");
        assert_eq!(glyphs("لا", &[(helvetica, 2), (times, 2)]).len(), 2);
    }

    #[test]
    fn test_layout_line_reuses_sized_fonts() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();
        let runs = [FontRun { font_id, len: 2 }, FontRun { font_id, len: 3 }];
        fonts.layout_line("fi fl", px(16.), &runs);
        let first = fonts.0.read().sized_fonts.clone();
        fonts.layout_line("fi fl", px(16.), &runs);
        let second = fonts.0.read().sized_fonts.clone();

        // The exact size and its `next_up()` neighbour for the second run.
        assert_eq!(first.len(), 2);
        for (key, font) in &first {
            // `CTFont`'s `==` is `CFEqual`, which holds for a rebuilt copy too.
            assert_eq!(
                font.as_concrete_TypeRef(),
                second[key].as_concrete_TypeRef()
            );
        }
    }

    #[test]
    fn test_layout_line_bounds_its_sized_fonts() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();
        for step in 0..MAX_SIZED_FONTS + 10 {
            let size = px(10. + step as f32 / 64.);
            fonts.layout_line("a", size, &[FontRun { font_id, len: 1 }]);
        }
        assert!(fonts.0.read().sized_fonts.len() <= MAX_SIZED_FONTS);
    }

    #[test]
    fn test_layout_line_bom_char() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();
        let line = "\u{feff}";
        let mut style = FontRun {
            font_id,
            len: line.len(),
        };

        let layout = fonts.layout_line(line, px(16.), &[style]);
        assert_eq!(layout.len, line.len());
        assert!(layout.runs.is_empty());

        let line = "a\u{feff}b";
        style.len = line.len();
        let layout = fonts.layout_line(line, px(16.), &[style]);
        assert_eq!(layout.len, line.len());
        assert_eq!(layout.runs.len(), 1);
        assert_eq!(layout.runs[0].glyphs.len(), 2);
        assert_eq!(layout.runs[0].glyphs[0].id, GlyphId(68u32)); // a
        // There's no glyph for \u{feff}
        assert_eq!(layout.runs[0].glyphs[1].id, GlyphId(69u32)); // b

        let line = "\u{feff}ab";
        let font_runs = &[
            FontRun {
                len: "\u{feff}".len(),
                font_id,
            },
            FontRun {
                len: "ab".len(),
                font_id,
            },
        ];
        let layout = fonts.layout_line(line, px(16.), font_runs);
        assert_eq!(layout.len, line.len());
        assert_eq!(layout.runs.len(), 1);
        assert_eq!(layout.runs[0].glyphs.len(), 2);
        // There's no glyph for \u{feff}
        assert_eq!(layout.runs[0].glyphs[0].id, GlyphId(68u32)); // a
        assert_eq!(layout.runs[0].glyphs[1].id, GlyphId(69u32)); // b
    }

    /// Once a cluster, an accent staying on its letter, and not among letters that join.
    #[test]
    fn test_layout_line_spaces_clusters_and_not_joined_letters() {
        let fonts = AppleTextSystem::new();
        let width = |words: &str, spacing: f32| {
            let mut helvetica = font("Helvetica");
            helvetica.letter_spacing = px(spacing);
            let font_id = fonts.font_id(&helvetica).unwrap();
            let len = words.len();
            f32::from(
                fonts
                    .layout_line(words, px(10.), &[FontRun { font_id, len }])
                    .width,
            )
        };
        for (words, times) in [
            ("abcde", 5.),
            ("e\u{301}\u{302}e", 2.),
            ("\u{62a}\u{62d}\u{62f}\u{64a}\u{62f}", 0.),
            ("\u{62a}\u{62d} 10", 1.),
            ("\u{5de}\u{5db}\u{5d9}", 3.),
        ] {
            let wider = width(words, 1.) - width(words, 0.);
            assert!((wider - times).abs() < 0.01, "{words:?}: {wider}");
        }
    }

    /// A mark for the direction takes no room, wherever it stands and however the letters are spaced.
    #[test]
    fn test_layout_line_direction_marks_take_no_room() {
        let fonts = AppleTextSystem::new();
        fonts
            .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
                "../../../assets/fonts/lilex/Lilex-Regular.ttf"
            ))])
            .unwrap();
        for spacing in [0., -0.5] {
            let mut lilex = font("Lilex");
            lilex.letter_spacing = px(spacing);
            let font_id = fonts.font_id(&lilex).unwrap();
            let laid = |text: &str| {
                let len = text.len();
                fonts.layout_line(text, px(16.), &[FontRun { font_id, len }])
            };
            for (bare, marked) in [
                ("one two", "\u{200f}one two"),
                ("one two", "one\u{200e} two"),
                ("one two", "one two\u{200f}"),
                ("one two", "\u{61c}one two"),
                ("one two", "\u{202a}one two\u{202c}"),
                ("one two", "\u{200e}\u{202d}one two\u{202c}"),
                ("one two", "\u{2066}one two\u{2069}"),
                ("one two", "\u{202e}one two\u{202c}"),
                ("one two", "\u{200f}\u{202e}one two\u{202c}"),
                ("one two", "\u{200f}\u{202e}one two"),
                // The spaces a line ends in are at its left where it reads from the right.
                ("one two ", "\u{200f}\u{202e}one two "),
                ("one two ", "\u{200f}\u{202e}one two\u{202c} "),
                ("one two ", "\u{200f}\u{202e}one two \u{202c}"),
            ] {
                let bare = f32::from(laid(bare).width);
                let layout = laid(marked);
                let marked_width = f32::from(layout.width);
                assert!(
                    (marked_width - bare).abs() < 0.01,
                    "{marked:?}: {marked_width}, not {bare}, as {:?}",
                    layout.runs
                );
                let starts = f32::from(layout.runs[0].glyphs[0].position.x);
                assert!(
                    starts.abs() < 0.01,
                    "{marked:?} starts at {starts}, as {:?}",
                    layout.runs
                );
            }
        }
    }

    #[test]
    fn test_layout_line_places_a_sign_drawn_first_at_its_letters() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();
        let text = "क्षि ह";
        let runs = [FontRun {
            font_id,
            len: text.len(),
        }];
        let layout = fonts.layout_line(text, px(16.), &runs);
        assert_eq!(layout.closest_index_for_x(px(0.)), 0);
        assert_eq!(layout.runs[0].glyphs[0].index, 0);
    }

    #[test]
    fn test_layout_line_zwnj_insertion() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();

        let text = "hello world";
        let font_runs = &[
            FontRun { font_id, len: 5 }, // "hello"
            FontRun { font_id, len: 6 }, // " world"
        ];

        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, text.len());

        for run in &layout.runs {
            for glyph in &run.glyphs {
                assert!(
                    glyph.index < text.len(),
                    "Glyph index {} is out of bounds for text length {}",
                    glyph.index,
                    text.len()
                );
            }
        }

        // Test with different font runs - should not insert ZWNJ
        let font_id2 = fonts.font_id(&font("Times")).unwrap_or(font_id);
        let font_runs_different = &[
            FontRun { font_id, len: 5 }, // "hello"
            // " world"
            FontRun {
                font_id: font_id2,
                len: 6,
            },
        ];

        let layout2 = fonts.layout_line(text, px(16.), font_runs_different);
        assert_eq!(layout2.len, text.len());

        for run in &layout2.runs {
            for glyph in &run.glyphs {
                assert!(
                    glyph.index < text.len(),
                    "Glyph index {} is out of bounds for text length {}",
                    glyph.index,
                    text.len()
                );
            }
        }
    }

    #[test]
    fn test_layout_line_zwnj_edge_cases() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();

        let text = "hello";
        let font_runs = &[FontRun { font_id, len: 5 }];
        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, text.len());

        let text = "abc";
        let font_runs = &[
            FontRun { font_id, len: 1 }, // "a"
            FontRun { font_id, len: 1 }, // "b"
            FontRun { font_id, len: 1 }, // "c"
        ];
        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, text.len());

        for run in &layout.runs {
            for glyph in &run.glyphs {
                assert!(
                    glyph.index < text.len(),
                    "Glyph index {} is out of bounds for text length {}",
                    glyph.index,
                    text.len()
                );
            }
        }

        // Test with empty text
        let text = "";
        let font_runs = &[];
        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, 0);
        assert!(layout.runs.is_empty());
    }
}
