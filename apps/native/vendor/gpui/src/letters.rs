//! The letters a part paints, as one shape: how much of each pixel they cover, for what draws them another way than each by
//! itself, as a blur does, which spreads a word's letters into one another.

use crate::{
    App, Bounds, DevicePixels, Hsla, Pixels, RenderGlyphParams, ScaledPixels, Window, point, px,
    size,
};
use std::mem;

/// The widest and the tallest shape made, in device pixels: past it a part is no word.
const MOST: usize = 4096;

/// A letter as it was painted: how it is rasterized, and the whole pixel it is put at.
#[derive(Clone)]
pub(crate) struct Letter {
    pub params: RenderGlyphParams,
    pub at: crate::Point<ScaledPixels>,
    pub color: Hsla,
}

/// The shape of some letters, all in one colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Letters {
    /// Where they stand, in the space of the element that painted them: whole pixels of the display.
    pub bounds: Bounds<Pixels>,
    /// How many pixels across and down it is.
    pub width: usize,
    /// How many down.
    pub height: usize,
    /// How much of each pixel they cover, row by row.
    pub coverage: Vec<u8>,
    /// The first one's colour, its own alpha in it and none of what fades it.
    pub color: Hsla,
}

impl Window {
    /// Paints `paint`, and gives the shape of the letters it painted: none where there are none, or one is turned. An emoji
    /// has colours of its own, and is none of them.
    pub fn paint_letters(&mut self, paint: impl FnOnce(&mut Window)) -> Option<Letters> {
        self.invalidator.debug_assert_paint();
        let outer = self.letters.replace(Vec::new());
        paint(self);
        let letters = mem::replace(&mut self.letters, outer)?;
        if let Some(outer) = &mut self.letters {
            outer.extend(letters.iter().cloned());
        }
        let shape = self.letters_shape(&letters);
        shape.filter(|_| self.sprite_rotation == crate::TransformationMatrix::unit())
    }

    fn letters_shape(&self, letters: &[Letter]) -> Option<Letters> {
        let mut rasters = Vec::with_capacity(letters.len());
        for Letter { params, at, .. } in letters {
            let raster = self.text_system().raster_bounds(params).ok()?;
            if raster.size.width.0 <= 0 || raster.size.height.0 <= 0 {
                continue;
            }
            let at = point(
                at.x.0 as i32 + raster.origin.x.0,
                at.y.0 as i32 + raster.origin.y.0,
            );
            let (size, bytes) = (self
                .text_system()
                .rasterize_glyph_with_bounds(params, raster))
            .ok()?;
            let (width, height) = (size.width.0 as usize, size.height.0 as usize);
            // One byte to a pixel, or it has colours.
            if bytes.len() != width * height {
                continue;
            }
            rasters.push((at, width, height, bytes));
        }
        let left = rasters.iter().map(|(at, ..)| at.x).min()?;
        let top = rasters.iter().map(|(at, ..)| at.y).min()?;
        let right = rasters
            .iter()
            .map(|(at, width, ..)| at.x + *width as i32)
            .max()?;
        let bottom = rasters
            .iter()
            .map(|(at, _, height, _)| at.y + *height as i32)
            .max()?;
        let (width, height) = ((right - left) as usize, (bottom - top) as usize);
        if width > MOST || height > MOST {
            return None;
        }
        let mut coverage = vec![0u8; width * height];
        for (at, across, _, bytes) in &rasters {
            let (x, y) = ((at.x - left) as usize, (at.y - top) as usize);
            for (row, bytes) in bytes.chunks_exact(*across).enumerate() {
                let start = (y + row) * width + x;
                for (under, over) in coverage[start..start + across].iter_mut().zip(bytes) {
                    // Each over those before it, as they are drawn.
                    let clear = (255 - *under as u32) * (255 - *over as u32);
                    *under = 255 - ((clear + 127) / 255) as u8;
                }
            }
        }
        let (drawn, scale) = (self.drawn_scale(), self.scale_factor());
        let back = |at: i32, offset: Pixels| (px(at as f32 / scale) - offset) / drawn.scale;
        let origin = point(back(left, drawn.offset.x), back(top, drawn.offset.y));
        let side = |pixels: usize| px(pixels as f32 / scale) / drawn.scale;
        Some(Letters {
            bounds: Bounds::new(origin, size(side(width), side(height))),
            width,
            height,
            coverage,
            color: letters.first()?.color,
        })
    }

    /// Paints `paint` as faint as `opacity`, over what fades what is being painted already.
    pub fn paint_faded<R>(&mut self, opacity: f32, paint: impl FnOnce(&mut Window) -> R) -> R {
        self.with_element_opacity(Some(opacity), paint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AnyElement, IntoElement, ParentElement as _, Styled as _, TestAppContext, canvas, div, rgb,
    };
    use std::{cell::RefCell, rc::Rc};

    /// What a word at `left` gives, painted by an element that asks for its letters.
    fn letters(cx: &mut TestAppContext, word: &'static str, left: f32) -> Option<Letters> {
        let given = Rc::new(RefCell::new(None));
        let cx = cx.add_empty_window();
        let told = given.clone();
        cx.draw(
            point(px(left), px(0.)),
            size(px(200.), px(40.)),
            move |_, _| {
                let mut child: AnyElement = div()
                    .text_color(rgb(0xff0000))
                    .child(word)
                    .into_any_element();
                canvas(
                    move |bounds, window, cx: &mut App| {
                        child.prepaint_as_root(
                            bounds.origin,
                            bounds.size.map(Into::into),
                            window,
                            cx,
                        );
                        child
                    },
                    move |_, mut child, window, cx| {
                        *told.borrow_mut() = window.paint_letters(|window| child.paint(window, cx));
                    },
                )
                .size_full()
            },
        );
        let given = given.borrow_mut().take();
        given
    }

    /// Each letter is a block of 8 by 10 pixels.
    fn blocks() -> TestAppContext {
        let text = std::sync::Arc::new(
            crate::text_system::font_resolution_tests::CountingTextSystem::new(1),
        );
        TestAppContext::build_with_text_system(crate::TestDispatcher::new(0), None, text)
    }

    #[test]
    fn the_letters_of_a_part_are_one_shape_where_they_stand() {
        let cx = &mut blocks();
        let one = letters(cx, "word", 0.).expect("its letters");
        assert_eq!(one.height, 10);
        assert!(one.width > 8, "all four are in it");
        assert_eq!(one.coverage.len(), one.width * one.height);
        assert_eq!(one.coverage[0], 255);
        assert_eq!(one.color, rgb(0xff0000).into());
        // Elsewhere it is the same shape, moved.
        let other = letters(cx, "word", 30.).expect("its letters");
        assert_eq!(other.bounds.origin.x - one.bounds.origin.x, px(30.));
        assert_eq!((other.width, &other.coverage), (one.width, &one.coverage));
        assert_eq!(letters(cx, "", 0.), None);
    }
}
