//! `primitives/Path`: a path, shortened where its room is narrow by whole folders from its start, never by part of a
//! name: "…/tests/coordinatorTools.test.ts".

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    App, ElementId, FontWeight, Hsla, IntoElement, Refineable as _, RenderOnce, Rgba, SharedString,
    StyleRefinement, Styled, Window, canvas_again,
};

use crate::{
    code::short_path::{ellipsis_of, folders_to_drop, parts_of},
    css::{El, Module, el},
};

static STYLES: Module = Module::new("primitives/Path/Path.module.css");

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
#[cfg(test)]
fn visible_path(path: &str, dropped: usize) -> String {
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
        // Each piece as it is drawn: in the type it inherits, under what is set on the path itself (a `className`'s
        // font), which isn't the window's yet.
        let mut style = window.text_style();
        style.refine(&self.style.text);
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

        // The room as it was last laid out: shortened again on the next frame where it changed, as an observer of its
        // size would.
        // One drawn before starts with the room it had.
        let kept = crate::css::Room::of((self.id.clone(), "room"), window);
        let was = kept.was(cx).map(|(width, _)| width);
        let room = window
            .use_keyed_state((self.id.clone(), "room"), cx, |_, _| {
                Rc::new(Cell::new(was))
            })
            .read(cx)
            .clone();
        let drops = move |room: Option<f32>| match room {
            Some(room) if !folders.is_empty() => folders_to_drop(&folders, end, ellipsis, room),
            _ => 0,
        };
        let dropped = drops(room.get());
        let out = dropped.min(parts.folders.len());
        // How many gave way, told to whoever names itself by the path ([`spoken_path`]).
        if let Some(told) = &self.told
            && told.replace(out) != out
        {
            window.refresh();
        }

        // The folders' and the end's inks and weight, where they're given (`dirClassName`, `nameClassName`).
        let dir = self.dir;
        let (name, weight) = (self.name, self.name_weight);
        let in_dir = move |span: El| match dir {
            Some(ink) => span.style("color", css_colour(ink)),
            None => span,
        };
        let in_name = move |span: El| {
            let span = match name {
                Some(ink) => span.style("color", css_colour(ink)),
                None => span,
            };
            match weight {
                Some(weight) => span.style("font-weight", weight.0.to_string()),
                None => span,
            }
        };
        let span = || El::new().tag("span");

        let mut shown = el(&STYLES, "shown").tag("span").style("display", "block");
        if out > 0 {
            shown = shown.child(
                in_dir(span())
                    .attr("aria-hidden", "true")
                    .text(mark.clone()),
            );
        }
        if out == 0 && dir.is_none() && name.is_none() && weight.is_none() {
            shown = shown.child(span().text(self.path.clone()));
        } else {
            for (at, folder) in parts.folders.iter().enumerate() {
                let mut one = in_dir(span());
                if at < out {
                    // Out of sight and in the page. Not drawn at all here: placed absolutely, as the web's is, it
                    // would break the line its neighbours share. What says the path says it whole ([`spoken_path`]).
                    one = one
                        .class(&STYLES, "out")
                        .attr("data-out", "")
                        .style("display", "none");
                }
                shown = shown.child(one.text(folder.clone()));
            }
            shown = shown.child(in_name(span()).text(parts.end.clone()));
        }

        // Whole, after it and not seen: the room the path asks for stays the same as it shortens.
        let mut whole = el(&STYLES, "whole")
            .tag("span")
            .attr("aria-hidden", "true")
            .style("display", "block")
            // The web's is clipped to no height; words clipped so are still among those GPUI says it painted.
            .style("visibility", "hidden")
            .child(in_dir(span()).attr("data-text", mark));
        for folder in &parts.folders {
            whole = whole.child(in_dir(span()).attr("data-text", folder.clone()));
        }
        whole = whole.child(in_name(span()).attr("data-text", parts.end.clone()));

        let mut path = el(&STYLES, "path")
            .tag("span")
            .id(self.id)
            .style("position", "relative")
            // The web's is a grid, both copies in one cell. Blocks lay them out the same, the hidden one having no
            // height, where a grid's row of a box that hides what overflows it is squashed away in a capped list.
            .style("display", "block")
            .refine(&self.style)
            .child(shown)
            .child(whole);
        // Cut, it is whole on the web's page all the same, its folders out of sight there: a test that reads the page's text
        // finds it.
        if out > 0 {
            path =
                (crate::observe::whole_text(self.path.clone()).into_iter()).fold(path, El::element);
        }
        // The whole path on hover.
        if self.hover {
            path = path.attr("title", self.path);
        }
        path.element(
            canvas_again(
                move |bounds, window, cx| {
                    let now = f32::from(bounds.size.width);
                    let was = room.replace(Some(now));
                    if was != Some(now) {
                        kept.tell((now, 0.), cx);
                        // As many give way in it: it is as it was drawn.
                        if drops(Some(now)) != dropped {
                            crate::css::measured_anew(was, now, window);
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

/// A colour as a style attribute writes it.
fn css_colour(colour: Hsla) -> String {
    let Rgba { r, g, b, a } = colour.into();
    format!(
        "rgba({}, {}, {}, {a})",
        (r * 255.).round(),
        (g * 255.).round(),
        (b * 255.).round()
    )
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

    #[cfg(feature = "test-support")]
    #[test]
    fn in_a_smaller_type_of_its_own_and_as_wide_as_it_asks_for_it_is_whole_and_named_so() {
        use std::{cell::Cell, rc::Rc};

        use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div, px};

        use crate::harness::{app, frame, open};

        let path = "~/Projects/kestrel";
        let out = Rc::new(Cell::new(usize::MAX));
        let told = out.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            div()
                .flex()
                .items_start()
                .child(
                    super::Path::new("path", path)
                        .telling(told.clone())
                        .text_size(px(9.)),
                )
                .into_any_element()
        });
        frame(cx);
        frame(cx);
        assert_eq!(out.get(), 0);
        assert_eq!(super::spoken_path(path, out.get()), path);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn narrow_it_is_drawn_as_the_web_s_spans_with_the_folders_that_gave_way_out_of_sight() {
        use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div, px};

        use crate::harness::{app, frame, open};

        let path = "packages/runtime/tests/coordinatorTools.test.ts";
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(240.))
                .child(super::Path::new("path", path))
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        // Its room is read as it is laid out, and it is shortened in the frame after.
        frame(cx);
        frame(cx);
        let (dom, painted, whole) = cx.update(|window, _| {
            let lines = crate::observe::painted_text(window);
            let painted: Vec<String> = lines.iter().map(|line| line.text.to_string()).collect();
            let whole: Vec<_> = lines.iter().map(crate::observe::whole_of).collect();
            (crate::observe::dom(window), painted, whole)
        });
        let root = dom
            .iter()
            .position(|one| one.attrs.iter().any(|(name, _)| name == "title"))
            .expect("the path, titled");
        let shown = dom
            .iter()
            .position(|one| one.parent == Some(root) && one.classes.iter().any(|c| c == "shown"))
            .expect("what is shown");
        let spans = &dom[shown].spans;
        let is_out =
            |span: &&crate::observe::DomSpan| span.attrs.iter().any(|(name, _)| name == "data-out");
        let out = spans.iter().filter(is_out).count();
        assert!(out > 0, "nothing gave way");
        let seen: String = spans
            .iter()
            .filter(|span| !is_out(span))
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(seen, super::visible_path(path, out));
        assert_eq!(painted, [seen]);
        assert_eq!(whole, [Some(path.to_owned())]);
    }
}
