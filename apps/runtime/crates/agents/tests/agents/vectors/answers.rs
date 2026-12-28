//! What Althar sends an agent (answerVectors.test.ts): the option that carries a decision out, a refusal in words, and
//! what goes in a prompt.

use althar_agents::connection::{
    Decided, PermissionDecision, PermissionOption, PromptPart, Takes, answer_for, carried_refusal,
    prompt_blocks, refusal_line, refusal_said,
};
use althar_agents::registry::PermissionMeanings;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{cases, held, text};

fn of<T: DeserializeOwned>(input: &Value, name: &str) -> T {
    let read = serde_json::from_value(input[name].clone());
    read.unwrap_or_else(|error| panic!("{name} in {input}: {error}"))
}

#[test]
fn it_sends_what_the_typescript_does() {
    let cases = cases(include_str!("../../vectors/answers.json"));
    // A file's address is written as this system has its paths.
    let here = |case: &Value| cfg!(unix) || text(&case["input"], "ask") != "prompt";
    let cases: Vec<Value> = cases.into_iter().filter(here).collect();
    let made = cases.iter().map(|case| {
        let input = &case["input"];
        match text(input, "ask") {
            "option" => {
                let options: Vec<PermissionOption> = of(input, "options");
                let decision: Decided = of(input, "decision");
                let meanings: PermissionMeanings = of(input, "meanings");
                json!(answer_for(&options, decision, &meanings))
            }
            "refusal" => {
                let (title, decided) = (
                    text(input, "title"),
                    of::<PermissionDecision>(input, "decided"),
                );
                let said = refusal_said(title, &decided);
                let carried = carried_refusal(&said, "Go on.");
                json!([refusal_line(title, &decided), said, carried])
            }
            _ => {
                let parts: Vec<PromptPart> = of(input, "parts");
                json!(prompt_blocks("Look.", &parts, of::<Takes>(input, "takes")))
            }
        }
    });
    held(&cases, made);
}
