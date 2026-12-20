//! What a client decides a failure by (the contract's `refusalOf`): the name of the code the workspace refused with,
//! and its why. A failure that isn't the workspace's word (the connection broke, the call was cut short) has none.

/// A refusal, as its code says it (`Refusal`): its name, as `ErrorCode`'s `_tag`, and why, where it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub name: String,
    pub why: Option<String>,
}

impl Refusal {
    pub fn new(name: impl Into<String>) -> Refusal {
        Refusal {
            name: name.into(),
            why: None,
        }
    }

    pub fn because(name: impl Into<String>, why: impl Into<String>) -> Refusal {
        Refusal {
            name: name.into(),
            why: Some(why.into()),
        }
    }

    /// Whether it is the refusal of that name, and, where given, of one of those whys (`refusedAs`).
    pub fn is(&self, name: &str, whys: &[&str]) -> bool {
        self.name == name
            && (whys.is_empty() || self.why.as_deref().is_some_and(|why| whys.contains(&why)))
    }

    /// Whether the workspace took nothing: a code, but not one that says the connection under the call closed, or that
    /// the workspace lost track of the command, which say nothing of whether it ran.
    pub fn took_nothing(&self) -> bool {
        !self.is("ConnectionClosed", &[]) && !self.is("CommandRefused", &["outcome_unknown"])
    }
}

/// A failure of a call, as the store reads it: the workspace's refusal by a code, or none.
pub trait Failure {
    fn refusal(&self) -> Option<Refusal>;
}

impl Failure for Refusal {
    fn refusal(&self) -> Option<Refusal> {
        Some(self.clone())
    }
}
