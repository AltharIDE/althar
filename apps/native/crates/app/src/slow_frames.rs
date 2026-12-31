//! Each window's slow frames and presses in main.log (Electron's `renderer/shared/window/frames.ts`, as
//! `main/diagnostics/logs.ts` logs them): the engine says how long each took (`Window::on_took`), what took long is kept
//! by the window's model (`Frames`), and a few go to the log at a time. A press is said with its event and the role of what
//! it was on, never a name, which a person may have written.
//!
//! And how evenly it scrolled and moved, a line a minute for each screen it did on (`Evenness`): what a person's own display
//! made of it, which no measure of ours sees.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use althar_shell::diagnostics::logs::{Field, MainLog};
use althar_window::shared::window::evenness::{self, Even, Evenness, Kind, SAID_EVERY};
use althar_window::shared::window::frames::{Entry, EntryType, Frames, SlowFrames, SlowKind};
use gpui_kit::{App, Pixels, Point, Showed, Took, Window};

/// What the engine said took long, as the model reads it.
fn entry_of(took: Took) -> Entry {
    let ms = |lasted: Duration| lasted.as_secs_f64() * 1000.;
    match took {
        Took::Frame(lasted) => Entry::new(EntryType::LongAnimationFrame, "", ms(lasted)),
        Took::Press {
            event,
            press,
            on,
            lasted,
        } => Entry {
            interaction_id: Some(press),
            // A role's own word, in small letters: `button`, `menuitem`.
            target: on.map(|role| format!("{role:?}").to_lowercase()),
            ..Entry::new(EntryType::Event, event, ms(lasted))
        },
    }
}

