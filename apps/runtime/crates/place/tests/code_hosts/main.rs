//! What Althar says of a pull request, its checks and its merge queue, and what it reads of the checks a queue's build
//! failed, held to the TypeScript's (packages/runtime/tests/connections/codeHosts/wordVectors.test.ts).

#[path = "../common/mod.rs"]
mod common;
mod credit;
mod reading;
mod scripted;

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{Annotation, Check, Comment, LeftQueue, Repository, Review};
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::code_hosts::check_logs::{
    Build, LogRead, log_for_lead, queue_detail_of, read_log, unread_jobs, why_unread,
};
use althar_rt_place::code_hosts::checks::ChecksSum;
use althar_rt_place::code_hosts::checks_words::{self as checks, check_failures_in};
use althar_rt_place::code_hosts::queue_tests::{
    Compared, FailedTest, compare_tests, shown_test, tests_annotated, tests_in_log,
};
use althar_rt_place::code_hosts::queue_words::{self as queue, QueueDetail, QueueJob};
use althar_rt_place::code_hosts::said_words::{self as said, Said};
use althar_rt_place::policy::bots::{known_agents, reviewer_bot, trusts};
use serde::de::DeserializeOwned;

use common::support::home::list;
use common::support::vectors;
use common::{json, part, read_as, same};
use scripted::{Told, failed};

const PR: &str = "PR #12";

fn case(name: &str) -> (Json, Json) {
    case_in("codeHosts.json", name)
}

fn case_in(file: &str, name: &str) -> (Json, Json) {
    let all = vectors(file);
    let found = all.into_iter().find(|case| case.name == name);
    let found = found.unwrap_or_else(|| panic!("no case {name}"));
    (found.input, found.output)
}

/// What each input of a case answers.
#[track_caller]
fn holds<A: DeserializeOwned>(name: &str, answer: impl Fn(A) -> Json) {
    holds_in("codeHosts.json", name, answer);
}

#[track_caller]
fn holds_in<A: DeserializeOwned>(file: &str, name: &str, answer: impl Fn(A) -> Json) {
    let (input, output) = case_in(file, name);
    let asked = list(Some(&input));
    assert!(!asked.is_empty(), "{name}");
    for (asked, theirs) in asked.iter().zip(list(Some(&output))) {
        let mine = answer(read_as(asked));
        same(&format!("{name}: {}", asked.text()), &mine, theirs);
    }
}

fn get<T: DeserializeOwned>(asked: &Json, name: &str) -> T {
    read_as(asked.get(name).unwrap_or(&Json::Null))
}

/// A queue's build as the TypeScript has it, whose parts may be left out.
fn detail_of(asked: &Json) -> Option<QueueDetail> {
    let detail = asked.get("detail")?;
    if *detail == Json::Null {
        return None;
    }
    fn of<T: DeserializeOwned + Default>(detail: &Json, name: &str) -> T {
        part(detail, name).unwrap_or_default()
    }
    let pages: Vec<Json> = of(detail, "pages");
    Some(QueueDetail {
        queue_sha: get(detail, "queueSha"),
        failing: of(detail, "failing"),
        logs: of(detail, "logs"),
        main: get(detail, "main"),
        jobs: Vec::<QueueJob>::new(),
        on_base_too: of(detail, "onBaseToo"),
        passed_on_base: of(detail, "passedOnBase"),
        pages: (pages.iter())
            .map(|page| queue::JobPage {
                name: get(page, "name"),
                url: get(page, "url"),
            })
            .collect(),
        tests: of(detail, "tests"),
        tests_on_base: of(detail, "testsOnBase"),
        unconfirmed: of(detail, "unconfirmed"),
    })
}

#[test]
fn the_merge_queues_words_are_said_to_the_person_and_the_lead() {
    holds("queued", |one: Json| {
        json(&queue::queued_note(
            PR,
            get::<Option<String>>(&one, "target").as_deref(),
        ))
    });
    holds("sendBack", |target: String| {
        json(&queue::send_back_hint(&target))
    });
    holds("listed", |names: Vec<String>| json(&queue::listed(&names)));
    holds("failingTests", |tests: Vec<String>| {
        json(&queue::failing_tests_line(&tests))
    });
    holds("left", |one: Json| {
        let why: Option<LeftQueue> = get(&one, "why");
        let detail = detail_of(&one);
        let detail = detail.as_ref();
        let url = "https://github.test/a/b/pull/12";
        let (title, links) = queue::left_queue_linked(PR, url, why, detail);
        fields! {
            "note" => queue::left_queue_note(PR, why),
            "line" => queue::left_queue_line(PR, why, detail),
            "linked" => fields! { "title" => title, "links" => json(&links) },
            "own" => queue::queue_own_failures(why, detail),
            "unclaimed" => queue::left_queue_unclaimed(why, detail, "main"),
            "noted" => queue::left_queue_note_for_lead(PR, why, detail),
            "lead" => queue::left_queue_for_lead(PR, why, detail),
        }
    });
    holds("onBase", |one: Json| {
        let failing: Vec<String> = get(&one, "failing");
        let checks: Vec<Json> = get(&one, "checks");
        let checks = checks.iter().map(|check| Check {
            id: String::new(),
            name: get(check, "name"),
            state: get(check, "state"),
            url: None,
            workflow: None,
            started_at: None,
            completed_at: None,
            summary: None,
        });
        let checks: Vec<Check> = checks.collect();
        fields! {
            "failing" => queue::failing_on_base(&failing, &checks),
            "passing" => queue::passing_on_base(&failing, &checks),
            "line" => queue::queue_main_line("main (0123456)", &failing, &checks),
        }
    });
}

