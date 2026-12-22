//! `thread/ThreadNavigator/navigation.ts` and the navigator's own arithmetic: the stops of a conversation, which of
//! them is being read, which of them have a preview ready, and where the keys go. All of it is pure.
//!
//! The web indexes the messages from the DOM (`[data-thread-prompt]`); natively a thread drawn in part tells what it
//! holds ([`althar_kit::dom::virtual_thread::VirtualThread::stops`]), which is what the web's own
//! `virtualThreadIn(el).stops()` branch reads, so only that branch is ported: [`index`] and [`active`].

use althar_kit::dom::virtual_thread::VirtualStop;
use gpui_kit::SharedString;

/// Stops past those in the navigator's view, each way, whose preview is ready: more than a turn of the wheel moves
/// it. A long thread has a stop for each of hundreds of messages, and each preview is a tooltip of its own; so only
/// the stops the pointer and the keys can come to soon have one.
pub const AROUND: usize = 16;

/// How tall a stop is, in px (ThreadNavigator.module.css).
pub const STOP: f32 = 12.;

/// How long a preview that has shut stays ready, so it shuts as it does anywhere: past its 90ms.
pub const SHUTTING_MS: u64 = 300;

/// How far under its top a message is taken to, when a stop is pressed, in px.
pub const GO_OFFSET: f32 = 30.;

/// How far under the scroller's top the message being read is taken to start, in px.
pub const EDGE: f32 = 40.;

/// The longest a prompt or a reply is kept to preview.
pub const PREVIEW: usize = 280;

/// A message of the person's, where the navigator stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadStop {
    pub id: SharedString,
    /// Its block's key, in a thread drawn only near the view.
    pub key: SharedString,
    pub prompt: SharedString,
    pub reply: SharedString,
}

/// A text as a preview holds it: its white space collapsed, trimmed, and at most [`PREVIEW`] characters.
pub fn words(text: &str) -> String {
    let mut said = String::new();
    let mut left = PREVIEW;
    // Word by word, so a long message is read no further than it is kept.
    for (at, word) in text.split_whitespace().enumerate() {
        let spaced = (at > 0).then_some(' ').into_iter().chain(word.chars());
        for letter in spaced.take(left) {
            said.push(letter);
            left -= 1;
        }
        if left == 0 {
            break;
        }
    }
    said
}

/// The stops of a thread drawn in part, in order.
pub fn index(stops: Vec<VirtualStop>) -> Vec<ThreadStop> {
    stops
        .into_iter()
        .map(|stop| ThreadStop {
            id: format!("virtual-{}", stop.key).into(),
            key: stop.key,
            prompt: words(&stop.prompt).into(),
            reply: words(&stop.reply).into(),
        })
        .collect()
}

/// The stop being read: the last one whose top is above [`EDGE`] under the view's top, `top_of` giving where each
/// one's block is (drawn or not), or the first where none is yet. They come in order, so it is found by halving.
pub fn active(stops: &[ThreadStop], top_of: impl Fn(&str) -> Option<f32>) -> Option<SharedString> {
    let (mut low, mut high) = (0i64, stops.len() as i64 - 1);
    let mut found = -1i64;
    while low <= high {
        let mid = (low + high) >> 1;
        match top_of(&stops[mid as usize].key) {
            Some(top) if top <= EDGE => {
                found = mid;
                low = mid + 1;
            }
            _ => high = mid - 1,
        }
    }
    stops.get(found.max(0) as usize).map(|stop| stop.id.clone())
}

/// The stops whose preview is ready around the navigator's view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    pub from: usize,
    pub to: usize,
}

impl Reach {
    /// Every stop of `count`.
    pub fn all(count: usize) -> Reach {
        Reach { from: 0, to: count }
    }

