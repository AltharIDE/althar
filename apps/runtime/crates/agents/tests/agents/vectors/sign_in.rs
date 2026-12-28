//! What a failed sign-in is told as, and who Claude Code says it signed in as (`signInVectors.test.ts`).

use althar_agents::sign_in::{claude_who, said, sign_in_failure_of};
use serde_json::{Value, json};

use super::{cases, held, text};

fn made(case: &Value) -> Value {
    let input = &case["input"];
    match text(input, "what") {
        "signInFailureOf" => json!(sign_in_failure_of(text(input, "agent"), text(input, "raw"))),
        "claudeWho" => {
            let (who, plan) = claude_who(text(input, "output"));
            json!({ "who": who, "plan": plan })
        }
        _ => match text(input, "name") {
            "noReply" => json!(said::NO_REPLY),
            "timedOut" => json!(said::TIMED_OUT),
            "notApproved" => json!(said::NOT_APPROVED),
            "busy" => json!(said::BUSY),
            "unknown" => json!(said::UNKNOWN),
            "stopped" => json!(said::stopped("{agent}")),
            "notStarted" => json!(said::not_started("{agent}")),
            "subscription" => json!(said::subscription("{agent}")),
            "ineligible" => json!(said::ineligible("{agent}")),
            _ => Value::Null,
        },
    }
}

#[test]
fn a_sign_in_is_told_in_the_same_words() {
    let all = cases(include_str!("../../vectors/signIn.json"));
    held(&all, all.iter().map(made));
}
