//! The code a lead names, on a task's screen, and the conversation's workbench (`shared/code/code.test.tsx`): what each
//! name names, found where the agent works, the file beside the thread read as it is now or as it was when said, what the
//! task changed in it, and the person's editor. What only the page did (the chips, ⌥↓ and ⌥↑ through them, the panel's
//! drawing, the lead's document with its Back) is the views'.

mod code_fixtures;
mod support;

use std::rc::Rc;

use althar_contract::{CodeFile, CodeFound, CodePlace, ErrorCode, ErrorCodeNotFound};
use althar_window::model;
use althar_window::model::{Scope, moved};
use althar_window::shared::code::bench::{BENCH, BenchWidth, PAGE_BENCH};
use althar_window::shared::code::code_host::{
    CodeHost, CodeMode, CodeOpen, CodeReading, first_mode, mark_of, where_of,
};
use althar_window::shared::code::file_picture::{FilePicture, Pictured};
use althar_window::shared::code::finds::CodeAsks;
use althar_window::state::Saved;
use jiff::Timestamp;
use serde_json::{Value, json};

use code_fixtures::{Choice, found, retry, task_place};
use support::{Opened, opened};

fn editors(opened: &Opened, list: Value) {
    opened
        .calls
        .answer("ListEditors", move |_| Ok(list.clone()));
}

fn host(opened: &Opened, choice: &Rc<Choice>, thread: &str) -> CodeHost {
    CodeHost::new(
        opened.workspace.clone(),
        None,
        choice.clone(),
        thread,
        false,
        &opened.scope,
    )
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn reading() -> impl Fn(&Value) -> Result<Value, althar_client::Failed> {
    |payload| {
        Ok(json!({
            "path": payload["path"], "text": "export function retry() {\n  return 3\n}\n",
            "from": 1, "total": 3, "cut": false,
        }))
    }
}

#[test]
fn what_messages_name_is_asked_before_their_thread_shows_in_one_question_and_not_again_as_it_does()
{
    let opened = opened();
    opened.calls.answer("FindCode", |payload| {
        let asked = payload["messages"].as_array().unwrap().len();
        let messages = vec![json!({ "found": [retry()] }); asked];
        Ok(json!({ "place": task_place(), "messages": messages }))
    });
    let named = names(&["src/retry.ts:2"]);
    let asks = CodeAsks::new(
        opened.workspace.calls(),
        opened.workspace.reads(),
        opened.workspace.runtime(),
    );
    asks.ahead(
        "th1",
        &[(Some("i1".into()), named.clone()), (None, named.clone())],
    );
    opened.runtime.run();
    let host = host(&opened, &Rc::new(Choice::default()), "th1");
    for item in [Some("i1"), None] {
        let said = host.use_found(item, &named);
        let found = said.data().expect("found by then");
        assert!(found.contains_key("src/retry.ts:2"));
    }
    opened.runtime.run();
    let made = opened.calls.made_of("FindCode");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["messages"].as_array().unwrap().len(), 2);
}

