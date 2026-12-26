//! What Undo and Redo do beside a composer's words, for what is taken off it (an image, a file, a comment): the steps
//! the kit's composer history keeps (`packages/ui/src/composer/Composer/history.ts`), as far as they are not the field's
//! own. The words' steps are the kit's field's, typed on in the one it draws; this keeps the attachments' steps and the
//! words as the history last knew them (for a quote, `quote_into`).
//!
//! Where a composer is drawn, the kit's own history takes its place ([`History::kept_by`]), so Undo takes back the last of
//! the words' and the attachments' steps, in the order they happened. Without one, as in a test, it keeps the
//! attachments' alone.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

/// The words in a composer's field, and where its caret or selection was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

/// A step a composer can take back and do again: an attachment taken off, and how to put it back.
#[derive(Clone)]
pub struct Step {
    /// Puts it back where it was, as it was. False where there was nothing left to put back, as an image whose reading
    /// failed since.
    pub undo: Rc<dyn Fn() -> bool>,
    /// Takes it off again.
    pub redo: Rc<dyn Fn() -> bool>,
}

/// How many steps are kept, each way.
const KEPT: usize = 100;

/// The history a composer drawn keeps its words in: the kit's, which the attachments' steps go in too.
pub trait Keeps: Any {
    fn push(&self, step: Step);
    /// Words put in from outside the field: a step of their own.
    fn wrote(&self, before: Words, after: Words);
    /// The words as it last knew them.
    fn known(&self) -> Option<Words>;
    fn clear(&self);
    fn any(self: Rc<Self>) -> Rc<dyn Any>;
}

#[derive(Default)]
struct Inner {
    keeps: Option<Rc<dyn Keeps>>,
    undoing: Vec<Step>,
    redoing: Vec<Step>,
    words: Option<Words>,
}

/// A composer's history of what was taken off it. Clones are the same.
#[derive(Clone, Default)]
pub struct History {
    inner: Rc<RefCell<Inner>>,
}

impl History {
    pub fn new() -> History {
        History::default()
    }

    /// The drawn composer's history that takes this one's place: the one it has, or `make`'s, given the steps this one
    /// had.
    pub fn kept_by<K: Keeps>(&self, make: impl FnOnce() -> K) -> Rc<K> {
        if let Some(keeps) = self.keeps()
            && let Ok(kept) = keeps.any().downcast::<K>()
        {
            return kept;
        }
        let kept = Rc::new(make());
        let had = {
            let mut inner = self.inner.borrow_mut();
            inner.keeps = Some(kept.clone());
            std::mem::take(&mut inner.undoing)
        };
        for step in had {
            kept.push(step);
        }
        kept
    }

    fn keeps(&self) -> Option<Rc<dyn Keeps>> {
        self.inner.borrow().keeps.clone()
    }

    /// An attachment taken off: a step of its own, after which nothing is left to redo.
    pub fn push(&self, step: Step) {
        if let Some(keeps) = self.keeps() {
            return keeps.push(step);
        }
        let mut inner = self.inner.borrow_mut();
        inner.undoing.push(step);
        if inner.undoing.len() > KEPT {
            inner.undoing.remove(0);
        }
        inner.redoing.clear();
    }

    /// The words as the field wrote them: what a quote put in from outside is put ahead of.
    pub fn wrote(&self, after: Words) {
        self.inner.borrow_mut().words = Some(after);
    }

    /// The words as this history last knew them; none before the composer first shows, or once sent.
    pub fn known(&self) -> Option<Words> {
        if let Some(keeps) = self.keeps() {
            return keeps.known();
        }
        self.inner.borrow().words.clone()
    }

    /// How many steps can be taken back.
    pub fn undoable(&self) -> usize {
        self.inner.borrow().undoing.len()
    }

    /// Takes back the last attachment's step: false where it took back none.
    pub fn undo(&self) -> bool {
        self.moved(true)
    }

    /// Does again the step last taken back.
    pub fn redo(&self) -> bool {
        self.moved(false)
    }

    fn moved(&self, back: bool) -> bool {
        loop {
            let step = {
                let mut inner = self.inner.borrow_mut();
                if back {
                    inner.undoing.pop()
                } else {
                    inner.redoing.pop()
                }
            };
            let Some(step) = step else { return false };
            // An attachment with nothing left to put back is skipped, so the key does the next step.
            let did = if back { (step.undo)() } else { (step.redo)() };
            if !did {
                continue;
            }
            let mut inner = self.inner.borrow_mut();
            let to = if back {
                &mut inner.redoing
            } else {
                &mut inner.undoing
            };
            to.push(step);
            if to.len() > KEPT {
                to.remove(0);
            }
            return true;
        }
    }

    /// Forgets every step, and the words, as its message is sent.
    pub fn clear(&self) {
        if let Some(keeps) = self.keeps() {
            keeps.clear();
        }
        let mut inner = self.inner.borrow_mut();
        inner.undoing.clear();
        inner.redoing.clear();
        inner.words = None;
    }
}

/// Puts one taken off back in a list, after the nearest of those that were before it and are still there, so a change to
/// the list since (one added, or one whose reading failed) doesn't move it among the rest.
pub fn put_back<T: Clone>(
    now: &[T],
    one: &T,
    before: &[String],
    id: impl Fn(&T) -> &str,
) -> Vec<T> {
    if now.iter().any(|x| id(x) == id(one)) {
        return now.to_vec();
    }
    let after = before
        .iter()
        .rev()
        .find(|b| now.iter().any(|x| id(x) == b.as_str()));
    let at = after.map_or(0, |after| {
        now.iter()
            .position(|x| id(x) == after.as_str())
            .map_or(0, |i| i + 1)
    });
    let mut put = now.to_vec();
    put.insert(at, one.clone());
    put
}

/// Words as Markdown quotes them: each line after `> `, an empty one a bare `>`.
pub fn as_quote(words: &str) -> String {
    words
        .split('\n')
        .map(|line| {
            if line.trim().is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The words with a quote put in ahead of the caret, a blank line before it where words are, and the caret on the line
/// after it, before what followed. Spaces at the join go.
pub fn with_quote(words: &Words, quote: &str) -> Words {
    let chars: Vec<char> = words.text.chars().collect();
    let at = words.start.min(words.end).min(chars.len());
    let before: String = chars[..at].iter().collect();
    let before = before.trim_end_matches([' ', '\t']).to_owned();
    let after: String = chars[at..].iter().collect();
    let after = after.trim_start_matches([' ', '\t']);
    let gap = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let head = format!("{before}{gap}{}\n\n", as_quote(quote));
    let caret = head.chars().count();
    Words {
        text: format!("{head}{after}"),
        start: caret,
        end: caret,
    }
}

/// A quote put in a composer's words from outside its field: ahead of the caret where its history last knew it in these
/// words, else after them all. The words with it in, and the caret after it.
pub fn quote_into(history: &History, text: &str, quote: &str) -> Words {
    let length = text.chars().count();
    let before = match history.known() {
        Some(known) if known.text == text => known,
        _ => Words {
            text: text.to_owned(),
            start: length,
            end: length,
        },
    };
    let after = with_quote(&before, quote);
    match history.keeps() {
        Some(keeps) => keeps.wrote(before, after.clone()),
        None => history.wrote(after.clone()),
    }
    after
}
