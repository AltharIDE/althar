//! The token a Wayland desktop gives with a click on what isn't Althar's window (a notification, its launcher), by which
//! alone the window may come forward (xdg-activation): kept from who hears the click to the window that comes forward for
//! it. Nowhere else gives one, and then a window comes forward as it does.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The argument a second launch hands its token to the first by.
const HANDED: &str = "--althar-activation-token=";

/// What a launch is given its token in, by the desktop.
const GIVEN_IN: &str = "XDG_ACTIVATION_TOKEN";

/// How long one is any good: a desktop forgets it a few seconds after the click, and then a window asks as it would with none.
const GOOD_FOR: Duration = Duration::from_secs(5);

static GIVEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// A click came with `token`.
pub fn give(token: &str) {
    if !token.is_empty() {
        let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
        *given = Some((token.to_owned(), Instant::now()));
    }
}

/// The token of the click the window comes forward for, once.
pub fn take() -> Option<String> {
    let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
    let (token, at) = given.take()?;
    (at.elapsed() < GOOD_FOR).then_some(token)
}

/// What a launch hands the one already open, `token` being its own: its arguments, and the token.
pub fn handing(arguments: &[String], token: Option<&str>) -> Vec<String> {
    let mut all = arguments.to_vec();
    all.extend((token.filter(|token| !token.is_empty())).map(|token| format!("{HANDED}{token}")));
    all
}

/// The token this launch was given.
pub fn of_this_launch() -> Option<String> {
    std::env::var(GIVEN_IN).ok()
}

/// Keeps the token among what another launch handed over.
pub fn handed(arguments: &[String]) {
    if let Some(token) = arguments.iter().find_map(|one| one.strip_prefix(HANDED)) {
        give(token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launchs_token_goes_to_the_window_once() {
        let link = ["althar://threads/thr_1".to_owned()];
        assert_eq!(handing(&link, None), link);
        assert_eq!(handing(&link, Some("")), link);
        handed(&handing(&link, Some("token-1")));
        assert_eq!(take().as_deref(), Some("token-1"));
        assert_eq!(take(), None);
        handed(&link);
        assert_eq!(take(), None);
    }
}
