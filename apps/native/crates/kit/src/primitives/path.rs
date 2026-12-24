//! `primitives/Path`: a path, shortened where its room is narrow by whole folders from its start, never by part of a
//! name: "…/tests/coordinatorTools.test.ts".

use std::{cell::Cell, ops::Range, rc::Rc};

use gpui_kit::{
    App, ElementId, FontWeight, HighlightStyle, Hsla, IntoElement, ParentElement, RenderOnce,
    SharedString, StyleRefinement, Styled, StyledText, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};

use crate::{
    code::short_path::{ellipsis_of, folders_to_drop, parts_of},
    css::El,
};

/// A path, shortened where its room is narrow by whole folders from its start, never by part of a name:
/// "…/tests/coordinatorTools.test.ts". It measures its folders in the type it inherits, so it holds for any font, and
/// its room as it was laid out, so it holds as the room is resized. Give it the room by where you put it (a flex item
/// with the rest fixed, a column); it asks for what the whole path needs. Where even its end doesn't fit, the end of
/// the name gives way to "…", as the last thing to.
///
/// The web keeps the folders that gave way in the page, out of sight, so a screen reader and a copy have the whole
/// path: a part that names itself by a path gives the whole path as its name ([`Path::whole`]).
#[derive(IntoElement)]
pub struct Path {
    id: ElementId,
    path: SharedString,
    /// The folders in front's ink, where it isn't the line's.
    dir: Option<Hsla>,
    /// The end's ink, where it isn't the line's.
    name: Option<Hsla>,
    /// The end's weight, where it isn't the line's.
    name_weight: Option<FontWeight>,
    /// Where it says how many folders gave way.
    told: Option<Rc<Cell<usize>>>,
    /// Shows the whole path on hover; on by default.
    hover: bool,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Path {
    /// Folders and a file, "packages/runtime/src/Coordinator.ts"; or a folder, with its slash or not. Windows paths
    /// too.
    pub fn new(id: impl Into<ElementId>, path: impl Into<SharedString>) -> Path {
        Path {
            id: id.into(),
            path: path.into(),
            dir: None,
            name: None,
            name_weight: None,
            told: None,
            hover: true,
            style: StyleRefinement::default(),
        }
    }

    /// Tells `out` how many folders gave way each time it is drawn, for a part that names itself by the path as the
    /// web does ([`spoken_path`]); the window is drawn again when that changes.
    pub fn telling(mut self, out: Rc<Cell<usize>>) -> Path {
        self.told = Some(out);
        self
    }

    /// Whether the whole path shows on hover: not where what holds it says it already.
    pub fn hover(mut self, hover: bool) -> Path {
        self.hover = hover;
        self
    }

    /// The folders in front, in this ink (`dirClassName`).
    pub fn dir_color(mut self, ink: Hsla) -> Path {
        self.dir = Some(ink);
        self
    }

    /// What the path ends with, in this ink (`nameClassName`).
    pub fn name_color(mut self, ink: Hsla) -> Path {
        self.name = Some(ink);
        self
    }

    /// What the path ends with, in this weight.
    pub fn name_weight(mut self, weight: FontWeight) -> Path {
        self.name_weight = Some(weight);
        self
    }

    /// The whole path, as a part that holds it names itself.
    pub fn whole(&self) -> &SharedString {
        &self.path
    }
}

impl Styled for Path {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a path shows in a room: its "…/" where folders gave way, the folders that fit, then its end.
pub fn visible_path(path: &str, dropped: usize) -> String {
    let parts = parts_of(path);
    let out = dropped.min(parts.folders.len());
    let mut shown = String::new();
    if out > 0 {
        shown.push_str(&ellipsis_of(&parts.folders));
    }
    for folder in &parts.folders[out..] {
        shown.push_str(folder);
    }
    shown.push_str(&parts.end);
    shown
}

/// The path as a part that holds it is named by it on the web: whole, with a space after each folder that gave way,
/// as Chromium reads a name's parts that are out of the flow (`.out` is placed absolutely) apart from those around
/// them: "~/ Projects/ northwind/services/payments". `out` is how many gave way, as [`Path::telling`] tells it.
pub fn spoken_path(path: &str, out: usize) -> String {
    spoken(path, out)
}

/// [`spoken_path`], given how many folders gave way.
fn spoken(path: &str, dropped: usize) -> String {
    let parts = parts_of(path);
    let out = dropped.min(parts.folders.len());
    let mut said = String::new();
    for folder in &parts.folders[..out] {
        said.push_str(folder);
        said.push(' ');
    }
    for folder in &parts.folders[out..] {
        said.push_str(folder);
    }
    said.push_str(&parts.end);
    said
}

impl RenderOnce for Path {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let parts = parts_of(&self.path);
        let mark = ellipsis_of(&parts.folders);
        // Each piece as the type it inherits draws it.
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let set = |text: &str, weight: Option<FontWeight>| -> f32 {
            if text.is_empty() {
                return 0.;
            }
            let text = SharedString::from(text.to_owned());
            let mut run = style.to_run(text.len());
            run.font.weight = weight.unwrap_or(run.font.weight);
            f32::from(
                window
                    .text_system()
                    .layout_line(text, size, &[run], None)
                    .width,
            )
        };
        let width = |text: &str| set(text, None);
        let folders: Vec<f32> = parts.folders.iter().map(|folder| width(folder)).collect();
        let end = set(&parts.end, self.name_weight);
        let ellipsis = width(&mark);
        // The hidden copy holds its mark too, as the web's does, so the room it asks for has the mark's width in it.
        let whole = ellipsis + end + folders.iter().sum::<f32>();

