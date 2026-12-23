//! How an element lays out what it holds, and where it sits in its parent's grid, set on a GPUI style: `display`,
//! the flex container's properties, and the grid's track lists as GPUI's grid takes them (vendor patch 0008).

use gpui_kit::{
    AlignContent, AlignItems, BoxSizing, DefiniteLength, FlexDirection, FlexWrap, GridAutoFlow,
    GridLocation, GridPlacement, GridRepetition, GridTrack, JustifyContent, Styled, TrackMax,
    TrackMin, TrackSize, px, relative,
};

use super::{Align, Css, Display, Len, Placement, Reading, Term, expand, length, repeats, terms};

fn align_of(align: Align) -> AlignItems {
    match align {
        Align::Start => AlignItems::FlexStart,
        Align::End => AlignItems::FlexEnd,
        Align::Center => AlignItems::Center,
        Align::Baseline => AlignItems::Baseline,
        _ => AlignItems::Stretch,
    }
}

fn justify_of(align: Align) -> JustifyContent {
    match align {
        Align::End => JustifyContent::FlexEnd,
        Align::Center => JustifyContent::Center,
        Align::SpaceBetween => JustifyContent::SpaceBetween,
        Align::SpaceAround => JustifyContent::SpaceAround,
        Align::SpaceEvenly => JustifyContent::SpaceEvenly,
        _ => JustifyContent::FlexStart,
    }
}

fn content_of(align: Align) -> AlignContent {
    match align {
        Align::Start => AlignContent::FlexStart,
        Align::End => AlignContent::FlexEnd,
        Align::Center => AlignContent::Center,
        Align::SpaceBetween => AlignContent::SpaceBetween,
        Align::SpaceAround => AlignContent::SpaceAround,
        Align::SpaceEvenly => AlignContent::SpaceEvenly,
        _ => AlignContent::Stretch,
    }
}

fn definite(len: Len, em: f32) -> DefiniteLength {
    match len {
        Len::Percent(share) | Len::AtMost(_, share) => relative(share),
        other => px(other.px(em).unwrap_or(0.)).into(),
    }
}

fn placement(placed: Placement) -> std::ops::Range<GridPlacement> {
    let line = |line: Option<i16>| line.map_or(GridPlacement::Auto, GridPlacement::Line);
    match (placed.start, placed.end, placed.span) {
        (start, None, Some(span)) => line(start)..GridPlacement::Span(span),
        // `span 2 / 5`: as many tracks before the line it ends at.
        (None, end, Some(span)) => GridPlacement::Span(span)..line(end),
        (start, end, _) => line(start)..line(end),
    }
}

/// A length a track takes: px or a share of the grid; an em would need the element's font size, which a track list
/// read once for every element can't have.
fn track_length(term: &Term, reading: &Reading) -> Option<DefiniteLength> {
    match length(term, reading)? {
        Len::Px(length) => Some(px(length).into()),
        Len::Percent(share) => Some(relative(share)),
        _ => None,
    }
}

fn track_size(term: &Term, reading: &Reading) -> Option<TrackSize> {
    Some(match term {
        Term::Dimension(share, unit) if unit == "fr" => TrackSize::fr(*share),
        Term::Ident(word) => match word.as_str() {
            "auto" => TrackSize::auto(),
            "min-content" => TrackSize::min_content(),
            "max-content" => TrackSize::max_content(),
            _ => return None,
        },
        Term::Function(name, inner) if name == "minmax" => {
            let parts = expand(terms(inner), reading, 0)?;
            let [least, Term::Comma, most] = parts.as_slice() else {
                return None;
            };
            let min = match least {
                Term::Ident(word) if word == "auto" => TrackMin::Auto,
                Term::Ident(word) if word == "min-content" => TrackMin::MinContent,
                Term::Ident(word) if word == "max-content" => TrackMin::MaxContent,
                least => TrackMin::Fixed(track_length(least, reading)?),
            };
            let max = match most {
                Term::Dimension(share, unit) if unit == "fr" => TrackMax::Fr(*share),
                Term::Ident(word) if word == "auto" => TrackMax::Auto,
                Term::Ident(word) if word == "min-content" => TrackMax::MinContent,
                Term::Ident(word) if word == "max-content" => TrackMax::MaxContent,
                most => TrackMax::Fixed(track_length(most, reading)?),
            };
            TrackSize::minmax(min, max)
        }
        Term::Function(name, inner) if name == "fit-content" => {
            let parts = expand(terms(inner), reading, 0)?;
            let [limit] = parts.as_slice() else {
                return None;
            };
            TrackSize::fit_content(track_length(limit, reading)?)
        }
        term => TrackSize::fixed(track_length(term, reading)?),
    })
}

