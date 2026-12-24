//! `primitives/FileChanges`: the files a change touched: each path with its directory quieter, the lines added and
//! removed, and a bar for how big its change is against the largest, split by how much of it is addition. Green only
//! for additions, red only for deletions. With [`FileChanges::on_open`], each file is a button to its diff.

use std::rc::Rc;

use gpui_kit::{
    App, Bounds, Corners, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Pixels, Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, canvas, div, fill, prelude::FluentBuilder as _, px, relative,
    size,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::{FOCUS_OFFSET, eased, edge, focus_ring},
    fonts::Family,
    forced::{self, Kind},
    observe::Observe as _,
    primitives::{Path, pressable::Pressable},
    text::{Typed as _, inline::Inline},
    theme::colour,
};

/// A file a change touched, and its lines added and removed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChangedFile {
    pub path: SharedString,
    pub add: u32,
    pub del: u32,
}

type OpenHandler = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// The files a change touched, each a row: its path, its delta and a bar for its size.
/// The window's own words for a file's button, given its path.
type OpenWords = Rc<dyn Fn(&str) -> String>;

#[derive(IntoElement)]
pub struct FileChanges {
    id: ElementId,
    files: Vec<ChangedFile>,
    most: Option<u32>,
    on_open: Option<OpenHandler>,
    open_words: Option<OpenWords>,
    style: StyleRefinement,
}

impl FileChanges {
    pub fn new(id: impl Into<ElementId>, files: Vec<ChangedFile>) -> FileChanges {
        FileChanges {
            id: id.into(),
            files,
            most: None,
            on_open: None,
            open_words: None,
            style: StyleRefinement::default(),
        }
    }

    /// The largest change the bars measure against; by default the largest here. Give it to keep several lists on
    /// one scale.
    pub fn most(mut self, most: u32) -> FileChanges {
        self.most = Some(most);
        self
    }

    /// Each file a button that opens its diff.
    pub fn on_open(
        mut self,
        on_open: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> FileChanges {
        self.on_open = Some(Rc::new(on_open));
        self
    }

    /// The window's own words for a file's button (`text.open`), given its path: a list under a folder's heading
    /// names each by its whole path.
    pub fn open_words(mut self, words: impl Fn(&str) -> String + 'static) -> FileChanges {
        self.open_words = Some(Rc::new(words));
        self
    }
}

impl Styled for FileChanges {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How long each bar is against the largest, and how much of it is addition.
pub fn bar_of(file: &ChangedFile, scale: u32) -> (f32, f32) {
    let lines = file.add + file.del;
    (
        lines as f32 / scale as f32,
        file.add as f32 / lines.max(1) as f32,
    )
}

impl RenderOnce for FileChanges {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let words = &althar_words::words().kit.primitives.file_changes;
        let scale = self
            .files
            .iter()
            .map(|file| file.add + file.del)
            .chain([1, self.most.unwrap_or(0)])
            .max()
            .unwrap_or(1);
        let mut list = div()
            .id(self.id.clone())
            .role(Role::List)
            .mx(px(-8.))
            .flex()
            .flex_col();
        list.style().refine(&self.style);

