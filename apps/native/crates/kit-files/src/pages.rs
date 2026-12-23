//! `files/Pages/PagesView` and `PageView`: a document as a column of pages, zoomed and searched, each page white
//! paper of its size with its words on it; a slide's notes under it.

use std::{cell::RefCell, rc::Rc, time::Duration};

use althar_kit::{
    css::{El, Module, el},
    foundations::{IconName, picture::Picture},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, Role,
    StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div,
};

use crate::{
    bar::{Find, Finding, Viewed, Zoom},
    field,
    readers::{Match, PageLink, PageSize, Pages},
};

static STYLES: Module = Module::new("files/Pages/Pages.module.css");

/// Where the person is in a document, kept while a newer version of it opens.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// The page at the top of the screen, and how far down it.
    pub page: usize,
    pub down: f32,
    /// How it is zoomed; `None` fits the width.
    pub zoom: Option<f32>,
}

impl Default for Place {
    fn default() -> Place {
        Place {
            page: 0,
            down: -1.,
            zoom: None,
        }
    }
}

const GAP: f32 = 14.;
const EDGE: f32 = 20.;
/// A page is never drawn larger than this to fit the width: a slide in a wide panel is no poster.
const FITS: f32 = 1.6;
/// Liberation Sans's ascent over its ascent and descent (1854 and 434 of its units).
const EM_ASCENT: f32 = 1854. / (1854. + 434.);
/// What three lines of a slide's notes take, and the gap over them.
const NOTES: f32 = 62.;
/// How long typing must rest before the pages are searched.
const SEARCH_PAUSE: Duration = Duration::from_millis(160);

/// Where each page starts, at a zoom, and where the last one ends.
pub fn starts_of(sizes: &[PageSize], scale: f32) -> (Vec<f32>, f32) {
    let mut starts = Vec::new();
    let mut at = EDGE;
    for size in sizes {
        starts.push(at);
        at += size.height * scale + GAP + if size.notes.is_some() { NOTES } else { 0. };
    }
    (starts, at - GAP + EDGE)
}

/// The scale a document is drawn at by default: its widest page in the room there is.
pub fn fit_of(sizes: &[PageSize], room: f32) -> f32 {
    let widest = sizes.iter().fold(1_f32, |most, size| most.max(size.width));
    if room == 0. {
        1.
    } else {
        FITS.min(0.1_f32.max((room - 2. * EDGE) / widest))
    }
}

/// What the view keeps across frames.
#[derive(Default)]
struct Kept {
    finding: bool,
    words: String,
    at: usize,
    /// The words last searched for, `SEARCH_PAUSE` after they stopped changing; what is found stands until then.
    searched: String,
    /// The words the pause is under way for, and it: dropped, it is given up.
    awaited: String,
    pause: Option<Task<()>>,
}

pub type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// A document as a column of pages.
pub struct PagesView {
    pub id: ElementId,
    pub pages: Rc<Pages>,
    /// Kept by the viewer, so it outlives one document opening in the place of another.
    pub place: Rc<RefCell<Place>>,
    pub on_link: OnLink,
}

/// A page painted: white paper with its words on it, as a canvas the web draws them on; the words over it, in
/// the layer, are what is selected, searched and read out.
fn paint(pages: &Pages, index: usize, size: &PageSize, scale: f32) -> String {
    let (width, height) = (size.width * scale, size.height * scale);
    let mut svg =
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\">");
    for span in &pages.text[index] {
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"Liberation Sans, Arial, sans-serif\" font-size=\"{}\" font-weight=\"{}\" fill=\"#26231f\">{}</text>",
            span.left * width,
            // `textBaseline = 'top'`, the em box's top: the font's ascent's share of it above the baseline.
            span.top * height + span.size * width * EM_ASCENT,
            span.size * width,
            if span.size > 0.03 { 600 } else { 400 },
            span.text.replace('&', "&amp;").replace('<', "&lt;")
        ));
    }
    svg.push_str("</svg>");
    svg
}

