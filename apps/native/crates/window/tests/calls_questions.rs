//! An agent's question (DEV-13): asked in the kit's terms and answered in the runtime's, listed with what it asks.
//!
//! Not ported: the cases that open a task (`TaskView`), its thread blocks (`blocksOf`), answer it in the window, and list
//! it on the home and the board (`needsOf`, `callCardOf`): they stand on those features. The line a list says under a
//! question (`brief_of`) is ported from the home case.

use althar_contract::{AttentionRequestQuestion, FieldAnswer, QuestionField};
use althar_window::shared::calls::{
    QuestionAnswer, QuestionOption, QuestionPart, QuestionPick, answers_of, brief_of, more_of,
    parts_of, picked_of,
};
use indexmap::IndexMap;
use serde_json::{Value, json};

fn field(value: Value) -> QuestionField {
    serde_json::from_value(value).unwrap()
}

fn database() -> QuestionField {
    field(json!({
        "id": "database",
        "question": "Which database should the cache use?",
        "type": "choice",
        "options": [
            { "value": "postgres", "label": "Postgres", "note": "what production runs" },
            { "value": "sqlite", "label": "SQLite" },
        ],
        "multiple": false,
        "wordsField": "database_custom",
        "required": false,
    }))
}

fn checks() -> QuestionField {
    field(json!({
        "id": "checks",
        "question": "Which checks should run?",
        "header": "Checks",
        "type": "choice",
        "options": [{ "value": "unit", "label": "Unit tests" }, { "value": "lint", "label": "Lint" }],
        "multiple": true,
        "required": false,
    }))
}

fn option(id: &str, label: &str, note: Option<&str>) -> QuestionOption {
    QuestionOption {
        id: id.into(),
        label: label.into(),
        note: note.map(String::from),
    }
}

#[test]
fn is_asked_in_the_kits_terms_and_answered_in_the_runtimes() {
    let mut name = database();
    name.id = "name".into();
    name.r#type = serde_json::from_value(json!("text")).unwrap();
    name.options = vec![];
    name.words_field = None;
    assert_eq!(
        parts_of(&[database(), checks(), name]),
        [
            QuestionPart {
                id: "database".into(),
                question: "Which database should the cache use?".into(),
                header: None,
                options: vec![
                    option("postgres", "Postgres", Some("what production runs")),
                    option("sqlite", "SQLite", None)
                ],
                multiple: false,
                words: true,
            },
            QuestionPart {
                id: "checks".into(),
                question: "Which checks should run?".into(),
                header: Some("Checks".into()),
                options: vec![
                    option("unit", "Unit tests", None),
                    option("lint", "Lint", None)
                ],
                multiple: true,
                words: false,
            },
            QuestionPart {
                id: "name".into(),
                question: "Which database should the cache use?".into(),
                header: None,
                options: vec![],
                multiple: false,
                words: true,
            },
        ]
    );
    let picks: QuestionAnswer = IndexMap::from([
        (
            "database".to_string(),
            QuestionPick {
                option_ids: vec![],
                words: Some(" DuckDB ".into()),
            },
        ),
        (
            "checks".to_string(),
            QuestionPick {
                option_ids: vec!["unit".into()],
                words: Some(" ".into()),
            },
        ),
    ]);
    let answers = answers_of(&picks);
    assert_eq!(
        answers
            .iter()
            .map(|(id, said)| (id.as_str(), said.values.clone(), said.words.clone()))
            .collect::<Vec<_>>(),
        [
            ("database", vec![], Some("DuckDB".to_string())),
            ("checks", vec!["unit".to_string()], None)
        ]
    );
    let kept: IndexMap<String, FieldAnswer> = IndexMap::from([
        (
            "database".to_string(),
            FieldAnswer {
                values: vec!["sqlite".into()],
                ..FieldAnswer::default()
            },
        ),
        (
            "checks".to_string(),
            FieldAnswer {
                values: vec![],
                words: Some("all".into()),
                ..FieldAnswer::default()
            },
        ),
    ]);
    assert_eq!(
        picked_of(&kept),
        IndexMap::from([
            (
                "database".to_string(),
                QuestionPick {
                    option_ids: vec!["sqlite".into()],
                    words: None
                }
            ),
            (
                "checks".to_string(),
                QuestionPick {
                    option_ids: vec![],
                    words: Some("all".into())
                }
            ),
        ])
    );
    assert_eq!(more_of(&[database()]), None);
    assert_eq!(
        more_of(&[database(), checks()]).as_deref(),
        Some("and 1 more question")
    );
    assert_eq!(
        more_of(&[database(), checks(), checks()]).as_deref(),
        Some("and 2 more questions")
    );
}

#[test]
fn says_under_it_in_a_list_why_the_agent_asks_else_who_asks_and_where_else_how_many_more() {
    let question = |value: Value| -> AttentionRequestQuestion {
        let mut base = json!({ "message": "Which?", "fields": [database()] });
        for (key, said) in value.as_object().unwrap() {
            base[key] = said.clone();
        }
        serde_json::from_value(base).unwrap()
    };
    let model_name = |agent: &str, model: Option<&str>| format!("{}!", model.unwrap_or(agent));
    let brief = |title: Option<&str>, asked: AttentionRequestQuestion| {
        brief_of(title, Some(&asked), &model_name)
    };
    // Why it asks, where the agent said; else who asks, and where.
    assert_eq!(
        brief(
            Some("Add a cache"),
            question(json!({
                "why": "The rates change hourly.",
                "askedBy": { "agentId": "claude-code", "model": "opus" },
            }))
        )
        .as_deref(),
        Some("The rates change hourly.")
    );
    assert_eq!(
        brief(
            Some("Add a cache"),
            question(json!({ "askedBy": { "agentId": "claude-code", "model": "opus" } }))
        )
        .as_deref(),
        Some("opus! asks, in Add a cache")
    );
    assert_eq!(
        brief_of(
            None,
            Some(&question(
                json!({ "askedBy": { "agentId": "codex", "model": null } })
            )),
            &|agent, _| format!("{agent}?")
        )
        .as_deref(),
        Some("codex? asks, as the coordinator")
    );
    let several = serde_json::from_value::<AttentionRequestQuestion>(json!({
        "message": "A few things.",
        "fields": [database(), checks()],
    }))
    .unwrap();
    assert_eq!(
        brief(Some("Add a cache"), several).as_deref(),
        Some("and 1 more question")
    );
    assert_eq!(brief_of(Some("x"), None, &model_name), None);
}
