//! A very long message, laid out in part ([`super::long`]); and how long it takes a frame while it streams:
//! `cargo test --release -p althar-kit-reads growing -- --ignored --nocapture`

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui_kit::InteractiveElement as _;
use gpui_kit::{
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::Markdown;
use crate::harness::{app, frame, open};

/// A message of about `bytes`, of the kinds of block an agent writes.
pub(super) fn message(bytes: usize) -> String {
    let mut said = String::new();
    let mut at = 0;
    while said.len() < bytes {
        at += 1;
        said.push_str(&format!(
            "## Part {at}\n\nThe charge router wraps its handler in `withPartnerLimit`; the **refund router**, added later, doesn't, so a partner over its limit at `{at}` still gets through.\n\n- It reads the limit once a request.\n- It keeps the *window* in memory.\n\n```ts\nconst limit{at} = partnerLimit(id)\nif (limit{at}.over) return refuse()\n```\n\n"
        ));
    }
    said
}

/// Laid out in part, a long text is as tall as it is whole, and what shows of it stands where it would, at its top,
/// scrolled into its middle and at its end.
#[test]
fn a_long_text_in_part_is_laid_out_as_it_is_whole() {
    let text = message(24 * 1024);
    let drawn = |whole: bool| {
        super::long::WHOLE.set(whole);
        let mut app = app();
        let handle = gpui_kit::ScrollHandle::new();
        let cx = open(&mut app, {
            let (text, handle) = (text.clone(), handle.clone());
            move |_, _| {
                div()
                    .id("scroller")
                    .w(px(700.))
                    .h(px(500.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(Markdown::new("said", text.clone()))
                    .into_any_element()
            }
        });
        // Enough frames for all of it to be measured.
        (0..60).for_each(|_| frame(cx));
        let mut seen = Vec::new();
        for at in [0., 1500., 100_000.] {
            handle.set_offset(gpui_kit::point(px(0.), px(-at)));
            (0..3).for_each(|_| frame(cx));
            let dom = cx.update(|window, _| althar_kit::observe::dom(window));
            let tall = (dom.iter())
                .find(|one| one.classes.iter().any(|class| &**class == "md"))
                .map(|one| f32::from(one.bounds.size.height).round());
            // The headings in view, and where each stands.
            let shown: Vec<(String, f32)> = (dom.iter())
                .filter(|one| &*one.tag == "h4" || &*one.tag == "h3")
                .map(|one| (one.text.to_string(), f32::from(one.bounds.top()).round()))
                .filter(|(_, top)| (16. ..516.).contains(top))
                .collect();
            assert!(!shown.is_empty(), "headings show at {at}");
            seen.push((tall, shown, dom.len()));
        }
        super::long::WHOLE.set(false);
        seen
    };
    let (whole, part) = (drawn(true), drawn(false));
    for ((tall, shown, all), (tall_in_part, shown_in_part, some)) in whole.iter().zip(&part) {
        assert_eq!(tall, tall_in_part);
        assert_eq!(shown, shown_in_part);
        assert!(some < all, "{some} of {all} elements");
    }
}

/// What an agent said on the way, a column with a gap of its own, stands as it does whole: what shows at its top, in its middle and
/// at its end, and after one more came.
#[test]
fn a_long_column_in_part_is_laid_out_as_it_is_whole() {
    use althar_kit::css::El;
    let said: Vec<String> = (0..90)
        .map(|at| format!("### Said {at}\n\n{}\n", "words of it ".repeat(at % 23 + 1)))
        .collect();
    let drawn = |whole: bool| {
        super::long::WHOLE.set(whole);
        let mut app = app();
        let handle = gpui_kit::ScrollHandle::new();
        let count = Rc::new(std::cell::Cell::new(80));
        let cx = open(&mut app, {
            let (said, handle, count) = (said.clone(), handle.clone(), count.clone());
            move |window, cx| {
                let said = said.clone();
                let column = super::column(
                    "way".into(),
                    El::new()
                        .style("display", "flex")
                        .style("flex-direction", "column")
                        .style("gap", "12px"),
                    count.get(),
                    |_| 40.,
                    move |at| Markdown::new(("said", at), said[at].clone()).into_any_element(),
                    window,
                    cx,
                );
                div()
                    .id("scroller")
                    .w(px(500.))
                    .h(px(400.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(column)
                    .child(div().child("what it is doing now"))
                    .into_any_element()
            }
        });
        (0..40).for_each(|_| frame(cx));
        let mut seen = Vec::new();
        for (at, many) in [(0., 80), (1500., 80), (1500., 90), (100_000., 90)] {
            count.set(many);
            handle.set_offset(gpui_kit::point(px(0.), px(-at)));
            cx.update(|window, _| window.refresh());
            (0..4).for_each(|_| frame(cx));
            let dom = cx.update(|window, _| althar_kit::observe::dom(window));
            let shown: Vec<(String, f32)> = (dom.iter())
                .filter(|one| one.text.starts_with("Said "))
                .map(|one| (one.text.to_string(), f32::from(one.bounds.top()).round()))
                .filter(|(_, top)| (16. ..416.).contains(top))
                .collect();
            assert!(!shown.is_empty(), "some of it shows at {at}");
            seen.push((f32::from(handle.max_offset().y).round(), shown, dom.len()));
        }
        super::long::WHOLE.set(false);
        seen
    };
    let (whole, part) = (drawn(true), drawn(false));
    for ((tall, shown, all), (tall_in_part, shown_in_part, some)) in whole.iter().zip(&part) {
        assert_eq!((tall, shown), (tall_in_part, shown_in_part));
        assert!(some * 2 < *all, "{some} of {all} elements");
    }
}

/// A list of thousands of items, thousands of lines of code and a table of hundreds of rows, each laid out in part, stand as they do whole: what shows at
/// the top, in the middle and at the end is where it would be, and an item is numbered as it is.
#[test]
fn a_long_list_and_long_code_in_part_are_laid_out_as_they_are_whole() {
    let items: String = (1..=1_500)
        .map(|at| match at % 7 {
            0 => format!("{at}. item {at}\n      - one in it\n"),
            1 => format!("{at}. item {at}, {}\n", "of many words ".repeat(12)),
            _ => format!("{at}. item {at}\n"),
        })
        .collect();
    let code: String = (1..=2_000)
        .map(|at| format!("const line{at} = {}\n", "1 + ".repeat(at % 40)))
        .collect();
    // And a text of many blocks that begins with a list, whose first item's margin moves all of it.
    let blocks = format!("- one\n- two\n\n{}", "Some words.\n\n".repeat(600));
    // A table, whose columns are as wide as its widest cells, wherever those are.
    let rows: String = (1..=700)
        .map(|at| {
            let words = match at % 97 {
                0 => "a reason of a good many words, which takes two lines or three of its column"
                    .repeat(at % 4),
                _ => format!("reason {at}"),
            };
            format!("| {at} | {words} | `code_{}` |\n", "x".repeat(at % 13))
        })
        .collect();
    let table = format!("| n | why | what |\n| --: | --- | --- |\n{rows}");
    for text in [items, format!("```ts\n{code}```"), blocks, table] {
        let drawn = |whole: bool| {
            super::long::WHOLE.set(whole);
            let mut app = app();
            let handle = gpui_kit::ScrollHandle::new();
            let cx = open(&mut app, {
                let (text, handle) = (text.clone(), handle.clone());
                move |_, _| {
                    div()
                        .id("scroller")
                        .w(px(700.))
                        .h(px(500.))
                        .overflow_y_scroll()
                        .track_scroll(&handle)
                        .child(Markdown::new("said", text.clone()))
                        .into_any_element()
                }
            });
            (0..if whole { 3 } else { 110 }).for_each(|_| frame(cx));
            let mut seen = Vec::new();
            for at in [0., 9_000., 1_000_000.] {
                handle.set_offset(gpui_kit::point(px(0.), px(-at)));
                (0..3).for_each(|_| frame(cx));
                let dom = cx.update(|window, _| althar_kit::observe::dom(window));
                let tall = (dom.iter())
                    .find(|one| one.classes.iter().any(|class| &**class == "md"))
                    .map(|one| f32::from(one.bounds.size.height).round());
                let shown: Vec<(String, [f32; 3])> = (dom.iter())
                    .filter(|one| matches!(&*one.tag, "li" | "td"))
                    .map(|one| {
                        let at = [one.bounds.top(), one.bounds.left(), one.bounds.size.width];
                        (one.text.to_string(), at.map(|at| f32::from(at).round()))
                    })
                    .filter(|(_, at)| (16. ..516.).contains(&at[0]))
                    .collect();
                seen.push((tall, shown, dom.len()));
            }
            super::long::WHOLE.set(false);
            seen
        };
        let (whole, part) = (drawn(true), drawn(false));
        for ((tall, shown, _), (tall_in_part, shown_in_part, _)) in whole.iter().zip(&part) {
            assert_eq!(tall, tall_in_part);
            assert_eq!(shown, shown_in_part);
        }
        if text.starts_with(['1', '|']) {
            assert!(part[1].1.len() > 10);
            assert!(
                part[0].2 * 4 < whole[0].2,
                "{} of {}",
                part[0].2,
                whole[0].2
            );
        }
    }
}

/// In a page that is all drawn, a text drawn in part itself is copied whole, and stands where it did after.
#[test]
fn all_of_a_long_text_is_copied_and_it_stays_where_it_is() {
    use althar_kit::text::selection::{Selection, selectable};
    use gpui_kit::{AppContext as _, Modifiers};

    let blocks: String = (0..400).map(|at| format!("Said ({at}).\n\n")).collect();
    let rows: String = (0..400)
        .map(|at| format!("| {} | ({at}) |\n", "why ".repeat(at % 90)))
        .collect();
    for text in [blocks, format!("| a | b |\n| - | - |\n{rows}")] {
        let mut app = app();
        let selection = app.update(|cx| cx.new(|_| Selection::new()));
        let handle = gpui_kit::ScrollHandle::new();
        let cx = open(&mut app, {
            let (text, handle, over) = (text.clone(), handle.clone(), selection.clone());
            move |_, _| {
                div()
                    .id("scroller")
                    .w(px(700.))
                    .h(px(500.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(selectable(&over, {
                        let page = althar_kit::css::El::new().id("page");
                        page.element(Markdown::new("said", text.clone()))
                    }))
                    .into_any_element()
            }
        });
        (0..60).for_each(|_| frame(cx));
        handle.set_offset(gpui_kit::point(px(0.), px(-4_000.)));
        (0..3).for_each(|_| frame(cx));
        let shown = |cx: &mut gpui_kit::VisualTestContext| -> Vec<(String, f32)> {
            let dom = cx.update(|window, _| althar_kit::observe::dom(window));
            (dom.iter())
                .filter(|one| matches!(&*one.tag, "td" | "p"))
                .map(|one| (one.text.to_string(), f32::from(one.bounds.top()).round()))
                .filter(|(_, top)| (16. ..516.).contains(top))
                .collect()
        };
        let before = shown(cx);
        assert!(before.len() > 3, "{before:?}");
        selection.update(cx, |selection, cx| {
            selection.select_all(cx);
            selection.copy(cx);
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let copied = cx.update(|_, cx| cx.read_from_clipboard()).expect("a copy");
        let copied = copied.text().expect("its words");
        let missing = (0..400).filter(|at| !copied.contains(&format!("({at})")));
        assert_eq!(missing.count(), 0, "{}", &text[..20]);
        assert_eq!(shown(cx), before, "as it is copied");
        for _ in 0..3 {
            frame(cx);
            assert_eq!(shown(cx), before, "after");
        }
        // From a press at its top to one with Shift far down it, all that is between them, never drawn or not.
        handle.set_offset(gpui_kit::point(px(0.), px(0.)));
        (0..3).for_each(|_| frame(cx));
        let (at, none) = (gpui_kit::point(px(30.), px(200.)), Modifiers::none());
        cx.simulate_click(at, none);
        handle.set_offset(gpui_kit::point(px(0.), px(-4_000.)));
        (0..3).for_each(|_| frame(cx));
        cx.simulate_click(at, Modifiers::shift());
        frame(cx);
        selection.update(cx, |selection, cx| selection.copy(cx));
        frame(cx);
        let copied = cx.update(|_, cx| cx.read_from_clipboard()).expect("a copy");
        let copied = copied.text().expect("its words");
        let there: Vec<bool> = (0..400)
            .map(|at| copied.contains(&format!("({at})")))
            .collect();
        let first = there.iter().position(|there| *there).expect("some");
        let last = there.iter().rposition(|there| *there).expect("some");
        assert!(first < 20 && last > 60 && last < 390, "{first} to {last}");
        assert!(there[first..=last].iter().all(|there| *there));
    }
}

/// A row more at the end of a long table, as one still being written gets, moves nothing of what is read in its middle.
#[test]
fn a_long_table_that_grows_leaves_the_reader_where_they_are() {
    let table = |rows: usize| {
        let rows: String = (1..=rows)
            .map(|at| {
                format!(
                    "| {at} | reason {at} | {} |\n",
                    "some words ".repeat(at % 30)
                )
            })
            .collect();
        format!("| n | why | what |\n| --: | --- | --- |\n{rows}")
    };
    let text = Rc::new(RefCell::new(table(300)));
    let handle = gpui_kit::ScrollHandle::new();
    let mut app = app();
    let cx = open(&mut app, {
        let (text, handle) = (text.clone(), handle.clone());
        move |_, _| {
            div()
                .id("scroller")
                .w(px(700.))
                .h(px(500.))
                .overflow_y_scroll()
                .track_scroll(&handle)
                .child(Markdown::new("said", text.borrow().clone()))
                .into_any_element()
        }
    });
    (0..60).for_each(|_| frame(cx));
    handle.set_offset(gpui_kit::point(px(0.), px(-6_000.)));
    (0..3).for_each(|_| frame(cx));
    let shown = |cx: &mut gpui_kit::VisualTestContext| -> Vec<(String, f32)> {
        let dom = cx.update(|window, _| althar_kit::observe::dom(window));
        (dom.iter())
            .filter(|one| one.text.starts_with("reason"))
            .map(|one| (one.text.to_string(), f32::from(one.bounds.top()).round()))
            .filter(|(_, top)| (16. ..516.).contains(top))
            .collect()
    };
    let before = shown(cx);
    assert!(before.len() > 3, "{before:?}");
    for rows in 301..305 {
        *text.borrow_mut() = table(rows);
        cx.update(|window, _| window.refresh());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(handle.offset().y, px(-6_000.), "{rows} rows");
        assert_eq!(shown(cx), before, "{rows} rows, in the first frame");
        frame(cx);
        assert_eq!(shown(cx), before, "{rows} rows");
    }
}

/// The class its consumer gives it stands on the text's own root, whose blocks its CSS reads.
#[test]
fn a_consumers_class_stands_on_the_text() {
    let mut app = app();
    let cx = open(&mut app, |_, _| {
        Markdown::new("said", "Two words.")
            .class(&super::STYLES, "oneLine")
            .into_any_element()
    });
    let dom = cx.update(|window, _| althar_kit::observe::dom(window));
    let root = (dom.iter()).find(|one| one.classes.iter().any(|class| &**class == "md"));
    assert!(root.is_some_and(|root| root.classes.iter().any(|class| &**class == "oneLine")));
}

#[test]
#[ignore = "a measure, run by hand"]
fn time_a_frame_of_a_long_message_as_it_streams() {
    for kb in [10, 50, 200] {
        let whole = message(kb * 1024);
        let start = whole.len() - 2_000;
        let start = (0..=start)
            .rev()
            .find(|at| whole.is_char_boundary(*at))
            .unwrap();
        let said = Rc::new(RefCell::new(whole[..start].to_owned()));
        let mut app = app();
        let first = Instant::now();
        let cx = open(&mut app, {
            let said = said.clone();
            move |_, _| {
                div()
                    .id("scroller")
                    .w(px(700.))
                    .h(px(700.))
                    .overflow_y_scroll()
                    .child(Markdown::new("said", said.borrow().clone()).streaming(true))
                    .into_any_element()
            }
        });
        let first = first.elapsed();
        let mut frames = Vec::new();
        for step in 1..=20 {
            *said.borrow_mut() = whole[..start + step * 90].to_owned();
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            let now = Instant::now();
            frame(cx);
            frames.push(now.elapsed().as_secs_f64() * 1000.);
        }
        frames.sort_by(f64::total_cmp);
        let parse = Instant::now();
        let blocks = super::draw::blocks_of(&whole).len();
        eprintln!(
            "{kb} kB, {blocks} blocks: first {:.1} ms, a frame {:.1} ms (worst {:.1}); reading it all {:.1} ms",
            first.as_secs_f64() * 1000.,
            frames[10],
            frames[19],
            parse.elapsed().as_secs_f64() * 1000.
        );
    }
}

/// A table that grows as it is written shows in every frame as it will stay: never unseen, nor taller, for one.
#[test]
fn a_table_being_written_is_in_its_place_in_every_frame() {
    let whole = "Two things.\n\n| Case | Now | After |\n| --- | --- | --: |\n| Times out once | charged twice | 1 |\n| Declined | tried again | 1 |\n\nA key is only good for a day.";
    for room in [260., 620.] {
        let said = Rc::new(RefCell::new(String::new()));
        let list = gpui_kit::ListState::new(2, gpui_kit::ListAlignment::Bottom, px(200.));
        let mut app = app();
        let cx = open(&mut app, {
            let (said, list) = (said.clone(), list.clone());
            move |_, _| {
                let said = said.clone();
                gpui_kit::list(list.clone(), move |at, _, _| {
                    let text = if at == 0 {
                        "Before.\n\n".repeat(30)
                    } else {
                        said.borrow().clone()
                    };
                    Markdown::new(("said", at), text)
                        .streaming(at == 1)
                        .into_any_element()
                })
                .w(px(room))
                .h(px(300.))
                .into_any_element()
            }
        });
        let pieces: Vec<char> = whole.chars().collect();
        for cut in (4..pieces.len()).step_by(4) {
            *said.borrow_mut() = pieces[..cut].iter().collect();
            list.remeasure_items(1..2);
            let mut tall = || {
                cx.update(|window, cx| {
                    althar_kit::observe::begin_frame(window);
                    window.refresh();
                    window.draw(cx).clear(cx);
                    let nodes = althar_kit::observe::nodes(window);
                    let table =
                        (nodes.iter().rev()).find(|one| one.node.role() == gpui_kit::Role::Table);
                    table.map(|table| table.bounds)
                })
            };
            let first = tall();
            assert_eq!(tall(), first, "{:?}", said.borrow());
        }
    }
}
