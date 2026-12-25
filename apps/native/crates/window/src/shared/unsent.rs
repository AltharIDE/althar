//! The person's words that didn't go through, there to send again (packages/ui's `lib/dom/unsent.ts`): a name the
//! runtime refused, kept by whose it is until another is said of it.

use std::collections::HashMap;

use crate::model::{Scope, State};

#[derive(Default)]
struct Held {
    /// Goes up with each thing said, so a refusal knows whether its words are the last.
    said: u64,
    of: HashMap<String, Words>,
}

struct Words {
    at: u64,
    words: String,
    refused: bool,
}

#[derive(Clone)]
pub struct Unsent(State<Held>);

/// Words on their way: let go of where they go through, or given back.
#[must_use = "its answer says whether the words went through"]
pub struct Sending {
    held: State<Held>,
    of: String,
    at: u64,
}

impl Unsent {
    pub fn new(scope: &Scope) -> Unsent {
        Unsent(State::new(Held::default(), scope))
    }

    /// `words` go out for `of`, in the place of those refused before.
    pub fn say(&self, of: &str, words: &str) -> Sending {
        let at = self.0.update(|held| {
            held.said += 1;
            let words = Words {
                at: held.said,
                words: words.to_owned(),
                refused: false,
            };
            held.of.insert(of.to_owned(), words);
            held.said
        });
        Sending {
            held: self.0.clone(),
            of: of.to_owned(),
            at,
        }
    }

    /// What was last said of `of`, where it didn't go through.
    pub fn of(&self, of: &str) -> Option<String> {
        self.0.read(|held| {
            let said = held.of.get(of).filter(|said| said.refused)?;
            Some(said.words.clone())
        })
    }
}

impl Sending {
    /// It is answered. Words said since are the ones that count.
    pub fn went(self, through: bool) {
        self.held.update_if(|held| {
            let Some(said) = held.of.get_mut(&self.of).filter(|said| said.at == self.at) else {
                return false;
            };
            if through {
                held.of.remove(&self.of);
                return false;
            }
            said.refused = true;
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use althar_store::testing::TestRuntime;

    use super::*;

    fn unsent() -> Unsent {
        Unsent::new(&Scope::counted(TestRuntime::new().runtime()).0)
    }

    #[test]
    fn gives_back_the_words_refused_until_others_are_said() {
        let unsent = unsent();
        let sent = unsent.say("a", "One");
        assert_eq!(unsent.of("a"), None);
        sent.went(false);
        assert_eq!(unsent.of("a").as_deref(), Some("One"));
        assert_eq!(unsent.of("b"), None);
        let sent = unsent.say("a", "Two");
        assert_eq!(unsent.of("a"), None);
        sent.went(true);
        assert_eq!(unsent.of("a"), None);
        assert!(unsent.0.read(|held| held.of.is_empty()));
    }

    /// A refusal that comes after others were said is of words no longer wanted.
    #[test]
    fn keeps_only_the_last_said() {
        let unsent = unsent();
        let (first, last) = (unsent.say("a", "One"), unsent.say("a", "Two"));
        first.went(false);
        assert_eq!(unsent.of("a"), None);
        last.went(false);
        assert_eq!(unsent.of("a").as_deref(), Some("Two"));
    }
}