        let rows = self.files.iter().enumerate().map(|(index, file)| {
            let row_id = ElementId::from((self.id.clone(), file.path.clone()));
            let (share, added) = bar_of(file, scale);
            let inner = |row: gpui_kit::Stateful<gpui_kit::Div>| {
                row.flex()
                    .items_center()
                    .gap(px(12.))
                    .w_full()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .child(
                        // Narrow, whole folders give way before its name, from the left: …/unit/middleware.test.js.
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .family(Family::Mono)
                            .text_size(px(12.))
                            .line_height(relative(1.3))
                            .child(
                                Path::new((row_id.clone(), "path"), file.path.clone())
                                    .dir_color(colour(theme.t_3))
                                    .name_color(colour(theme.t_1)),
                            ),
                    )
                    .child(Delta::new().added(file.add).removed(file.del))
                    .child(Bar { share, added })
            };
            let row = match &self.on_open {
                None => inner(div().id((row_id.clone(), "file"))).into_any_element(),
                Some(on_open) => {
                    let forced = match index {
                        0 => forced::take(Kind::new("button")),
                        _ => forced::Forced::NONE,
                    };
                    let (on_open, path) = (on_open.clone(), file.path.clone());
                    let (button, pointer) = Pressable {
                        on_click: Some(Rc::new(move |_, window, cx| {
                            on_open(path.clone(), window, cx)
                        })),
                        ..Pressable::new(
                            (row_id.clone(), "file").into(),
                            match &self.open_words {
                                Some(open) => open(&file.path).into(),
                                None => words.open(&file.path).into(),
                            },
                            forced,
                        )
                    }
                    .build(window, cx);
                    let wash = eased(
                        (row_id.clone(), "wash"),
                        match pointer.hovered {
                            true => colour(theme.hover_paper),
                            false => colour(theme.hover_paper).opacity(0.),
                        },
                        window,
                        cx,
                    );
                    // Its wash, as the motion capture reads a background the CSS engine paints.
                    crate::observe::say(crate::observe::Said {
                        background: Some(wash),
                        ..Default::default()
                    });
                    inner(button)
                        .relative()
                        .bg(wash)
                        .when(pointer.focus_visible, |button| {
                            button.child(focus_ring(6., FOCUS_OFFSET, cx))
                        })
                        .observe()
                        .into_any_element()
                }
            };
            div()
                .id(row_id.clone())
                .role(Role::ListItem)
                .child(row)
                .observe()
        });
        list.children(rows.collect::<Vec<_>>()).observe()
    }
}

/// How much of a pill `whole` wide from `left` is green: the gradient is sized to the pill as it is painted, on whole
/// device pixels, and its hard stop takes each pixel by where its middle is.
fn green_of(left: Pixels, whole: Pixels, added: f32, scale: f32) -> Pixels {
    let near = (f32::from(left) * scale).round();
    let far = (f32::from(left + whole) * scale).round();
    let green = ((far - near) * added).round();
    px((near + green) / scale) - left
}

/// `.bar`: 56 wide, the file's change against the largest, green for its additions and red for the rest.
#[derive(IntoElement)]
struct Bar {
    share: f32,
    added: f32,
}

impl RenderOnce for Bar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let (ok, danger) = (colour(theme.ok), colour(theme.danger));
        let (share, added) = (self.share, self.added);
        div()
            .flex_none()
            .w(px(56.))
            .h(px(5.))
            .rounded(px(99.))
            .bg(colour(theme.n_3))
            .shadow(vec![edge(1., colour(theme.line))])
            .overflow_hidden()
            .child(
                // `linear-gradient(to right, var(--ok) calc(var(--a) * 100%), var(--danger) 0)` on a pill of `--w`: a
                // hard stop, so the pill in red with its green start over it.
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let whole = bounds.size.width * share;
                        if whole <= px(0.) {
                            return;
                        }
                        let radius = bounds.size.height / 2.;
                        let pill = Bounds::new(bounds.origin, size(whole, bounds.size.height));
                        let green = green_of(bounds.origin.x, whole, added, window.scale_factor());
                        window.paint_quad(fill(pill, danger).corner_radii(radius));
                        if green > px(0.) {
                            let end = match green < whole {
                                true => px(0.),
                                false => radius,
                            };
                            window.paint_quad(
                                fill(
                                    Bounds::new(pill.origin, size(green, bounds.size.height)),
                                    ok,
                                )
                                .corner_radii(Corners {
                                    top_left: radius,
                                    bottom_left: radius,
                                    top_right: end,
                                    bottom_right: end,
                                }),
                            );
                        }
                    },
                )
                .size_full(),
            )
    }
}

/// Lines added and removed, each shown when given. Green only for additions, red only for deletions.
#[derive(IntoElement, Default)]
pub struct Delta {
    add: Option<u32>,
    del: Option<u32>,
}

impl Delta {
    pub fn new() -> Delta {
        Delta::default()
    }

