//! The words arriving while dictating, drawn over the field: faint where they will land, with what is written around
//! them. They are what shows while they do: the newest stay in sight, until the person scrolls up to read earlier ones,
//! and again from when they come back to the end.

use althar_kit::css::{El, el};
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    point, prelude::FluentBuilder as _, px,
};

use super::{ComposerProps, STYLES};

/// What of the last line of the words arriving is under its letters: the web scrolls to the letters' own end
/// (`offsetHeight` of the words), not the line's.
const UNDER_LAST: f32 = 3.;

/// The words arriving, and what keeps them where the person reads.
pub(super) struct Arriving {
    /// The words, over the field's own.
    pub words: Option<El>,
    /// What follows the newest of them, once they are laid out.
    pub following: Option<AnyElement>,
    /// What the field stands on, whether words arrive or not: what it holds is known by it, and stays what it was. The
    /// wheel over it turns the words arriving, which take no pointer of their own.
    pub under: Stateful<Div>,
}

pub(super) fn arriving(
    id: &ElementId,
    interim: Option<SharedString>,
    p: &ComposerProps,
    window: &mut Window,
    cx: &mut App,
) -> Arriving {
    let arriving = window
        .use_keyed_state((id.clone(), "arriving"), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    let newest = window.use_keyed_state((id.clone(), "newest"), cx, |_, _| 0f32);
    // How far it goes is known once it is laid out: read after it, and followed on the frame after.
    let following = interim.is_some().then(|| {
        let (arriving, newest) = (arriving.clone(), newest.clone());
        canvas(
            move |_, window, cx| {
                let next = (f32::from(arriving.max_offset().y) - UNDER_LAST).max(0.);
                let was = *newest.read(cx);
                // At the newest as it was, give or take 4 px: following still.
                let follows = (f32::from(-arriving.offset().y) - was).abs() <= 4.;
                if follows && next != was {
                    arriving.set_offset(point(px(0.), px(-next)));
                    newest.update(cx, |newest, _| *newest = next);
                    window.refresh_before_shown();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size(px(0.))
        .into_any_element()
    });
    if interim.is_none() && *newest.read(cx) != 0. {
        newest.update(cx, |newest, _| *newest = 0.);
    }
    let overlay = interim.map(|interim| {
        let value: Vec<char> = p.value.chars().collect();
        let at = p
            .dictation
            .as_ref()
            .and_then(|d| d.at)
            .unwrap_or(value.len())
            .min(value.len());
        let before: String = value[..at].iter().collect();
        let after: String = value[at..].iter().collect();
        let gap_before = !before.is_empty() && !before.ends_with(char::is_whitespace);
        let gap_after = !after.is_empty() && !after.starts_with(char::is_whitespace);
        el(&STYLES, "interim")
            .attr("aria-hidden", "true")
            .on(div()
                .id((id.clone(), "interim"))
                .overflow_y_scroll()
                .track_scroll(&arriving))
            // The words in a box of their own, as long as they are, in the one that scrolls.
            .child(
                El::new()
                    .child(el(&STYLES, "written").tag("span").text(before))
                    .when(gap_before, |words| words.text(" "))
                    .child(El::new().tag("span").text(interim))
                    .when(gap_after, |words| words.text(" "))
                    .child(el(&STYLES, "written").tag("span").text(after)),
            )
    });
    // The wheel over the field turns the words arriving, which take no pointer of their own. Where it leaves them
    // says whether the newest are followed from there: at their end, give or take 4 px, and nowhere else.
    // The field stands on it whether words arrive or not: what it holds is known by it, and stays what it was.
    let arrives = overlay.is_some();
    let read_earlier = div()
        .id((id.clone(), "read-earlier"))
        .when(arrives, |field| {
            field.on_scroll(move |event, window, cx| {
                let turned = f32::from(event.delta.pixel_delta(px(20.)).y);
                let most = f32::from(arriving.max_offset().y);
                let far = (turned - f32::from(-arriving.offset().y)).clamp(-most, 0.);
                arriving.set_offset(point(px(0.), px(far)));
                let at_end = (-far - (most - UNDER_LAST).max(0.)).abs() <= 4.;
                newest.update(cx, |newest, _| {
                    *newest = if at_end { -far } else { f32::NAN };
                });
                window.refresh();
                cx.stop_propagation();
            })
        });
    Arriving {
        words: overlay,
        following,
        under: read_earlier,
    }
}
