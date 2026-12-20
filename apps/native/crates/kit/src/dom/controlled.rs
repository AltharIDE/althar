//! State a parent may drive (`useControlled`): controlled when a value is given, otherwise kept here from where it
//! started. A change is said either way, to the parent's `on_change`; only one kept here is made here. `None` given is
//! "not driven": a parent that drives "nothing chosen" gives `Some(None)` of an `Option`.

/// State a parent may drive. Keep it in the part's own state, and read it with what the parent gives each render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Controlled<T> {
    own: T,
    driven: Option<bool>,
}

impl<T: Clone> Controlled<T> {
    pub fn new(initial: T) -> Self {
        Controlled {
            own: initial,
            driven: None,
        }
    }

    /// What shows: the value given, or the one kept here. A component that changes between kept and driven is told so
    /// in debug builds, once each way: decide once.
    pub fn value<'a>(&'a mut self, given: Option<&'a T>) -> &'a T {
        let driven = given.is_some();
        if let Some(was) = self.driven.replace(driven)
            && was != driven
            && cfg!(debug_assertions)
        {
            let say = |driven: bool| if driven { "controlled" } else { "uncontrolled" };
            eprintln!(
                "A component changed from {} to {}. Decide once.",
                say(was),
                say(driven)
            );
        }
        given.unwrap_or(&self.own)
    }

    /// A change: kept here where nothing drives it, and said to `on_change` either way.
    pub fn set(&mut self, next: T, driven: bool, on_change: Option<&dyn Fn(&T)>) {
        if let Some(on_change) = on_change {
            on_change(&next);
        }
        if !driven {
            self.own = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn keeps_its_own_from_the_start_given_where_no_value_is_given_and_says_each_change() {
        let heard = RefCell::new(Vec::new());
        let mut state = Controlled::new(Some("first"));
        assert_eq!(state.value(None), &Some("first"));
        state.set(
            None,
            false,
            Some(&|next: &Option<&str>| heard.borrow_mut().push(*next)),
        );
        assert_eq!(state.value(None), &None);
        assert_eq!(*heard.borrow(), vec![None]);
    }

    #[test]
    fn shows_the_value_given_and_only_says_a_change_for_the_parent_to_make() {
        let heard = RefCell::new(Vec::new());
        let mut state = Controlled::new("first");
        assert_eq!(state.value(Some(&"given")), &"given");
        state.set(
            "next",
            true,
            Some(&|next: &&str| heard.borrow_mut().push(*next)),
        );
        assert_eq!(state.value(Some(&"given")), &"given");
        assert_eq!(*heard.borrow(), vec!["next"]);
        assert_eq!(state.value(Some(&"next")), &"next");
    }
}