    /// The stops in the navigator's view, and [`AROUND`] each way: `scroll_height` is its content's, `client_height`
    /// its own.
    pub fn of(scroll_top: f32, client_height: f32, scroll_height: f32, count: usize) -> Reach {
        let step = scroll_height / count.max(1) as f32;
        if step <= 0. {
            return Reach::default();
        }
        Reach {
            from: ((scroll_top / step).floor() as i64 - AROUND as i64).max(0) as usize,
            to: (((scroll_top + client_height) / step).ceil() as usize + AROUND).min(count),
        }
    }
}

/// What the navigator keeps of what is being done to its stops.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// The stop the keys are on.
    pub focused: Option<SharedString>,
    /// The stops whose preview shows now, or has shut this moment.
    pub showing: Vec<SharedString>,
    /// A stop being pressed, and whether it was ready when the press began: drawn as it was until the press is over.
    pub press: Option<(SharedString, bool)>,
}

/// Whether stop `at` of `count` has its preview ready: those in reach, the first and the last, the one the keys are
/// on, and any showing; a stop being pressed as it was.
pub fn ready(at: usize, stop: &ThreadStop, count: usize, reach: Reach, touched: &Touched) -> bool {
    if let Some((id, was)) = &touched.press
        && *id == stop.id
    {
        return *was;
    }
    (at >= reach.from && at < reach.to)
        || at == 0
        || at + 1 == count
        || touched.focused.as_ref() == Some(&stop.id)
        || touched.showing.contains(&stop.id)
}

/// How near the one in view a stop is, up to 3: the ticks brighten by it. Where none is in view, all are far.
pub fn distance(at: usize, active_at: Option<usize>) -> usize {
    match active_at {
        None => 3,
        Some(active) => at.abs_diff(active).min(3),
    }
}

/// Whether the navigator is drawn: the thread overflows its view, and has two stops or more.
pub fn shown(overflow: bool, stops: usize) -> bool {
    overflow && stops >= 2
}

/// Whether a scroller's content overflows its view: `scrollHeight > clientHeight + 1`.
pub fn overflows(scroll_height: f32, client_height: f32) -> bool {
    scroll_height > client_height + 1.
}

/// Where the arrow keys, Home and End take the focus, of `len` stops from stop `at`; none for another key.
pub fn key_target(key: &str, at: usize, len: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    match key {
        "up" | "ArrowUp" => Some(at.saturating_sub(1)),
        "down" | "ArrowDown" => Some((at + 1).min(last)),
        "home" | "Home" => Some(0),
        "end" | "End" => Some(last),
        _ => None,
    }
}

