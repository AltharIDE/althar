//! What a pull request Althar opens is called and says, as the TypeScript says it (packages/runtime/tests/workflow/changes/
//! describingVectors.test.ts).

use althar_rt_place::code_hosts::credit::for_host;
use althar_rt_place::code_hosts::descriptions::{
    Undescribed, description_ask, framed_of, same_description, with_described,
};
use althar_rt_place::code_hosts::pull_request_words::{
    FollowUp, Issue, ReviewShown, Saying, body_of, title_words,
};
use althar_rt_place::policy::conventions::Doc;
use althar_rt_workflow::changes::follow_up_words::{
    FixCommit, answers_of, follow_up_body, follow_up_words,
};
use althar_rt_workflow::changes::review_shown::{ReviewRecord, unreviewed_note};
use althar_wire::SealStyle;
use serde_json::{Value, json};

fn vectors(of: &str) -> Vec<(String, Value, Value)> {
    let all = include_str!("../vectors/describing.json");
    let all: Vec<Value> = serde_json::from_str(all).unwrap();
    let of = all
        .iter()
        .filter(|one| one["name"].as_str().unwrap().starts_with(of));
    let of = of.map(|one| {
        let name = one["name"].as_str().unwrap().to_owned();
        (name, one["input"].clone(), one["output"].clone())
    });
    let of: Vec<_> = of.collect();
    assert!(!of.is_empty());
    of
}

fn agents() -> Vec<String> {
    vec!["Claude Code".to_owned(), "Codex".to_owned()]
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

#[test]
fn its_title_is_without_a_credit_and_what_goes_in_front_of_it() {
    for (name, given, expected) in vectors("title ") {
        let said = title_words(
            given["text"].as_str().unwrap(),
            &agents(),
            given["key"].as_str(),
        );
        assert_eq!(json!(said), expected, "{name}");
    }
}

#[test]
fn what_its_lead_wrote_goes_without_a_credit_or_a_credential() {
    for (name, given, expected) in vectors("written ") {
        let said = for_host(given["text"].as_str().unwrap(), &agents());
        assert_eq!(json!(said), expected, "{name}");
    }
}

#[test]
fn its_description_is_the_lead_s_with_its_issues_its_review_and_who_opened_it() {
    for (name, given, expected) in vectors("body ") {
        let its = |value: &Value| value.is_object().then(|| value.clone());
        let follow_up = its(&given["followUp"]).map(|its| FollowUp {
            text: text(&its["text"]).unwrap(),
            answers: its["answers"] == true,
        });
        let review = its(&given["review"]).map(|its| ReviewShown {
            seal: text(&its["seal"]),
            details: text(&its["details"]),
            note: text(&its["note"]),
        });
        let issues = given["issues"].as_array().into_iter().flatten();
        let issues = issues.map(|its| Issue {
            key: text(&its["key"]).unwrap(),
            url: text(&its["url"]).unwrap(),
            same_host: its["sameHost"] == true,
            part_of: its["partOf"] == true,
        });
        let issues: Vec<_> = issues.collect();
        let said = body_of(&Saying {
            written: given["written"].as_str(),
            built: given["built"].as_str(),
            lead: given["lead"].as_str(),
            follow_up: follow_up.as_ref(),
            issues: &issues,
            template: given["template"].as_str(),
            credit: given["credit"] != false,
            automation: given["automation"].as_str(),
            review: review.as_ref(),
        });
        assert_eq!(json!(said), expected, "{name}");
    }
}

#[test]
fn its_lead_s_part_is_said_anew_and_what_althar_put_around_it_stays() {
    for (name, given, expected) in vectors("framed ") {
        let body = given.as_str().unwrap();
        let framed = framed_of(body);
        let anew = ["Said anew.\n", "  "].map(|described| with_described(body, described));
        let said = json!({
            "head": framed.head,
            "described": framed.described,
            "tail": framed.tail,
            "anew": anew,
        });
        assert_eq!(said, expected, "{name}");
    }
    for (name, given, expected) in vectors("same ") {
        let [a, b] = [0, 1].map(|at| given[at].as_str().unwrap());
        assert_eq!(json!(same_description(a, b)), expected, "{name}");
    }
}

#[test]
fn a_lead_that_left_it_out_is_asked_for_it() {
    for (name, given, expected) in vectors("asked ") {
        let undescribed = given["undescribed"].as_array().unwrap().iter();
        let undescribed = undescribed.map(|its| Undescribed {
            name: text(&its["name"]).unwrap(),
            template: text(&its["template"]["path"]).map(|path| Doc {
                path,
                text: text(&its["template"]["text"]).unwrap(),
            }),
        });
        let undescribed: Vec<_> = undescribed.collect();
        let asked = description_ask(&undescribed, given["several"] == true);
        assert_eq!(json!(asked), expected, "{name}");
    }
}

#[test]
fn one_that_follows_another_says_what_it_does_and_why() {
    for (name, given, expected) in vectors("follow-up ") {
        let commits: Vec<FixCommit> = serde_json::from_value(given["commits"].clone()).unwrap();
        let findings = answers_of(Some(&given["findings"].to_string()));
        assert_eq!(findings.len(), given["findings"].as_array().unwrap().len());
        let words = follow_up_words(
            given["written"].as_str(),
            (&commits, &findings),
            (&agents(), Some("MER-231")),
            48,
        );
        let said = json!({
            "words": words,
            "merged": follow_up_body(("#2", false), &findings, &commits),
            "closed": follow_up_body(("!2", true), &findings, &commits),
        });
        assert_eq!(said, expected, "{name}");
    }
}

#[test]
fn its_review_is_sealed_and_folded() {
    for (name, given, expected) in vectors("review ") {
        let record: ReviewRecord = serde_json::from_value(given).unwrap();
        let styles = ["ring", "wax", "colophon"].map(|style| {
            let style: SealStyle = serde_json::from_value(json!(style)).unwrap();
            record.seal(style)
        });
        let said = json!({ "seals": styles, "details": record.details() });
        assert_eq!(said, expected, "{name}");
    }
    for (name, given, expected) in vectors("note ") {
        let passes = given.as_u64().map(|passes| passes as usize);
        assert_eq!(json!(unreviewed_note(passes)), expected, "{name}");
    }
}
