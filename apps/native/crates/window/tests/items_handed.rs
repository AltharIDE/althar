//! `tests/renderer/shared/items/handed.test.ts`, ported.

mod thread_fixtures;

use std::collections::BTreeMap;

use althar_contract::{FileMention, Picture, ThreadItem};
use althar_window::shared::items::handed::{
    LINES_SHOWN, OutputSoFar, PartHanded, Ran, ShotStatus, VersionPart, bytes_text,
    document_versions, editor_path, handed_by, is_table, kind_of, lines_of, outputs_caught_up,
    ran_of, shown_path, whole_path, with_output,
};
use althar_window::shared::items::model::{id_of, tool_call};
use althar_window::shared::thread::model::{ToolKind, ToolState, target_of, tool_state_of};
use serde_json::{Value, json};
use thread_fixtures::*;

const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const WORKTREE: &str = "/w/kestrel";

fn pictures_of(value: &Value) -> Vec<Picture> {
    serde_json::from_value(value.clone()).unwrap()
}

fn files_of(value: &Value) -> Vec<FileMention> {
    serde_json::from_value(value.clone()).unwrap()
}

/// What each part of a turn hands back, as the thread makes its blocks of them (`partHanded` in `thread.ts`).
fn handed_of(thread: &[ThreadItem]) -> althar_window::shared::items::handed::Handed {
    let parts: Vec<PartHanded> = thread
        .iter()
        .filter_map(|item| match item {
            ThreadItem::AgentTextItem(said) => Some(PartHanded {
                id: said.id.clone(),
                pictures: said.content.pictures.clone(),
                files: said.content.files.clone(),
                ..Default::default()
            }),
            ThreadItem::ToolCallItem(call) => Some(PartHanded {
                id: call.id.clone(),
                pictures: call.content.pictures.clone(),
                files: call.content.files.clone(),
                undone: tool_state_of(&call.content.status, false, call.content.declined)
                    != ToolState::Done,
                target: Some(target_of(&call.content, Some(WORKTREE))),
            }),
            _ => None,
        })
        .collect();
    handed_by(&parts, Some(WORKTREE))
}

#[test]
fn what_a_turn_hands_back_gathers_its_pictures_once_each_in_order_at_their_smaller_and_full_size_named_by_what_made_them()
 {
    let handed = handed_of(&[
        tool(
            json!({ "title": "Read assets/logo.png", "locations": [{ "path": "/w/kestrel/assets/logo.png" }], "pictures": [picture(json!({}))] }),
        ),
        tool(json!({
            "title": "browser_take_screenshot", "toolKind": "other",
            "pictures": [picture(json!({})), picture(json!({ "digest": OTHER, "name": "after.png" }))],
        })),
        hands(
            "Before and after.",
            json!({ "pictures": [picture(json!({ "digest": null, "unkept": "too_large", "width": null, "height": null }))] }),
        ),
    ]);
    assert_eq!(handed.pictures.len(), 3);
    let first = &handed.pictures[0];
    assert_eq!(first.id, DIGEST);
    assert_eq!(first.name, "logo.png");
    assert_eq!(
        first.src.as_deref(),
        Some(format!("althar-picture://shot/{DIGEST}").as_str())
    );
    assert_eq!(
        first.thumb.as_deref(),
        Some(format!("althar-picture://shot/{DIGEST}?w=1120").as_str())
    );
    assert_eq!(first.meta.as_deref(), Some("1440 × 900 · 212 KB"));
    assert_eq!((first.width, first.height), (Some(1440.0), Some(900.0)));
    assert_eq!(
        (
            handed.pictures[1].id.as_str(),
            handed.pictures[1].name.as_str()
        ),
        (OTHER, "after.png")
    );
    // One that wasn't kept says why, and doesn't open.
    let unkept = &handed.pictures[2];
    assert!(unkept.id.contains(":0"));
    assert_eq!(unkept.name, "Image 3");
    assert_eq!(unkept.status, Some(ShotStatus::Failed));
    assert_eq!(unkept.meta.as_deref(), Some("Not kept: larger than 20 MB"));
    assert!(unkept.src.is_none() && unkept.thumb.is_none());
}