/// Each press since a spec last asked: its event, which press it is of, and how long it took to show, in ms (hooks.rs, `presses`).
#[cfg(feature = "test-hooks")]
static PRESSES: std::sync::Mutex<Vec<(&'static str, u32, f64)>> = std::sync::Mutex::new(Vec::new());

/// Takes them, for a spec that asked.
#[cfg(feature = "test-hooks")]
pub fn presses() -> Vec<(&'static str, u32, f64)> {
    (PRESSES.lock()).map_or_else(|_| Vec::new(), |mut all| std::mem::take(&mut *all))
}

/// What took long, a line each, as Electron's main says them.
fn logged(log: &MainLog, window: u64, said: &SlowFrames) {
    for frame in &said.frames {
        let (message, kind) = match frame.kind {
            SlowKind::Press => ("Slow press in the window", "press"),
            SlowKind::Frame => ("Long frame in the window", "frame"),
            SlowKind::Task => ("Long frame in the window", "task"),
        };
        let mut fields: Vec<(&str, Field)> = vec![("kind", kind.into()), ("ms", frame.ms.into())];
        if let Some(event) = &frame.event {
            fields.push(("event", event.into()));
        }
        if let Some(on) = &frame.on {
            fields.push(("on", on.into()));
        }
        fields.push(("window_id", window.into()));
        log.warn(message, &fields);
    }
    if said.more > 0 {
        log.warn(
            "More long frames in the window",
            &[("more", said.more.into()), ("window_id", window.into())],
        );
    }
}

/// How evenly the window moved, a line each.
fn moved(log: &MainLog, window: u64, said: &[Even]) {
    for even in said {
        let kind = match even.kind {
            Kind::Scroll => "scroll",
            Kind::Motion => "motion",
        };
        let mut fields: Vec<(&str, Field)> =
            vec![("screen", even.screen.into()), ("kind", kind.into())];
        if let Some(hz) = even.hz {
            fields.push(("hz", hz.into()));
        }
        let [half, most, longest] = even.ms;
        fields.extend([
            ("times", even.times.into()),
            ("frames", even.frames.into()),
            ("missed", even.missed.into()),
            ("ms_p50", half.into()),
            ("ms_p95", most.into()),
            ("ms_max", longest.into()),
            ("window_id", window.into()),
        ]);
        log.info("How evenly the window moved", &fields);
    }
}

/// What the engine said of a frame, as the model reads it: `scrolled`, how far all that scrolls had gone in the one before.
fn frame_of(showed: &Showed, scrolled: Point<Pixels>) -> evenness::Frame {
    evenness::Frame {
        began: showed.began,
        handed: showed.handed,
        waited: showed.waited,
        display: showed.display.map(|display| (display.at, display.every)),
        scrolled: showed.scrolled != scrolled,
    }
}

/// Says in main.log what takes long in this window from now on, and how evenly it moves.
pub fn watch(log: MainLog, window: &mut Window, cx: &App) {
    let id = window.window_handle().window_id().as_u64();
    let frames = Rc::new(RefCell::new(Frames::new({
        let log = log.clone();
        move |said| logged(&log, id, &said)
    })));
    let cx = cx.to_async();
    let (evenness, later, log) = (
        Rc::new(RefCell::new(Evenness::default())),
        cx.clone(),
        log.clone(),
    );
    let scrolled = Cell::new(Point::default());
    window.on_shown(move |showed| {
        #[cfg(feature = "test-hooks")]
        crate::hooks::felt::showed(showed);
        let frame = frame_of(&showed, scrolled.replace(showed.scrolled));
        if !(evenness.borrow_mut()).showed(evenness::screen_of_window(id), frame) {
            return;
        }
        let (evenness, log) = (evenness.clone(), log.clone());
        let timer = later.background_executor().timer(SAID_EVERY);
        (later.foreground_executor())
            .spawn(async move {
                timer.await;
                moved(&log, id, &evenness.borrow_mut().say());
            })
            .detach();
    });
    window.on_took(move |took| {
        #[cfg(feature = "test-hooks")]
        if let Took::Frame(_) = took {
            crate::hooks::felt::drawn();
        }
        #[cfg(feature = "test-hooks")]
        if let Took::Press {
            event,
            press,
            lasted,
            ..
        } = took
            && let Ok(mut all) = PRESSES.lock()
        {
            all.push((event, press, lasted.as_secs_f64() * 1000.));
        }
        let Some(wait) = frames.borrow_mut().took(&[entry_of(took)]) else {
            return;
        };
        let later = frames.clone();
        let timer = cx.background_executor().timer(Duration::from_millis(wait));
        cx.foreground_executor()
            .spawn(async move {
                timer.await;
                later.borrow_mut().out();
            })
            .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_evenly_it_moved_and_on_which_kind_of_screen() {
        let dir = tempfile::tempdir().unwrap();
        let log = MainLog::open(dir.path());
        let even = Even {
            screen: "board",
            kind: Kind::Scroll,
            hz: Some(120),
            times: 3,
            frames: 400,
            missed: 12,
            ms: [2.5, 6.1, 14.],
        };
        moved(&log, 7, &[even]);
        log.file.flush(Duration::from_secs(5));
        let text = std::fs::read_to_string(dir.path().join("main.log")).unwrap();
        assert!(text.contains(
            "level=INFO message=\"How evenly the window moved\" screen=board kind=scroll hz=120 times=3 frames=400 missed=12 ms_p50=2.5 ms_p95=6.1 ms_max=14 window_id=7"
        ), "{text}");
    }

    #[test]
    fn says_what_took_long_in_electrons_words_a_press_once_at_its_longest_and_nothing_that_was_quick()
     {
        let dir = tempfile::tempdir().unwrap();
        let log = MainLog::open(dir.path());
        let mut frames = Frames::new({
            let log = log.clone();
            move |said| logged(&log, 7, &said)
        });
        let press = |event, lasted| {
            entry_of(Took::Press {
                event,
                press: 3,
                on: Some(gpui_kit::Role::MenuItem),
                lasted: Duration::from_millis(lasted),
            })
        };
        frames.took(&[
            entry_of(Took::Frame(Duration::from_millis(16))),
            entry_of(Took::Frame(Duration::from_millis(240))),
            press("pointerdown", 120),
            press("pointerup", 180),
        ]);
        frames.out();
        log.file.flush(Duration::from_secs(5));
        let text = std::fs::read_to_string(dir.path().join("main.log")).unwrap();
        let lines: Vec<&str> = (text.lines())
            .filter_map(|line| line.split_once(' ').map(|(_, said)| said))
            .collect();
        assert_eq!(
            lines,
            [
                "level=WARN message=\"Long frame in the window\" kind=frame ms=240 window_id=7",
                "level=WARN message=\"Slow press in the window\" kind=press ms=180 event=pointerup on=menuitem window_id=7",
            ]
        );
    }
}
