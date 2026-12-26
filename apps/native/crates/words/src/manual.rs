//! The few sentences the generator can't say in Rust, written by hand from their TypeScript. Each says why it is here;
//! the generator stops, naming the key, when one it refuses isn't, and the golden test holds each to what Bun says.

use crate::args::Doing;
use crate::generated::{AppProjectsSetup, AppTaskReports};
use crate::{Part, Slot, Slots};

/// `kit.coordinator.automationCard.untimed`, by hand because it reads `next` with a regular expression's `exec`,
/// `/ at \d{1,2}:\d{2}$/`: the time at its end, which is dropped where `when` ends with the same time.
pub(crate) fn kit_coordinator_automation_card_untimed(next: &str, when: &str) -> String {
    match time_at_end(next) {
        Some(at) if when.ends_with(at) => next[..next.len() - at.len()].to_string(),
        _ => next.to_string(),
    }
}

/// What `/ at \d{1,2}:\d{2}$/` matches at the end of the words, where it does. Only one can: what comes before a time
/// of two digits is one of them, not the space a time of one would need.
fn time_at_end(words: &str) -> Option<&str> {
    let bytes = words.as_bytes();
    let digits = |from: usize, to: usize| bytes[from..to].iter().all(u8::is_ascii_digit);
    let n = bytes.len();
    if n < 3 || !digits(n - 2, n) || bytes[n - 3] != b':' {
        return None;
    }
    [2, 1].into_iter().find_map(|hours| {
        let start = (n - 3).checked_sub(hours + 4)?;
        (digits(n - 3 - hours, n - 3) && &bytes[start..start + 4] == b" at ")
            .then(|| &words[start..])
    })
}

/// `kit.board.callCard.key`, by hand because `String.fromCharCode` is a conversion of JavaScript's own: the number
/// made a 16-bit code unit (truncated, modulo 2¹⁶, nothing where it isn't finite), one letter from `A` on.
pub(crate) fn kit_board_call_card_key(i: f64) -> String {
    let sum = 65.0 + i;
    let unit = if sum.is_finite() {
        sum.trunc().rem_euclid(65536.0) as u32
    } else {
        0
    };
    // A lone half of a surrogate pair is no character Rust can hold; the letters a board has are far below them.
    char::from_u32(unit)
        .unwrap_or(char::REPLACEMENT_CHARACTER)
        .to_string()
}

/// `app.projects.setup.putsOn`'s function, by hand because it gives back an object the caller reads (`Doing`), which
/// borrows the host it was given: a lifetime the generator's signatures don't say.
pub(crate) type AppProjectsSetupPutsOnFn = for<'a> fn(Option<&'a str>) -> Doing<'a>;

pub(crate) fn app_projects_setup_puts_on(host: Option<&str>) -> Doing<'_> {
    Doing {
        kind: "putsOn",
        remotes: None,
        host: Some(host.unwrap_or("its host")),
    }
}

impl AppProjectsSetup {
    /// A step that puts the new project on its code host: on the one named, or on "its host" where none is.
    pub fn puts_on<'a>(&self, host: Option<&'a str>) -> Doing<'a> {
        (self.puts_on)(host)
    }
}

/// A repository's instructions for its reviewers, as `reviewedWith` takes them: whose they are where the review read
/// several, its files and the branch they came from, each an element the caller places (a link, a code span).
#[derive(Clone, Debug, PartialEq)]
pub struct Instructed<'a, T> {
    pub whose: Option<&'a str>,
    pub files: Vec<T>,
    pub branch: T,
}

/// The one file of a repository's instructions too long to give whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut<'a, T> {
    pub whose: Option<&'a str>,
    pub path: T,
}

