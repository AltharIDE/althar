//! The codes of the errors the runtime tells a client of (packages/runtime/src/kit/errors/errorCodes.ts; docs/plans/
//! refactor.md, 3.6): each a stable name with the facts its words need, which a client says in its own words. The codes
//! and the runtime's tables of them are generated from the TypeScript (`codes.rs`, by packages/runtime/scripts/
//! rustErrors.ts), so a code can't change on one side only; what is written here by hand is what reads them.
//!
//! Not here yet: the TypeScript's `codeOf`, which makes a code of each of the runtime's errors by its fields, and
//! `saidOf`, which says one in words. They stand on the runtime's error types and `@althar/words`, which come with the
//! layers above the kit.

// Written by packages/runtime/scripts/rustErrors.ts, which `--check` holds it to, so rustfmt leaves it as it's written.
#[rustfmt::skip]
mod codes;
mod json;

pub use codes::*;

impl ErrorCode {
    /// A code as a client reads it in an error (the contract's `HeardCode`): one that doesn't read, as a known one with
    /// facts of another shape, is one it doesn't know. A code never costs a client the error it comes in.
    pub fn heard(value: serde_json::Value) -> Self {
        serde_json::from_value(value).unwrap_or(Self::Unknown)
    }
}

/// The word `NotFound` says for what isn't there any more, by the runtime's kind for it: none for a kind the interface
/// has no word for.
pub fn gone(kind: &str) -> Option<Gone> {
    GONE.iter()
        .find(|(named, _)| *named == kind)
        .map(|(_, word)| *word)
}

/// The last line of what a program said, which usually says why: its last that isn't blank, trimmed as JavaScript trims.
pub fn last_line(output: &str) -> &str {
    output
        .split('\n')
        .map(|line| line.trim_matches(is_javascript_space))
        .rfind(|line| !line.is_empty())
        .unwrap_or("")
}

/// What JavaScript's `trim` takes as space: its white space and line terminators.
fn is_javascript_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn says_the_last_line_that_isnt_blank() {
        assert_eq!(last_line("error: one\n  fatal: two  \n\n"), "fatal: two");
        assert_eq!(last_line("one\r\ntwo\r\n"), "two");
        assert_eq!(last_line("\u{FEFF}\u{A0} said \u{3000}"), "said");
        // NEL is space to Rust, not to JavaScript.
        assert_eq!(last_line("\u{85}x"), "\u{85}x");
        assert_eq!(last_line(" \n\t\n"), "");
        assert_eq!(last_line(""), "");
    }

    #[test]
    fn finds_the_word_for_what_is_gone() {
        assert_eq!(
            gone("task thread with a ready worktree"),
            Some(Gone::Worktree)
        );
        assert_eq!(gone("attention_request"), Some(Gone::Call));
        assert_eq!(gone("constructor"), None);
        assert!(BARE.contains(&"DatabaseInUse"));
        assert!(CARRIED.contains(&"LaunchRefused"));
    }

    #[test]
    fn reads_a_code_it_cant_read_as_one_it_doesnt_know() {
        let free = json!({ "_tag": "NoRoom", "free": "lots", "needed": 1 });
        assert!(serde_json::from_value::<ErrorCode>(free.clone()).is_err());
        assert_eq!(ErrorCode::heard(free), ErrorCode::Unknown);
        assert_eq!(
            ErrorCode::heard(json!({ "_tag": "NoRoom", "free": 1, "needed": 2 })),
            ErrorCode::NoRoom {
                free: 1.0,
                needed: 2.0
            }
        );
        // Null is no value of a fact that may be left out.
        assert!(
            serde_json::from_value::<ErrorCode>(json!({ "_tag": "NotFound", "what": null }))
                .is_err()
        );
    }

    #[test]
    fn never_sends_what_it_made_of_one_it_didnt_know() {
        let read: ErrorCode =
            serde_json::from_value(json!({ "_tag": "Newer", "said": 1 })).unwrap();
        assert_eq!(read, ErrorCode::Unknown);
        assert_eq!(read.tag(), "Unknown");
        assert!(serde_json::to_string(&read).is_err());
        let why: ErrorCode =
            serde_json::from_value(json!({ "_tag": "TaskRefused", "why": "newer" })).unwrap();
        assert_eq!(
            why,
            ErrorCode::TaskRefused {
                why: TaskRefusal::Unknown
            }
        );
        assert!(serde_json::to_string(&why).is_err());
        assert_eq!(TaskRefusal::Unknown.as_str(), "unknown");
    }

    #[test]
    fn writes_a_code_as_the_contract_does() {
        let code = ErrorCode::PlacementRefused {
            why: PlacementRefusedWhy::Disk,
            name: Some("Builder".into()),
            count: None,
            most: None,
            free_mib: Some(512.0),
            model: None,
            problem: None,
            workspace: None,
            repository: None,
            host: None,
            sign_in: Some(vec!["gh auth login".into()]),
        };
        assert_eq!(
            serde_json::to_string(&code).unwrap(),
            r#"{"_tag":"PlacementRefused","why":"disk","name":"Builder","freeMib":512,"signIn":["gh auth login"]}"#
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::SessionRunning).unwrap(),
            r#"{"_tag":"SessionRunning"}"#
        );
    }
}
