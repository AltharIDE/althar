//! One skill read, checked, named and compared as the TypeScript does it (packages/runtime/tests/agents/tools/
//! skillVectors.test.ts).

use althar_skills::github::{diff_lines, parse_source};
use althar_skills::skill::{Files, Value as Yaml, parse_frontmatter, validate_skill};
use serde_json::{Value, json};

/// A front matter's value as `JSON.stringify` writes it.
fn told(value: &Yaml) -> Value {
    match value {
        Yaml::Null => Value::Null,
        Yaml::Bool(is) => json!(is),
        // A number JSON has no words for is null, and a whole one is written whole.
        Yaml::Number(number) if !number.is_finite() => Value::Null,
        Yaml::Number(number) if number.fract() == 0.0 && number.abs() < 1e15 => {
            #[expect(clippy::cast_possible_truncation, reason = "it is whole, and small")]
            let whole = *number as i64;
            json!(whole)
        }
        Yaml::Number(number) => json!(number),
        Yaml::Text(text) => json!(text),
        Yaml::Date(_) => json!("a date"),
        Yaml::List(all) => all.iter().map(told).collect(),
        Yaml::Map(all) => {
            let fields = all.iter().map(|(name, value)| (name.clone(), told(value)));
            Value::Object(fields.collect())
        }
    }
}

/// The TypeScript's, its dates told as only that: their time is nothing a skill is checked by.
fn without_dates(value: &mut Value) {
    let is_date = |text: &str| text.ends_with(".000Z") || text.ends_with(".100Z");
    match value {
        Value::String(text) if is_date(text) => *value = json!("a date"),
        Value::Array(all) => all.iter_mut().for_each(without_dates),
        Value::Object(all) => all.values_mut().for_each(without_dates),
        _ => {}
    }
}

fn made(name: &str, input: &Value) -> Value {
    let text = || input.as_str().unwrap();
    match name.split([' ', ':']).next().unwrap() {
        "read" => parse_frontmatter(text()).map_or(Value::Null, |read| {
            let data = read.data.iter();
            let data = data.map(|(name, value)| (name.clone(), told(value)));
            json!({ "data": Value::Object(data.collect()), "body": read.body })
        }),
        "check" => {
            let file = |file: &Value| {
                let bytes = match file[1]["x"].as_u64() {
                    Some(long) => vec![b'x'; usize::try_from(long).unwrap()],
                    None => file[1].as_str().unwrap().as_bytes().to_vec(),
                };
                (file[0].as_str().unwrap().to_owned(), bytes)
            };
            let files: Files = input.as_array().unwrap().iter().map(file).collect();
            json!({ "checked": validate_skill("my-skill", &files), "hash": files.tree_hash() })
        }
        "diff" => {
            let side = |name: &str| input[name].as_str().unwrap();
            json!(diff_lines(side("before"), side("after")))
        }
        "source" => json!(parse_source(text())),
        other => panic!("no case is a {other}"),
    }
}

#[test]
fn a_skill_is_read_checked_and_compared_as_the_typescript_does() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("vectors/skills.json")).unwrap();
    let mut differ = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let mut said = case["output"].clone();
        without_dates(&mut said);
        let made = made(name, &case["input"]);
        // The order of a front matter's fields is the order its findings come in, which are compared.
        if made != said {
            let input: String = case["input"].to_string().chars().take(300).collect();
            differ.push(format!(
                "{name}\n  {input}\n  TypeScript: {said}\n  Rust:       {made}"
            ));
        }
    }
    let count = differ.len();
    assert!(differ.is_empty(), "{count} differ:\n{}", differ.join("\n"));
}

#[test]
fn a_diff_of_two_long_files_is_not_worked_out() {
    let long = "a\n".repeat(4000);
    assert!(diff_lines(&long, "b").is_empty());
    let most = "a\n".repeat(3999);
    assert!(!diff_lines(&most, "b").is_empty());
}
