//! A list item's `::marker`, outside the item and on its first line, drawn as Chromium draws one: a disc, a circle or
//! a square as a shape sized from the item's font (`ListMarker::RelativeSymbolMarkerRect`, placed by
//! `InlineMarginsForOutside`), and a number as words ending where the item's content starts.

use gpui_kit::{
    App, BorderStyle, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    LayoutId, Pixels, Position, SharedString, Style, TextAlign, Window, baseline_in_line, point,
    px, quad, rounded_heights, size, transparent_black,
};

use super::value::ListType;

/// The marker of an item, where its content starts in its padding box.
pub struct Marker {
    list: ListType,
    ordinal: usize,
    /// The item's padding before its content: its left and its top.
    padding: (f32, f32),
    /// What `::marker` says its `color` is, over the item's.
    ink: Option<Hsla>,
}

impl Marker {
    /// The marker of the `ordinal`th item (from 1) of a list of `list`, `None` for none.
    pub fn new(
        list: ListType,
        ordinal: usize,
        padding: (f32, f32),
        ink: Option<Hsla>,
    ) -> Option<Marker> {
        (list != ListType::None).then_some(Marker {
            list,
            ordinal,
            padding,
            ink,
        })
    }
}

impl Element for Marker {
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
        // Nothing of the item's layout: a point at its padding box's corner, which it is drawn from.
        let mut style = Style {
            position: Position::Absolute,
            ..Style::default()
        };
        style.inset.top = px(0.).into();
        style.inset.left = px(0.).into();
        (window.request_layout(style, [], cx), ())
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
        // In the item's type, as the item's text has it here: its words, or for a shape the bullet it stands for.
        let mut text = window.text_style();
        text.color = self.ink.unwrap_or(text.color);
        let rem = window.rem_size();
        let font_size = text.font_size.to_pixels(rem);
        let scale = window.scale_factor();
        let line_height = window.text_system().layout_line_height(&text, rem, scale);
        let Some(words) = self.list.marker(self.ordinal).map(SharedString::from) else {
            return;
        };
        let run = text.to_run(words.len());
        let shaped = window
            .text_system()
            .shape_line(words, font_size, &[run], None);
        let start = bounds.origin.x + px(self.padding.0);
        let top = bounds.origin.y + px(self.padding.1);
        // On the item's first line, its baseline where the item's words have theirs: as GPUI draws a line, from its
        // top rounded to the device's pixel and the font's ascent and descent there.
        let drawn_top = px((((f32::from(top) * scale * 64.).round() / 64.) + 0.5).floor() / scale);
        let (ascent, descent) = (shaped.ascent * scale, shaped.descent * scale);
        let baseline = drawn_top + baseline_in_line(line_height * scale, ascent, descent) / scale;
        let colour = text.color;
        match self.list {
            ListType::None => {}
            // Its words end where the content starts.
            ListType::Decimal => {
                // The web's capture reads a page's text nodes, `::before` and `::after`, never a `::marker`: what
                // it paints isn't kept among the lines a test reads.
                #[cfg(any(test, feature = "test-support"))]
                let kept = window.painted_text_mut().map(|lines| lines.len());
                let origin = point(start - shaped.width, top);
                shaped
                    .paint(origin, line_height, TextAlign::Left, None, window, cx)
                    .ok();
                #[cfg(any(test, feature = "test-support"))]
                if let (Some(kept), Some(lines)) = (kept, window.painted_text_mut()) {
                    lines.truncate(kept);
                }
            }
            // Its box starts two thirds of the ascent and 8 pixels before the content, the shape 1 into it, and a
            // circle's line is 1 wide, the screen's whatever its scale, which Chromium zooms none of but the font for:
            // a third of the ascent across, its top half the rest of the ascent's two thirds below the ascent's.
            ListType::Disc | ListType::Circle | ListType::Square => {
                // In device pixels, as Chromium zooms for them, its font's ascent a whole number of them.
                let ascent = f32::from(rounded_heights(ascent, descent).0) as i32;
                let device = |length: i32| px(length as f32 / scale);
                let (offset, side) = (ascent * 2 / 3, (ascent * 2 / 3 + 1) / 2);
                let shape = Bounds::new(
                    point(
                        start - device(offset) - device(7),
                        baseline - device(ascent) + device(3 * (ascent - ascent * 2 / 3) / 2),
                    ),
                    size(device(side), device(side)),
                );
                let round = device(side) / 2.;
                let clear = transparent_black();
                window.paint_quad(match self.list {
                    ListType::Disc => quad(shape, round, colour, 0., clear, BorderStyle::Solid),
                    // Stroked along its edge, half of it outside.
                    ListType::Circle => {
                        let stroked = shape.dilate(px(0.5 / scale));
                        quad(
                            stroked,
                            round + px(0.5 / scale),
                            clear,
                            1. / scale,
                            colour,
                            BorderStyle::Solid,
                        )
                    }
                    _ => quad(shape, 0., colour, 0., clear, BorderStyle::Solid),
                });
            }
        }
    }
}
