//! `composer/Composer/history.ts`: what Undo and Redo do in a composer. One history of its words and of what is taken
//! off it (an image, a file, a comment), in the order they happened. Words typed on in one run are one step, and so is
//! what one composition writes; words put in otherwise (dictated, a suggestion taken, a message given back) are a
//! step each. Offsets are byte offsets of the words' UTF-8.

use std::{collections::VecDeque, rc::Rc, time::Duration};

use gpui_kit::App;

/// The words in a composer's field, and where its caret or selection was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComposerWords {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

impl ComposerWords {
    /// The words with the caret at `at`, nothing selected.
    pub fn at(text: impl Into<String>, at: usize) -> ComposerWords {
        ComposerWords {
            text: text.into(),
            start: at,
            end: at,
        }
    }

    /// The words with the caret at their end.
    pub fn caret_at_end(text: impl Into<String>) -> ComposerWords {
        let text = text.into();
        let at = text.len();
        ComposerWords::at(text, at)
    }
}

/// A step beside the words': an attachment taken off, and how to put it back. Each returns false where there was
/// nothing left to do, as an image whose reading failed since.
#[derive(Clone)]
pub struct ComposerStep {
    pub undo: Step,
    pub redo: Step,
}

/// Puts an attachment back, or takes it off again: false where there was nothing left to do.
pub type Step = Rc<dyn Fn(&mut App) -> bool>;

/// How words were changed: typed or deleted in a run that is one step; written by a composition; or otherwise
/// (`None`): a step of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerTyping {
    Insert,
    Delete,
    Compose,
}

/// How many steps are kept, each way.
const KEPT: usize = 100;
/// How long a pause ends a run of typing.
const PAUSE: Duration = Duration::from_secs(1);

#[derive(Clone)]
enum Entry {
    Attachment(ComposerStep),
    Words {
        before: ComposerWords,
        after: ComposerWords,
        typing: Option<ComposerTyping>,
        at: Duration,
    },
}

/// A composer's history of its words and attachments.
pub struct ComposerHistory {
    undoing: VecDeque<Entry>,
    redoing: VecDeque<Entry>,
    words: Option<ComposerWords>,
    /// Whether typing on joins the last step.
    joinable: bool,
    now: Box<dyn Fn() -> Duration>,
}

impl Default for ComposerHistory {
    fn default() -> ComposerHistory {
        let start = std::time::Instant::now();
        ComposerHistory::with_clock(move || start.elapsed())
    }
}

fn keep(stack: &mut VecDeque<Entry>, entry: Entry) {
    stack.push_back(entry);
    if stack.len() > KEPT {
        stack.pop_front();
    }
}

impl ComposerHistory {
    /// A history whose runs of typing are timed by `now`.
    pub fn with_clock(now: impl Fn() -> Duration + 'static) -> ComposerHistory {
        ComposerHistory {
            undoing: VecDeque::new(),
            redoing: VecDeque::new(),
            words: None,
            joinable: false,
            now: Box::new(now),
        }
    }

    /// An attachment taken off: a step of its own, after which nothing is left to redo.
    pub fn push(&mut self, step: ComposerStep) {
        keep(&mut self.undoing, Entry::Attachment(step));
        self.redoing.clear();
        self.joinable = false;
    }

    /// The words changed, from `before`: a step, or the last one gone on, where it is typing that goes on.
    pub fn wrote(
        &mut self,
        before: ComposerWords,
        after: ComposerWords,
        typing: Option<ComposerTyping>,
    ) {
        self.words = Some(after.clone());
        if before.text == after.text {
            return;
        }
        self.redoing.clear();
        let at = (self.now)();
        let joinable = self.joinable;
        self.joinable = typing.is_some();
        if let Some(Entry::Words {
            before: first,
            after: last,
            typing: was,
            at: then,
        }) = self.undoing.back_mut()
        {
            let typed = after
                .text
                .get(before.start.min(after.start)..after.start.max(before.start))
                .unwrap_or("");
            let joins = joinable
                && typing.is_some()
                && *was == typing
                && last.text == before.text
                && (typing == Some(ComposerTyping::Compose)
                    || (at.saturating_sub(*then) < PAUSE && !typed.contains('\n')));
            if joins {
                *last = after;
                *then = at;
                // A run that ends where it began, as a composition given up, is no step.
                if last.text == first.text {
                    self.undoing.pop_back();
                    self.joinable = false;
                }
                return;
            }
        }
        keep(
            &mut self.undoing,
            Entry::Words {
                before,
                after,
                typing,
                at,
            },
        );
    }