#[test]
fn what_a_turn_hands_back_cards_the_markdown_documents_it_wrote_or_pointed_at_and_other_files_it_pointed_at_but_not_files_written_in_passing()
 {
    let handed = handed_of(&[
        tool(json!({
            "title": "Write docs/plan.md", "toolKind": "edit",
            "files": [mention("/w/kestrel/docs/plan.md", "wrote", None), mention("/w/kestrel/src/new.ts", "wrote", None)],
        })),
        // A write that was declined wrote nothing.
        tool(json!({
            "title": "Write docs/denied.md", "toolKind": "edit", "declined": true, "status": "failed",
            "files": [mention("/w/kestrel/docs/denied.md", "wrote", None)],
        })),
        hands(
            "Here.",
            json!({ "files": [
                { "path": "file:///w/kestrel/report.csv", "how": "linked", "mediaType": "text/csv", "bytes": 48 * 1024, "title": null },
                mention("/w/kestrel/docs/plan.md", "linked", None),
                mention("/elsewhere/notes", "linked", None),
            ] }),
        ),
    ]);
    let documents: Vec<_> = handed
        .documents
        .iter()
        .map(|file| (file.shown.as_str(), file.kind.as_str()))
        .collect();
    assert_eq!(documents, [("docs/plan.md", "Markdown")]);
    let files: Vec<_> = handed
        .files
        .iter()
        .map(|file| {
            (
                file.shown.as_str(),
                file.kind.as_str(),
                file.size.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            ("report.csv", "CSV", Some("48 KB")),
            ("/elsewhere/notes", "File", None)
        ]
    );
}

#[test]
fn what_a_turn_hands_back_ignores_an_agents_own_markdown_outside_the_task_keeps_a_worktree_document_and_shows_one_it_pointed_at_there_as_a_plain_file()
 {
    let memory = "/Users/me/.claude/projects/-Users-me-app/memory/value-before-layout.md";
    let handed = handed_of(&[
        tool(json!({
            "title": "Write memory", "toolKind": "edit",
            "files": [mention(memory, "wrote", None), mention("/Users/me/.codex/memories/a.md", "wrote", None), mention("/w/kestrel/docs/plan.md", "wrote", None)],
        })),
        hands(
            "Notes are at the link.",
            json!({ "files": [mention(memory, "linked", None)] }),
        ),
    ]);
    assert_eq!(
        handed
            .documents
            .iter()
            .map(|file| file.shown.as_str())
            .collect::<Vec<_>>(),
        ["docs/plan.md"]
    );
    // Pointed at from outside: a plain file with no way to open it, never a document card that fails to read.
    assert_eq!(
        handed
            .files
            .iter()
            .map(|file| (file.shown.as_str(), file.local.clone()))
            .collect::<Vec<_>>(),
        [(memory, None)]
    );
    let part = PartHanded {
        id: "p".into(),
        files: files_of(&json!([mention(memory, "wrote", None)])),
        ..Default::default()
    };
    assert!(handed_by(&[part], Some(WORKTREE)).is_nothing());
}

#[test]
fn what_a_turn_hands_back_hands_back_nothing_for_a_turn_that_only_worked() {
    assert!(handed_of(&[tool(json!({})), says("Done.")]).is_nothing());
    assert!(handed_by(&[], None).is_nothing());
    // A part's own pictures read as the wire says them.
    assert_eq!(pictures_of(&json!([picture(json!({}))])).len(), 1);
}

fn running_tool() -> ThreadItem {
    tool(
        json!({ "title": "npm test", "toolKind": "execute", "status": "in_progress", "command": "npm test" }),
    )
}

#[test]
fn a_command_in_its_tool_call_streams_while_it_runs_says_how_much_it_printed_once_it_ended_and_is_nothing_for_a_call_that_isnt_one()
 {
    let running = running_tool();
    let call = tool_call(&running).unwrap();
    let state = tool_state_of(&call.status, true, false);
    assert_eq!(state, ToolState::Running);
    let streamed = OutputSoFar {
        text: " ✓ a\n ✓ b".into(),
        dropped: 3.0,
    };
    assert_eq!(
        ran_of(
            &call.tool_kind,
            call.output.as_ref(),
            state,
            Some(&streamed)
        ),
        Some(Ran::Running {
            text: " ✓ a\n ✓ b".into(),
            dropped: 3.0
        })
    );
    // Before its first line, the cursor waits.
    assert_eq!(
        ran_of(&call.tool_kind, call.output.as_ref(), state, None),
        Some(Ran::Running {
            text: String::new(),
            dropped: 0.0
        })
    );
    let ended = tool(json!({
        "title": "npm test", "toolKind": "execute", "status": "failed",
        "output": { "kept": true, "lines": 2, "bytes": 10, "dropped": 0, "error": null }, "exit": 1,
    }));
    let call = tool_call(&ended).unwrap();
    let state = tool_state_of(&call.status, false, false);
    assert_eq!(state, ToolState::Failed);
    match ran_of(&call.tool_kind, call.output.as_ref(), state, None) {
        Some(Ran::Ended { output }) => assert_eq!(output.lines.get(), 2.0),
        other => panic!("expected an ended command, got {other:?}"),
    }
    assert_eq!(call.exit.map(|exit| exit.get()), Some(1.0));
    // A read isn't a command; nor is a command from before output was kept, once it ended.
    assert_eq!(ran_of("read", None, ToolState::Running, None), None);
    assert_eq!(ran_of("execute", None, ToolState::Done, None), None);
    // Output heard for a call of another kind still streams.
    assert_eq!(
        ran_of(
            "other",
            None,
            ToolState::Running,
            Some(&OutputSoFar {
                text: "x".into(),
                dropped: 0.0
            })
        ),
        Some(Ran::Running {
            text: "x".into(),
            dropped: 0.0
        })
    );
}

#[test]
fn a_command_in_its_tool_call_shows_its_last_lines_those_before_them_a_click_away() {
    let many = (1..=30)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let output = format!("{many}\n");
    let (lines, earlier) = lines_of(&output);
    assert_eq!(lines.len(), LINES_SHOWN);
    assert_eq!(lines.last(), Some(&"line 30"));
    assert_eq!(earlier.len(), 30 - LINES_SHOWN);
    assert_eq!(lines_of("one"), (vec!["one"], vec![]));
    assert_eq!(lines_of(""), (vec![], vec![]));
}

#[test]
fn a_command_in_its_tool_call_keeps_a_commands_output_so_far_until_the_store_has_it_whole() {
    let running = tool(json!({ "toolKind": "execute", "status": "in_progress" }));
    let outputs: BTreeMap<String, OutputSoFar> =
        with_output(&BTreeMap::new(), id_of(&running), "a", 0.0);
    // Not changed: what was held is what comes back.
    assert!(matches!(
        outputs_caught_up(&outputs, std::slice::from_ref(&running)),
        std::borrow::Cow::Borrowed(_)
    ));
    let ended = with(
        &running,
        json!({ "content": { "status": "completed", "output": { "kept": true, "lines": 1, "bytes": 1, "dropped": 0, "error": null } } }),
    );
    assert_eq!(outputs_caught_up(&outputs, &[ended, says("x")]).len(), 0);
}

#[test]
fn files_as_people_read_them_names_paths_from_the_worktree_kinds_from_their_names_and_sizes_in_words()
 {
    assert_eq!(
        shown_path("/w/kestrel/docs/a.md", Some("/w/kestrel")),
        "docs/a.md"
    );
    assert_eq!(
        shown_path("file:///w/kestrel/docs/a%20b.md", Some("/w/kestrel")),
        "docs/a b.md"
    );
    assert_eq!(
        shown_path("/elsewhere/a.md", Some("/w/kestrel")),
        "/elsewhere/a.md"
    );
    assert_eq!(shown_path("docs/a.md", None), "docs/a.md");
    assert_eq!(
        ["a.md", "a.MDX", "a.parquet", "Makefile"].map(kind_of),
        ["Markdown", "MDX", "PARQUET", "File"]
    );
    assert_eq!(["a.csv", "a.TSV"].map(kind_of), ["CSV", "TSV"]);
    assert_eq!(
        ["a.csv", "b.TSV", "c.csv.md", "csv"].map(is_table),
        [true, true, false, false]
    );
    assert_eq!(
        [512.0, 2048.0, 3.5 * 1024.0 * 1024.0].map(bytes_text),
        ["512 B", "2 KB", "3.5 MB"]
    );
}

#[test]
fn files_as_people_read_them_knows_a_file_by_its_whole_path_wherever_it_was_named_from() {
    assert_eq!(
        whole_path("docs/a.md", Some("/w/kestrel")),
        "/w/kestrel/docs/a.md"
    );
    assert_eq!(
        whole_path("file:///t/web/a%20b.md", Some("/w/kestrel")),
        "/t/web/a b.md"
    );
    assert_eq!(whole_path("/t/web/c.md", None), "/t/web/c.md");
    assert_eq!(whole_path("docs/a.md", None), "docs/a.md");
}

#[test]
fn files_as_people_read_them_opens_a_file_in_the_editor_by_its_whole_path_only_inside_the_tasks_folder_where_its_worktrees_are()
 {
    assert_eq!(
        editor_path("docs/a.md", Some("/t/kestrel/task/api")).as_deref(),
        Some("/t/kestrel/task/api/docs/a.md")
    );
    // Another of the task's repositories is beside the first, in the same folder.
    assert_eq!(
        editor_path("/t/kestrel/task/web/b.md", Some("/t/kestrel/task/api")).as_deref(),
        Some("/t/kestrel/task/web/b.md")
    );
    assert_eq!(
        editor_path(
            "file:///t/kestrel/task/web/c%20d.md",
            Some("/t/kestrel/task/api")
        )
        .as_deref(),
        Some("/t/kestrel/task/web/c d.md")
    );
    assert_eq!(
        editor_path("/elsewhere/e.md", Some("/t/kestrel/task/api")),
        None
    );
    assert_eq!(editor_path("docs/a.md", None), None);
    assert_eq!(editor_path("a.md", Some("api")), None);
}

#[test]
fn files_as_people_read_them_knows_what_each_document_was_last_changed_by_a_call_that_named_it_or_any_command_that_ended()
 {
    let part = |id: &str,
                state: Option<ToolState>,
                tool_kind: Option<ToolKind>,
                touches: &[&str]| VersionPart {
        kind: if tool_kind.is_some() {
            "tool"
        } else {
            "message"
        }
        .into(),
        id: id.into(),
        state,
        tool_kind,
        touches: touches.iter().map(|touch| (*touch).to_owned()).collect(),
    };
    let version_of = document_versions(
        &[
            part(
                "one",
                Some(ToolState::Done),
                Some(ToolKind::Edit),
                &["/w/kestrel/docs/a.md"],
            ),
            part("two", None, None, &[]),
            part(
                "three",
                Some(ToolState::Running),
                Some(ToolKind::Edit),
                &["docs/a.md", "/w/kestrel/b.ts"],
            ),
            // A command that ended may have rewritten anything; one still running, or refused, nothing yet.
            part("four", Some(ToolState::Failed), Some(ToolKind::Run), &[]),
            part("five", Some(ToolState::Running), Some(ToolKind::Run), &[]),
            part("six", Some(ToolState::Declined), Some(ToolKind::Run), &[]),
        ],
        Some("/w/kestrel"),
    );
    // By which file it is: its whole path.
    assert_eq!(version_of("/w/kestrel/docs/a.md"), "three:running four");
    assert_eq!(version_of("/w/kestrel/b.ts"), "three:running four");
    assert_eq!(version_of("/w/kestrel/c.md"), " four");
    assert_eq!(document_versions(&[], None)("/w/a.md"), " ");
}

#[test]
fn files_as_people_read_them_reads_a_path_of_windows_as_any_other() {
    let api = Some(r"D:\t\kestrel\task\api");
    assert_eq!(
        shown_path(r"D:\t\kestrel\task\api\docs\a.pdf", api),
        "docs/a.pdf"
    );
    assert_eq!(
        shown_path("file:///D:/t/kestrel/task/api/a%20b.pdf", api),
        "a b.pdf"
    );
    assert_eq!(shown_path(r"docs\a.pdf", api), "docs/a.pdf");
    assert_eq!(
        whole_path("docs/a.pdf", api),
        "D:/t/kestrel/task/api/docs/a.pdf"
    );
    assert_eq!(whole_path(r"C:\tmp\a.pdf", api), "C:/tmp/a.pdf");
    assert_eq!(
        editor_path(r"D:\t\kestrel\task\web\b.md", api).as_deref(),
        Some("D:/t/kestrel/task/web/b.md")
    );
    assert_eq!(editor_path(r"C:\tmp\a.pdf", api), None);
    // Elsewhere a name may hold one.
    assert_eq!(
        shown_path(r"/w/kestrel/a\b.md", Some("/w/kestrel")),
        r"a\b.md"
    );
}