/// How far to scroll to keep the stop being read in the navigator's own view (`offsetTop`, `offsetHeight`): the
/// scroll it should have, or none where it shows.
pub fn keep_in_view(top: f32, height: f32, scroll_top: f32, client_height: f32) -> Option<f32> {
    if top < scroll_top {
        Some(top)
    } else if top + height > scroll_top + client_height {
        Some(top + height - client_height)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(key: &str) -> ThreadStop {
        ThreadStop {
            id: format!("virtual-{key}").into(),
            key: key.to_owned().into(),
            prompt: "".into(),
            reply: "".into(),
        }
    }

    fn stops(count: usize) -> Vec<ThreadStop> {
        (0..count).map(|at| stop(&format!("k{at}"))).collect()
    }

    #[test]
    fn a_stops_words_are_collapsed_and_cut() {
        assert_eq!(words("  one \n two\t three  "), "one two three");
        assert_eq!(words(&"x".repeat(400)).len(), 280);
        assert_eq!(words(&"abc ".repeat(100)), "abc ".repeat(70));
        assert_eq!(words(&"ab ".repeat(400)).len(), 280);
        assert_eq!(words(""), "");
    }

    #[test]
    fn a_thread_drawn_in_part_gives_a_stop_for_each_message() {
        let held = index(vec![VirtualStop {
            key: "b1".into(),
            prompt: "First   question".into(),
            reply: "First answer".into(),
        }]);
        assert_eq!(held[0].id, "virtual-b1");
        assert_eq!(held[0].prompt, "First question");
        assert_eq!(held[0].reply, "First answer");
    }

    #[test]
    fn the_stop_being_read_is_the_last_one_above_the_edge() {
        let held = stops(4);
        let tops = |key: &str| match key {
            "k0" => Some(-300.),
            "k1" => Some(-20.),
            "k2" => Some(39.),
            "k3" => Some(400.),
            _ => None,
        };
        assert_eq!(active(&held, tops).as_deref(), Some("virtual-k2"));
        // None is above it yet: the first.
        assert_eq!(active(&held, |_| Some(500.)).as_deref(), Some("virtual-k0"));
        // None has a place yet, nor is there any stop.
        assert_eq!(active(&held, |_| None).as_deref(), Some("virtual-k0"));
        assert_eq!(active(&[], |_| Some(0.)), None);
    }

    #[test]
    fn its_reach_is_its_view_and_a_few_stops_each_way() {
        // 100 stops over 1500px: 15px each, a view of 400 from the top.
        let reach = Reach::of(0., 400., 1500., 100);
        assert_eq!(
            reach,
            Reach {
                from: 0,
                to: 27 + AROUND
            }
        );
        let reach = Reach::of(900., 400., 1500., 100);
        assert_eq!(reach.from, 60 - AROUND);
        assert_eq!(reach.to, 100);
        assert_eq!(Reach::of(0., 400., 1500., 10).to, 10);
    }

    #[test]
    fn a_preview_is_ready_in_reach_at_the_ends_where_the_keys_are_and_where_one_shows() {
        let held = stops(100);
        let reach = Reach::of(0., 400., 1500., 100);
        let mut touched = Touched::default();
        assert!(ready(10, &held[10], 100, reach, &touched));
        assert!(!ready(60, &held[60], 100, reach, &touched));
        assert!(ready(99, &held[99], 100, reach, &touched));
        touched.focused = Some(held[80].id.clone());
        assert!(ready(80, &held[80], 100, reach, &touched));
        touched.showing.push(held[70].id.clone());
        assert!(ready(70, &held[70], 100, reach, &touched));
    }

    #[test]
    fn a_stop_pressed_is_drawn_as_it_was_until_the_press_is_over() {
        let held = stops(100);
        let reach = Reach::of(0., 400., 1500., 100);
        let touched = Touched {
            focused: Some(held[60].id.clone()),
            press: Some((held[60].id.clone(), false)),
            ..Touched::default()
        };
        assert!(!ready(60, &held[60], 100, reach, &touched));
    }

    #[test]
    fn the_ticks_brighten_by_their_nearness_to_the_one_in_view() {
        assert_eq!(distance(5, Some(5)), 0);
        assert_eq!(distance(4, Some(5)), 1);
        assert_eq!(distance(9, Some(5)), 3);
        assert_eq!(distance(0, None), 3);
    }

    #[test]
    fn it_is_left_out_of_short_conversations() {
        assert!(!shown(false, 5));
        assert!(!shown(true, 1));
        assert!(shown(true, 2));
        assert!(!overflows(401., 400.));
        assert!(overflows(402., 400.));
    }

    #[test]
    fn the_keys_move_the_focus_along_the_stops() {
        assert_eq!(key_target("ArrowUp", 0, 3), Some(0));
        assert_eq!(key_target("ArrowDown", 1, 3), Some(2));
        assert_eq!(key_target("ArrowDown", 2, 3), Some(2));
        assert_eq!(key_target("Home", 2, 3), Some(0));
        assert_eq!(key_target("End", 0, 3), Some(2));
        assert_eq!(key_target("x", 0, 3), None);
        assert_eq!(key_target("End", 0, 0), None);
    }

    #[test]
    fn the_stop_being_read_is_kept_in_the_navigators_view() {
        assert_eq!(keep_in_view(10., 12., 20., 100.), Some(10.));
        assert_eq!(keep_in_view(150., 12., 20., 100.), Some(62.));
        assert_eq!(keep_in_view(50., 12., 20., 100.), None);
    }
}