#[allow(clippy::too_many_arguments)]
fn page_el(
    id: &ElementId,
    index: usize,
    size: &PageSize,
    scale: f32,
    top: f32,
    pages: &Pages,
    matches: &[Match],
    chosen: Option<&Match>,
    on_link: &OnLink,
) -> El {
    let t = &words().kit.files.file_viewer;
    let width = size.width * scale;
    let label = format!(
        "{} {}",
        if size.hidden { t.slide_hidden } else { t.page },
        index + 1
    );
    let mut layer = el(&STYLES, "layer");
    for (at, span) in pages.text[index].iter().enumerate() {
        let marks: Vec<&Match> = matches
            .iter()
            .filter(|one| one.page == index && one.span == at)
            .collect();
        let mut one = El::new()
            .tag(if span.link.is_some() { "a" } else { "span" })
            .style("left", format!("{}%", span.left * 100.))
            .style("top", format!("{}%", span.top * 100.))
            .style("font-size", format!("{}px", span.size * width));
        // Its words, in the pieces the marks of a search cut them into.
        let text = &span.text;
        let mut from = 0;
        let mut pieces: Vec<(String, Option<bool>)> = Vec::new();
        for mark in &marks {
            if mark.from > from {
                pieces.push((text[from..mark.from].to_owned(), None));
            }
            pieces.push((
                text[mark.from..mark.to].to_owned(),
                Some(chosen == Some(*mark)),
            ));
            from = mark.to;
        }
        if from < text.len() || pieces.is_empty() {
            pieces.push((text[from..].to_owned(), None));
        }
        let plain = pieces.len() == 1;
        for (piece, marked) in pieces {
            match marked {
                None if plain => one = one.text(piece),
                None => {
                    one = one.child(
                        El::new()
                            .tag("span")
                            .style("position", "static")
                            .text(piece),
                    )
                }
                Some(at_it) => {
                    one = one.child(
                        El::new()
                            .tag("span")
                            .style("position", "static")
                            .style(
                                "background",
                                if at_it {
                                    "rgba(255, 138, 20, 0.62)"
                                } else {
                                    "rgba(255, 196, 46, 0.42)"
                                },
                            )
                            .text(piece),
                    )
                }
            }
        }
        if let Some(link) = &span.link {
            let (name, url) = (
                span.text.clone(),
                match link {
                    PageLink::External(url) => url.clone(),
                    PageLink::Bookmark(bookmark) => format!("#{bookmark}"),
                },
            );
            let on_link = on_link.clone();
            one = one
                .on(div()
                    .id((id.clone(), format!("link {index} {at}")))
                    .role(Role::Link)
                    .tab_index(0)
                    .aria_label(name)
                    .aria_description(url.clone())
                    .on_click(move |_, window, cx| on_link(&url, window, cx)))
                .observed();
        }
        layer = layer.child(one);
    }
    let mut page = el(&STYLES, "page")
        .tag("section")
        .on(div()
            .id((id.clone(), format!("page {index}")))
            .role(Role::Region)
            .aria_label(label))
        .observed()
        .style("top", format!("{top}px"))
        .style("width", format!("{width}px"))
        .style("height", format!("{}px", size.height * scale))
        .style("--page-width", format!("{width}px"));
    if let Some(background) = &size.background {
        page = page.style("background", background.clone());
    }
    page.child(el(&STYLES, "paper").element(Picture::new(paint(pages, index, size, scale))))
        .child(layer)
}

/// Searches for the words typed once they have rested [`SEARCH_PAUSE`].
fn search_later(kept: &Entity<Kept>, window: &mut Window, cx: &mut App) {
    let (words, awaited) = {
        let kept = kept.read(cx);
        (kept.words.clone(), kept.awaited.clone())
    };
    if words == awaited {
        return;
    }
    let pause = (!words.trim().is_empty()).then(|| {
        let kept = kept.downgrade();
        let timer = cx.background_executor().timer(SEARCH_PAUSE);
        let words = words.clone();
        window.spawn(cx, async move |cx| {
            timer.await;
            let _ = cx.update(|window, cx| {
                let _ = kept.update(cx, |kept, _| kept.searched = words);
                window.refresh();
            });
        })
    });
    kept.update(cx, |kept, _| {
        kept.awaited = words;
        kept.pause = pause;
    });
}

