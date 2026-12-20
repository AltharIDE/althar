//! Lifecycles as data: the states a row is made in, and the edges it may move along, in the order the TypeScript draws
//! them (`@althar/domain`'s lifecycles.ts). A state with no edges is terminal. The lifecycles themselves are generated
//! (`generated/lifecycles.rs`), through `lifecycle!`; another crate may draw its own, as the worker ledger does.

use std::error::Error;
use std::fmt::{self, Display};

use crate::vocabulary::Vocabulary;

/// A lifecycle: where its rows start, and the edges each state may move along.
#[derive(Debug)]
pub struct Lifecycle<S: 'static> {
    /// Its name, as a sentence says it: `node attempt`.
    pub name: &'static str,
    /// The states a row is made in.
    pub starts: &'static [S],
    /// Every state, each with the states it may move to, in the order the TypeScript draws them.
    pub edges: &'static [(S, &'static [S])],
}

impl<S: Vocabulary> Lifecycle<S> {
    /// Every state it knows, in the order its edges are drawn.
    pub fn states(&self) -> impl Iterator<Item = S> + '_ {
        self.edges.iter().map(|(state, _)| *state)
    }

    /// Where a state may move to: nothing for a terminal state, or one the lifecycle doesn't draw.
    pub fn edges_from(&self, from: S) -> &'static [S] {
        self.edges
            .iter()
            .find(|(state, _)| *state == from)
            .map_or(&[], |(_, to)| to)
    }

    /// Whether a row may move from `from` to `to`.
    pub fn can_transition(&self, from: S, to: S) -> bool {
        self.edges_from(from).contains(&to)
    }

    /// Whether nothing leaves `state`.
    pub fn is_terminal(&self, state: S) -> bool {
        self.edges_from(state).is_empty()
    }

    /// `to`, where the lifecycle allows the move, and `InvalidTransition` otherwise.
    pub fn transition(&self, from: S, to: S) -> Result<S, InvalidTransition> {
        if self.can_transition(from, to) {
            Ok(to)
        } else {
            Err(InvalidTransition {
                lifecycle: self.name,
                from: from.as_str(),
                to: to.as_str(),
            })
        }
    }

    /// Whether a row may be made in `state`.
    pub fn starts_in(&self, state: S) -> bool {
        self.starts.contains(&state)
    }

    /// Whether a move to `to` from where a row stood is one the lifecycle draws, as the runtime's `move` checks it
    /// (packages/runtime/src/store/records/records.ts): `stood` is the state as the store holds it, so it may be one
    /// the lifecycle doesn't know, as one a newer release wrote, which draws no edge. Staying where it stands is no
    /// edge, and always drawn.
    pub fn drawn(&self, stood: &str, to: S) -> bool {
        stood == to.as_str()
            || S::from_word(stood).is_some_and(|from| self.can_transition(from, to))
    }

    /// The lifecycle's name with its article, to begin a sentence: `A task`, `An issue draft`.
    pub fn an(&self) -> String {
        let article = if self.name.starts_with(['a', 'e', 'i', 'o', 'u']) {
            "An"
        } else {
            "A"
        };
        format!("{article} {}", self.name)
    }
}

/// A move a lifecycle doesn't allow, as `transition` refuses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidTransition {
    /// The lifecycle's name.
    pub lifecycle: &'static str,
    /// Where the row stood.
    pub from: &'static str,
    /// Where it was to move.
    pub to: &'static str,
}

impl Display for InvalidTransition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the {} lifecycle draws no edge from {} to {}",
            self.lifecycle, self.from, self.to
        )
    }
}

impl Error for InvalidTransition {}

/// Writes a lifecycle as a static `Lifecycle` of its states' vocabulary: its name, the states it starts in, and each
/// state's edges, by the vocabulary's variants, in the order given.
macro_rules! lifecycle {
    (
        $(#[$doc:meta])*
        $static:ident: $state:ident = $name:literal;
        starts [$($start:ident),+ $(,)?];
        edges {
            $($from:ident => [$($to:ident),* $(,)?],)+
        }
    ) => {
        $(#[$doc])*
        pub static $static: $crate::lifecycle::Lifecycle<$state> = $crate::lifecycle::Lifecycle {
            name: $name,
            starts: &[$($state::$start,)+],
            edges: &[$(($state::$from, &[$($state::$to,)*]),)+],
        };
    };
}

pub(crate) use lifecycle;
