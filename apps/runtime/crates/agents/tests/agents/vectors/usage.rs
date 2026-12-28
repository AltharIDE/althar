//! What each agent and provider answers of a plan, read (`usageVectors.test.ts`).

use althar_agents::json::{parse, stringify};
use althar_agents::usage::{
    CredentialResolution, OpenCodeCredential, Unrecognized, UsagePair, UsageWindow,
    chat_gpt_usage_windows, claude_usage_windows, codex_usage, copilot_usage, grok_usage_windows,
    kimi_usage_windows, left_of, no_reading_of, opencode_cannot_list, opencode_credentials,
    opencode_go_usage, plan_pair_of, resolve_opencode_credential, said, stops_work,
    tightest_window, usage_failure_of, window_kind,
};
use serde::Deserialize as _;
use serde_json::{Value, json};

use super::{cases, held};

/// The time every reading but OpenCode Go's own tests' is made at.
fn at(time: &Value) -> i64 {
    let time: jiff::Timestamp = time.as_str().expect("a time").parse().expect("a time");
    time.as_millisecond()
}

fn windows(read: Result<Vec<UsageWindow>, Unrecognized>) -> Value {
    match read {
        Ok(windows) => json!(windows),
        Err(why) => json!({ "unrecognized": why.to_string() }),
    }
}

fn window(value: &Value) -> UsageWindow {
    UsageWindow::deserialize(value).expect("a window")
}

fn named(pair: &UsagePair) -> Value {
    json!({ "provider": pair.provider, "pays": pair.pays })
}

/// OpenCode's word for a method that hasn't been seen, as the TypeScript has it.
fn credential(credential: &OpenCodeCredential) -> Value {
    let pays = credential.pays.map_or(json!("unknown"), |pays| json!(pays));
    json!({ "provider": credential.provider, "pays": pays })
}

fn fixed(name: &str) -> String {
    match name {
        "signedOut" => said::SIGNED_OUT,
        "expired" => return said::expired("Codex"),
        "rateLimited" => said::RATE_LIMITED,
        "noReply" => said::NO_REPLY,
        "providerError" => said::PROVIDER_ERROR,
        "unknown" => said::UNKNOWN,
        "notYet" => said::NOT_YET,
        "afterTurn" => said::AFTER_TURN,
        "noSignIn" => said::NO_SIGN_IN,
        name => panic!("{name}"),
    }
    .to_owned()
}

fn made(input: &Value) -> Value {
    let what = input["what"].as_str().expect("what is asked");
    let nothing = Value::Null;
    let args = input["args"].as_array().expect("arguments");
    let arg = |at: usize| args.get(at).unwrap_or(&nothing);
    let text = |at: usize| arg(at).as_str().expect("a text");
    match what {
        "windowKind" => json!(window_kind(arg(0).as_f64())),
        "codexUsage" => json!(codex_usage(arg(0), at(arg(1)))),
        "copilotUsage" => json!(copilot_usage(arg(0), at(arg(1)))),
        "leftOf" => json!(left_of(&window(arg(0)))),
        "stopsWork" => json!(stops_work(&window(arg(0)))),
        "tightestWindow" => {
            let windows = Vec::<UsageWindow>::deserialize(arg(0)).expect("windows");
            let now = arg(1).as_i64().expect("a time");
            json!(tightest_window(&windows, now, arg(2).as_str()))
        }
        "usageFailureOf" => {
            let failure = usage_failure_of(text(0));
            json!({ "signedOut": failure.signed_out, "said": failure.said })
        }
        "usageSaid" => fixed(text(0)).into(),
        "claudeUsageWindows" => windows(claude_usage_windows(arg(0))),
        "chatGptUsageWindows" => windows(chat_gpt_usage_windows(arg(0))),
        "kimiUsageWindows" => windows(kimi_usage_windows(arg(0))),
        "grokUsageWindows" => windows(grok_usage_windows(arg(0))),
        "openCodeCredentials" => match opencode_credentials(text(0)) {
            Some(all) => all.iter().map(credential).collect(),
            None => Value::Null,
        },
        "openCodeGoUsage" => json!(opencode_go_usage(text(0), at(arg(1)))),
        "openCodeCannotList" => json!(opencode_cannot_list(text(0), arg(1).as_u64())),
        "resolveOpenCodeCredential" => {
            let pays = arg(0)["pays"].clone();
            let asked = OpenCodeCredential {
                provider: arg(0)["provider"].as_str().expect("a provider").to_owned(),
                pays: serde_json::from_value(pays).ok(),
            };
            match resolve_opencode_credential(&asked) {
                CredentialResolution::Covered { pair } => named(pair),
                gap => json!(gap),
            }
        }
        "noReadingOf" => json!(no_reading_of(
            &UsagePair::deserialize(arg(0)).expect("a pair")
        )),
        "planPairOf" => json!(plan_pair_of(text(0)).map(named)),
        what => panic!("{what}"),
    }
}

#[test]
fn each_answer_is_read_as_the_typescript_reads_it() {
    let cases = cases(include_str!("../../vectors/usage.json"));
    // Written and read again: a whole number is one however it is kept.
    let said = |case: &Value| parse(&stringify(&made(&case["input"]))).expect("JSON");
    held(&cases, cases.iter().map(said));
}
