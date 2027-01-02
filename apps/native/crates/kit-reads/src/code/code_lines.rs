//! `thread/Code/CodeLines`: a file's lines, read-only: numbered, in their colours, the lines named marked. Prose wraps;
//! code scrolls sideways. In a peek (`around`), only the lines named and a few around them, with a gap either side
//! that shows more.
//!
//! A long file's lines are in chunks (`lib/code/chunks.ts`), laid out only while on the screen or close by, as `content-visibility:
//! auto` has it: one away holds the size its lines take, or the size it was once drawn.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use althar_kit::{
    code::{
        chunks::{CHUNK, width_of},
        syntax::{is_prose, tokens},
    },
    css::{El, Module, el},
    foundations::{Icon, IconName},
    observe::{self, ObservePart as _},
    primitives::Pressable,
};
use althar_words::{types::CodeLinesText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};

use super::CodeRead;
use crate::{
    diff::mono_ch,
    inked::{inked, stretches_of},
};

static STYLES: Module = Module::new("thread/Code/Code.module.css");

/// How many more lines a gap shows each time it is pressed.
const MORE: u32 = 20;

/// Lines shown more of, above and below, as a peek's gaps are pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct More {
    above: u32,
    below: u32,
}

/// The lines a peek shows: the first and the last, by number.
pub fn shown_lines(
    first: u32,
    last: u32,
    mark: Option<(u32, u32)>,
    around: Option<u32>,
    above: u32,
    below: u32,
) -> (u32, u32) {
    let lo = match (around, mark) {
        (Some(around), Some((line, _))) => first.max(line.saturating_sub(around + above)),
        _ => first,
    };
    let hi = match around {
        None => last,
        Some(around) => last.min(
            match mark {
                None => first + around * 2 + 1,
                Some((_, end)) => end + around,
            } + below,
        ),
    };
    (lo, hi)
}

/// Where a file's lines are scrolled: what they were last brought to, the text and the line named in it.
#[derive(Default)]
struct Scrolled {
    handle: ScrollHandle,
    at: Option<(SharedString, Option<u32>)>,
    /// How many frames more it is brought there.
    frames: u8,
}

/// A line's height, in px (`font: 12px/20px`), and what is beside its words: its number and margins (`84px`).
const LINE: f32 = 20.;
const BESIDE: f32 = 84.;

/// Lines to a chunk of a long file here. The web's are of 200, which it lays out once and keeps; what shows here is laid
/// out each frame, so it is kept to little more than what is on screen.
const LAID: usize = 20;
/// How far past what shows a chunk is laid out, in px.
const REACH: f32 = 200.;

/// Which chunk a line is in, by its place in the file.
fn chunk_of(at: usize) -> usize {
    at / LAID
}

/// What a long file's chunks were as last drawn, so one away from the screen holds its place.
#[derive(Default)]
struct Chunks {
    /// The text they are of.
    of: SharedString,
    /// How tall each was, once drawn.
    heights: HashMap<usize, f32>,
    /// Those the last frame laid out, each with its place among the lines' children.
    drawn: Vec<(usize, usize)>,
}

/// The chunks from the first line shown to the last, by their places in the file: each its number and its lines.
fn chunks_of(first: u32, lo: u32, hi: u32) -> Vec<(usize, u32, u32)> {
    let (from, to) = (
        chunk_of((lo - first) as usize),
        chunk_of((hi - first) as usize),
    );
    (from..=to)
        .map(|k| {
            let start = first + (k * LAID) as u32;
            (k, lo.max(start), hi.min(start + LAID as u32 - 1))
        })
        .collect()
}

/// How many frames a file just opened takes to be laid out: its own, and one for each part above it that is as tall as
/// what it measured the frame before.
const SETTLING: u8 = 4;

/// A file's lines, read-only.
#[derive(IntoElement)]
pub struct CodeLines {
    id: ElementId,
    path: SharedString,
    read: CodeRead,
    mark: Option<(u32, u32)>,
    around: Option<u32>,
    text: CodeLinesText,
}