/// `app.task.reports.reviewedWith`'s function, by hand because its elements sit in objects inside a list
/// (`Instructed<T>`), where the generator only places an element its sentence takes as a parameter of its own.
pub(crate) type AppTaskReportsReviewedWithFn =
    fn(&[Instructed<'_, Slot>], Option<&Cut<'_, Slot>>) -> Vec<Part<Slot>>;

pub(crate) fn app_task_reports_reviewed_with(
    repositories: &[Instructed<'_, Slot>],
    cut: Option<&Cut<'_, Slot>>,
) -> Vec<Part<Slot>> {
    let words = |text: &'static str| Part::Words(text.into());
    let whose = |repository: &str| Part::Words(format!("{repository}’s ").into());
    let mut parts = vec![words("Reviewed with ")];
    for (index, repository) in repositories.iter().enumerate() {
        if index > 0 {
            parts.push(words(if index == repositories.len() - 1 {
                ", and "
            } else {
                ", "
            }));
        }
        parts.extend(repository.whose.map(whose));
        for (at, file) in repository.files.iter().enumerate() {
            if at > 0 {
                parts.push(words(" and "));
            }
            parts.push(Part::Item(*file));
        }
        parts.extend([words(" from "), Part::Item(repository.branch)]);
    }
    parts.push(words("."));
    if let Some(cut) = cut {
        parts.push(words(" Only the start of "));
        parts.extend(cut.whose.map(whose));
        parts.extend([Part::Item(cut.path), words(" was given: it’s too long.")]);
    }
    parts
}

impl AppTaskReports {
    /// The repositories' own instructions a review was given, with the one cut short where one was: "Reviewed with
    /// api’s AGENTS.md and REVIEW.md from main, and web’s AGENTS.md from dev."
    pub fn reviewed_with<T>(
        &self,
        repositories: Vec<Instructed<'_, T>>,
        cut: Option<Cut<'_, T>>,
    ) -> Vec<Part<T>> {
        let slots = Slots::new();
        let repositories: Vec<Instructed<'_, Slot>> = repositories
            .into_iter()
            .map(|repository| Instructed {
                whose: repository.whose,
                files: repository
                    .files
                    .into_iter()
                    .map(|file| slots.put(file))
                    .collect(),
                branch: slots.put(repository.branch),
            })
            .collect();
        let cut = cut.map(|cut| Cut {
            whose: cut.whose,
            path: slots.put(cut.path),
        });
        let parts = (self.reviewed_with)(&repositories, cut.as_ref());
        slots.fill(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untimed_drops_the_time_when_says_too() {
        // What Bun's `untimed` gives for each (packages/words, kit/coordinator.ts).
        let cases = [
            ("Mon at 9:30", "Every day at 9:30", "Mon"),
            ("Mon at 12:30", "Every day at 12:30", "Mon"),
            ("Mon at 12:30", "Every day at 2:30", "Mon at 12:30"),
            ("Mon at 2:30", "Every day at 12:30", "Mon at 2:30"),
            ("Mon at 123:30", "at 123:30", "Mon at 123:30"),
            ("at 9:30", " at 9:30", "at 9:30"),
            ("Mon at 9:30", "at 9:30", "Mon at 9:30"),
            ("😀 at 9:30", "😀 at 9:30", "😀"),
            ("Mon at 09:30", "at 9:30", "Mon at 09:30"),
            ("Mon at 9:3", "at 9:3", "Mon at 9:3"),
            ("Mon at 9:30 ", "at 9:30 ", "Mon at 9:30 "),
            ("", "", ""),
        ];
        for (next, when, said) in cases {
            assert_eq!(
                kit_coordinator_automation_card_untimed(next, when),
                said,
                "{next:?} under {when:?}"
            );
        }
    }

    #[test]
    fn keys_are_letters_from_a() {
        assert_eq!(kit_board_call_card_key(0.0), "A");
        assert_eq!(kit_board_call_card_key(1.5), "B");
        assert_eq!(kit_board_call_card_key(f64::NAN), "\0");
        assert_eq!(kit_board_call_card_key(-65.0 + 65536.0 * 3.0 + 90.0), "Z");
    }
}