    /// A composition starts: what it writes is a step apart from what came before.
    pub fn composing(&mut self) {
        self.joinable = false;
    }

    /// The words as this history last knew them.
    pub fn known(&self) -> Option<&ComposerWords> {
        self.words.as_ref()
    }

    /// Takes back the last step: an attachment's itself, the words' by `put`. Without `put` it takes back an
    /// attachment's alone, and stops at the words'. False where it took back none.
    pub fn undo(&mut self, put: Option<&mut dyn FnMut(&ComposerWords)>, cx: &mut App) -> bool {
        self.step(true, put, cx)
    }

    /// Does again the step last taken back, as Undo does.
    pub fn redo(&mut self, put: Option<&mut dyn FnMut(&ComposerWords)>, cx: &mut App) -> bool {
        self.step(false, put, cx)
    }

    fn step(
        &mut self,
        back: bool,
        mut put: Option<&mut dyn FnMut(&ComposerWords)>,
        cx: &mut App,
    ) -> bool {
        loop {
            let from = if back {
                &mut self.undoing
            } else {
                &mut self.redoing
            };
            let Some(entry) = from.back().cloned() else {
                return false;
            };
            match &entry {
                Entry::Words { before, after, .. } => {
                    // Words that can't be put now stay as they are, and so does all that came before them.
                    let Some(put) = put.as_mut() else {
                        return false;
                    };
                    from.pop_back();
                    self.joinable = false;
                    let words = if back { before.clone() } else { after.clone() };
                    self.words = Some(words.clone());
                    keep(
                        if back {
                            &mut self.redoing
                        } else {
                            &mut self.undoing
                        },
                        entry,
                    );
                    put(&words);
                    return true;
                }
                Entry::Attachment(step) => {
                    from.pop_back();
                    self.joinable = false;
                    // One with nothing left to put back is skipped, so the key does the next step.
                    let done = if back {
                        (step.undo)(cx)
                    } else {
                        (step.redo)(cx)
                    };
                    if !done {
                        continue;
                    }
                    keep(
                        if back {
                            &mut self.redoing
                        } else {
                            &mut self.undoing
                        },
                        entry,
                    );
                    return true;
                }
            }
        }
    }

    /// Forgets every step, and the words, as its message is sent.
    pub fn clear(&mut self) {
        self.undoing.clear();
        self.redoing.clear();
        self.words = None;
        self.joinable = false;
    }
}