impl CodeLines {
    pub fn new(
        id: impl Into<ElementId>,
        path: impl Into<SharedString>,
        read: CodeRead,
    ) -> CodeLines {
        CodeLines {
            id: id.into(),
            path: path.into(),
            read,
            mark: None,
            around: None,
            text: words().kit.thread.code_lines,
        }
    }

    /// The lines named, marked.
    pub fn mark(mut self, mark: Option<(u32, u32)>) -> CodeLines {
        self.mark = mark;
        self
    }

    /// Only this many lines around those named, with a gap either side that shows more: a peek.
    pub fn around(mut self, around: u32) -> CodeLines {
        self.around = Some(around);
        self
    }
}

impl RenderOnce for CodeLines {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let CodeLines {
            id,
            path,
            read,
            mark,
            around,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let more = window.use_keyed_state(child("more"), cx, |_, _| More::default());
        let More { above, below } = *more.read(cx);
        let body = read
            .text
            .strip_suffix('\n')
            .unwrap_or(&read.text)
            .to_owned();
        let rows: Vec<&str> = body.split('\n').collect();
        let coloured = tokens(child("tokens"), Some(&read.text), &path, window, cx);
        let first = read.from;
        let last = first + rows.len() as u32 - 1;
        let (lo, hi) = shown_lines(first, last, mark, around, above, below);

        // How wide the lines' window is, for the gaps that span it however far the lines scroll sideways.
        let width = window.use_keyed_state(child("box"), cx, |_, _| None::<f32>);
        // The lines named a third of the way down, as an editor puts a line it goes to, once where each is is known.
        let line = mark.map(|(line, _)| line.clamp(lo, hi));
        let scroll = window.use_keyed_state(child("scroll"), cx, |_, _| Scrolled::default());
        let handle = scroll.read(cx).handle.clone();
        let opened = (read.text.clone(), line);
        if scroll.read(cx).at.as_ref() != Some(&opened) {
            scroll.update(cx, |scroll, _| {
                scroll.at = Some(opened);
                scroll.frames = SETTLING;
            });
        }
        // Brought there again while what is around it takes its place: the box is measured as it is drawn, so its
        // height is known a frame after what holds it is.
        let frames = scroll.read(cx).frames;
        let long = (hi - lo) as usize >= CHUNK;
        if frames > 0 {
            window.request_animation_frame();
            let before = usize::from(around.is_some() && lo > 1);
            let top = match line {
                // In a long file its chunk's place, and as many lines down it.
                Some(line) if long => {
                    let at = chunk_of((line - first) as usize);
                    let i = at - chunk_of((lo - first) as usize);
                    let start = lo.max(first + (at * LAID) as u32);
                    handle.bounds_for_item(before + i).map(|chunk| {
                        chunk.top() - handle.bounds().top() + px((line - start) as f32 * LINE)
                            - handle.bounds().size.height / 3.
                    })
                }
                Some(line) => handle
                    .bounds_for_item(before + (line - lo) as usize)
                    .map(|row| {
                        row.top() - handle.bounds().top() - handle.bounds().size.height / 3.
                    }),
                None => Some(px(0.)),
            };
            if let Some(top) = top.filter(|_| frames < SETTLING) {
                handle.set_offset(point(px(0.), -top.max(px(0.))));
            }
            scroll.update(cx, |scroll, _| scroll.frames -= 1);
        }
        let mut lines = el(&STYLES, "lines").tag("pre");
        if let Some(width) = *width.read(cx) {
            lines = lines.style("--box", format!("{width}px"));
        }

