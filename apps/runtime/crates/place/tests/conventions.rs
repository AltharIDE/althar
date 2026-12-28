//! What a repository says of how its pull requests are named, written and reviewed, held to the TypeScript's
//! (packages/runtime/tests/policy/conventionVectors.test.ts). Each repository is made by the steps its vector gives.
#![cfg(unix)]

#[path = "../../store/tests/support/mod.rs"]
mod support;

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use althar_git::environment::Environment;
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::SystemClock;
use althar_kit::machine::spawner::Lanes;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::policy::conventions::{
    Conventions, Doc, Found, TitleIssue, branch_for, branch_pattern_of, conventions_at,
    conventions_on_base, keeps_template, naming_in, place_summary, rule_of, title_for,
    title_pattern_of, untick,
};
use althar_rt_place::policy::names::{NameKind, branch_name_ok, problem};
use althar_rt_place::policy::review_instructions::{
    Instructed, in_brief, instructions_of, of_change, of_merged, of_pull_request, section,
};

use support::home::{Home, list, long_words, text};
use support::vectors;

const TASK: &str = "task_00000000000000000000000000000001";
const ANOTHER: &str = "task_00000000000000000000000000000002";
const DEVICE: &str = "dev_00000000000000000000000000000001";

fn case(name: &str) -> (Json, Json) {
    let all = vectors("conventions.json");
    let found = all.into_iter().find(|case| case.name == name).unwrap();
    (found.input, found.output)
}

fn maybe(value: &Json) -> Option<&str> {
    match value {
        Json::Text(text) => Some(text),
        _ => None,
    }
}

/// What each input of a case answers.
fn holds(name: &str, answer: impl Fn(&Json) -> Json) {
    let (input, output) = case(name);
    for (asked, theirs) in list(Some(&input)).iter().zip(list(Some(&output))) {
        assert_eq!(answer(asked), *theirs, "{name}: {}", asked.text());
    }
}

fn found(found: Option<Found>) -> Json {
    Json::from(found.map(|found| fields! { "pattern" => found.pattern, "from" => found.from }))
}

fn said(read: Conventions) -> Json {
    let template = read.template;
    let template = template.map(|doc| fields! { "path" => doc.path, "text" => doc.text });
    fields! { "branch" => found(read.branch), "title" => found(read.title), "template" => template }
}

#[test]
fn branches_and_titles_are_named_by_patterns() {
    holds("branch patterns", |one| branch_pattern_of(text(one)).into());
    holds("title patterns", |one| title_pattern_of(text(one)).into());
    holds("problems", |one| {
        let pattern = text(one);
        Json::List(vec![
            problem(NameKind::Branch, pattern).into(),
            problem(NameKind::Title, pattern).into(),
            rule_of(NameKind::Branch, Some(pattern)).into(),
            rule_of(NameKind::Title, None).into(),
        ])
    });
    holds("branch names", |one| branch_name_ok(text(one)).into());
    holds("branches", |one| {
        let of = list(Some(one));
        branch_for(maybe(&of[0]), maybe(&of[1]), text(&of[2])).into()
    });
    holds("titles", |one| {
        let of = list(Some(one));
        let issue = maybe(&of[2]).map(|key| TitleIssue {
            key,
            same_host: of[3] == Json::Bool(true),
        });
        title_for(maybe(&of[0]), text(&of[1]), issue).into()
    });
    holds("naming", |one| {
        let docs = list(Some(one)).iter().map(|doc| Doc {
            path: doc.text_of("path").unwrap().to_owned(),
            text: doc.text_of("text").unwrap().to_owned(),
        });
        let read = naming_in(&docs.collect::<Vec<_>>());
        fields! { "branch" => found(read.branch), "title" => found(read.title) }
    });
}

#[test]
fn descriptions_are_written_in_a_template() {
    holds("kept", |one| {
        let of = list(Some(one));
        keeps_template(text(&of[0]), text(&of[1])).into()
    });
    holds("summaries", |one| {
        let template = text(one);
        let placed = place_summary(template, "Did it.\n\n\nAll.");
        Json::List(vec![placed.into(), untick(template).into()])
    });
}

/// Althar's git, reading no config but a repository's own.
fn git() -> Git {
    let quiet = [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ];
    let own = std::env::vars().filter(|(name, _)| !name.starts_with("GIT_"));
    let own = own.chain(quiet.map(|(name, value)| (name.to_owned(), value.to_owned())));
    Git::new(Parts {
        spawner: Arc::new(Lanes::new()),
        clock: Arc::new(SystemClock),
        opened: AfterOpen::immediate(),
        environment: Environment::of(own),
    })
}

