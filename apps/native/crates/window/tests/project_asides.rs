//! Asides (docs/decisions/tasks.md, "Asides"; `tests/renderer/features/project/asides.test.ts`): the pills' asides, those
//! left a week apart, and what a new one is titled and opens with. The cases that run the hooks (`useAsideMoves`,
//! `useAsides`: `moves on asides`, `an aside's first words`) are the view model's.

mod board_fixtures;

use std::sync::Arc;

use althar_contract::{SearchDocument, ThreadItem};
use althar_window::features::board::lanes::Task;
use althar_window::features::project::asides::{
    Aside, AsideOpen, COORDINATOR, Keep, aside_words, asides_of, glimpse_of, left_scratch, note_of,
    passages_of, with_open_aside,
};
use althar_window::shared::tasks::aside_title;
use board_fixtures::{decoded, over, task};
use jiff::Timestamp;
use serde_json::{Value, json};

/// An aside on the board, as much of one as the pills read.
fn board_task(one: Value) -> Task {
    let id = one["taskId"].as_str().unwrap_or_default().to_owned();
    Arc::new(task(over(
        json!({
            "threadId": format!("th-{id}"), "phase": "ready", "scratch": true,
            "createdAt": "2026-11-11T11:00:00.000Z",
        }),
        one,
    )))
}

fn now() -> i64 {
    "2026-11-11T12:00:00Z"
        .parse::<Timestamp>()
        .map_or(0, |time| time.as_millisecond())
}

fn ago(days: i64) -> String {
    Timestamp::from_millisecond(now() - days * 24 * 60 * 60 * 1000)
        .map_or_else(|_| String::new(), |time| time.to_string())
}

fn aside(id: &str, title: &str) -> Aside {
    Aside {
        id: id.to_owned(),
        title: title.to_owned(),
        ..Aside::default()
    }
}

fn ids(asides: &[Aside]) -> Vec<&str> {
    asides.iter().map(|one| one.id.as_str()).collect()
}

#[test]
fn keeps_the_latest_apart_from_those_left_a_week_by_their_latest_exchange_or_else_when_they_began()
{
    let found = asides_of(
        &[
            board_task(json!({
                "taskId": "a1", "title": "Why does the retry back off twice?", "phase": "running",
                "latest": { "at": ago(0), "by": "lead", "said": "In two places." },
            })),
            board_task(
                json!({ "taskId": "a2", "title": "Name for the export", "createdAt": ago(2) }),
            ),
            board_task(json!({
                "taskId": "a3", "title": "Is the webhook checked twice?",
                "latest": { "at": ago(9), "by": "person", "said": "Thanks." },
            })),
        ],
        now(),
        &Keep::default(),
    );
    assert_eq!(
        found.recent,
        [
            Aside {
                said: Some("In two places.".to_owned()),
                running: true,
                ..aside("a1", "Why does the retry back off twice?")
            },
            aside("a2", "Name for the export"),
        ]
    );
    assert_eq!(
        found.older,
        [Aside {
            said: Some("Thanks.".to_owned()),
            ..aside("a3", "Is the webhook checked twice?")
        }]
    );
}

#[test]
fn titles_a_new_one_by_its_first_line_cut_at_a_word_and_opens_it_with_what_it_quotes_above_the_persons_words()
 {
    assert_eq!(
        aside_title("Which file holds the retry?\nAnd why twice?"),
        "Which file holds the retry?"
    );
    // As long as a task's title may be, so naming it from its first words is never refused.
    let long = aside_title(&format!("{}end", "word ".repeat(30)));
    assert!(long.encode_utf16().count() <= 60);
    assert!(long.ends_with("word…"));
    assert_eq!(
        aside_words(
            "Which is safe to drop?",
            Some("It backs off in two places.\nThe client waits.")
        ),
        "> It backs off in two places.\n> The client waits.\n\nWhich is safe to drop?"
    );
    // A blank line in what it quotes stays in the quote, as a composer's quote has it.
    assert_eq!(
        aside_words("Which?", Some("It backs off.\n\nThe client waits.")),
        "> It backs off.\n>\n> The client waits.\n\nWhich?"
    );
    assert_eq!(aside_words("Just this", None), "Just this");
}