fn track_sizes(terms: &[Term], reading: &Reading) -> Option<Vec<TrackSize>> {
    terms
        .iter()
        // A line's name, `[full-start]`, sizes nothing.
        .filter(|term| !matches!(term, Term::Ident(name) if name.starts_with('[')))
        .map(|term| track_size(term, reading))
        .collect()
}

/// A track list, as `grid-template-columns` writes one: tracks, and `repeat()`s of them, a count of times or as
/// many as fit (`auto-fill`, `auto-fit`).
pub(super) fn grid_tracks(list: &[Term], reading: &Reading) -> Option<Vec<GridTrack>> {
    if matches!(list, [Term::Ident(none)] if none == "none") {
        return Some(Vec::new());
    }
    let mut found = Vec::new();
    for term in list {
        match term {
            Term::Ident(name) if name.starts_with('[') => {}
            Term::Function(name, inner) if name == "repeat" => {
                // Its comma is the first once what it holds is read: `var(--columns, 4)` has one of its own.
                let held = expand(terms(inner), reading, 0)?;
                let comma = held.iter().position(|term| matches!(term, Term::Comma))?;
                let count = match &held[..comma] {
                    [Term::Ident(fill)] if fill == "auto-fill" => GridRepetition::AutoFill,
                    [Term::Ident(fit)] if fit == "auto-fit" => GridRepetition::AutoFit,
                    count => GridRepetition::Count(repeats(count, reading)?.try_into().ok()?),
                };
                let sizes = track_sizes(&held[comma + 1..], reading)?;
                found.push(GridTrack::Repeat(count, sizes));
            }
            term => found.push(GridTrack::Single(track_size(term, reading)?)),
        }
    }
    Some(found)
}

/// `grid-auto-rows` and `grid-auto-columns`: sizes, with no `repeat()`.
pub(super) fn auto_tracks(list: &[Term], reading: &Reading) -> Option<Vec<TrackSize>> {
    track_sizes(list, reading)
}

