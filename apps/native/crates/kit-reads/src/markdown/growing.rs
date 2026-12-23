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