#[test]
fn puts_a_new_one_first_by_the_id_it_keeps_before_the_board_has_it_and_after_and_shows_one_left_unsaid_only_while_open()
 {
    let asides = [
        board_task(json!({
            "taskId": "a1", "title": "Why does the retry back off twice?",
            "latest": { "at": ago(0), "by": "lead", "said": "Twice." },
        })),
        // Opened with +, nothing said in it yet: its lead waits for the person's words, and isn't at work.
        board_task(json!({ "taskId": "a2", "title": "", "phase": "running", "unsaid": true })),
    ];
    let keep = |open: &'static str, first: &'static str| Keep {
        open: Some(open),
        first: Some(first),
        title: None,
    };
    // Not open, it takes no pill; + opens it again.
    assert_eq!(
        ids(&asides_of(&asides, now(), &Keep::default()).recent),
        ["a1"]
    );
    // Open, its one pill comes first, as it did before the board had it, untitled and not at work.
    assert_eq!(
        asides_of(&asides, now(), &keep("a2", "a2")).recent,
        [
            aside("a2", ""),
            Aside {
                said: Some("Twice.".to_owned()),
                ..aside("a1", "Why does the retry back off twice?")
            },
        ]
    );
    assert_eq!(
        ids(&asides_of(&asides[..1], now(), &keep("a9", "a9")).recent),
        ["a9", "a1"]
    );
    // Its first words sent, a board read from before them still says it is unsaid: it keeps its pill, and its place.
    assert_eq!(
        ids(&asides_of(&asides, now(), &keep("a2", "a2")).recent),
        ["a2", "a1"]
    );
    assert_eq!(
        ids(&asides_of(&asides, now(), &keep("a1", "a2")).recent),
        ["a2", "a1"]
    );
}

#[test]
fn keeps_the_title_it_is_given_for_the_one_just_started() {
    let asides = [board_task(json!({ "taskId": "a1", "title": "Hi" }))];
    let found = asides_of(
        &asides,
        now(),
        &Keep {
            open: Some("a1"),
            first: Some("a1"),
            title: Some("Which file?"),
        },
    );
    assert_eq!(found.recent, [aside("a1", "Which file?")]);
}