/// Puts one taken off back in a list, after the nearest of those that were before it and are still there.
pub fn put_back<T: Clone>(now: &[T], one: T, before: &[&str], id: impl Fn(&T) -> &str) -> Vec<T> {
    if now.iter().any(|x| id(x) == id(&one)) {
        return now.to_vec();
    }
    let after = before
        .iter()
        .rev()
        .find(|wanted| now.iter().any(|x| id(x) == **wanted));
    let at = after.map_or(0, |after| {
        now.iter()
            .position(|x| id(x) == *after)
            .map_or(0, |at| at + 1)
    });
    let mut list = now.to_vec();
    list.insert(at, one);
    list
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// Runs `f` with an app, as the steps are given one.
    fn with_app(f: impl FnOnce(&mut App)) {
        let app = crate::harness::app();
        app.update(f);
    }

    fn clocked() -> (ComposerHistory, Rc<Cell<u64>>) {
        let ms = Rc::new(Cell::new(0));
        let clock = ms.clone();
        (
            ComposerHistory::with_clock(move || Duration::from_millis(clock.get())),
            ms,
        )
    }

    #[test]
    fn typing_on_in_one_run_is_one_step_and_a_pause_starts_another() {
        with_app(|cx| {
            let (mut history, ms) = clocked();
            history.wrote(
                ComposerWords::at("", 0),
                ComposerWords::at("a", 1),
                Some(ComposerTyping::Insert),
            );
            ms.set(200);
            history.wrote(
                ComposerWords::at("a", 1),
                ComposerWords::at("ab", 2),
                Some(ComposerTyping::Insert),
            );
            ms.set(2000);
            history.wrote(
                ComposerWords::at("ab", 2),
                ComposerWords::at("abc", 3),
                Some(ComposerTyping::Insert),
            );
            let mut now = None;
            assert!(history.undo(
                Some(&mut |words: &ComposerWords| now = Some(words.clone())),
                cx
            ));
            assert_eq!(now.as_ref().unwrap().text, "ab");
            assert!(history.undo(
                Some(&mut |words: &ComposerWords| now = Some(words.clone())),
                cx
            ));
            assert_eq!(now.as_ref().unwrap().text, "");
            assert!(!history.undo(Some(&mut |_: &ComposerWords| {}), cx));
            assert!(history.redo(
                Some(&mut |words: &ComposerWords| now = Some(words.clone())),
                cx
            ));
            assert_eq!(now.unwrap().text, "ab");
        });
    }

    #[test]
    fn an_attachment_taken_off_is_a_step_between_the_words() {
        with_app(|cx| {
            let (mut history, _) = clocked();
            let back = Rc::new(Cell::new(0));
            history.wrote(ComposerWords::at("", 0), ComposerWords::at("hi", 2), None);
            let counted = back.clone();
            history.push(ComposerStep {
                undo: Rc::new(move |_: &mut App| {
                    counted.set(counted.get() + 1);
                    true
                }),
                redo: Rc::new(|_: &mut App| true),
            });
            assert!(history.undo(None, cx));
            assert_eq!(back.get(), 1);
            // Without a way to put words, it stops at the words' step.
            assert!(!history.undo(None, cx));
            let mut now = None;
            assert!(history.undo(
                Some(&mut |words: &ComposerWords| now = Some(words.clone())),
                cx
            ));
            assert_eq!(now.unwrap().text, "");
        });
    }

    #[test]
    fn an_attachment_with_nothing_left_to_put_back_is_skipped() {
        with_app(|cx| {
            let (mut history, _) = clocked();
            history.wrote(ComposerWords::at("", 0), ComposerWords::at("hi", 2), None);
            history.push(ComposerStep {
                undo: Rc::new(|_: &mut App| false),
                redo: Rc::new(|_: &mut App| true),
            });
            let mut now = None;
            assert!(history.undo(
                Some(&mut |words: &ComposerWords| now = Some(words.clone())),
                cx
            ));
            assert_eq!(now.unwrap().text, "");
        });
    }

    #[test]
    fn a_composition_given_up_is_no_step() {
        with_app(|cx| {
            let (mut history, _) = clocked();
            history.composing();
            history.wrote(
                ComposerWords::at("", 0),
                ComposerWords::at("k", 1),
                Some(ComposerTyping::Compose),
            );
            history.wrote(
                ComposerWords::at("k", 1),
                ComposerWords::at("", 0),
                Some(ComposerTyping::Compose),
            );
            assert!(!history.undo(Some(&mut |_: &ComposerWords| {}), cx));
        });
    }

    /// A composer's words and its attachments, as a consumer keeps them, with the steps they make: the web test's
    /// `composer`, its caret always at the words' end.
    struct Desk {
        history: ComposerHistory,
        list: Rc<RefCell<Vec<&'static str>>>,
        words: String,
    }

    const INSERT: Option<ComposerTyping> = Some(ComposerTyping::Insert);

    impl Desk {
        fn new(mut history: ComposerHistory) -> Desk {
            history.wrote(
                ComposerWords::caret_at_end(""),
                ComposerWords::caret_at_end(""),
                None,
            );
            Desk {
                history,
                list: Rc::new(RefCell::new(vec!["a", "b", "c"])),
                words: String::new(),
            }
        }

        fn wrote(&mut self, next: &str, typing: Option<ComposerTyping>) {
            self.history.wrote(
                ComposerWords::caret_at_end(self.words.clone()),
                ComposerWords::caret_at_end(next),
                typing,
            );
            self.words = next.into();
        }

        fn type_(&mut self, next: &str) {
            self.wrote(next, INSERT);
        }

        /// A composition, as an input method writes it: each update in turn, the last what was chosen.
        fn compose(&mut self, updates: &[&str]) {
            self.history.composing();
            for next in updates {
                self.wrote(next, Some(ComposerTyping::Compose));
            }
        }

        fn off(&mut self, one: &'static str) {
            let at = self.list.borrow().iter().position(|x| *x == one).unwrap();
            let before: Vec<&'static str> = self.list.borrow()[..at].to_vec();
            self.list.borrow_mut().remove(at);
            let (back, again) = (self.list.clone(), self.list.clone());
            self.history.push(ComposerStep {
                undo: Rc::new(move |_: &mut App| {
                    let now = put_back(&back.borrow(), one, &before, |x| x);
                    *back.borrow_mut() = now;
                    true
                }),
                redo: Rc::new(move |_: &mut App| {
                    again.borrow_mut().retain(|x| *x != one);
                    true
                }),
            });
        }

        fn undo(&mut self, cx: &mut App) -> bool {
            let words = &mut self.words;
            self.history.undo(
                Some(&mut |now: &ComposerWords| *words = now.text.clone()),
                cx,
            )
        }

        fn redo(&mut self, cx: &mut App) -> bool {
            let words = &mut self.words;
            self.history.redo(
                Some(&mut |now: &ComposerWords| *words = now.text.clone()),
                cx,
            )
        }

        fn now(&self) -> (Vec<&'static str>, &str) {
            (self.list.borrow().clone(), &self.words)
        }
    }

    /// A history whose clock goes on two seconds each time it is read: every change after a pause.
    fn paused() -> ComposerHistory {
        let ms = Cell::new(0);
        ComposerHistory::with_clock(move || {
            ms.set(ms.get() + 2000);
            Duration::from_millis(ms.get())
        })
    }

    #[test]
    fn takes_back_words_and_attachments_in_turn_last_first_and_redo_does_them_again_the_other_way()
    {
        with_app(|cx| {
            let mut c = Desk::new(ComposerHistory::default());
            c.type_("Look");
            c.off("b");
            c.type_("Look at this");
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "c"], "Look"));
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "b", "c"], "Look"));
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "b", "c"], ""));
            assert!(!c.undo(cx));
            assert!(c.redo(cx));
            assert!(c.redo(cx));
            assert_eq!(c.now(), (vec!["a", "c"], "Look"));
            assert!(c.redo(cx));
            assert_eq!(c.now(), (vec!["a", "c"], "Look at this"));
            assert!(!c.redo(cx));
        });
    }

    #[test]
    fn takes_back_a_letter_typed_and_deleted_after_an_attachment_went_before_the_attachment() {
        with_app(|cx| {
            let mut c = Desk::new(paused());
            c.type_("Look");
            c.off("b");
            c.type_("Look!");
            c.wrote("Look", Some(ComposerTyping::Delete));
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "c"], "Look!"));
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "c"], "Look"));
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "b", "c"], "Look"));
        });
    }

    #[test]
    fn makes_one_step_of_a_run_of_typing_and_a_new_one_after_a_pause_a_new_line_or_something_else_done()
     {
        with_app(|cx| {
            let (history, ms) = clocked();
            let mut c = Desk::new(history);
            c.type_("L");
            c.type_("Lo");
            c.type_("Look");
            ms.set(5000);
            c.type_("Look at");
            c.type_("Look at\n");
            c.wrote("Look at\nit", None);
            for words in ["Look at\n", "Look at", "Look", ""] {
                assert!(c.undo(cx));
                assert_eq!(c.now().1, words);
            }
        });
    }

    #[test]
    fn makes_one_step_of_what_a_composition_writes_whatever_its_pauses_apart_from_what_came_before_it()
     {
        with_app(|cx| {
            let mut c = Desk::new(paused());
            c.type_("Look ");
            // かんじ, written letter by letter, then 漢字 chosen: one step, as the field had it.
            c.compose(&[
                "Look k",
                "Look か",
                "Look かn",
                "Look かん",
                "Look かんj",
                "Look かんじ",
                "Look 漢字",
            ]);
            c.compose(&["Look 漢字d", "Look 漢字で"]);
            // An accent's dead key, then its letter.
            c.compose(&["Look 漢字で´", "Look 漢字でé"]);
            assert!(c.undo(cx));
            assert_eq!(c.now().1, "Look 漢字で");
            assert!(c.undo(cx));
            assert_eq!(c.now().1, "Look 漢字");
            assert!(c.undo(cx));
            assert_eq!(c.now().1, "Look ");
            assert!(c.redo(cx));
            assert_eq!(c.now().1, "Look 漢字");
        });
    }

    #[test]
    fn makes_no_step_of_a_composition_given_up_where_it_ends_as_it_began() {
        with_app(|cx| {
            let mut c = Desk::new(ComposerHistory::default());
            c.wrote("Look", None);
            c.compose(&["Lookk", "Lookか", "Look"]);
            c.off("b");
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "b", "c"], "Look"));
            assert!(c.undo(cx));
            assert_eq!(c.now().1, "");
        });
    }

    #[test]
    fn takes_back_no_words_without_anywhere_to_put_them_as_while_they_are_dictated_and_stops_there()
    {
        with_app(|cx| {
            let mut c = Desk::new(ComposerHistory::default());
            c.off("a");
            c.wrote("Look", None);
            c.off("b");
            assert!(c.history.undo(None, cx));
            assert_eq!(c.now(), (vec!["b", "c"], "Look"));
            assert!(!c.history.undo(None, cx));
            assert_eq!(c.now(), (vec!["b", "c"], "Look"));
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["b", "c"], ""));
            assert!(c.undo(cx));
            assert_eq!(c.now(), (vec!["a", "b", "c"], ""));
        });
    }

    #[test]
    fn forgets_what_could_be_redone_once_the_words_change_or_something_else_is_taken_off() {
        with_app(|cx| {
            let mut c = Desk::new(ComposerHistory::default());
            c.off("a");
            assert!(c.undo(cx));
            c.type_("New words");
            assert!(!c.redo(cx));
            assert!(c.undo(cx));
            c.off("c");
            assert!(!c.redo(cx));
            assert_eq!(c.now(), (vec!["a", "b"], ""));
        });
    }

    #[test]
    fn keeps_no_step_past_a_send_and_no_words_until_its_composer_shows_again() {
        with_app(|cx| {
            let mut history = ComposerHistory::default();
            history.wrote(
                ComposerWords::caret_at_end(""),
                ComposerWords::caret_at_end("x"),
                None,
            );
            history.clear();
            assert_eq!(history.known(), None);
            assert!(!history.undo(Some(&mut |_: &ComposerWords| {}), cx));
        });
    }

    #[test]
    fn keeps_the_last_hundred_steps() {
        with_app(|cx| {
            let mut history = ComposerHistory::default();
            let undone = Rc::new(Cell::new(0));
            for _ in 0..120 {
                let undone = undone.clone();
                history.push(ComposerStep {
                    undo: Rc::new(move |_: &mut App| {
                        undone.set(undone.get() + 1);
                        true
                    }),
                    redo: Rc::new(|_: &mut App| true),
                });
            }
            while history.undo(Some(&mut |_: &ComposerWords| {}), cx) {}
            assert_eq!(undone.get(), 100);
        });
    }

    #[test]
    fn one_taken_off_goes_back_after_the_nearest_before_it_still_there() {
        let now = ["a", "c"];
        assert_eq!(put_back(&now, "b", &["a"], |x| x), ["a", "b", "c"]);
        assert_eq!(put_back(&now, "b", &["z"], |x| x), ["b", "a", "c"]);
        assert_eq!(put_back(&now, "a", &[], |x| x), ["a", "c"]);
        // A, still being read, then B and C; B is taken off, then A's reading fails: B comes back before C.
        assert_eq!(put_back(&["c"], "b", &["a"], |x| x), ["b", "c"]);
        assert_eq!(
            put_back(&["a", "new", "c"], "b", &["a"], |x| x),
            ["a", "b", "new", "c"]
        );
        assert_eq!(put_back(&["a", "b"], "b", &["a"], |x| x), ["a", "b"]);
    }
}
