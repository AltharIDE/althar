//! How much work one question may take, as the TypeScript counts it too. A line can be written so that reading it would
//! take hours (`xargs xargs xargs …`, a hundred `cd`s to folders that aren't there) or run out of stack (`eval eval eval …`),
//! so everything that goes back over a line counts what it does here, and a question that runs out is refused by whoever
//! asked it. A line a person or an agent writes in earnest comes nowhere near these.

use std::cell::Cell;

/// How much one question may take, in characters read or folders looked at.
const MOST: u64 = 16 * 1024 * 1024;

/// How deep a line may hand another to a shell, or a command another command.
const DEEPEST: u32 = 64;

/// What is left of a question's work.
#[derive(Debug)]
pub struct Effort {
    left: Cell<u64>,
    depth: Cell<u32>,
    over: Cell<bool>,
}

impl Default for Effort {
    fn default() -> Self {
        Self {
            left: Cell::new(MOST),
            depth: Cell::new(0),
            over: Cell::new(false),
        }
    }
}

impl Effort {
    /// Takes some of what is left, and says whether the work may go on.
    pub fn spend(&self, amount: usize) -> bool {
        match self.left.get().checked_sub(amount as u64) {
            Some(left) if !self.over.get() => {
                self.left.set(left);
                true
            }
            _ => {
                self.over.set(true);
                false
            }
        }
    }

    /// Goes one level down for as long as the answer is kept; none where that is too deep.
    pub fn deeper(&self) -> Option<Deeper<'_>> {
        if self.over.get() || self.depth.get() >= DEEPEST {
            self.over.set(true);
            return None;
        }
        self.depth.set(self.depth.get() + 1);
        Some(Deeper(self))
    }

    /// Whether it ran out: what was read since is not to be relied on.
    pub fn is_over(&self) -> bool {
        self.over.get()
    }
}

/// A level down, until it is dropped.
#[derive(Debug)]
pub struct Deeper<'a>(&'a Effort);

impl Drop for Deeper<'_> {
    fn drop(&mut self) {
        self.0.depth.set(self.0.depth.get().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_over_once_it_runs_out() {
        let effort = Effort::default();
        assert!(effort.spend(1));
        assert!(!effort.spend(usize::MAX));
        assert!(!effort.spend(0));
        assert!(effort.is_over());
    }

    #[test]
    fn goes_only_so_deep() {
        let effort = Effort::default();
        let levels: Vec<_> = (0..DEEPEST).map(|_| effort.deeper()).collect();
        assert!(levels.iter().all(Option::is_some) && !effort.is_over());
        assert!(effort.deeper().is_none() && effort.is_over());
        drop(levels);
        assert!(effort.deeper().is_none());
    }
}