#[test]
fn opens_a_file_a_message_names_beside_the_thread_at_its_lines_and_in_the_editor_from_there() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    let (retry_found, runs) = (retry(), {
        let mut runs = retry();
        runs["name"] = json!("Runs.ts");
        runs["path"] = json!("src/runs/Runs.ts");
        runs["byName"] = json!(true);
        runs["changed"] = json!(null);
        runs
    });
    let all = [retry_found.clone(), runs];
    opened.calls.answer("FindCode", move |payload| {
        let messages: Vec<Value> = payload["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| {
                let asked = message["names"].as_array().unwrap();
                json!({ "found": all.iter().filter(|one| asked.contains(&one["name"])).collect::<Vec<_>>() })
            })
            .collect();
        Ok(json!({ "place": task_place(), "messages": messages }))
    });
    opened.calls.answer("ReadCode", reading());
    opened.calls.answer("GetFileDiff", |payload| {
        Ok(json!({
            "file": { "path": payload["path"], "from": null, "status": "modified", "add": 3, "del": 0, "binary": false, "uncommitted": false },
            "lines": [], "truncated": false, "whole": true,
        }))
    });
    opened.calls.accept("OpenCode");
    editors(&opened, json!([{ "id": "zed", "name": "Zed" }]));
    let host = host(&opened, &choice, "th1");

    // Each message asks once, by the item it is, for its names that may be code.
    let names = names(&["src/retry.ts:2", "Runs.ts"]);
    let said = host.use_found(Some("i1"), &names);
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("FindCode"),
        [
            json!({ "threadId": "th1", "messages": [{ "itemId": "i1", "names": ["src/retry.ts:2", "Runs.ts"] }] })
        ]
    );
    let chips = said.data().expect("what the names name");
    let named = chips.get("src/retry.ts:2").unwrap().clone();

    // A press on the name: the panel, read at its lines, with the branch it was read from.
    let panel = host.panel(
        CodeOpen {
            found: named.clone(),
            on_top: false,
        },
        Some("t1"),
        choice.clone(),
        None,
    );
    opened.runtime.run();
    let CodeReading::Text(text) = panel.read() else {
        panic!("its lines");
    };
    assert!(text.text.contains("return 3"));
    assert_eq!(
        opened.calls.made_of("ReadCode"),
        [json!({ "threadId": "th1", "path": "src/retry.ts", "line": 2 })]
    );
    assert_eq!(
        panel.where_from(Timestamp::now()).unwrap().branch,
        "althar/add-a-retry"
    );

    // And in the editor, from there.
    panel.editors().open("zed", &named);
    opened.runtime.run();
    let opens = opened.calls.made_of("OpenCode");
    assert_eq!(opens.len(), 1);
    assert_eq!(
        (
            &opens[0]["threadId"],
            &opens[0]["editor"],
            &opens[0]["path"],
            &opens[0]["line"]
        ),
        (
            &json!("th1"),
            &json!("zed"),
            &json!("src/retry.ts"),
            &json!(2)
        )
    );

    // What the task changed in it, from git.
    panel.choose_mode(CodeMode::Change);
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("GetFileDiff"),
        [json!({ "taskId": "t1", "path": "src/retry.ts" })]
    );
    assert!(panel.change().is_some());
}

#[test]
fn opens_and_steps_to_the_same_name_in_two_messages_where_each_names_another_file() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    let (desktop, kit) = (
        json!({ "kind": "file", "name": "model.ts", "path": "apps/desktop/src/model.ts", "byName": true, "bytes": 40, "lines": 3, "content": "text", "changed": null, "since": null }),
        json!({ "kind": "file", "name": "model.ts", "path": "packages/ui/src/model.ts", "byName": true, "bytes": 40, "lines": 3, "content": "text", "changed": null, "since": null }),
    );
    let (for_first, for_second) = (desktop.clone(), kit.clone());
    // Each message's folder tells its model.ts apart.
    opened.calls.answer("FindCode", move |payload| {
        let messages: Vec<Value> = payload["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| json!({ "found": [if message["itemId"] == "first" { for_first.clone() } else { for_second.clone() }] }))
            .collect();
        Ok(json!({ "place": task_place(), "messages": messages }))
    });
    let host = host(&opened, &choice, "th1");
    let model = names(&["model.ts"]);
    let first = host.use_found(Some("first"), &model);
    let second = host.use_found(Some("second"), &model);
    opened.runtime.run();
    // The messages that ask in the same moment go to the runtime as one question.
    assert_eq!(opened.calls.made_of("FindCode").len(), 1);
    let path_of = |found: &CodeFound| match found {
        CodeFound::CodeFile(file) => file.path.clone(),
        _ => String::new(),
    };
    assert_eq!(
        path_of(first.data().unwrap().get("model.ts").unwrap()),
        "apps/desktop/src/model.ts"
    );
    assert_eq!(
        path_of(second.data().unwrap().get("model.ts").unwrap()),
        "packages/ui/src/model.ts"
    );
    // Each is a reference of its own.
    assert_ne!(
        althar_window::shared::code::code_host::code_key(
            first.data().unwrap().get("model.ts").unwrap()
        ),
        althar_window::shared::code::code_host::code_key(
            second.data().unwrap().get("model.ts").unwrap()
        ),
    );
}

