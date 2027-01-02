//! A notification's body in the app's language, by the sentence the runtime names (the contract's
//! `attention/nudgeCopy.ts`, `nudgeBodyOf`): said here from the locale, or as the runtime wrote it where this app doesn't
//! know the sentence, as a newer workspace may name one.

use std::collections::BTreeMap;

use althar_contract::HeardAttentionNudgeCopy;
use althar_words::words;

/// A count as the wire places it: digits alone.
fn count(value: Option<&String>) -> Option<f64> {
    let value = value?;
    (!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

/// The sentence a nudge names, said in the app's language; none where it names one this app doesn't know, or without
/// what it places.
pub fn nudge_words(copy: &HeardAttentionNudgeCopy) -> Option<String> {
    let empty = BTreeMap::new();
    let facts = copy.with.as_ref().unwrap_or(&empty);
    let text = |name: &str| facts.get(name).map(String::as_str);
    let said = &words().errors.work.nudges;
    let step = text("step");
    let step_of = |step: &str| match step {
        "implement" => Some(said.steps.implement),
        "review" => Some(said.steps.review),
        "settle" => Some(said.steps.settle),
        "publish" => Some(said.steps.publish),
        _ => None,
    };
    let during_of = |step: &str| match step {
        "implement" => Some(said.during.implement),
        "review" => Some(said.during.review),
        "settle" => Some(said.during.settle),
        "publish" => Some(said.during.publish),
        _ => None,
    };
    Some(match copy.key.as_str() {
        "usage" => said.usage(text("agent")?, during_of(step?)?),
        "stuck" => said.stuck(step_of(step?)?),
        "waiting" => said.waiting(text("asked")?),
        "question" => said.question(text("asked")?, count(facts.get("more"))?),
        "command" => said.command(text("program")?),
        "reason" => said.reason(text("reason")?),
        "issues" => said.issues(count(facts.get("drafts"))?, count(facts.get("changes"))?),
        "abandoned" => said.abandoned(text("title")),
        "ready" => said.ready(text("said")?),
        "drafted" => said.drafted(count(facts.get("number"))?, text("author")?),
        "word" => ready_word(text("word")?, count(facts.get("findings")))?,
        _ => return None,
    })
}

/// A ready task's card word, as the contract's `readyKindWord` says it.
fn ready_word(word: &str, findings: Option<f64>) -> Option<String> {
    let work = &words().errors.work;
    let (waiting, ready) = (&work.waiting, &work.ready);
    Some(
        match word {
            "found" => return Some(work.found(findings?)),
            "drafted" => waiting.drafted,
            "blocked" => ready.blocked,
            "notShipped" => waiting.not_shipped,
            "finished" => waiting.finished,
            "replied" => waiting.replied,
            "mergeConflict" => ready.merge_conflict,
            "nothingBuilt" => waiting.nothing_built,
            "unshipped" => waiting.unshipped,
            "ready" => waiting.ready,
            "readyOnPush" => ready.ready_on_push,
            "toPush" => ready.to_push,
            "checksStuck" => ready.checks_stuck,
            _ => return None,
        }
        .to_owned(),
    )
}

/// A nudge's body: in the app's language by the sentence it names, else as the runtime wrote it.
pub fn nudge_body_of(body: &str, copy: Option<&HeardAttentionNudgeCopy>) -> String {
    copy.and_then(nudge_words)
        .unwrap_or_else(|| body.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(key: &str, with: &[(&str, &str)]) -> HeardAttentionNudgeCopy {
        HeardAttentionNudgeCopy {
            key: key.to_owned(),
            with: Some(
                with.iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                    .collect(),
            ),
            ..HeardAttentionNudgeCopy::default()
        }
    }

    #[test]
    fn says_the_sentence_a_nudge_names_and_else_what_the_runtime_wrote() {
        assert_eq!(
            nudge_body_of(
                "Ready: Did it.",
                Some(&copy("ready", &[("said", "Did it.")]))
            ),
            "Ready: Did it."
        );
        assert_eq!(
            nudge_body_of("Something newer", Some(&copy("somethingNewer", &[]))),
            "Something newer"
        );
        // Without what it places, or a count that isn't one, as the runtime wrote it.
        assert_eq!(
            nudge_body_of(
                "As written",
                Some(&copy("question", &[("asked", "Which?"), ("more", "two")]))
            ),
            "As written"
        );
        assert_eq!(
            nudge_body_of("As written", Some(&copy("stuck", &[("step", "dance")]))),
            "As written"
        );
        assert_eq!(nudge_body_of("As written", None), "As written");
        assert_eq!(
            nudge_body_of("", Some(&copy("stuck", &[("step", "review")]))),
            words()
                .errors
                .work
                .nudges
                .stuck(words().errors.work.nudges.steps.review)
        );
        assert_eq!(
            nudge_body_of("", Some(&copy("word", &[("word", "toPush")]))),
            words().errors.work.ready.to_push
        );
        assert_eq!(
            nudge_body_of(
                "",
                Some(&copy("word", &[("word", "found"), ("findings", "2")]))
            ),
            words().errors.work.found(2.0)
        );
    }
}