#[test]
fn shows_the_open_one_that_waits_on_the_person_over_scratch() {
    let waiting = board_task(json!({ "taskId": "a3", "title": "Waits", "phase": "ready" }));
    let scratch = [board_task(json!({ "taskId": "a1", "title": "On scratch" }))];
    let tasks = [scratch[0].clone(), waiting.clone()];
    let open = AsideOpen::Aside {
        task_id: "a3".to_owned(),
        thread_id: "th-a3".to_owned(),
    };
    let ids_of = |tasks: &[Task]| {
        tasks
            .iter()
            .map(|one| one.task_id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids_of(&with_open_aside(&scratch, &open, &tasks)),
        ["a3", "a1"]
    );
    assert_eq!(
        ids_of(&with_open_aside(&scratch, &COORDINATOR, &tasks)),
        ["a1"]
    );
}

#[test]
fn lists_what_was_said_latest_first_by_the_asides_id() {
    let said = |id: &str,
                task: Option<&str>,
                project: &str,
                at: &str,
                title: &str,
                body: &str|
     -> SearchDocument {
        decoded(json!({
            "body": body, "changedAt": at, "id": id, "itemId": null, "kind": "said", "projectId": project,
            "ref": id, "state": "", "taskId": task, "threadId": null, "title": title, "url": null,
        }))
    };
    let documents = [
        said(
            "d1",
            Some("a1"),
            "p1",
            "2026-11-01T00:00:00Z",
            "First",
            "  ",
        ),
        said("d2", None, "p1", "2026-11-03T00:00:00Z", "", "Coordinator"),
        said(
            "d3",
            Some("a1"),
            "p1",
            "2026-11-02T00:00:00Z",
            "Second",
            "Body",
        ),
        said(
            "d4",
            Some("a9"),
            "p2",
            "2026-11-04T00:00:00Z",
            "Other",
            "project",
        ),
    ];
    let found = passages_of(&documents, Some("p1"));
    assert_eq!(
        found.keys().cloned().collect::<Vec<_>>(),
        [None, Some("a1".to_owned())]
    );
    assert_eq!(found[&None], ["Coordinator"]);
    assert_eq!(found[&Some("a1".to_owned())], ["Second", "Body", "First"]);
    assert!(passages_of(&documents, None).is_empty());
}

#[test]
fn reads_a_quote_as_its_few_lines_over_the_composer_do() {
    assert_eq!(
        glimpse_of("> It backs off.\n> ```ts\n> `retry()` twice\n> ```\n>> deep"),
        "It backs off.\nts\nretry() twice\n\ndeep"
    );
}

#[test]
fn a_cleared_aside_has_left_scratch_where_the_workspace_says_so() {
    let card = |task: Value| {
        althar_store::wire::KeptObject::from_json(json!({
            "kind": "card", "id": "a1", "at": 1, "calls": [], "onHome": false, "projectId": "p1",
            "settled": false, "task": task, "turnsAt": null,
        }))
        .unwrap_or_else(|error| panic!("a card: {error}"))
    };
    let on_scratch = |phase: &str, state: &str| {
        card(over(
            board_fixtures::task_json(json!({ "scratch": true })),
            json!({ "phase": phase, "state": state }),
        ))
    };
    assert!(!left_scratch(&on_scratch("running", "working")));
    assert!(left_scratch(&on_scratch("settled", "working")));
    assert!(left_scratch(&on_scratch("ready", "open")));
    assert!(left_scratch(&card(Value::Null)));
}

/// What an aside asks itself (computer use) shows where it is open, so the window stays there, and goes to the thread
/// from anywhere else (`asked.ts`).
#[test]
fn an_open_aside_is_on_its_own_thread_alone() {
    let open = AsideOpen::Aside {
        task_id: "tsk_1".into(),
        thread_id: "thr_1".into(),
    };
    assert!(open.is_on("thr_1"));
    assert!(!open.is_on("thr_2"));
    assert!(!COORDINATOR.is_on("thr_1"));
    let new = |thread_id: Option<&str>| AsideOpen::New {
        task_id: "tsk_1".into(),
        thread_id: thread_id.map(str::to_owned),
        quote: None,
    };
    assert!(new(Some("thr_1")).is_on("thr_1"));
    assert!(!new(None).is_on("thr_1"));
}

/// Beside its move to the board, when it was first asked: one brought in from another agent has no start of its own, and
/// says when its first message was sent.
#[test]
fn an_aside_says_when_it_was_first_asked_by_its_first_message_or_its_start() {
    let said = |text: &str| -> Vec<ThreadItem> {
        vec![decoded(json!({
            "id": "m1", "kind": "user_message", "sequence": 1, "agentId": null,
            "createdAt": "2026-11-11T11:00:00.000Z",
            "content": { "text": text, "links": [], "pictures": [], "files": [] },
        }))]
    };
    let at = "2026-11-11T12:00:00Z".parse::<Timestamp>().unwrap();
    let asked = Some("Asked 1h ago".to_owned());
    assert_eq!(note_of(None, None, &said("Why is it flaky?"), at), asked);
    let started = Some("2026-11-11T11:00:00.000Z");
    assert_eq!(note_of(Some("Why?"), started, &[], at), asked);
    assert_eq!(note_of(None, None, &[], at), None);
    let quotes = note_of(None, None, &said("> It backs off.\n\nWhy?"), at);
    assert!(quotes.is_some() && quotes != asked);
}
