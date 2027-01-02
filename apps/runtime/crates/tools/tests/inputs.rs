//! What each tool's input is read as, or refused with, held to the TypeScript's answers
//! (packages/runtime/tests/agents/tools/toolVectors.test.ts).

mod support;

use std::collections::BTreeSet;

use althar_rules::json::Json;
use althar_tools::catalog::Catalog;
use althar_tools::json::written;
use althar_tools::{reading, takes};
use support::{vectors, whole};

#[test]
fn every_input_is_read_or_refused_as_the_typescript_does() {
    let catalog = Catalog::althar().unwrap();
    let mut wrong = Vec::new();
    let mut asked = BTreeSet::new();
    let (mut read_all, mut refused_all) = (0, 0);
    for vector in vectors("inputs.json") {
        let (key, _) = vector.name.rsplit_once(' ').unwrap();
        let tool = catalog.tool(key).unwrap();
        asked.insert(key.to_owned());
        let answer = reading::read(catalog, tool, &whole(&vector.input));
        let expected = whole(&vector.output);
        let same = match &answer {
            Ok(read) => {
                read_all += 1;
                expected.field("read") == Some(read.as_ref().unwrap_or(&Json::Null))
                    && written(expected.field("read").unwrap())
                        == written(read.as_ref().unwrap_or(&Json::Null))
            }
            Err(why) => {
                refused_all += 1;
                expected.field("refused").and_then(Json::text) == Some(why)
            }
        };
        if !same {
            wrong.push(format!(
                "{}: {}\n  the TypeScript: {}\n  here: {answer:?}",
                vector.name,
                written(&vector.input),
                written(&vector.output)
            ));
        }
    }
    let shown: Vec<String> = wrong.iter().take(20).cloned().collect();
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        shown.join("\n")
    );
    // Every tool that takes an input is asked, and with both kinds.
    let nothing = |key: &str| {
        reading::read(catalog, catalog.tool(key).unwrap(), &Json::Bool(true)) == Ok(None)
    };
    for tool in &catalog.tools {
        assert!(
            asked.contains(&tool.key) || nothing(&tool.key),
            "{} is asked nothing",
            tool.key
        );
    }
    assert!(
        read_all > 800 && refused_all > 1_000,
        "{read_all} read, {refused_all} refused"
    );
}

#[test]
fn every_tool_that_reads_its_own_input_has_a_reading_here() {
    assert_eq!(
        reading::unread(Catalog::althar().unwrap()),
        Vec::<&str>::new()
    );
}

#[test]
fn a_text_is_a_regular_expression_where_javascript_takes_it() {
    let [vector] = <[_; 1]>::try_from(vectors("patterns.json")).ok().unwrap();
    let answers = vector.output.array().unwrap();
    assert!(answers.len() > 1_000);
    let wrong: Vec<&Json> = (answers.iter())
        .filter(|one| {
            let [text, reads] = one.array().unwrap() else {
                panic!("a text and its answer")
            };
            Json::Bool(takes::reads_as_pattern(text.text().unwrap())) != *reads
        })
        .collect();
    assert_eq!(wrong, Vec::<&Json>::new());
}
