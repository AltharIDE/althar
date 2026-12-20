//! What a sentence gives back where an element sits inside it (`['Press ', key, ' to send']`), and a table of words
//! looked up by a key it doesn't know ahead.
//!
//! A sentence's function is a field, a plain `fn`, so it can't be generic: an element it places is a `Slot`, and the
//! method that calls it puts each element it was given in one (`Slots`) and takes them back out where they landed.

use std::{borrow::Cow, cell::RefCell, fmt};

/// A piece of a sentence: its words, or an element the caller gave it, where it falls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part<T> {
    Words(Cow<'static, str>),
    Item(T),
}

/// Where a sentence places an element its caller gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot(usize);

/// The elements a call was given, each in its slot until the sentence says where it goes.
pub(crate) struct Slots<T> {
    items: RefCell<Vec<Option<T>>>,
}

impl<T> Slots<T> {
    pub(crate) fn new() -> Self {
        Self {
            items: RefCell::new(Vec::new()),
        }
    }

    pub(crate) fn put(&self, item: T) -> Slot {
        let mut items = self.items.borrow_mut();
        items.push(Some(item));
        Slot(items.len() - 1)
    }

    /// The sentence's parts with each element back where its slot was. A sentence places each element once.
    pub(crate) fn fill(self, parts: Vec<Part<Slot>>) -> Vec<Part<T>> {
        let mut items = self.items.into_inner();
        parts
            .into_iter()
            .filter_map(|part| match part {
                Part::Words(words) => Some(Part::Words(words)),
                Part::Item(Slot(at)) => {
                    let item = items.get_mut(at).and_then(Option::take);
                    debug_assert!(item.is_some(), "a sentence placed an element twice");
                    item.map(Part::Item)
                }
            })
            .collect()
    }
}

/// A table of words by a key the locale doesn't fix, as `Record<string, string>` is: what it holds under each.
#[derive(Clone, Copy, Debug)]
pub struct Dict<V: 'static>(pub(crate) &'static [(&'static str, V)]);

impl<V: Copy> Dict<V> {
    /// What it holds under a key, where it holds anything.
    pub fn get(&self, key: &str) -> Option<V> {
        self.0
            .iter()
            .find(|(each, _)| *each == key)
            .map(|(_, value)| *value)
    }

    /// Each key and what it holds, in the locale's order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, V)> + '_ {
        self.0.iter().copied()
    }
}

/// A number or a word, where a sentence takes either, as `number | 'failed'` is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumOrStr<'a> {
    Num(f64),
    Str(&'a str),
}

// The generator reads one as TypeScript narrows it: where no sentence does so in a way, that method goes unused.
#[allow(dead_code)]
impl NumOrStr<'_> {
    /// It, where TypeScript knows it is a number.
    pub(crate) fn num(self) -> f64 {
        match self {
            NumOrStr::Num(value) => value,
            NumOrStr::Str(_) => f64::NAN,
        }
    }

    /// It, where TypeScript knows it is a word.
    pub(crate) fn text(&self) -> &str {
        match self {
            NumOrStr::Num(_) => "",
            NumOrStr::Str(text) => text,
        }
    }

    /// Whether JavaScript reads it as true: a number but 0 and NaN, a word but the empty one.
    pub(crate) fn truthy(self) -> bool {
        match self {
            NumOrStr::Num(value) => crate::js::truthy(value),
            NumOrStr::Str(text) => !text.is_empty(),
        }
    }
}

impl fmt::Display for NumOrStr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NumOrStr::Num(value) => crate::js::Num(*value).fmt(f),
            NumOrStr::Str(text) => f.write_str(text),
        }
    }
}