#[test]
fn opens_a_markdown_file_as_a_page_what_the_task_changed_marked_and_its_picture_read_from_the_tasks_folder_m_shows_its_source()
 {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    let readme = found(json!({
        "kind": "file", "name": "README.md", "path": "README.md", "byName": false, "bytes": 60, "lines": 5,
        "content": "text", "changed": { "add": 1, "del": 1 }, "since": null,
    }));
    opened.calls.answer("ReadCode", |payload| {
        Ok(if payload["image"] == json!(true) {
            json!({ "path": payload["path"], "text": "", "from": 1, "total": 0, "cut": false, "image": { "type": "image/png", "data": "iVBORw0KGgo=" } })
        } else {
            json!({ "path": payload["path"], "text": "# Retries\n\nTried **3** times.\n\n![flow](docs/flow.png)\n", "from": 1, "total": 5, "cut": false })
        })
    });
    opened.calls.answer("GetFileDiff", |payload| {
        Ok(json!({
            "file": { "path": payload["path"], "from": null, "status": "modified", "add": 1, "del": 1, "binary": false, "uncommitted": false },
            "lines": [
                { "kind": "hunk", "text": "@@ -1,5 +1,5 @@" },
                { "kind": "context", "old": 1, "new": 1, "text": "# Retries" },
                { "kind": "removed", "old": 3, "text": "Tried 2 times." },
                { "kind": "added", "new": 3, "text": "Tried **3** times." },
            ],
            "truncated": false, "whole": true,
        }))
    });
    let host = host(&opened, &choice, "th1");
    let panel = host.panel(
        CodeOpen {
            found: readme,
            on_top: false,
        },
        Some("t1"),
        choice.clone(),
        None,
    );
    opened.runtime.run();
    // A page, with what the task changed marked.
    assert_eq!(panel.mode(), CodeMode::Change);
    assert!(matches!(panel.read(), CodeReading::Text(_)));
    let change = panel.change().expect("what the task changed");
    assert!(change.whole);
    assert_eq!(change.before.as_deref(), Some("README.md"));
    assert_eq!(change.lines.len(), 4);
    assert_eq!(
        opened.calls.made_of("GetFileDiff"),
        [json!({ "taskId": "t1", "path": "README.md" })]
    );
    // Its picture is the task's own file, drawn where it was read.
    let picture = FilePicture::new(
        &opened.workspace,
        &opened.scope,
        "th1",
        "docs/flow.png",
        "flow",
        None,
        None,
    );
    opened.runtime.run();
    assert_eq!(
        picture.shown(),
        Pictured::Image {
            src: "data:image/png;base64,iVBORw0KGgo=".into(),
            alt: "flow".into(),
            title: None,
            width: None
        }
    );
    assert!(
        opened
            .calls
            .made_of("ReadCode")
            .contains(&json!({ "threadId": "th1", "path": "docs/flow.png", "image": true }))
    );
    // Source is what the task changed, as a diff.
    panel.choose_mode(CodeMode::Source);
    opened.runtime.run();
    assert_eq!(panel.mode(), CodeMode::Source);
    assert!(panel.change().is_some());
    // And on to the page as it is, nothing marked: what the task changed isn't read for it.
    panel.choose_mode(CodeMode::Rendered);
    opened.runtime.run();
    assert_eq!(panel.mode(), CodeMode::Rendered);
    assert!(panel.change().is_none());
}

