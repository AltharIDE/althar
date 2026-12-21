//! What made the page slow: a long frame, a slow press, and what goes to main's log, a few at a time.
//!
//! Not ported: what names a DOM element a press was on (`targetOf`), and the watching of the page's own
//! `PerformanceObserver` (the cases "names what a press was on by its test id", "watches long tasks where Chromium has no
//! long animation frames…" and "watches the page's own observer and timer by default"): Chromium's, which the native
//! window has none of. The press's `on` is given by the entry.

use althar_window::shared::window::frames::{
    Entry, EntryType, Frames, MOST, SENT_EVERY, SLOW_MS, Script, SlowFrame, SlowFrames, SlowKind,
    slow_of,
};

fn frame(ms: u64) -> SlowFrame {
    SlowFrame {
        kind: SlowKind::Frame,
        ms,
        blocking_ms: None,
        event: None,
        on: None,
        script: None,
    }
}

fn script(
    duration: f64,
    invoker: Option<&str>,
    url: Option<&str>,
    function: Option<&str>,
) -> Script {
    Script {
        duration,
        invoker: invoker.map(String::from),
        source_url: url.map(String::from),
        source_function_name: function.map(String::from),
    }
}

fn press(name: &str, duration: f64, interaction: u32) -> Entry {
    Entry {
        interaction_id: Some(interaction),
        ..Entry::new(EntryType::Event, name, duration)
    }
}

fn long_frame(duration: f64) -> Entry {
    Entry::new(EntryType::LongAnimationFrame, "x", duration)
}

fn slow(entry: &Entry) -> Option<SlowFrame> {
    slow_of(entry).map(|(slow, _)| slow)
}

#[test]
fn says_a_long_frame_how_much_of_it_held_input_back_and_its_longest_script_by_its_files_name_never_its_path()
 {
    let entry = Entry {
        blocking_duration: Some(120.2),
        scripts: vec![
            script(
                20.0,
                Some("Window.requestAnimationFrame"),
                Some("file:///home/dana/Althar/assets/index-a1.js"),
                Some("draw"),
            ),
            script(
                150.0,
                Some("BUTTON#send.onclick"),
                Some("file:///home/dana/Althar/assets/index-a1.js?v=2"),
                Some("send"),
            ),
        ],
        ..long_frame(182.6)
    };
    assert_eq!(
        slow(&entry),
        Some(SlowFrame {
            blocking_ms: Some(120),
            script: Some("BUTTON#send.onclick:index-a1.js:send".into()),
            ..frame(183)
        })
    );
    assert_eq!(slow(&long_frame(140.0)), Some(frame(140)));
    let bare = Entry {
        scripts: vec![script(1.0, None, None, None)],
        ..long_frame(140.0)
    };
    assert_eq!(slow(&bare), Some(frame(140)));
    assert_eq!(
        slow(&Entry::new(EntryType::LongTask, "self", 120.0)),
        Some(SlowFrame {
            kind: SlowKind::Task,
            ..frame(120)
        })
    );
    // Under the threshold, nothing.
    assert_eq!(
        slow(&Entry::new(EntryType::LongTask, "self", SLOW_MS - 1.0)),
        None
    );
}

#[test]
fn says_a_slow_press_by_its_event_and_what_it_was_on_and_nothing_of_an_event_that_was_no_interaction()
 {
    let target = Some("button.send".to_string());
    let entry = Entry {
        target: target.clone(),
        ..press("click", 240.0, 7)
    };
    assert_eq!(
        slow_of(&entry),
        Some((
            SlowFrame {
                kind: SlowKind::Press,
                ms: 240,
                blocking_ms: None,
                event: Some("click".into()),
                on: target.clone(),
                script: None
            },
            Some(7)
        ))
    );
    let none = Entry {
        target,
        interaction_id: Some(0),
        ..press("pointerover", 240.0, 0)
    };
    assert_eq!(slow_of(&none), None);
    assert_eq!(
        slow(&press("keydown", 240.0, 3)),
        Some(SlowFrame {
            kind: SlowKind::Press,
            event: Some("keydown".into()),
            ..frame(240)
        })
    );
    assert_eq!(
        slow(&Entry::new(EntryType::Other, "first-paint", 400.0)),
        None
    );
}

#[test]
fn sends_what_took_long_a_few_at_a_time_after_a_while_counting_the_rest() {
    let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::<SlowFrames>::new()));
    let log = sent.clone();
    let mut frames = Frames::new(move |slow| log.borrow_mut().push(slow));
    // Nothing long, nothing to send, no timer.
    assert_eq!(frames.took(&[long_frame(30.0)]), None);
    let many: Vec<Entry> = (0..MOST + 3).map(|_| long_frame(150.0)).collect();
    // The first long one asks for the timer; the rest, and a press, wait for it.
    assert_eq!(frames.took(&many), Some(SENT_EVERY));
    assert_eq!(frames.took(&[press("click", 300.0, 1)]), None);
    assert!(sent.borrow().is_empty());
    frames.out();
    assert_eq!(sent.borrow().len(), 1);
    assert_eq!(sent.borrow()[0].frames.len(), MOST);
    assert_eq!(sent.borrow()[0].more, 4);
    // A press's pointerdown, pointerup and click are one press, said once, at its longest.
    assert_eq!(
        frames.took(&[
            press("pointerdown", 180.0, 9),
            press("pointerup", 180.0, 9),
            press("click", 176.0, 9),
        ]),
        Some(SENT_EVERY)
    );
    frames.out();
    assert_eq!(
        sent.borrow()[1],
        SlowFrames {
            frames: vec![SlowFrame {
                kind: SlowKind::Press,
                event: Some("pointerup".into()),
                ..frame(180)
            }],
            more: 0
        }
    );
    // A later one waits for a timer of its own, and what is left goes as it stops.
    assert_eq!(frames.took(&[press("keydown", 200.0, 2)]), Some(SENT_EVERY));
    frames.stop();
    assert_eq!(
        sent.borrow()[2],
        SlowFrames {
            frames: vec![SlowFrame {
                kind: SlowKind::Press,
                event: Some("keydown".into()),
                ..frame(200)
            }],
            more: 0
        }
    );
    // The timer that was armed finds nothing left.
    frames.out();
    assert_eq!(sent.borrow().len(), 3);
}
