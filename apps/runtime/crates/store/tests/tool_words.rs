//! What the store keeps of a tool call's input, of what a failed command printed and of a command's output as it comes, held
//! to the TypeScript's (packages/runtime/tests/store/tools/toolWordVectors.test.ts).

mod support;

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::artifacts::diagnostics::{Failed, diagnostic_in, diagnostic_of};
use althar_rt_store::artifacts::output::Output;
use althar_rt_store::artifacts::pictures::{picture_size, picture_type};
use althar_rt_store::tools::brought::{BROUGHT_TOOLS, BroughtTool, OpenBy, brought_tool};
use althar_rt_store::tools::calls::{command_in, essentials, stopped_in};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use support::home::{list, long_words, text};
use support::vectors;

/// Each of a list's answers.
fn each<T: Into<Json>>(input: &Json, answer: impl Fn(&Json) -> T) -> Json {
    let all = list(Some(input)).iter();
    Json::List(all.map(|one| answer(one).into()).collect())
}

fn stopped(printed: &Json) -> Json {
    let calls = [(true, true), (true, false), (false, true)];
    let stopped = |(sandboxed, failed)| Json::from(stopped_in(text(printed), sandboxed, failed));
    Json::List(calls.map(stopped).to_vec())
}

fn diagnosed(failed: &Json) -> Option<Json> {
    let failed = Failed {
        command: failed.text_of("command"),
        printed: failed.text_of("printed").unwrap(),
        error: failed.text_of("error"),
        exit: match failed.get("exit") {
            Some(Json::Number(exit)) => Some(*exit),
            _ => None,
        },
        raw_output: failed.get("rawOutput"),
    };
    diagnostic_of(&failed).map(Json::from)
}

fn reads(command: &Json) -> bool {
    let failed = Failed {
        command: Some(text(command)),
        printed: "x",
        error: None,
        exit: None,
        raw_output: None,
    };
    diagnostic_of(&failed).is_none()
}

fn printed(steps: &Json) -> Json {
    let mut output = Output::of("item");
    let words = |text: &str| {
        let start: String = text.chars().take(30).collect();
        let length = text.encode_utf16().count() as i64;
        [Json::from(length), Json::from(start)]
    };
    let after = list(Some(steps)).iter().map(|step| {
        match step.text_of("add") {
            Some(more) => output.add(more),
            None => output.replace(step.text_of("replace").unwrap()),
        }
        let (tail, dropped) = output.tail();
        let mut said = words(&output.text).to_vec();
        said.extend([
            Json::from(output.dropped as i64),
            Json::Bool(output.terminal),
        ]);
        said.extend(words(&tail));
        said.push(Json::from(dropped as i64));
        Json::List(said)
    });
    Json::List(after.collect())
}

fn picture(bytes: &Json) -> Json {
    let bytes = STANDARD.decode(text(bytes)).unwrap();
    let kind = picture_type(&bytes);
    let size = kind.and_then(|kind| picture_size(&bytes, kind));
    let size = size.map(
        |(width, height)| fields! { "width" => f64::from(width), "height" => f64::from(height) },
    );
    Json::List(vec![kind.into(), size.into()])
}

fn brought(tool: &BroughtTool) -> Json {
    fields! {
        "tool" => tool.tool,
        "agentId" => tool.agent_id,
        "programs" => tool.programs.to_vec(),
        "script" => tool.script,
        "open" => match tool.open {
            OpenBy::Records => "records",
            OpenBy::Lock => "lock",
        },
    }
}

#[test]
fn a_tool_call_is_kept_as_the_typescript_keeps_it() {
    for vector in vectors("toolWords.json") {
        let input = &long_words(&vector.input.text());
        let made = match vector.name.as_str() {
            "inputs" => each(input, |given| {
                let kept = essentials(Some(given));
                fields! { "command" => command_in(given), "input" => kept.input, "cut" => kept.cut }
            }),
            "stopped" => each(input, stopped),
            "reads" => each(input, reads),
            "diagnostics" => each(input, diagnosed),
            "diagnostics kept" => each(input, |kept| diagnostic_in(Some(kept)).map(Json::from)),
            "pictures" => each(input, picture),
            "brought" => {
                let all = Json::List(BROUGHT_TOOLS.iter().map(brought).collect());
                fields! { "all" => all, "unknown" => brought_tool("claude").map(brought) }
            }
            name if name.starts_with("output: ") => printed(input),
            other => panic!("{other} isn't asked here"),
        };
        for (at, (ours, theirs)) in (list(Some(&made)).iter())
            .zip(list(Some(&vector.output)))
            .enumerate()
        {
            assert_eq!(ours.text(), theirs.text(), "{} {at}", vector.name);
        }
        assert_eq!(made.text(), vector.output.text(), "{}", vector.name);
    }
}
