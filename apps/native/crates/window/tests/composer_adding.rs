//! What the person drops on a composer, pastes into it or picks (`useAttachments.ts`' `add`), and Undo of what is taken
//! off it, behind the drawn composer's own history.

mod support;

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use althar_window::host::{AddedFrom, FakeHost, Hosted};
use althar_window::shared::composer::attachments::{Added, Attachments, Receiver};
use althar_window::shared::composer::drafts::Drafts;
use althar_window::shared::composer::history::{History, Keeps, Step, Words, quote_into};
use althar_window::shared::items::images::Previews;
use althar_window::state::Saved;
use althar_words::words;
use support::{Opened, opened, opened_as};

const DRAFT: &str = "thread:t1";

/// Each chip by its name, with whether it is still read.
type Chips = Vec<(String, bool)>;

struct Adding {
    opened: Opened,
    drafts: Drafts,
    attachments: Attachments,
    host: Hosted,
}

fn adding() -> Adding {
    let opened = opened();
    let drafts = Drafts::new(&Saved::in_memory(), &opened.scope);
    let previews = Rc::new(RefCell::new(Previews::default()));
    Adding {
        attachments: Attachments::new(DRAFT, &drafts, previews, &opened.scope),
        host: Rc::new(FakeHost::default()),
        drafts,
        opened,
    }
}

fn receiver(takes: Option<bool>) -> Receiver {
    Receiver {
        name: "Codex".into(),
        takes,
    }
}

fn dropped(name: &str) -> Added {
    Added {
        name: name.into(),
        from: AddedFrom::Path(format!("/home/me/{name}").into()),
        picture: name.ends_with(".png"),
    }
}

impl Adding {
    fn add(&self, added: Vec<Added>, takes: Option<bool>) {
        self.attachments.add(added, &receiver(takes), &self.host);
    }

    /// The images and files waiting, each with whether it is still read.
    fn waiting(&self) -> (Chips, Chips) {
        let draft = self.drafts.draft_of(DRAFT);
        (
            draft
                .images
                .iter()
                .map(|one| (one.name.clone(), one.ready.is_none()))
                .collect(),
            draft
                .files
                .iter()
                .map(|one| (one.name.clone(), one.ready.is_none()))
                .collect(),
        )
    }
}

fn named(name: &str, reading: bool) -> Chips {
    vec![(name.to_owned(), reading)]
}

#[test]
fn a_picture_and_a_file_show_at_once_and_go_with_the_message_once_read() {
    let a = adding();
    a.add(vec![dropped("shot.png"), dropped("notes.txt")], None);
    assert_eq!(
        a.waiting(),
        (named("shot.png", true), named("notes.txt", true))
    );
    a.opened.runtime.run();
    assert_eq!(
        a.waiting(),
        (named("shot.png", false), named("notes.txt", false))
    );
    let going = a
        .attachments
        .take(&receiver(None), false)
        .expect("it can go");
    assert_eq!((going.sent.len(), going.files.len()), (1, 1));
    assert_eq!(going.attached[0].id, "attached:notes.txt");
}

#[test]
fn a_picture_for_an_agent_that_takes_none_goes_as_a_file_but_one_pasted_has_none_behind_it() {
    let a = adding();
    a.add(vec![dropped("shot.png")], Some(false));
    a.opened.runtime.run();
    assert_eq!(a.waiting(), (vec![], named("shot.png", false)));

    let pasted = Added {
        name: String::new(),
        from: AddedFrom::Bytes(vec![1, 2, 3].into()),
        picture: true,
    };
    a.add(vec![pasted], Some(false));
    a.opened.runtime.run();
    assert_eq!(a.waiting(), (vec![], named("shot.png", false)));
    let images = &words().app.conversation.images;
    assert_eq!(a.attachments.note(), Some(images.refused("Codex")));
}

#[test]
fn one_that_cant_be_read_goes_with_a_line_saying_why() {
    let a = adding();
    a.add(vec![dropped("broken.png")], Some(true));
    a.opened.runtime.run();
    assert_eq!(a.waiting(), (vec![], vec![]));
    let images = &words().app.conversation.images;
    assert_eq!(a.attachments.note(), Some(images.unreadable("broken.png")));
}

/// A drawn composer's history, in small: it notes what goes in it.
#[derive(Default)]
struct Drawn {
    steps: RefCell<Vec<Step>>,
    wrote: RefCell<Vec<(String, String)>>,
}

impl Keeps for Drawn {
    fn push(&self, step: Step) {
        self.steps.borrow_mut().push(step);
    }
    fn wrote(&self, before: Words, after: Words) {
        self.wrote.borrow_mut().push((before.text, after.text));
    }
    fn known(&self) -> Option<Words> {
        None
    }
    fn clear(&self) {
        self.steps.borrow_mut().clear();
    }
    fn any(self: Rc<Self>) -> Rc<dyn Any> {
        self
    }
}

#[test]
fn what_is_taken_off_is_a_step_of_the_drawn_composers_history_which_undo_puts_back() {
    let a = adding();
    a.add(vec![dropped("notes.txt"), dropped("more.txt")], None);
    a.opened.runtime.run();
    let ids: Vec<String> = a
        .drafts
        .draft_of(DRAFT)
        .files
        .iter()
        .map(|one| one.id.clone())
        .collect();
    // One taken off before the composer is first drawn is there too.
    a.attachments.remove_file(&ids[0]);
    let drawn = a.drafts.history(DRAFT).kept_by(Drawn::default);
    a.attachments.remove_file(&ids[1]);
    assert_eq!(drawn.steps.borrow().len(), 2);
    let again = a.drafts.history(DRAFT).kept_by(Drawn::default);
    assert!(Rc::ptr_eq(&drawn, &again), "the draft keeps the one it has");
    let steps = drawn.steps.borrow();
    assert!(steps.iter().rev().all(|step| (step.undo)()));
    assert_eq!(
        a.waiting().1,
        [named("notes.txt", false), named("more.txt", false)].concat()
    );
}

#[test]
fn words_quoted_are_a_step_of_the_drawn_composers_history() {
    let history = History::new();
    let drawn = history.kept_by(Drawn::default);
    let after = quote_into(&history, "Mine", "Theirs");
    assert_eq!(
        *drawn.wrote.borrow(),
        [("Mine".to_owned(), after.text.clone())]
    );
}

/// A window on another computer's workspace: a picture goes, and a file says it doesn't go there yet.
#[test]
fn says_a_file_does_not_go_to_a_workspace_on_another_computer() {
    let mut a = adding();
    let away = opened_as("far", Default::default());
    a.attachments = a.attachments.clone().on(&away.workspace);
    a.add(vec![dropped("shot.png"), dropped("notes.txt")], None);
    a.opened.runtime.run();
    assert_eq!(a.waiting(), (named("shot.png", false), vec![]));
    let said = words().app.conversation.files.elsewhere("notes.txt");
    assert_eq!(a.attachments.note(), Some(said));
}