impl Css {
    /// Sets how the element lays out what it holds: as a flex container, a grid, or a block. `em` is its font size.
    pub fn apply_container<E: Styled>(&self, mut part: E, em: f32) -> E {
        let style = part.style();
        match self.display {
            Some(Display::Flex | Display::InlineFlex) => {
                style.display = Some(gpui_kit::Display::Flex);
                style.flex_direction = Some(self.flex_direction.unwrap_or(FlexDirection::Row));
                if let Some(wrap) = self.flex_wrap.filter(|wrap| *wrap != FlexWrap::NoWrap) {
                    style.flex_wrap = Some(wrap);
                }
            }
            Some(Display::Grid | Display::InlineGrid) => {
                style.display = Some(gpui_kit::Display::Grid);
                let extra = &self.extra;
                // With no columns said a grid has one, as wide as the grid: an `auto` track stretches to it.
                // `grid-template-areas` makes a track of every row and column it names, whether an item is in it or
                // not, so a row left empty still has the gap before it: those the template sizes none of are sized
                // as `grid-auto-rows` and `grid-auto-columns` say, `auto` where they say nothing.
                let named = |tracks: &Option<Vec<GridTrack>>,
                             named: usize,
                             auto: &Option<Vec<TrackSize>>| {
                    let mut tracks = tracks.clone().unwrap_or_default();
                    let said = (tracks.iter()).try_fold(0, |said, track| match track {
                        GridTrack::Single(_) => Some(said + 1),
                        GridTrack::Repeat(GridRepetition::Count(count), sizes) => {
                            Some(said + usize::from(*count) * sizes.len())
                        }
                        GridTrack::Repeat(..) => None,
                    });
                    if let Some(said) = said {
                        for index in 0..named.saturating_sub(said) {
                            let size = (auto.as_deref().filter(|sizes| !sizes.is_empty()))
                                .map_or_else(TrackSize::auto, |sizes| sizes[index % sizes.len()]);
                            tracks.push(GridTrack::Single(size));
                        }
                    }
                    (!tracks.is_empty()).then_some(tracks)
                };
                let (rows, columns) = (extra.areas.as_deref()).map_or((0, 0), |areas| {
                    (areas.len(), areas.first().map_or(0, Vec::len))
                });
                style.grid_template_columns =
                    named(&extra.template_columns, columns, &extra.auto_column_sizes);
                style.grid_template_rows = named(&extra.template_rows, rows, &extra.auto_row_sizes);
                style.grid_auto_rows = extra.auto_row_sizes.clone();
                style.grid_auto_columns = extra.auto_column_sizes.clone();
                if extra.flow_column == Some(true) {
                    style.grid_auto_flow = Some(GridAutoFlow::Column);
                }
                if let Some(justify) = self.justify_items {
                    style.justify_items = Some(align_of(justify));
                }
            }
            _ => {
                style.display = Some(gpui_kit::Display::Block);
                if let Some((count, width)) = self.extra.multicol
                    && (count.is_some() || width.is_some())
                {
                    let width = width.map(|width| gpui_kit::px(width).into());
                    style.columns = Some(gpui_kit::Columns { count, width });
                    // `normal` is 1em between columns, and nothing between a grid's or a flex box's.
                    style.gap.width = Some(definite(self.column_gap.unwrap_or(Len::Em(1.)), em));
                }
                return part;
            }
        }
        if let Some(align) = self.align_items {
            style.align_items = Some(align_of(align));
        }
        if let Some(justify) = self.justify_content {
            style.justify_content = Some(justify_of(justify));
        }
        if let Some(align) = self.align_content {
            style.align_content = Some(content_of(align));
        }
        if let Some(row) = self.row_gap {
            style.gap.height = Some(definite(row, em));
        }
        if let Some(column) = self.column_gap {
            style.gap.width = Some(definite(column, em));
        }
        part
    }

    /// Where the area `name` of its `grid-template-areas` is, as lines: its rows, and its columns. `None` where it has
    /// no such area.
    pub fn area(&self, name: &str) -> Option<(Placement, Placement)> {
        let areas = self.extra.areas.as_ref()?;
        // Its first and last lines across and down, as the cells named for it reach.
        let mut lines: Option<((i16, i16), (i16, i16))> = None;
        for (row, cells) in areas.iter().enumerate() {
            for (column, cell) in cells.iter().enumerate() {
                if cell == name {
                    let (row, column) = (row as i16 + 1, column as i16 + 1);
                    let ((top, bottom), (left, right)) =
                        lines.unwrap_or(((row, row + 1), (column, column + 1)));
                    lines = Some((
                        (top.min(row), bottom.max(row + 1)),
                        (left.min(column), right.max(column + 1)),
                    ));
                }
            }
        }
        let line = |(start, end): (i16, i16)| Placement {
            start: Some(start),
            end: Some(end),
            span: None,
        };
        lines.map(|(rows, columns)| (line(rows), line(columns)))
    }

    /// Sets where the element sits in its parent's grid, and what else of it is its parent's to place.
    pub fn apply_item<E: Styled>(&self, mut part: E) -> E {
        let style = part.style();
        let extra = &self.extra;
        if extra.column.is_some() || extra.row.is_some() {
            style.grid_location = Some(GridLocation {
                row: placement(extra.row.unwrap_or_default()),
                column: placement(extra.column.unwrap_or_default()),
            });
        }
        if let Some(justify) = self.justify_self {
            style.justify_self = Some(align_of(justify));
        }
        if let Some(ratio) = extra.aspect_ratio {
            style.aspect_ratio = Some(ratio);
        }
        // `box-sizing: content-box`: Taffy adds the padding and the border to each size it lays out with, a share
        // of the containing block's too (`width: 100%` with a padding either side).
        if extra.content_box == Some(true) {
            style.box_sizing = Some(BoxSizing::ContentBox);
        }
        part
    }
}
