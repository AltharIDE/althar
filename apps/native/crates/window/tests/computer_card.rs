//! A task's card for its use of this computer (the renderer's `computerUse.test.tsx`): it shows its own session alone,
//! asks once and folds to the answer at once, says where the session refused a press, and names its last picture. What
//! it can't reach has no counterpart: the session is in the app itself.

use std::cell::RefCell;

use althar_client::computer::{
    Ask, ComputerSessions, ComputerState, ComputerWindow, Control, Phase, Seen,
};
use althar_window::features::task::computer::ComputerCard;

const TASK: &str = "task_0123456789abcdef0123456789abcdef";
const OTHER: &str = "task_fedcba9876543210fedcba9876543210";
const REQUEST: &str = "0b8e7c1e-5d4a-4f7a-9d1b-2c3e4f5a6b7c";
const WRITER: &str = "7d6c5b4a-3e2f-4a1b-8c9d-0e1f2a3b4c5d";
const CHANGED: &str = "The computer session changed. Check its current state and try again.";

fn state() -> ComputerState {
    ComputerState {
        task_id: TASK.into(),
        thread_id: "thread_1".into(),
        title: "Verify the desktop report".into(),
        phase: Phase::Active,
        windows: vec![ComputerWindow {
            id: WRITER.into(),
            app: "Writer".into(),
            title: "Report".into(),
        }],
        desktop: true,
        foreground: false,
        action: "Using Writer.".into(),
        request: None,
        preview: None,
    }
}

fn asking() -> ComputerState {
    ComputerState {
        phase: Phase::Asking,
        request: Some(Ask {
            id: REQUEST.into(),
            reason: "To move the note.".into(),
            primary_display: true,
        }),
        ..state()
    }
}

fn seen(target: &str) -> Option<Seen> {
    Some(Seen {
        target: target.into(),
        mime_type: "image/png".into(),
        file: [0u8].into(),
    })
}

/// The sessions as they stand, which take what they are told to.
#[derive(Default)]
struct Fake {
    states: Vec<ComputerState>,
    refuses: bool,
    told: RefCell<Vec<String>>,
}

impl ComputerSessions for Fake {
    fn states(&self) -> Vec<ComputerState> {
        self.states.clone()
    }
    fn allow(&self, task_id: &str, request_id: &str, allow: bool) -> bool {
        let said = format!("{task_id} {request_id} {allow}");
        self.told.borrow_mut().push(said);
        !self.refuses
    }
    fn control(&self, task_id: &str, control: Control) -> bool {
        self.told
            .borrow_mut()
            .push(format!("{task_id} {control:?}"));
        !self.refuses
    }
}

fn on(state: ComputerState) -> (Fake, ComputerCard) {
    let fake = Fake {
        states: vec![state],
        ..Fake::default()
    };
    let card = ComputerCard::new(TASK, &fake);
    (fake, card)
}

#[test]
fn shows_its_own_tasks_session_alone() {
    let other = ComputerState {
        task_id: OTHER.into(),
        ..state()
    };
    let (_, mut card) = on(other.clone());
    assert!(card.state().is_none());
    assert!(!card.heard(&other));
    assert!(card.state().is_none());
    assert!(card.heard(&state()));
    assert_eq!(card.state().unwrap().action, "Using Writer.");
}

#[test]
fn folds_to_the_answer_at_once_until_the_session_goes_on() {
    let (fake, mut card) = on(asking());
    assert_eq!(card.ask().unwrap().reason, "To move the note.");
    card.answer(REQUEST, true, &fake);
    assert_eq!(*fake.told.borrow(), [format!("{TASK} {REQUEST} true")]);
    assert_eq!(card.answered(), Some(&(REQUEST.to_owned(), true)));
    card.heard(&state());
    assert!(card.answered().is_none() && card.ask().is_none());
}

#[test]
fn a_press_the_session_refuses_leaves_it_as_it_stood_with_a_line() {
    let (mut fake, mut card) = on(asking());
    fake.refuses = true;
    card.answer(REQUEST, false, &fake);
    assert_eq!((card.answered(), card.error()), (None, Some(CHANGED)));
    assert!(card.ask().is_some());

    let paused = ComputerState {
        phase: Phase::Paused,
        action: "You have it.".into(),
        ..state()
    };
    card.heard(&paused);
    card.control(Control::Resume, &fake);
    assert_eq!((card.pending(), card.error()), (None, Some(CHANGED)));
    assert_eq!(card.state(), Some(&paused));
    fake.refuses = false;
    card.control(Control::Resume, &fake);
    assert_eq!((card.pending(), card.error()), (Some("Resuming…"), None));
}

#[test]
fn takes_over_and_stops_at_once_its_picture_gone() {
    let (fake, mut card) = on(ComputerState {
        preview: seen(WRITER),
        ..state()
    });
    card.control(Control::Pause, &fake);
    assert_eq!(card.pending(), Some("Taking over…"));
    assert_eq!(card.state().unwrap().phase, Phase::Paused);
    assert!(card.seen().is_none());
    card.heard(&state());
    assert_eq!(card.pending(), None);
    card.control(Control::Stop, &fake);
    assert_eq!(card.pending(), Some("Stopping…"));
    assert_eq!(card.state().unwrap().phase, Phase::Stopped);
    assert_eq!(
        *fake.told.borrow(),
        [format!("{TASK} Pause"), format!("{TASK} Stop")]
    );
}

#[test]
fn names_its_picture_by_the_app_the_display_or_the_task() {
    let named = |target: &str, windows: bool| {
        let mut state = ComputerState {
            preview: seen(target),
            ..state()
        };
        if !windows {
            state.windows.clear();
        }
        on(state).1.seen().map(str::to_owned)
    };
    assert_eq!(named(WRITER, true).as_deref(), Some("Writer"));
    assert_eq!(
        named("desktop", true).as_deref(),
        Some("the primary display")
    );
    assert_eq!(
        named(WRITER, false).as_deref(),
        Some("Verify the desktop report")
    );
}
