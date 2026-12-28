//! What each kind of session is offered, and told of what it isn't, held to packages/runtime/tools.md, tools.json and the
//! TypeScript's own answers.

mod support;

use std::path::Path;

use althar_rules::json::Json;
use althar_tools::catalog::{Catalog, Role};
use althar_tools::guards::{Situation, Untold, refusal};
use althar_tools::listing::{Listing, offered};
use support::{session, vectors};

/// tools.md, as the TypeScript's test writes it (toolListing.test.ts), made of this catalog.
fn written(catalog: &Catalog) -> String {
    // Each way a tool is listed, once, in the order it is met: a second way of one name is its (2).
    let mut ways: Vec<(String, &str, String)> = Vec::new();
    let mut offers = Vec::new();
    for one in &catalog.sessions {
        let (role, has_task, at) = session(&one.who);
        assert_eq!(role, one.role, "{}", one.who);
        let mut lines = Vec::new();
        for tool in offered(catalog, role, has_task, &at) {
            let shown = format!(
                "{}\n\n```json\n{}\n```\n",
                tool.description_on("this computer"),
                laid_out(tool.input_schema().get())
            );
            let met = ways
                .iter()
                .find(|(_, name, way)| *name == tool.name && *way == shown);
            let key = match met {
                Some((key, ..)) => key.clone(),
                None => {
                    let before = ways
                        .iter()
                        .filter(|(_, name, _)| *name == tool.name)
                        .count();
                    let key = match before {
                        0 => tool.name.clone(),
                        before => format!("{} ({})", tool.name, before + 1),
                    };
                    ways.push((key.clone(), &tool.name, shown));
                    key
                }
            };
            lines.push(format!("- {key}"));
        }
        offers.push(format!("## {}\n\n{}\n", one.who, lines.join("\n")));
    }
    ways.sort_by(|(a, ..), (b, ..)| collated(a).cmp(&collated(b)));
    let each = ways
        .iter()
        .map(|(key, _, shown)| format!("### {key}\n\n{shown}"));
    let mut all = vec![
        "# Althar’s tools, as agents are offered them\n".to_owned(),
        "Written by `tests/agents/tools/toolListing.test.ts`; `bunx vitest run tests/agents/tools/toolListing.test.ts -u` writes it again. What changes here changes what every agent reads.\n".to_owned(),
    ];
    all.extend(offers);
    all.push("## Each tool\n".to_owned());
    all.extend(each);
    all.join("\n")
}

/// `localeCompare` of the tools' names: `_` before a space, and both before a letter.
fn collated(key: &str) -> String {
    key.replace('_', "\u{1}").replace(' ', "\u{2}")
}

/// JSON laid out as `JSON.stringify(value, null, 2)` lays it out, from the same JSON on one line.
fn laid_out(json: &str) -> String {
    let mut out = String::new();
    let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    let mut from = json.chars().peekable();
    while let Some(c) = from.next() {
        if quoted {
            out.push(c);
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '{' | '[' => {
                out.push(c);
                if let Some(end) = from.next_if(|next| matches!(next, '}' | ']')) {
                    out.push(end);
                } else {
                    depth += 1;
                    line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth -= 1;
                line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c => {
                quoted = c == '"';
                out.push(c);
            }
        }
    }
    out
}

#[test]
fn the_listing_is_tools_md() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../packages/runtime/tools.md");
    let kept = std::fs::read_to_string(path).unwrap();
    let made = written(Catalog::althar().unwrap());
    for (at, (made, kept)) in made.lines().zip(kept.lines()).enumerate() {
        assert_eq!(made, kept, "line {}", at + 1);
    }
    assert_eq!(made, kept);
}

#[test]
fn each_session_is_offered_what_tools_json_says() {
    let catalog = Catalog::althar().unwrap();
    assert_eq!(catalog.sessions.len(), 6);
    for one in &catalog.sessions {
        let (role, has_task, at) = session(&one.who);
        let keys: Vec<&String> = offered(catalog, role, has_task, &at)
            .map(|tool| &tool.key)
            .collect();
        assert_eq!(keys, one.offered.iter().collect::<Vec<_>>(), "{}", one.who);
    }
}

#[test]
fn each_tool_not_offered_says_why_as_the_typescript_does() {
    let catalog = Catalog::althar().unwrap();
    for vector in vectors("guards.json") {
        let (role, has_task, at) = session(&vector.name);
        let mut told: Vec<Json> = Vec::new();
        for tool in catalog.of(role) {
            if let Some(why) = refusal(tool, role, has_task, &at) {
                told.push(Json::Array(vec![
                    Json::String(tool.name.clone()),
                    Json::String(why),
                ]));
            }
        }
        assert_eq!(Json::Array(told), vector.output, "{}", vector.name);
    }
}

#[test]
fn what_cannot_be_told_refuses_all_but_what_a_review_may_use() {
    let catalog = Catalog::althar().unwrap();
    let told =
        |key: &str, at: &Situation| refusal(catalog.tool(key).unwrap(), Role::Lead, true, at);
    let at = Situation {
        outside_review: Err(Untold),
        ..Situation::default()
    };
    assert_eq!(told("draft_review", &at), None);
    let said =
        "Althar couldn’t tell whether this task may use that. Try again, or tell the person.";
    assert_eq!(told("finish_step", &at).as_deref(), Some(said));
    let at = Situation {
        not_a_quick_task: Err(Untold),
        ..Situation::default()
    };
    assert_eq!(told("finish_step", &at), None);
    let said = "Althar couldn’t tell whether this task may be made a change. Try again, or tell the person.";
    assert_eq!(told("make_it_a_change", &at).as_deref(), Some(said));
}

#[test]
fn a_description_names_the_computer_it_is_read_on() {
    let catalog = Catalog::althar().unwrap();
    let start = catalog.tool("start_task").unwrap();
    assert!(
        start
            .description_on("this Mac")
            .contains("which stays on this Mac.")
    );
    assert!(
        Listing::of(catalog.tools.iter())
            .tools
            .iter()
            .all(|one| !one.description.contains("{this"))
    );
}