fn run_git(folder: &Path, args: &[&str]) -> String {
    let ran = Command::new("git").args(args).current_dir(folder).output();
    let ran = ran.unwrap();
    assert!(ran.status.success(), "{args:?}: {ran:?}");
    String::from_utf8(ran.stdout).unwrap().trim().to_owned()
}

fn make(folder: &Path, steps: &Json) {
    std::fs::create_dir_all(folder).unwrap();
    for step in list(Some(steps)) {
        let step: Vec<&str> = list(Some(step)).iter().map(text).collect();
        if step[0] == "git" {
            run_git(folder, &step[1..]);
            continue;
        }
        let path = folder.join(step[1]);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if step[0] == "write" {
            let words = long_words(&Json::from(step[2]).text());
            std::fs::write(path, text(&words)).unwrap();
        } else {
            std::os::unix::fs::symlink(step[2], path).unwrap();
        }
    }
}

fn home_with_repositories(input: &Json) -> Home {
    let home = Home::of(input);
    for (name, steps) in input.get("repositories").unwrap().fields().unwrap() {
        make(&home.folder.join(name), steps);
    }
    home
}

#[tokio::test]
async fn conventions_are_read_from_git() {
    let git = git();
    for case in vectors("conventions.json") {
        if !case.name.starts_with("read ") {
            continue;
        }
        let home = home_with_repositories(&case.input);
        let path = home.folder.join("api");
        let mine = fields! {
            "base" => said(conventions_on_base(&git, &path, "main", "origin").await),
            "head" => said(conventions_at(&git, &path, "HEAD").await),
        };
        assert_eq!(mine, case.output, "{}", case.name);
    }
}

#[tokio::test]
async fn a_repositorys_instructions_for_its_reviewers_are_read_from_its_default_branch() {
    let git = git();
    for case in vectors("conventions.json") {
        if !case.name.starts_with("reviewers: ") {
            continue;
        }
        let home = home_with_repositories(&case.input);
        let read = list(case.input.get("read")).iter().map(|one| {
            let name = one.text_of("name").unwrap();
            Instructed {
                name: name.to_owned(),
                path: home.folder.join(name).to_string_lossy().into_owned(),
                base: one.text_of("base").map(str::to_owned),
                at: one.text_of("at").map(str::to_owned),
            }
        });
        let given = instructions_of(&git, &read.collect::<Vec<_>>())
            .await
            .unwrap();
        let mine = serde_json::json!({ "given": given, "section": section(given.as_ref()) });
        let mine = Json::parse(&mine.to_string()).unwrap();
        assert_eq!(mine.canonical(), case.output.canonical(), "{}", case.name);
    }
}

#[tokio::test]
async fn a_changes_reviewers_are_told_of_the_repositories_it_is_in() {
    let (input, output) = case("reviewers of a task’s");
    let home = home_with_repositories(&input);
    let folder = home.folder.to_string_lossy().into_owned();
    let place = "UPDATE repository_locations SET path = ?1 || '/' || path";
    home.beside.execute(place, [&folder]).unwrap();
    let before = run_git(&home.folder.join("api"), &["rev-parse", "HEAD~1"]);
    let based = "UPDATE folders SET base_commit = ?1 WHERE base_commit IS NOT NULL";
    home.beside.execute(based, [&before]).unwrap();

    let git = git();
    let url = input.text_of("url").unwrap();
    let store = &home.beside;
    let brief = async |of: Vec<Instructed>| Json::from(in_brief(instructions_of(&git, &of).await));
    let mine = fields! {
        "change" => brief(of_change(store, TASK, DEVICE).unwrap()).await,
        "broken" => brief(of_change(store, ANOTHER, DEVICE).unwrap()).await,
        "merged" => brief(of_merged(store, TASK, url, DEVICE).unwrap()).await,
        "unknown" => brief(of_merged(store, ANOTHER, url, DEVICE).unwrap()).await,
        "theirs" => brief(of_pull_request(store, TASK, url, None, DEVICE).unwrap()).await,
        "merging" => brief(of_pull_request(store, TASK, "x", Some("HEAD~1"), DEVICE).unwrap()).await,
        "none" => brief(of_pull_request(store, ANOTHER, url, None, DEVICE).unwrap()).await,
    };
    assert_eq!(mine, output);
}