#[test]
fn the_words_of_its_checks_are_said_to_the_person_and_the_lead() {
    holds("checksLine", |sum: ChecksSum| {
        json(&checks::checks_line(&sum))
    });
    holds("counted", |one: Json| {
        let required: Option<Vec<String>> = get(&one, "required");
        let counted = check_failures_in(&get(&one, "sum"), required.as_deref());
        fields! {
            "failing" => counted.failing,
            "failed" => counted.failed as i64,
            "cancelled" => counted.cancelled,
            "optional" => counted.optional,
            "outcome" => json(&counted.outcome),
        }
    });
    holds("failed", |one: Json| {
        let failing: Vec<String> = get(&one, "failing");
        let logs: Vec<String> = get(&one, "logs");
        let alone = |left| checks::checks_for_lead_alone(&failing, PR, &logs, left, "main");
        fields! {
            "lead" => checks::checks_for_lead(&failing, PR, &logs),
            "alone" => [0, 1, 3].map(alone).to_vec(),
            "spent" => checks::checks_spent_for_lead(&failing, PR, &logs, 3),
            "unsettled" => checks::checks_unsettled_for_lead(PR, &failing),
            "gone" => checks::checks_gone_for_lead(PR, &failing),
            "ended" => checks::unsettled_line(&failing, false),
            "stopped" => checks::unsettled_line(&failing, true),
            "unreached" => checks::unreached_line(&failing),
        }
    });
    holds("base", |sum: ChecksSum| {
        json(&checks::base_checks_for_lead(
            &sum,
            "main",
            &["One log.".to_owned()],
        ))
    });
}

#[test]
fn what_people_and_bots_said_is_told_the_lead_as_theirs() {
    holds("comments", |one: Comment| {
        fields! {
            "line" => said::comment_line(&one, None),
            "as" => said::comment_line(&one, Some("You")),
            "lead" => said::comment_for_lead(&one, PR),
            "bot" => said::bot_finding_line(Said::Comment(&one)),
        }
    });
    holds("reviews", |one: Review| {
        fields! {
            "line" => said::review_line(&one),
            "lead" => said::review_for_lead(&one, PR),
            "bot" => said::bot_finding_line(Said::Review(&one)),
        }
    });
    let (input, output) = case("findings");
    let (comments, reviews) = (
        get::<Vec<Comment>>(&input, "comments"),
        get::<Vec<Review>>(&input, "reviews"),
    );
    let all = (reviews.iter().map(Said::Review)).chain(comments.iter().map(Said::Comment));
    let all: Vec<Said<'_>> = all.collect();
    let mine = said::bot_findings_for_lead("CodeRabbit", PR, &all);
    assert_eq!(json(&mine), output);
    holds("quiet", |one: Json| {
        let bots: Vec<String> = get(&one, "bots");
        json(&said::quiet_bots_line(&bots, get(&one, "others")))
    });
    holds("outsiders", |count: usize| {
        json(&said::outsiders_line(count))
    });
    holds("signed", |one: Json| {
        let by: Option<String> = get(&one, "by");
        let automation: Option<String> = get(&one, "automation");
        let body: String = get(&one, "body");
        json(&said::signed(&body, by.as_deref(), automation.as_deref()))
    });
    holds("unsigned", |body: String| {
        fields! { "from" => said::from_althar(&body), "said" => said::unsigned(&body) }
    });
    holds("files", |paths: Vec<String>| {
        fields! { "eight" => said::files_line(&paths, 8), "two" => said::files_line(&paths, 2) }
    });
    assert_eq!(json(&said::ANSWER_HINT), case("hint").1);
    let trusted = ["CodeRabbitAI[bot]".to_owned(), "ada ".to_owned()];
    holds("bots", |login: String| {
        fields! { "name" => reviewer_bot(&login), "trusted" => trusts(&trusted, &login) }
    });
    assert_eq!(json(&known_agents().collect::<Vec<_>>()), case("agents").1);
}