#[test]
fn shows_a_changed_markdown_file_as_it_is_where_what_the_task_changed_cant_be_read_its_lines_read_though_nothing_had_them()
 {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    let notes = found(json!({
        "kind": "file", "name": "NOTES.md", "path": "NOTES.md", "byName": false, "bytes": 20, "lines": 2,
        "content": "text", "changed": { "add": 1, "del": 0 }, "since": null,
    }));
    opened.calls.answer("ReadCode", |payload| {
        Ok(json!({ "path": payload["path"], "text": "# Notes\n\nStill here.\n", "from": 1, "total": 3, "cut": false }))
    });
    opened.calls.refuse(
        "GetFileDiff",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let host = host(&opened, &choice, "th1");
    let panel = host.panel(
        CodeOpen {
            found: notes,
            on_top: false,
        },
        Some("t1"),
        choice,
        None,
    );
    opened.runtime.run();
    assert_eq!(panel.mode(), CodeMode::Change);
    assert!(matches!(panel.read(), CodeReading::Text(_)));
    assert!(!opened.calls.made_of("GetFileDiff").is_empty());
    assert!(panel.change().is_none());
    assert_eq!(
        opened.calls.made_of("ReadCode"),
        [json!({ "threadId": "th1", "path": "NOTES.md" })]
    );
}

#[test]
fn command_press_on_a_name_opens_it_in_the_editor_without_opening_it_beside() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    editors(&opened, json!([{ "id": "zed", "name": "Zed" }]));
    opened.calls.accept("OpenCode");
    let host = host(&opened, &choice, "th1");
    opened.runtime.run();
    let main = host
        .editors()
        .list()
        .main()
        .expect("the editor files open in");
    host.editors().open(&main.id, &found(retry()));
    opened.runtime.run();
    let opens = opened.calls.made_of("OpenCode");
    assert_eq!(opens.len(), 1);
    assert_eq!(
        (
            &opens[0]["threadId"],
            &opens[0]["editor"],
            &opens[0]["path"],
            &opens[0]["line"]
        ),
        (
            &json!("th1"),
            &json!("zed"),
            &json!("src/retry.ts"),
            &json!(2)
        )
    );
}

#[test]
fn is_dragged_wider_by_its_edge_and_keeps_the_width() {
    let opened = opened();
    let saved = Saved::in_memory();
    let bench = BenchWidth::new(saved.clone(), BENCH, 1_200.0, &opened.scope);
    let was = bench.width(None);
    assert_eq!(was, 400.0, "a third of the window, between 400 and 520");
    let (all, told) = (model::moved(), opened.told.get());
    bench.set(was + 8.0);
    assert!(opened.told.get() > told, "its screen is told");
    assert_eq!(
        model::moved(),
        all,
        "and nothing else, for each step of the drag"
    );
    bench.keep(was + 16.0);
    assert_eq!(bench.width(None), was + 16.0);
    assert_eq!(saved.get("althar.bench"), Some((was + 16.0).to_string()));
    // Kept across launches, and never past what leaves the conversation its measure.
    let again = BenchWidth::new(saved.clone(), BENCH, 1_200.0, &opened.scope);
    assert_eq!(again.width(None), 416.0);
    again.resized(700.0);
    assert_eq!(again.width(None), 360.0);
    // Put back by a double click.
    bench.reset();
    assert_eq!(saved.get("althar.bench"), None);
    assert_eq!(bench.width(None), 400.0);
}

#[test]
fn starts_as_wide_as_the_window_it_is_first_drawn_in_says_and_stays_as_that_is_sized() {
    let opened = opened();
    let saved = Saved::in_memory();
    let bench = BenchWidth::unmeasured(saved.clone(), BENCH, &opened.scope);
    bench.resized(1_440.0);
    assert_eq!(bench.width(None), 480.0);
    bench.resized(1_800.0);
    assert_eq!(bench.width(None), 480.0);
    // One the person dragged is as they left it.
    bench.keep(444.0);
    let again = BenchWidth::unmeasured(saved, BENCH, &opened.scope);
    again.resized(1_440.0);
    assert_eq!(again.width(None), 444.0);
}

#[test]
fn reads_it_around_the_line_as_it_is_now_and_as_it_was_when_said_around_the_line_it_named() {
    let opened = opened();
    let choice = Rc::new(Choice::default());
    let moved = found(json!({
        "kind": "file", "name": "src/runs/Runs.ts:10000", "path": "src/runs/Runs.ts", "line": 10000, "byName": false,
        "bytes": 40, "lines": 12000, "content": "text", "changed": null,
        "since": { "commit": "abc1234", "said": "2026-10-18T16:40:00.000Z", "now": { "line": 11000 } },
    }));
    opened.calls.answer("ReadCode", |payload| {
        Ok(json!({ "path": payload["path"], "text": "// a line\n", "from": 10990, "total": 12000, "cut": true }))
    });
    let host = host(&opened, &choice, "th1");
    // The coordinator's has no task.
    let panel = host.panel(
        CodeOpen {
            found: moved,
            on_top: false,
        },
        None,
        choice,
        None,
    );
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("ReadCode"),
        [json!({ "threadId": "th1", "path": "src/runs/Runs.ts", "line": 11000 })]
    );
    panel.choose_mode(CodeMode::Then);
    opened.runtime.run();
    assert!(opened.calls.made_of("ReadCode").contains(&json!({
        "threadId": "th1", "path": "src/runs/Runs.ts", "commit": "abc1234", "line": 10000
    })));
}

