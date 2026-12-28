//! Case for case: each vector is what the TypeScript makes of an input, and what the Rust makes of the same must be the
//! same.

mod answers;
mod events;
mod failures;
mod heard;
#[cfg(unix)]
mod in_place;
mod native;
// Their files are laid out, and their paths written, as a Mac and Linux have them.
#[cfg(unix)]
mod programs;
#[cfg(unix)]
mod registry;
#[cfg(unix)]
mod servers;
mod sign_in;
mod usage;

use serde_json::Value;

/// Each case of a file whose input a function makes another output of than the TypeScript, told all at once.
pub fn held(cases: &[Value], made: impl Iterator<Item = Value>) {
    let mut differ = Vec::new();
    for (case, made) in cases.iter().zip(made) {
        if made != case["output"] {
            differ.push(format!(
                "{}\n  input:      {}\n  TypeScript: {}\n  Rust:       {made}",
                case["name"], case["input"], case["output"]
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} cases differ from the TypeScript:\n{}",
        differ.len(),
        cases.len(),
        differ
            .iter()
            .take(12)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

pub fn cases(file: &str) -> Vec<Value> {
    let read = althar_agents::json::parse(file).expect("the vectors are JSON");
    read.as_array().expect("cases").clone()
}

/// A text of a case's.
pub fn text<'a>(input: &'a Value, name: &str) -> &'a str {
    input[name]
        .as_str()
        .unwrap_or_else(|| panic!("{name} in {input}"))
}
