//! A note said once for the whole profile, whichever window asks first (apps/desktop/src/main/preferences/claimOnce.ts):
//! the first ask claims it at once, before it is kept on disk, so two asking together, or one after another while the
//! write is under way, never both get it. Kept after, so a later launch knows too.

use std::sync::Mutex;

#[derive(Debug, Default)]
pub struct ClaimOnce {
    asked: Mutex<bool>,
}

impl ClaimOnce {
    /// True for the first ask in the profile's life where it wasn't said before (`said`), which then keeps it (`keep`);
    /// false for every other.
    pub fn claim(&self, said: impl FnOnce() -> bool, keep: impl FnOnce()) -> bool {
        let mut asked = self.asked.lock().unwrap_or_else(|held| held.into_inner());
        if *asked {
            return false;
        }
        *asked = true;
        if said() {
            return false;
        }
        keep();
        true
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn claims_it_once_and_only_where_it_wasnt_said_before() {
        let kept = Cell::new(0);
        let once = ClaimOnce::default();
        assert!(once.claim(|| false, || kept.set(kept.get() + 1)));
        assert!(!once.claim(|| false, || kept.set(kept.get() + 1)));
        assert_eq!(kept.get(), 1);
        let said = ClaimOnce::default();
        assert!(!said.claim(|| true, || kept.set(kept.get() + 1)));
        assert!(!said.claim(|| false, || kept.set(kept.get() + 1)));
        assert_eq!(kept.get(), 1);
    }
}