#[test]
fn says_the_branch_of_the_repository_its_path_is_in_and_when_it_was_said() {
    let place: CodePlace = serde_json::from_value(json!({
        "kind": "default",
        "repositories": [
            { "slug": "api", "name": "API", "branch": "main" },
            { "slug": "web", "name": "Web", "branch": "trunk" },
        ],
    }))
    .unwrap();
    let now = Timestamp::now();
    let said = (now - jiff::SignedDuration::from_secs(2 * 3600)).to_string();
    let mut web = retry();
    web["path"] = json!("web/src/a.ts");
    web["since"] = json!({ "commit": "abc1234", "said": said, "now": { "line": 4 } });
    let there = where_of(Some(&place), &found(web), now).unwrap();
    assert_eq!(there.kind, althar_contract::CodePlaceKind::Default);
    assert_eq!(there.branch, "trunk");
    assert_eq!(there.said.as_deref(), Some("2h ago"));
    assert_eq!(where_of(None, &found(retry()), now), None);
}

/// The lines a message named: followed to where they are now, and where they were rewritten since, shown as they were.
#[test]
fn opens_lines_rewritten_since_as_they_were_when_said() {
    let since = |now: Value| {
        let mut file = retry();
        file["line"] = json!(2);
        file["since"] = json!({ "commit": "abc1234", "said": "2026-10-18T16:40:00.000Z" });
        if now != json!("nothing said") {
            file["since"]["now"] = now;
        }
        match found(file) {
            CodeFound::CodeFile(file) => file,
            other => panic!("{other:?}"),
        }
    };
    let opens = |file: &CodeFile| first_mode(&CodeFound::CodeFile(file.clone()));
    let rewritten = since(Value::Null);
    assert_eq!(opens(&rewritten), CodeMode::Then);
    assert_eq!(mark_of(&rewritten, CodeMode::Then), Some((2, 2)));
    assert_eq!(mark_of(&rewritten, CodeMode::Now), None);
    let moved = since(json!({ "line": 3 }));
    assert_eq!(opens(&moved), CodeMode::Now);
    assert_eq!(mark_of(&moved, CodeMode::Now), Some((3, 3)));
    let still = since(json!("nothing said"));
    assert_eq!(opens(&still), CodeMode::Now);
    assert_eq!(mark_of(&still, CodeMode::Now), Some((2, 2)));
}

/// Said by the screen that draws it, just before it reads it: a view told as well would be drawn again for nothing, and every
/// other with it.
#[test]
fn a_benchs_window_is_said_to_no_view() {
    let opened = opened();
    let (scope, told) = Scope::counted(opened.runtime.runtime());
    let bench = BenchWidth::unmeasured(Saved::in_memory(), BENCH, &scope);
    let before = moved();
    bench.resized(1_440.0);
    bench.resized(900.0);
    assert_eq!(bench.max(None), 480.0);
    assert_eq!((told.get(), moved()), (0, before));
}

/// Nothing kept, a panel starts by the window it is first drawn in, and stays as the window is made wider.
#[test]
fn a_bench_starts_by_the_window_it_is_first_drawn_in() {
    let opened = opened();
    let bench = BenchWidth::unmeasured(Saved::in_memory(), PAGE_BENCH, &opened.scope);
    bench.resized(1_440.0);
    assert_eq!(bench.width(None), 720.0);
    bench.resized(1_800.0);
    assert_eq!(bench.width(None), 720.0);

    let kept = Saved::in_memory();
    kept.set("althar.bench.page", "500".to_owned());
    let bench = BenchWidth::unmeasured(kept, PAGE_BENCH, &opened.scope);
    bench.resized(1_440.0);
    assert_eq!(bench.width(None), 500.0);
}