        // The room as it was last laid out: shortened again on the next frame where it changed, as an observer of its
        // size would.
        let room = window
            .use_keyed_state((self.id.clone(), "room"), cx, |_, _| {
                Rc::new(Cell::new(None::<f32>))
            })
            .read(cx)
            .clone();
        let dropped = match room.get() {
            Some(room) if !parts.folders.is_empty() => {
                folders_to_drop(&folders, end, ellipsis, room)
            }
            _ => 0,
        };
        let out = dropped.min(parts.folders.len());
        // How many gave way, told to whoever names itself by the path ([`spoken_path`]).
        if let Some(told) = &self.told
            && told.replace(out) != out
        {
            window.refresh();
        }

        // The words shown, with the folders' and the end's inks where they're given.
        let mut text = String::new();
        let mut front: Range<usize> = 0..0;
        if out > 0 {
            text.push_str(&mark);
        }
        for folder in &parts.folders[out..] {
            text.push_str(folder);
        }
        front.end = text.len();
        text.push_str(&parts.end);
        let mut highlights = Vec::new();
        if let Some(dir) = self.dir.filter(|_| !front.is_empty()) {
            highlights.push((front.clone(), HighlightStyle::color(dir)));
        }
        if self.name.is_some() || self.name_weight.is_some() {
            let name = HighlightStyle {
                color: self.name,
                font_weight: self.name_weight,
                ..HighlightStyle::default()
            };
            highlights.push((front.end..text.len(), name));
        }
        let whole_text = crate::observe::whole_text(self.path.clone());
        let words = StyledText::new(SharedString::from(text)).with_highlights(highlights);

        let mut path = El::new()
            .tag("span")
            .id(self.id)
            .style("display", "block")
            .style("position", "relative")
            .style("min-width", "0")
            .style("overflow", "hidden")
            .style("white-space", "nowrap")
            .refine(&self.style);
        // The whole path on hover.
        if self.hover {
            path = path.attr("title", self.path);
        }
        path.element(
            canvas(
                move |bounds, window, _| {
                    let now = f32::from(bounds.size.width);
                    let was = room.replace(Some(now));
                    if was != Some(now) {
                        crate::css::measured_anew(was, now, window);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .element(
            div()
                .min_w(px(0.))
                .overflow_hidden()
                .text_ellipsis()
                .child(words),
        )
        // Cut, it is whole on the web's page all the same: a test that reads the page's text finds it.
        .map(|path| whole_text.into_iter().fold(path, El::element))
        // Whole, after it and not seen: the room the path asks for stays the same as it shortens. Its mark is in it,
        // as the web's hidden copy holds its "…/" beside every folder and its end.
        .element(div().h(px(0.)).w(px(whole)).max_w_full())
    }
}

#[cfg(test)]
mod tests {
    use super::{spoken, visible_path as shown};

    #[test]
    fn it_is_said_whole_with_a_space_after_each_folder_out_of_sight() {
        let path = "~/Projects/northwind/platform/services/payments-service";
        assert_eq!(spoken(path, 0), path);
        assert_eq!(
            spoken(path, 3),
            "~/ Projects/ northwind/ platform/services/payments-service"
        );
        assert_eq!(
            spoken(path, 9),
            "~/ Projects/ northwind/ platform/ services/ payments-service"
        );
    }

    #[test]
    fn it_shows_the_folders_that_fit_after_its_mark() {
        let path = "packages/runtime/tests/coordinatorTools.test.ts";
        assert_eq!(shown(path, 0), path);
        assert_eq!(shown(path, 2), "…/tests/coordinatorTools.test.ts");
        assert_eq!(shown(path, 9), "…/coordinatorTools.test.ts");
        assert_eq!(
            shown("C:\\Users\\alice\\project\\packages\\ui", 4),
            "…\\packages\\ui"
        );
        assert_eq!(shown("packages/runtime/src", 1), "…/runtime/src");
    }
}