        if is_prose(&path) {
            lines = lines.class(&STYLES, "wrap");
        }
        let (above, below) = (
            around.is_some() && lo > 1,
            around.is_some() && hi < read.total,
        );
        // Focusable, to scroll from the keyboard as from a pointer; what holds it names it.
        let focus = althar_kit::control::focus_handle(&child("lines"), window, cx);
        althar_kit::text::selection::words_in(&focus, cx);
        lines = lines
            .on(div()
                .id(child("lines"))
                .track_focus(&focus.tab_stop(true))
                .overflow_scroll()
                .track_scroll(&handle))
            // measured on the host itself, out of the tree selectors read (`.gap:first-child`)
            .finish(move |host| {
                // `--box`, as the web's own observer sets it: what the lines leave out is as wide as their panel is made.
                if above || below {
                    observe::say_sized();
                }
                host.child(
                    gpui_kit::canvas(
                        move |bounds, window, cx| {
                            let now = f32::from(bounds.size.width);
                            let was = *width.read(cx);
                            if was != Some(now) {
                                width.update(cx, |width, _| *width = Some(now));
                                althar_kit::css::measured_anew(was, now, window);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .part("lines")
                .into_any_element()
            });
        let gap =
            |hidden: u32, loaded: u32, upward: bool, window: &mut Window, cx: &mut App| -> El {
                let n = MORE.min(loaded);
                let left = t.hidden(f64::from(hidden), if upward { "above" } else { "below" });
                if n == 0 {
                    let mut said = El::new().tag("span");
                    for part in t.not_read(&left, t.in_editor) {
                        said = said.text(part);
                    }
                    return el(&STYLES, "gap")
                        .tag("span")
                        .child(el(&STYLES, "gapIcon").tag("span"))
                        .child(said);
                }
                let words = match (n == hidden, n == 1) {
                    (true, true) => t.one.to_owned(),
                    (true, false) => t.all(f64::from(n)),
                    (false, _) => t.more(f64::from(n)),
                };
                let name: SharedString = t.gap(&words, &left).into();
                let id = child(if upward { "gap-above" } else { "gap-below" });
                let more = more.clone();
                let (host, pointer) = Pressable {
                    on_click: Some(std::rc::Rc::new(move |_, window, cx| {
                        more.update(cx, |more, _| match upward {
                            true => more.above += MORE,
                            false => more.below += MORE,
                        });
                        window.refresh();
                    })),
                    ..Pressable::new(
                        id.clone(),
                        name,
                        althar_kit::forced::take(althar_kit::forced::Kind::new("button")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "gap")
                    .tag("button")
                    .id(id)
                    .pointer(pointer)
                    .on(host)
                    .observed()
                    .child(
                        el(&STYLES, "gapIcon").tag("span").glyph(
                            Icon::new(if upward {
                                IconName::ChevronU
                            } else {
                                IconName::ChevronD
                            })
                            .size(12.),
                        ),
                    )
                    .child(El::new().tag("span").text(left))
                    .child(el(&STYLES, "gapMore").tag("span").text(words))
            };
        if above {
            lines = lines.child(gap(lo - 1, lo - first, true, window, cx));
        }
        let numbered = |n: u32| {
            let named = mark.is_some_and(|(line, end)| n >= line && n <= end);
            let at = (n - first) as usize;
            let row = rows.get(at).copied().unwrap_or_default();
            let runs = coloured.as_ref().and_then(|lines| lines.get(at));
            let mut line = el(&STYLES, "line").tag("span");
            if named {
                line = line.class(&STYLES, "named").attr("data-named", "true");
            }
            line = line
                .child(
                    el(&STYLES, "n")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text(n.to_string()),
                )
                .child(inked(
                    el(&STYLES, "text").tag("span"),
                    &stretches_of(row, runs),
                ))
                .text("\n");
            line
        };
        if long {
            let wraps = is_prose(&path);
            let kept =
                window.use_keyed_state(child("chunks"), cx, |_, _| RefCell::new(Chunks::default()));
            let before = usize::from(around.is_some() && lo > 1);
            let opens = chunk_of((line.unwrap_or(lo) - first) as usize);
            let view = handle.bounds();
            let ch = mono_ch(12., window);
            // What the last frame laid out, as tall as it was.
            let (heights, known) = {
                let kept = kept.read(cx).borrow();
                let same = kept.of == read.text;
                let mut heights = if same {
                    kept.heights.clone()
                } else {
                    HashMap::new()
                };
                for (k, place) in kept.drawn.iter().filter(|_| same) {
                    if let Some(bounds) = handle.bounds_for_item(*place) {
                        heights.insert(*k, bounds.size.height.into());
                    }
                }
                (heights, same && view.size.height > px(0.))
            };
            let mut drawn = Vec::new();
            for (i, (k, from, to)) in chunks_of(first, lo, hi).into_iter().enumerate() {
                let place = before + i;
                // Those about where it opens show from its first frame; then those about what shows.
                let shows = match handle.bounds_for_item(place).filter(|_| known) {
                    Some(at) => {
                        let top = at.top() + handle.offset().y;
                        top <= view.bottom() + px(REACH)
                            && top + at.size.height >= view.top() - px(REACH)
                    }
                    None => k.abs_diff(opens) <= 2,
                };
                let chunk = el(&STYLES, "chunk").tag("span");
                lines = lines.child(if shows {
                    drawn.push((k, place));
                    chunk.children((from..=to).map(&numbered))
                } else {
                    let height =
                        (heights.get(&k).copied()).unwrap_or((to - from + 1) as f32 * LINE);
                    let widest = (from..=to)
                        .filter_map(|n| rows.get((n - first) as usize))
                        .map(|row| width_of(row))
                        .max()
                        .unwrap_or(0);
                    // Prose wraps at the width it is read in, so its chunk holds none of its own.
                    chunk
                        .style("height", format!("{height}px"))
                        .when(!wraps, |chunk| {
                            chunk.style("width", format!("{}px", widest as f32 * ch + BESIDE))
                        })
                });
            }
            // Read in the next frame alone: nothing is drawn again for it.
            *kept.read(cx).borrow_mut() = Chunks {
                of: read.text.clone(),
                heights,
                drawn,
            };
        } else {
            lines = lines.children((lo..=hi).map(&numbered));
        }
        if below {
            lines = lines.child(gap(read.total - hi, last - hi, false, window, cx));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_files_chunks_start_at_whole_multiples_of_its_own_lines() {
        assert_eq!(chunks_of(1, 1, 45), [(0, 1, 20), (1, 21, 40), (2, 41, 45)]);
        // lines shown from the middle join the chunk they are in
        assert_eq!(
            chunks_of(1, 15, 41),
            [(0, 15, 20), (1, 21, 40), (2, 41, 41)]
        );
    }

    #[test]
    fn a_peek_shows_the_lines_named_and_a_few_around() {
        // lines 22 to 33 named, five around, in a file read whole from line 1
        assert_eq!(shown_lines(1, 200, Some((22, 33)), Some(5), 0, 0), (17, 38));
        // a gap pressed shows twenty more
        assert_eq!(shown_lines(1, 200, Some((22, 33)), Some(5), 20, 0), (1, 38));
        // a whole file, without a peek
        assert_eq!(shown_lines(1, 200, Some((22, 33)), None, 0, 0), (1, 200));
        // nothing named: the file's first lines
        assert_eq!(shown_lines(1, 200, None, Some(5), 0, 0), (1, 12));
    }

    #[test]
    fn a_peek_shows_the_lines_named_and_a_few_around_and_more_a_press_at_a_time() {
        // lines 28 to 32 round line 30, in a file of forty lines
        let named = Some((30, 30));
        assert_eq!(shown_lines(1, 40, named, Some(2), 0, 0), (28, 32));
        // a gap below pressed: the lines below, to the file's end
        assert_eq!(shown_lines(1, 40, named, Some(2), 0, 20), (28, 40));
        // a gap above pressed
        assert_eq!(shown_lines(1, 40, named, Some(2), 20, 0), (8, 32));
        // never past the file's first line
        assert_eq!(shown_lines(1, 40, named, Some(2), 100, 0), (1, 32));
    }
}
