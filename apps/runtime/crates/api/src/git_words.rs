//! What a git command that failed says to the person (`words` of a `GitFailed`, packages/runtime/src/store/words/words.ts):
//! a sentence of what git said, or of how it ended where it said nothing, and all it said for a quiet Details under it
//! (`pushDetailOf`, `pushFailure.ts`). Nothing that signs Althar in reaches either.

use std::time::Duration;

use althar_git::GitFailure;
use althar_git::said::{git_line, redacted, subcommand_of};
use althar_kit::js::trim;

/// Words as a sentence: with a full stop, unless they end in one.
fn sentence(words: String) -> String {
    if words.ends_with(['.', '!', '?', '…']) {
        words
    } else {
        format!("{words}.")
    }
}

/// A text that says something.
fn some(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

/// A failed git command, in a sentence. `home` is this computer's where none is given.
pub fn said(failure: &GitFailure, home: Option<&str>) -> String {
    // A repository moved or deleted since, which git says as if it weren't there itself.
    if failure.gone {
        let folder = failure.cwd.display();
        return format!("{folder} isn’t there any more. Put it back, then try again.");
    }
    let command = format!("git {}", subcommand_of(&failure.args));
    let line = git_line(&failure.stderr, home);
    if !line.is_empty() {
        return sentence(format!("{command} didn't work: {line}"));
    }
    if let Some(reason) = some(failure.reason.as_deref()) {
        return sentence(format!("{command} couldn't complete: {}", redacted(reason)));
    }
    if let Some(time) = failure.timed_out {
        let time = seconds_of(time);
        return format!("{command} got no answer in {time}, so Althar stopped waiting. Try again.");
    }
    if let Some(signal) = some(failure.signal.as_deref()) {
        return format!("{command} was stopped ({signal}) before it was done. Try again.");
    }
    match failure.code {
        Some(code) => format!("{command} failed with code {code}, without saying why."),
        None => format!("{command} didn't work."),
    }
}

/// All git said and how it ended; none where it said nothing.
pub fn detail(failure: &GitFailure) -> Option<String> {
    let stderr = trim(&failure.stderr);
    if stderr.is_empty() {
        return None;
    }
    let ended = match (
        failure.timed_out,
        some(failure.signal.as_deref()),
        failure.code,
    ) {
        (Some(time), ..) => {
            let time = seconds_of(time);
            Some(format!("Stopped waiting after {time} with no answer."))
        }
        (None, Some(signal), _) => Some(format!("Stopped by {signal}.")),
        (None, None, Some(code)) => Some(format!("Exit code {code}.")),
        (None, None, None) => None,
    };
    let lines = [Some(redacted(stderr)), ended].into_iter().flatten();
    let lines: Vec<String> = lines.filter(|line| !line.is_empty()).collect();
    Some(lines.join("\n")).filter(|lines| !lines.is_empty())
}

/// A time limit in words: a second, 15 seconds, a minute, 2 minutes.
fn seconds_of(time: Duration) -> String {
    let seconds = (time.as_millis() + 500) / 1000;
    match seconds {
        0 | 1 => "a second".to_owned(),
        60 => "a minute".to_owned(),
        _ if seconds.is_multiple_of(60) => format!("{} minutes", seconds / 60),
        _ => format!("{seconds} seconds"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Every failure of packages/runtime/tests/store/words/gitWordVectors.test.ts said as the TypeScript says it.
    #[test]
    fn a_failure_is_said_as_the_typescript_says_it() {
        let cases = include_str!("../tests/vectors/gitWords.json");
        let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 200);
        for case in &cases {
            let given = &case["input"];
            let text = |name: &str| given[name].as_str().map(str::to_owned);
            let args = given["args"].as_array().unwrap().iter();
            let timed_out = given["timedOut"] == true;
            let failure = GitFailure {
                args: args.map(|arg| arg.as_str().unwrap().to_owned()).collect(),
                cwd: text("cwd").unwrap().into(),
                stderr: text("stderr").unwrap(),
                reason: text("reason"),
                code: given["code"].as_i64(),
                signal: text("signal"),
                timed_out: timed_out
                    .then(|| Duration::from_millis(given["timeout"].as_u64().unwrap())),
                missing: None,
                gone: given["gone"] == true,
            };
            // A home no path of them is in.
            let made = json!([said(&failure, Some("/nobody/home")), detail(&failure)]);
            assert_eq!(made, case["output"], "{given}");
        }
    }
}