impl PagesView {
    pub fn view(self, window: &mut Window, cx: &mut App) -> Viewed {
        let t = &words().kit.files.file_viewer;
        let id = self.id.clone();
        let room: Entity<(f32, f32)> =
            window.use_keyed_state((id.clone(), "room"), cx, |_, _| (0., 0.));
        let kept: Entity<Kept> =
            window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        let (room_width, room_height) = *room.read(cx);
        let sizes = &self.pages.sizes;
        let place = self.place.borrow().clone();
        let fit = fit_of(sizes, room_width);
        let scale = place.zoom.unwrap_or(fit);
        let (starts, end) = starts_of(sizes, scale);
        let widest = sizes.iter().fold(1_f32, |most, size| most.max(size.width));
        search_later(&kept, window, cx);
        let (finding, words_typed, searched, at) = {
            let kept = kept.read(cx);
            (
                kept.finding,
                kept.words.clone(),
                kept.searched.clone(),
                kept.at,
            )
        };
        let matches = if finding && !words_typed.trim().is_empty() {
            self.pages.find(&searched)
        } else {
            Vec::new()
        };
        let chosen = matches.get(at).copied();
        let said = if words_typed.trim().is_empty() {
            Finding {
                words: words_typed.clone(),
                ..Finding::default()
            }
        } else {
            Finding {
                words: words_typed.clone(),
                at,
                count: matches.len(),
                looking: false,
                more: false,
            }
        };

        // The bar: which page, how large, and find.
        let current = place.page.min(sizes.len().saturating_sub(1));
        let number = el(&STYLES, "number")
            .tag("span")
            .child(field::line(
                El::new().tag("input"),
                (id.clone(), "number"),
                &(current + 1).to_string(),
                "",
                t.page,
                field::Line {
                    centred: true,
                    ..field::Line::default()
                },
                window,
                cx,
            ))
            .text(t.of(sizes.len() as f64));
        let zoom = {
            let (place_a, place_b) = (self.place.clone(), self.place.clone());
            Zoom::new((id.clone(), "zoom"), scale, move |to, window, _| {
                place_a.borrow_mut().zoom = Some(to);
                window.refresh();
            })
            .fit(place.zoom.is_none(), move |window, _| {
                place_b.borrow_mut().zoom = None;
                window.refresh();
            })
        };
        let find = {
            let (open, close, step, typed) =
                (kept.clone(), kept.clone(), kept.clone(), kept.clone());
            let count = matches.len();
            Find::new(
                (id.clone(), "find"),
                finding,
                said,
                move |window, cx| {
                    open.update(cx, |kept, _| kept.finding = true);
                    window.refresh();
                },
                move |by, window, cx| {
                    step.update(cx, |kept, _| {
                        if count > 0 {
                            kept.at = (kept.at as i32 + by + count as i32) as usize % count;
                        }
                    });
                    window.refresh();
                },
                move |window, cx| {
                    close.update(cx, |kept, _| kept.finding = false);
                    window.refresh();
                },
            )
            .on_words(move |words, window, cx| {
                typed.update(cx, |kept, _| {
                    kept.words = words.to_owned();
                    kept.at = 0;
                });
                window.refresh();
            })
        };

        let mut column = el(&STYLES, "column")
            .style("height", format!("{end}px"))
            .style("width", format!("{}px", widest * scale + 2. * EDGE));
        // Only those near the screen are drawn: from a screen over it to two under it.
        let page_at = |top: f32| starts.iter().rposition(|start| *start <= top).unwrap_or(0);
        let (first, last) = (page_at(-room_height), page_at(2. * room_height));
        if room_width > 0. {
            for (index, size) in sizes.iter().enumerate() {
                if index < first || index > last {
                    continue;
                }
                let top = starts[index];
                column = column.child(page_el(
                    &id,
                    index,
                    size,
                    scale,
                    top,
                    &self.pages,
                    &matches,
                    chosen.as_ref(),
                    &self.on_link,
                ));
                if let Some(notes) = &size.notes {
                    column = column.child(
                        el(&STYLES, "notes")
                            .tag("p")
                            // The browser's own margin on a paragraph, `1em 0`, which the module leaves.
                            .style("margin", "12px 0")
                            .style("top", format!("{}px", top + size.height * scale + 10.))
                            .style("width", format!("{}px", size.width * scale))
                            .attr("title", notes.clone())
                            .child(El::new().tag("b").text(t.notes))
                            .text(notes.clone()),
                    );
                }
            }
        }
        let measure = {
            let room = room.clone();
            canvas(
                move |bounds, _, cx| {
                    let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    if *room.read(cx) != size {
                        room.update(cx, |room, _| *room = size);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let body = el(&STYLES, "desk")
            .id((id.clone(), "desk"))
            .child(column)
            .element(measure)
            .into_any_element();
        Viewed {
            start: vec![number.into_any_element()],
            end: vec![zoom.into_any_element(), find.into_any_element()],
            body,
            tail: Vec::new(),
        }
    }
}

#[allow(dead_code)]
fn _icon() -> IconName {
    IconName::Search
}

#[allow(dead_code)]
fn _any(_: AnyElement) {}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{fit_of, starts_of};
    use crate::{
        bar::zoomed,
        file_viewer::{FileViewer, FileViewerProps},
        harness::{after, all, app, find, frame, keys, open, painted, press, room, says},
        readers::{PageSize, Pages, Readers, Reading, TextSpan, ViewedFile},
    };

    fn line(text: &str, top: f32) -> TextSpan {
        TextSpan {
            size: 0.02,
            ..TextSpan::new(text, top)
        }
    }

    fn pdf_of(
        pages: Pages,
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        let pages = Rc::new(pages);
        let readers = Readers {
            pdf: Rc::new(move |_, _| Reading::Ready(pages.clone())),
            ..Readers::default()
        };
        move |_, _| {
            room(
                FileViewer::new(
                    "viewer",
                    FileViewerProps {
                        file: Some(ViewedFile::new("a.pdf", "a.pdf")),
                        ..FileViewerProps::default()
                    },
                )
                .readers(readers.clone())
                .into_any_element(),
            )
        }
    }

    fn pages_of(count: usize) -> Pages {
        Pages {
            sizes: vec![PageSize::new(600., 800.); count],
            text: (0..count)
                .map(|at| vec![line(&format!("Words of page {}", at + 1), 0.1)])
                .collect(),
        }
    }

    fn regions(cx: &mut VisualTestContext) -> Vec<String> {
        all(cx, Role::Region)
            .iter()
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect()
    }

    #[test]
    fn draws_the_pages_near_the_screen_each_with_its_words_and_no_others() {
        let mut app = app();
        let cx = open(&mut app, pdf_of(pages_of(10)));
        let drawn = regions(cx);
        assert!(drawn.contains(&"Page 1".to_owned()) && drawn.contains(&"Page 2".to_owned()));
        assert!(!drawn.contains(&"Page 10".to_owned()));
        assert!(says(cx, "Words of page 1"));
        assert!(!says(cx, "Words of page 10"));
    }

    #[test]
    fn zooms_by_steps_and_back_to_the_width() {
        assert_eq!(zoomed(1., 1), 1.1);
        assert_eq!(zoomed(1., -1), 0.9);
        assert_eq!(zoomed(5., 1), 5.);
        assert_eq!(zoomed(0.25, -1), 0.25);
        let mut app = app();
        let cx = open(&mut app, pdf_of(pages_of(3)));
        // 640 wide, a page 600 wide with its edges: the width it fits.
        assert!(find(cx, Role::Button, "Fit the width, 100%").is_some());
        assert!(press(cx, Role::Button, "Zoom in"));
        assert!(find(cx, Role::Button, "Fit the width, 110%").is_some());
        assert!(press(cx, Role::Button, "Zoom out"));
        assert!(press(cx, Role::Button, "Zoom out"));
        assert!(find(cx, Role::Button, "Fit the width, 90%").is_some());
        assert!(press(cx, Role::Button, "Fit the width, 90%"));
        assert!(find(cx, Role::Button, "Fit the width, 100%").is_some());
    }

    #[test]
    fn fits_the_widest_page_in_the_room_and_never_draws_one_larger_than_a_poster() {
        let sizes = [PageSize::new(612., 792.), PageSize::new(720., 405.)];
        assert!((fit_of(&sizes, 719.) - 679. / 720.).abs() < 1e-4);
        assert_eq!(fit_of(&sizes, 5000.), 1.6);
        assert_eq!(fit_of(&sizes, 0.), 1.);
        let (starts, end) = starts_of(&sizes, 1.);
        assert_eq!(starts, [20., 20. + 792. + 14.]);
        assert_eq!(end, 20. + 792. + 14. + 405. + 20.);
    }

    #[test]
    fn says_a_slides_notes_under_it_and_which_is_hidden() {
        let mut pages = pages_of(2);
        pages.sizes[0].notes = Some("Start with the change.".into());
        pages.sizes[1].hidden = true;
        let mut app = app();
        let cx = open(&mut app, pdf_of(pages));
        assert!(says(cx, "Notes"));
        assert!(says(cx, "Start with the change."));
        assert!(
            regions(cx).contains(&"Hidden slide 2".to_owned()),
            "{:?}",
            regions(cx)
        );
    }

    #[test]
    fn opens_a_newer_version_where_the_person_was() {
        let version = Rc::new(RefCell::new("1".to_owned()));
        let mut readers = Readers::default();
        let pages = Rc::new(pages_of(3));
        readers.pdf = Rc::new(move |_, _| Reading::Ready(pages.clone()));
        let mut app = app();
        let shown = version.clone();
        let cx = open(&mut app, move |_, _| {
            room(
                FileViewer::new(
                    "viewer",
                    FileViewerProps {
                        file: Some(
                            ViewedFile::new("a.pdf", "a.pdf").version(shown.borrow().clone()),
                        ),
                        ..FileViewerProps::default()
                    },
                )
                .readers(readers.clone())
                .into_any_element(),
            )
        });
        assert!(press(cx, Role::Button, "Zoom in"));
        assert!(find(cx, Role::Button, "Fit the width, 110%").is_some());
        *version.borrow_mut() = "2".into();
        frame(cx);
        assert!(find(cx, Role::Button, "Fit the width, 110%").is_some());
    }

    fn pages_with_refunds() -> Pages {
        Pages {
            sizes: vec![PageSize::new(600., 800.); 2],
            text: vec![
                vec![line("Refund limits", 0.1), line("Each refund waits", 0.2)],
                vec![line("A refund is tried", 0.1), line("again and again", 0.2)],
            ],
        }
    }

    fn find_in(cx: &mut VisualTestContext, words: &str) {
        assert!(press(cx, Role::Button, "Find"));
        assert!(press(cx, Role::TextInput, "Find in this file"));
        cx.simulate_input(words);
        frame(cx);
        // Searched once the typing has rested.
        after(super::SEARCH_PAUSE, cx);
    }

    #[test]
    fn counts_what_it_finds_and_steps_both_ways_round() {
        let mut app = app();
        let cx = open(&mut app, pdf_of(pages_with_refunds()));
        find_in(cx, "refund");
        assert!(says(cx, "1 of 3"), "{:?}", painted(cx));
        assert!(press(cx, Role::Button, "Next match"));
        assert!(says(cx, "2 of 3"));
        assert!(press(cx, Role::Button, "Next match"));
        assert!(press(cx, Role::Button, "Next match"));
        assert!(says(cx, "1 of 3"));
        assert!(press(cx, Role::Button, "Previous match"));
        assert!(says(cx, "3 of 3"));
    }

    #[test]
    fn says_there_is_none_and_closes_back_to_the_document() {
        let mut app = app();
        let cx = open(&mut app, pdf_of(pages_with_refunds()));
        find_in(cx, "zzz");
        assert!(says(cx, "None"));
        assert!(
            find(cx, Role::Button, "Next match").is_some_and(|button| button.node.is_disabled())
        );
        assert!(press(cx, Role::Button, "Close find"));
        assert!(find(cx, Role::Button, "Find").is_some());
        assert!(find(cx, Role::Search, "Find in this file").is_none());
    }

    #[test]
    fn keeps_the_words_whole_as_it_marks_a_match_in_them() {
        let mut app = app();
        let cx = open(&mut app, pdf_of(pages_with_refunds()));
        find_in(cx, "refund");
        // The marks are the words' own background, in the same lines: nothing is added or taken from them.
        let lines = painted(cx);
        for text in [
            "Refund limits",
            "Each refund waits",
            "A refund is tried",
            "again and again",
        ] {
            assert!(lines.iter().any(|line| line == text), "{text}: {lines:?}");
        }
        assert!(press(cx, Role::Button, "Close find"));
        assert!(says(cx, "Refund limits"));
        let _ = keys;
    }
}
