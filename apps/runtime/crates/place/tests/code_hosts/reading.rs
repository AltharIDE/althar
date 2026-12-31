//! What an agent reads of a pull request's checks, of its description and of a list of them, held to the TypeScript's
//! (packages/runtime/tests/connections/codeHosts/readVectors.test.ts).

use std::collections::HashMap;
use std::path::Path;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{Check, ListedChange, Product};
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::code_hosts::check_logs::log_page;
use althar_rt_place::code_hosts::pull_request_list::{
    Context, Held, ago_of, failure_words, line_of,
};
use althar_rt_place::code_hosts::read_checks::{ChecksAsked, Unread, inspect_checks};
use althar_rt_place::code_hosts::said_words::description_words;

use crate::common::support::home::list;
use crate::common::{json, same};
use crate::scripted::{Scripted, Told};
use crate::{case_in, get, holds_in, repository};

const FILE: &str = "pullRequestReads.json";
/// 2026-10-14T12:00:00.000Z.
const NOW: i64 = 1_791_979_200_000;

#[tokio::test]
async fn a_check_is_listed_searched_and_read_in_part() {
    let (there, _) = case_in(FILE, "checks there");
    let checks: Vec<Check> = get(&there, "checks");
    let logs: HashMap<String, Option<String>> = get(&there, "logs");
    let host = Scripted::new(Told::logged("main", checks, logs));
    let read = async |reference: &str, asked: &Json| {
        let asked = ChecksAsked::of(asked);
        let read = inspect_checks(&host, &repository(), reference, None, &asked).await;
        read.unwrap()
    };
    let (_, none) = case_in(FILE, "no checks");
    assert_eq!(json(&read("empty", &Json::Null).await), none);
    let (asked, theirs) = case_in(FILE, "checks");
    let asked = list(Some(&asked));
    assert!(asked.len() > 30);
    for (asked, theirs) in asked.iter().zip(list(Some(&theirs))) {
        same(&asked.text(), &json(&read("main", asked).await), theirs);
    }
}

#[test]
fn a_checks_log_is_read_a_page_at_a_time() {
    holds_in(FILE, "log pages", |one: Json| {
        let lines: Vec<_> = (1..=get::<usize>(&one, "lines"))
            .map(|at| format!("line {at}"))
            .collect();
        let log = format!("{}\n \n", lines.join("\n"));
        json(&log_page(&log, get(&one, "from"), "verify", "PR #12"))
    });
}

#[test]
fn a_description_is_given_as_its_authors() {
    holds_in(FILE, "descriptions", |body: String| {
        json(&description_words(&body))
    });
}

#[test]
fn a_pull_request_is_listed_with_what_its_host_knows_of_it() {
    holds_in(FILE, "ago", |at: String| json(&ago_of(&at, NOW)));
    holds_in(FILE, "lines", |one: Json| {
        let held = list(one.get("held")).iter().map(|held| Held {
            reviews: held.text_of("kind") == Some("review"),
            slug: get(held, "slug"),
            open: get(held, "open"),
            attached: held.get("attached") == Some(&Json::Bool(true)),
        });
        let held: Vec<Held> = held.collect();
        let context = Context {
            prefix: "!",
            state: get(&one, "state"),
            now: NOW,
            held: &held,
            linked: get(&one, "linked"),
        };
        json(&line_of(&get::<ListedChange>(&one, "change"), context))
    });
    holds_in(FILE, "unlisted", |why: Json| {
        let reason: Reason = get(&why, "reason");
        let failed = ConnectorFailed {
            scope: get(&why, "scope"),
            retry_at: get(&why, "retryAt"),
            ..ConnectorFailed::new(Product::GitHub, reason, "what the host said")
        };
        json(&failure_words(&failed, "pull request"))
    });
}

/// A check's whole log saved by an agent in its worktree.
async fn saves(workspace: &Path) -> Result<String, String> {
    let (there, _) = case_in(FILE, "checks there");
    let logs = HashMap::from([("small".to_owned(), Some("one\nFAIL test".to_owned()))]);
    let host = Scripted::new(Told::logged("main", get(&there, "checks"), logs));
    let asked = fields! { "check" => "small", "save" => true };
    let asked = ChecksAsked::of(&asked);
    let read = inspect_checks(&host, &repository(), "main", Some(workspace), &asked).await;
    read.map_err(|unread| match unread {
        Unread::Refused(words) => words,
        Unread::Host(failed) => panic!("{failed:?}"),
    })
}

#[tokio::test]
async fn a_whole_log_is_saved_where_git_ignores_it_and_never_over_one_there() {
    let folder = tempfile::tempdir().unwrap();
    let said = saves(folder.path()).await.unwrap();
    let at = said.strip_prefix("Saved full cleaned log: ").unwrap();
    assert!(at.starts_with(".althar/ci/main-small-"), "{at}");
    let kept = std::fs::read_to_string(folder.path().join(at)).unwrap();
    assert_eq!(kept, "one\nFAIL test");
    let ignore = std::fs::read_to_string(folder.path().join(".althar/ci/.gitignore")).unwrap();
    assert_eq!(ignore, "*\n");
    let again = saves(folder.path()).await.unwrap_err();
    assert!(again.contains(&format!("already saved at {at}")), "{again}");
}

/// A link in the worktree could lead a log anywhere on the computer.
#[cfg(unix)]
#[tokio::test]
async fn nothing_is_saved_through_a_link() {
    let (folder, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::os::unix::fs::symlink(elsewhere.path(), folder.path().join(".althar")).unwrap();
    let refused = saves(folder.path()).await.unwrap_err();
    assert!(refused.contains("must not be a symlink"), "{refused}");
    // Neither is an ignore the worktree brought, which would let what is saved be committed.
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join(".althar/ci")).unwrap();
    std::fs::write(folder.path().join(".althar/ci/.gitignore"), "").unwrap();
    let refused = saves(folder.path()).await.unwrap_err();
    assert!(refused.contains("must contain only *"), "{refused}");
}
