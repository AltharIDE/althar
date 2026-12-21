//! What a task used of each account (`shared/models/usage.ts`, tests/renderer/shared/models/usage.test.tsx): the logic of
//! its cases. What Outputs' Usage card draws (rows, tooltips, the context ring) is the views', not ported here.

mod models_fixtures;

use althar_contract::AccountUse;
use althar_window::shared::models::model_names::ModelNames;
use althar_window::shared::models::usage::{
    account_words, set_usage_open, usage_lines, usage_open,
};
use althar_window::state::Saved;
use models_fixtures::agents;
use serde_json::{Value, json};

fn account_use(overrides: Value) -> AccountUse {
    let mut base = json!({
        "accountId": "claude-max", "agentId": "claude-code", "agentName": "Claude Code", "accountName": "Personal",
        "several": false, "paidBy": "plan", "plan": "max", "took": 8, "spent": null, "estimated": true,
        "models": ["claude-opus-4-1"], "tokens": 2_400_000
    });
    base.as_object_mut()
        .unwrap()
        .extend(overrides.as_object().unwrap().clone());
    serde_json::from_value(base).unwrap()
}

#[test]
fn keeps_it_open_for_the_next_task_once_opened_and_closed_once_closed() {
    let saved = Saved::in_memory();
    assert!(!usage_open(&saved));
    set_usage_open(&saved, true);
    // Another task: open too, as this window kept it.
    assert!(usage_open(&saved));
    set_usage_open(&saved, false);
    assert!(!usage_open(&saved));
    assert_eq!(saved.get("althar.usage"), None);
}

#[test]
fn has_a_line_for_each_provider_an_opencode_account_ran_on_and_a_dash_that_says_why_where_there_is_no_figure()
 {
    let open_code = json!({ "accountId": "opencode", "agentId": "opencode", "agentName": "OpenCode", "plan": null });
    let with = |extra: Value| {
        let mut one = open_code.clone();
        one.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        account_use(one)
    };
    let usage = vec![
        with(
            json!({ "provider": "opencode", "paidBy": "key", "took": null, "spent": 1.2, "models": ["opencode/gpt-6-astra"] }),
        ),
        with(
            json!({ "provider": "opencode-go", "took": null, "models": ["opencode-go/glm-5.3"], "why": "OpenCode Go doesn’t report its usage to Althar." }),
        ),
        with(json!({ "provider": "openai", "took": 1.5, "models": ["openai/gpt-6-sol"] })),
    ];
    let names = ModelNames::new(None, Some(&agents()));
    let lines = usage_lines(Some(&usage), &names);
    assert_eq!(
        lines
            .iter()
            .map(|line| line.name.as_str())
            .collect::<Vec<_>>(),
        ["OpenCode Zen", "OpenCode Go", "OpenCode · OpenAI"]
    );
    assert_eq!(lines[0].spent, Some(1.2));
    assert_eq!(lines[2].took, Some(1.5));
    // Its "—" says why.
    assert_eq!(lines[1].took, None);
    assert_eq!(
        lines[1].why.as_deref(),
        Some("OpenCode Go doesn’t report its usage to Althar.")
    );
    assert_eq!(lines[0].id, "opencode:opencode");
}

#[test]
fn names_an_account_by_its_plan_and_by_its_own_name_where_the_agent_has_several() {
    assert_eq!(account_words(&account_use(json!({}))), "Claude Code Max");
    assert_eq!(
        account_words(&account_use(
            json!({ "several": true, "accountName": "Work" })
        )),
        "Claude Code Max · Work"
    );
    assert_eq!(
        account_words(&account_use(json!({ "paidBy": "key", "plan": null }))),
        "Claude Code"
    );
}

#[test]
fn shows_no_card_where_nothing_was_used() {
    let names = ModelNames::new(None, Some(&agents()));
    assert!(usage_lines(Some(&[]), &names).is_empty());
    assert!(usage_lines(None, &names).is_empty());
}
