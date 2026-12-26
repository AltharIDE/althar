//! A permission call as the kit's card asks it, and its answer as the runtime takes it (ADR-018): only the always
//! answers the runtime offers, and only the scope of one goes back.

use althar_contract::{AllowedBy, AlwaysScope, AttentionRequest, AttentionRequestReached};
use althar_window::shared::calls::{
    Decision, Glance, IrreversibleCard, IrreversibleThrough, PermissionAnswer, PermissionRequest,
    PermissionScope, Reply, Scopes, permission_of, reply_of, rule_words_of, waited_for,
    waited_words,
};
use althar_window::shared::words::Brand;
use serde_json::{Value, json};

fn glance(_: &str) -> Glance {
    Glance {
        lines: 1,
        has_summary: false,
    }
}

fn call(over: Value) -> AttentionRequest {
    let mut base = json!({
        "id": "a1",
        "kind": "permission",
        "title": "Edit notes.md",
        "reason": "Writing outside the task's worktree always asks: /Users/someone/notes.md",
        "command": null,
        "stuck": null,
        "createdAt": "2026-10-10T09:00:00.000Z",
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn asked(over: Value) -> PermissionRequest {
    permission_of(&call(over), &glance)
}

#[test]
fn asks_what_cant_be_undone_on_its_own_card_the_action_what_stays_the_words_the_server_and_no_always()
 {
    let merge = asked(json!({
        "title": "mcp__github__add_issue_comment",
        "irreversible": {
            "kind": "speak",
            "verb": "Post on #640",
            "done": "Posted on #640.",
            "stays": "Everyone watching it is told at once; it can’t be called back.",
            "words": "Not needed once #635 merges.",
            "through": { "server": "github", "tool": "add_issue_comment" },
        },
    }));
    assert_eq!(
        merge.irreversible,
        Some(IrreversibleCard {
            verb: "Post on #640".into(),
            done: "Posted on #640.".into(),
            stays: "Everyone watching it is told at once; it can’t be called back.".into(),
            words: Some("Not needed once #635 merges.".into()),
            through: IrreversibleThrough::Server {
                server: "github".into(),
                brand: Some(Brand::GitHub),
                tool: "Add issue comment".into(),
            },
        })
    );
    assert_eq!(merge.offers, None);
}

#[test]
fn offers_once_and_deny_alone_where_the_runtime_says_nothing_of_always() {
    let plain = call(json!({}));
    assert_eq!(
        permission_of(&plain, &glance),
        PermissionRequest {
            id: "a1".into(),
            what: "Edit notes.md".into(),
            cmd: "Edit notes.md".into(),
            why: Some(plain.reason.clone()),
            prefix: None,
            kind: None,
            offers: Some(vec![Decision::AllowOnce, Decision::Deny]),
            scopes: Some(Scopes {
                allow_always: vec![],
                deny_always: vec![]
            }),
            irreversible: None,
        }
    );
}

#[test]
fn offers_an_always_by_the_scopes_the_runtime_offers_a_kind_in_its_words() {
    let seen = asked(json!({
        "always": { "command": null, "prefix": null, "kind": "outside", "allow": ["kind"], "deny": ["kind"] },
    }));
    assert_eq!(
        seen.kind.as_deref(),
        Some("writing outside the task’s worktree")
    );
    assert_eq!(seen.prefix, None);
    assert_eq!(
        seen.offers,
        Some(vec![
            Decision::AllowOnce,
            Decision::AllowAlways,
            Decision::Deny,
            Decision::DenyAlways
        ])
    );
    assert_eq!(
        seen.scopes,
        Some(Scopes {
            allow_always: vec![PermissionScope::Kind],
            deny_always: vec![PermissionScope::Kind]
        })
    );
}

#[test]
fn sends_the_decision_what_to_do_instead_and_the_scope_of_an_always() {
    let reply = |allow, reason: Option<&str>, always| Reply {
        allow,
        reason: reason.map(String::from),
        always,
    };
    assert_eq!(
        reply_of(&PermissionAnswer::AllowOnce),
        reply(true, None, None)
    );
    assert_eq!(
        reply_of(&PermissionAnswer::AllowAlways {
            scope: PermissionScope::Exact
        }),
        reply(true, None, Some(AlwaysScope::Exact))
    );
    assert_eq!(
        reply_of(&PermissionAnswer::Deny {
            note: String::new()
        }),
        reply(false, None, None)
    );
    assert_eq!(
        reply_of(&PermissionAnswer::Deny {
            note: "Use the fixture".into()
        }),
        reply(false, Some("Use the fixture"), None)
    );
    assert_eq!(
        reply_of(&PermissionAnswer::DenyAlways {
            scope: PermissionScope::Kind
        }),
        reply(false, None, Some(AlwaysScope::Kind))
    );
}

#[test]
fn says_the_rule_that_let_a_request_through() {
    let rule = |value: Value| -> AllowedBy { serde_json::from_value(value).unwrap() };
    assert_eq!(
        rule_words_of(&rule(json!({ "pattern": "git status", "match": "prefix" }))),
        "commands starting “git status”"
    );
    assert_eq!(
        rule_words_of(&rule(
            json!({ "pattern": "git status -s", "match": "exact" })
        )),
        "this exact command"
    );
    assert_eq!(
        rule_words_of(&rule(json!({ "kind": "deploy" }))),
        "deploying and publishing"
    );
}

mod a_call_that_waits_while_the_person_is_away {
    use super::*;

    fn now() -> i64 {
        "2026-10-10T09:40:00.000Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond()
    }

    #[test]
    fn says_how_long_it_has_waited_in_the_words_people_use() {
        assert_eq!(waited_for("2026-10-10T09:39:30.000Z", now()), "1 min");
        assert_eq!(waited_for("2026-10-10T09:00:00.000Z", now()), "40 min");
        assert_eq!(waited_for("2026-10-10T08:40:00.000Z", now()), "1 h");
        assert_eq!(waited_for("2026-10-10T07:35:00.000Z", now()), "2 h 5 min");
    }

    #[test]
    fn says_where_else_it_reached_the_person_and_nothing_for_a_call_that_reached_no_other_device() {
        let plain = call(json!({}));
        assert_eq!(
            waited_words(&plain.created_at, plain.reached.as_ref(), now()),
            None
        );
        let reached: AttentionRequestReached =
            serde_json::from_value(json!({ "device": "iPhone", "at": "2026-10-10T09:05:00.000Z" }))
                .unwrap();
        let said = waited_words(&plain.created_at, Some(&reached), now()).unwrap();
        // "Waiting 40 min · sent to your iPhone at 09:05" in the zone the clock is in.
        let (head, tail) = said.split_once(" at ").unwrap();
        assert_eq!(head, "Waiting 40 min · sent to your iPhone");
        assert_eq!(tail.len(), 5);
        assert!(tail.chars().enumerate().all(|(at, one)| if at == 2 {
            one == ':'
        } else {
            one.is_ascii_digit()
        }));
    }
}
