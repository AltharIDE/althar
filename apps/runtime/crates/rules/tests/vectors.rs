//! What an agent asks, read as the TypeScript reads it (apps/runtime/compare/vectors.test.ts writes the vectors).

use althar_rules::questions::{background_of, headline_of, reason_of};
use althar_rules::shell::short_command;
use althar_rules::tools::{mcp_name_of, plain_title};
use serde_json::{Value, json};

fn cases(json: &str, at_least: usize) -> Vec<(String, Value)> {
    let cases: Vec<Value> = serde_json::from_str(json).unwrap();
    assert!(cases.len() >= at_least);
    let text = |case: &Value| case["input"].as_str().unwrap().to_owned();
    cases
        .into_iter()
        .map(|case| (text(&case), case["output"].clone()))
        .collect()
}

#[test]
fn shortens_a_line() {
    for (line, said) in cases(include_str!("vectors/shortCommand.json"), 400) {
        assert_eq!(short_command(&line), said, "{line:?}");
    }
}

#[test]
fn says_a_tool_in_plain_words() {
    for (title, said) in cases(include_str!("vectors/toolWords.json"), 300) {
        let named =
            mcp_name_of(&title).map(|(server, tool)| json!({ "server": server, "tool": tool }));
        assert_eq!(
            json!({ "named": named, "plain": plain_title(&title) }),
            said,
            "{title:?}"
        );
    }
}

#[test]
fn heads_a_question_and_keeps_the_rest_of_it() {
    for (asked, said) in cases(include_str!("vectors/questions.json"), 33) {
        let read = json!({ "headline": headline_of(&asked), "background": background_of(&asked) });
        assert_eq!(read, said, "{asked:?}");
    }
}

#[test]
fn says_why_a_question_is_asked() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("vectors/why.json")).unwrap();
    assert!(cases.len() >= 20);
    for case in cases {
        let input = &case["input"];
        let asked = input["asked"].as_array().unwrap().iter();
        let asked: Vec<&str> = asked.map(|asked| asked.as_str().unwrap()).collect();
        let why = reason_of(input["said"].as_str(), &asked);
        assert_eq!(json!(why), case["output"], "{input}");
    }
}
