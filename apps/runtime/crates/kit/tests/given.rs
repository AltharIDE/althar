//! A pattern the person wrote, matched as JavaScript matches it, held to it
//! (packages/runtime/tests/workflow/tasks/patternVectors.test.ts); and given up where it would go on and on.

use althar_kit::js::given::{Given, TooSlow};
use serde_json::{Value, json};

const VECTORS: &str = include_str!("vectors/givenPatterns.json");

/// How much of a text these read.
const ALL: usize = 10_000;

fn test(pattern: &str, text: &str) -> bool {
    Given::any_case(pattern).test(text, ALL).unwrap()
}

#[test]
fn a_pattern_matches_what_javascript_says_it_does() {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    let mut wrong = Vec::new();
    for vector in vectors.as_array().unwrap() {
        let texts = vector["input"]["texts"].as_array().unwrap();
        let patterns = vector["input"]["patterns"].as_array().unwrap();
        for (pattern, expected) in patterns.iter().zip(vector["output"].as_array().unwrap()) {
            let given = Given::any_case(pattern.as_str().unwrap());
            let matched = texts.iter().enumerate();
            let matched =
                matched.filter(|(_, text)| given.test(text.as_str().unwrap(), ALL) == Ok(true));
            let matched = json!(matched.map(|(at, _)| at).collect::<Vec<_>>());
            if matched != *expected {
                wrong.push(format!("{pattern}: {matched}, not {expected}: {given:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_group_turns_its_flags_on_and_off_within_it_alone() {
    // Newer engines than the vectors' take these.
    assert!(test("(?-i:a)b", "aB"));
    assert!(!test("(?-i:a)b", "AB"));
    assert!(test("(?s:a.b).c", "a\nb-c"));
    assert!(!test("(?s:a.b).c", "a\nb\nc"));
    assert!(test("(?m:^two$)", "one\ntwo\nthree"));
    assert!(!test("(?m:x)|^two$", "one\ntwo\nthree"));
}

#[test]
fn one_that_goes_back_over_itself_is_given_up_and_so_is_one_too_large() {
    let text = format!("{}!", "a".repeat(60));
    // Nothing in this one needs going back.
    assert!(!test("^(a+)+$", &text));
    let slow = Given::any_case(r"^(?:(a+)\1?)+$");
    assert_eq!(slow.test(&text, ALL), Err(TooSlow));
    assert_eq!(slow.test("aaa", ALL), Ok(true));
    let large = Given::any_case("(?:(?:a{1000}){1000}){1000}");
    assert_eq!(large.test("a", ALL), Err(TooSlow));
}

#[test]
fn it_reads_only_so_much_of_a_text() {
    assert_eq!(Given::any_case("b").test("aab", 2), Ok(false));
    assert_eq!(Given::any_case("b$").test("abc", 2), Ok(true));
}