fn test_said(test: &FailedTest) -> Json {
    fields! { "title" => test.title.as_str(), "path" => test.path.as_deref(), "said" => test.said.as_deref() }
}

#[test]
fn the_tests_a_build_failed_are_read_from_its_logs_and_annotations() {
    holds("tests in a log", |log: String| json(&tests_in_log(&log)));
    holds("tests annotated", |all: Vec<Annotation>| {
        Json::List(tests_annotated(&all).iter().map(test_said).collect())
    });
    holds("shown", |title: String| json(&shown_test(&title)));
    holds("compared", |two: Vec<Json>| {
        let test = |at: usize| FailedTest {
            title: get(&two[at], "title"),
            path: get(&two[at], "path"),
            said: get(&two[at], "said"),
        };
        json(&match compare_tests(&test(0), &test(1)) {
            Compared::Same => "same",
            Compared::Maybe => "maybe",
            Compared::Different => "different",
        })
    });
}

fn repository() -> Repository {
    let path = vec!["team".to_owned(), "repo".to_owned()];
    Repository {
        id: "1".to_owned(),
        path,
        default_branch: "trunk".to_owned(),
        web_url: "https://github.test/team/repo".to_owned(),
        can_push: true,
        merges: Vec::new(),
        parent: None,
    }
}

/// A detail as the TypeScript has it: with every part that says something, whichever leaves out what doesn't.
#[track_caller]
fn same_detail(name: &str, mine: &QueueDetail, theirs: &Json) {
    let said = |detail: &Json| match detail {
        Json::Fields(fields) => {
            let empty = [Json::List(Vec::new()), Json::Null, Json::Bool(false)];
            let kept = fields.iter().filter(|(_, value)| !empty.contains(value));
            Json::Fields(kept.cloned().collect())
        }
        other => other.clone(),
    };
    same(name, &said(&json(mine)), &said(theirs));
}

#[tokio::test]
async fn what_a_queues_build_failed_is_read_and_compared_with_the_default_branch() {
    let builds = vectors("codeHosts.json").into_iter();
    let mut read = 0;
    for case in builds.filter(|case| case.name.starts_with("build: ")) {
        let host = scripted::Scripted::new(get::<Told>(&case.input, "told"));
        let build = Build {
            sha: Some("build"),
            unread: None,
            unconfirmed: get(&case.input, "unconfirmed"),
        };
        let detail = queue_detail_of(&host, &repository(), build).await;
        same_detail(&case.name, &detail, case.output.get("read").unwrap());
        // A log is read once, whether for its tests or to give it.
        let mut logs = host.logs();
        let mut theirs: Vec<String> = get(&case.output, "logs");
        logs.sort();
        theirs.sort();
        assert_eq!(logs, theirs, "{}", case.name);
        read += 1;
    }
    assert!(read > 10);
    let (input, output) = case("build unnamed");
    let host = scripted::Scripted::new(Told::default());
    let unread: Vec<Option<String>> = read_as(&input);
    for (unread, theirs) in unread.iter().zip(list(Some(&output))) {
        let build = Build {
            unread: unread.as_deref(),
            ..Build::default()
        };
        let detail = queue_detail_of(&host, &repository(), build).await;
        same_detail("build unnamed", &detail, theirs);
    }
}

fn log_said(read: &LogRead) -> Json {
    fields! {
        "name" => read.name.as_str(),
        "url" => read.url.as_deref(),
        "log" => read.log.as_deref(),
        "missing" => read.missing.as_deref(),
        "report" => read.report.as_deref(),
        "kept" => read.kept,
        "passing" => read.passing,
    }
}

#[tokio::test]
async fn a_log_that_cant_be_read_says_why() {
    holds("unread", |why: scripted::Failure| {
        let failed: ConnectorFailed = failed(&why);
        json(&why_unread("GitHub", &failed))
    });
    holds("more jobs", |more: usize| json(&unread_jobs(more)));
    let (input, output) = case("logs");
    let logs: Vec<scripted::Says> = read_as(&input);
    for (at, (says, theirs)) in logs.into_iter().zip(list(Some(&output))).enumerate() {
        let host = scripted::Scripted::saying("test", says);
        let check = Check {
            id: "test".to_owned(),
            name: "test".to_owned(),
            state: althar_connectors::model::CheckState::Failed,
            url: (at % 2 == 0).then(|| "https://ci.test/test".to_owned()),
            workflow: None,
            started_at: None,
            completed_at: None,
            summary: None,
        };
        let read = read_log(&host, &repository(), &check, false).await;
        let mine = fields! { "read" => log_said(&read), "lead" => log_for_lead(&read) };
        same(&format!("logs: {at}"), &mine, theirs);
    }
}