    pub fn added(mut self, add: u32) -> Delta {
        self.add = Some(add);
        self
    }

    pub fn removed(mut self, del: u32) -> Delta {
        self.del = Some(del);
        self
    }
}

impl RenderOnce for Delta {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let ink = |count: u32, colour_of: althar_tokens::Rgba| match count {
            0 => colour(theme.t_3),
            _ => colour(colour_of),
        };
        div()
            .flex()
            .flex_none()
            .gap(px(6.))
            .family(Family::Mono)
            .text_size(px(11.))
            .line_height(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .when_some(self.add, |delta, add| {
                delta.child(
                    div()
                        .text_color(ink(add, theme.ok_ink))
                        // Two texts, as React makes of `+{add}`, each as wide as its own advance rounded up.
                        .child(Inline::new().text("+").text(add.to_string())),
                )
            })
            .when_some(self.del, |delta, del| {
                delta.child(
                    div()
                        .text_color(ink(del, theme.danger))
                        .child(Inline::new().text("−").text(del.to_string())),
                )
            })
    }
}

/// GitHub's five squares: how much of the change is addition.
#[derive(IntoElement)]
pub struct DiffStat {
    add: u32,
    del: u32,
}

impl DiffStat {
    pub fn new(add: u32, del: u32) -> DiffStat {
        DiffStat { add, del }
    }

    /// How many of the five are green.
    pub fn green(&self) -> usize {
        match self.add + self.del {
            0 => 0,
            lines => (self.add as f32 / lines as f32 * 5.).round() as usize,
        }
    }
}

impl RenderOnce for DiffStat {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let green = self.green();
        div()
            .flex()
            .flex_none()
            .gap(px(2.))
            .children((0..5).map(|index| {
                div()
                    .size(px(8.))
                    .rounded(px(2.))
                    .bg(colour(match index < green {
                        true => theme.ok,
                        false => theme.danger,
                    }))
            }))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{ChangedFile, DiffStat, bar_of, green_of};

    /// A file's button says its window's own words where it gives them (`text.open`): its whole path, under a folder.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_files_button_says_the_windows_own_words() {
        use gpui_kit::{IntoElement, Role};

        use super::FileChanges;
        use crate::primitives::harness::{app, nodes, open};
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            FileChanges::new(
                "files",
                vec![ChangedFile {
                    path: "create.ts".into(),
                    add: 3,
                    del: 1,
                }],
            )
            .on_open(|_, _, _| {})
            .open_words(|path| format!("Open src/refunds/{path}"))
            .into_any_element()
        });
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::Button
            && node.node.label() == Some("Open src/refunds/create.ts")));
    }

    #[test]
    fn a_bar_is_green_to_the_pixel_its_painted_pill_is_split_at() {
        // Four fifths of a pill 6.83 wide, painted 7 wide: green over 6 of its pixels, not 5.
        assert_eq!(green_of(px(638.), px(6.83), 0.8, 1.), px(6.));
        assert_eq!(green_of(px(638.), px(6.83), 0.8, 2.), px(5.5));
        assert_eq!(green_of(px(638.), px(20.), 0.5, 1.), px(10.));
        assert_eq!(green_of(px(638.), px(20.), 0., 1.), px(0.));
    }

    #[test]
    fn a_bar_is_its_change_against_the_largest_and_split_by_its_additions() {
        let file = ChangedFile {
            path: "src/auth/session.ts".into(),
            add: 30,
            del: 10,
        };
        assert_eq!(bar_of(&file, 80), (0.5, 0.75));
        let none = ChangedFile {
            path: "README.md".into(),
            add: 0,
            del: 0,
        };
        assert_eq!(bar_of(&none, 1), (0., 0.));
    }

    #[test]
    fn the_squares_say_how_much_is_addition() {
        assert_eq!(DiffStat::new(140, 34).green(), 4);
        assert_eq!(DiffStat::new(0, 0).green(), 0);
        assert_eq!(DiffStat::new(1, 0).green(), 5);
    }
}
