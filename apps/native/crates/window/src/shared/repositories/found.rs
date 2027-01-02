//! The repositories main found where people keep code (the renderer's `shared/repositories/found.ts`): the first screen
//! offers them, and so does a new project. Each is known by main's id and where it is, never by its path.

use jiff::Timestamp;

use crate::shared::words::ago;

/// What else says which one it is: its branch, and when it was last worked on (in milliseconds since the epoch; none or
/// 0 for never).
pub fn facts_of(branch: Option<&str>, worked: i64, now: Timestamp) -> String {
    let when = (worked > 0)
        .then(|| Timestamp::from_millisecond(worked).ok())
        .flatten()
        .map(|worked| ago(&worked.to_string(), now));
    [branch.map(str::to_owned), when]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_its_branch_and_when_it_was_last_worked_on() {
        let now: Timestamp = "2026-12-21T12:00:00Z".parse().unwrap();
        let two_hours = now.as_millisecond() - 2 * 3_600_000;
        assert_eq!(facts_of(Some("main"), two_hours, now), "main · 2h ago");
        assert_eq!(facts_of(Some("main"), 0, now), "main");
        assert_eq!(facts_of(None, two_hours, now), "2h ago");
        assert_eq!(facts_of(None, 0, now), "");
    }
}
