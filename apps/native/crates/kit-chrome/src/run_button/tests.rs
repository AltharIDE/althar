//! `packages/ui/tests/chrome/RunButton`: RunButton.test.tsx and RunButtonList.test.tsx, and the plays' assertions.

use super::*;

const LONG_COMMAND: &str = "export PATH=\"$HOME/.bun/bin:$PATH\"; unset ELECTRON_RUN_AS_NODE; P=$(pwd); cd apps/desktop && bun run build && cd \"$P\" && exec zypak-wrapper electron apps/desktop --no-sandbox";

fn target(id: &str, name: Option<&str>, command: &str, run: Option<RunTargetRun>) -> RunTarget {
    RunTarget {
        id: id.into(),
        name: name.map(Into::into),
        command: command.into(),
        from: RunFrom::Agent,
        run,
    }
}

fn run(state: RunState) -> RunTargetRun {
    RunTargetRun {
        state,
        ..RunTargetRun::default()
    }
}

#[test]
fn its_label_is_its_name_where_it_has_one() {
    assert_eq!(
        label_of(&target("one", Some("Storybook"), LONG_COMMAND, None)),
        "Storybook"
    );
}

#[test]
fn its_label_is_the_last_meaningful_command_of_a_chain_whole() {
    assert_eq!(short_command("cd app && bun run dev"), "bun run dev");
    assert_eq!(
        short_command("export A=1; A=2 npm start; cd x"),
        "A=2 npm start"
    );
    assert_eq!(
        short_command(LONG_COMMAND),
        "zypak-wrapper electron apps/desktop --no-sandbox"
    );
    assert_eq!(
        short_command("bun --filter @althar/ui storybook"),
        "bun --filter @althar/ui storybook"
    );
    assert_eq!(
        short_command("npm run dev -- --port 5290"),
        "npm run dev -- --port 5290"
    );
    assert_eq!(
        short_command("docker compose up --build web"),
        "docker compose up --build web"
    );
    assert_eq!(short_command("export A=1"), "export A=1");
    assert_eq!(
        short_command(&format!("bun {}", "a".repeat(200)))
            .chars()
            .count(),
        80
    );
}

#[test]
fn it_leaves_out_what_runs_only_on_failure_and_does_not_split_inside_quotes() {
    assert_eq!(short_command("bun run dev || echo failed"), "bun run dev");
    assert_eq!(short_command("make serve || exit 1"), "make serve");
    assert_eq!(
        short_command("sh -c 'cd web && npm start'"),
        "sh -c 'cd web && npm start'"
    );
    assert_eq!(
        short_command("sh -c \"echo \\\"a && b\\\"\""),
        "sh -c \"echo \\\"a && b\\\"\""
    );
    assert_eq!(
        short_command("cd web && npm start || true; echo done"),
        "echo done"
    );
}

#[test]
fn its_short_form_is_the_last_setup_step_where_the_command_is_nothing_else() {
    assert_eq!(short_command("export A=1; cd app"), "cd app");
    assert_eq!(short_command(" ; "), ";");
}

#[test]
fn it_counts_a_failure_as_one_unfetched_or_ended_by_itself_not_well() {
    let ended = |code: Option<f64>, stopped: bool| RunTargetRun {
        state: RunState::Ended,
        code,
        stopped,
        ..RunTargetRun::default()
    };
    let targets = vec![
        target("a", Some("a"), "bun run a", Some(ended(Some(1.), false))),
        target("b", Some("b"), "bun run b", Some(ended(None, false))),
        target(
            "c",
            Some("c"),
            "bun run c",
            Some(RunTargetRun {
                why: Some("offline".into()),
                ..run(RunState::Unfetched)
            }),
        ),
        target("d", Some("d"), "bun run d", Some(ended(Some(0.), false))),
        target("e", Some("e"), "bun run e", Some(ended(Some(143.), true))),
        target("f", Some("f"), "bun run f", Some(run(RunState::Running))),
        target("g", Some("g"), "bun run g", Some(run(RunState::Starting))),
    ];
    assert_eq!(
        status_of(&targets),
        RunStatus {
            failed: 3,
            live: 1,
            coming: true
        }
    );
}

#[test]
fn it_always_says_run_with_how_many_run_or_failed_after_it() {
    let status = |targets: Vec<RunTarget>| button_name(status_of(&targets));
    assert_eq!(
        status(vec![
            target(
                "dev",
                Some("dev"),
                "bun run dev",
                Some(run(RunState::Running))
            ),
            target(
                "test",
                Some("test"),
                "bun run test",
                Some(run(RunState::Running))
            ),
        ]),
        "Run 2 running"
    );
    assert_eq!(
        status(vec![
            target(
                "dev",
                Some("dev"),
                "bun run dev",
                Some(run(RunState::Running))
            ),
            target(
                "test",
                Some("test"),
                "bun run test",
                Some(RunTargetRun {
                    code: Some(1.),
                    ..run(RunState::Ended)
                })
            ),
        ]),
        "Run 1 failed"
    );
    assert_eq!(
        status(vec![target(
            "dev",
            Some("dev"),
            "bun run dev",
            Some(run(RunState::Fetching))
        )]),
        "Run Starting"
    );
    assert_eq!(
        status(vec![target("dev", Some("dev"), "bun run dev", None)]),
        "Run"
    );
}

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{IntoElement, Role, VisualTestContext};

use super::harness::{self, Calls};

fn named(id: &str) -> RunTarget {
    target(id, Some(id), &format!("bun run {id}"), None)
}

fn running(id: &str, state: RunTargetRun) -> RunTarget {
    RunTarget {
        run: Some(state),
        ..named(id)
    }
}

/// The button over `targets`, as the web's `handlers()` wire it: every call is kept as `name id`.
fn button(
    targets: Rc<RefCell<Vec<RunTarget>>>,
    default_open: bool,
    calls: &Calls,
) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement + 'static {
    let calls = calls.clone();
    move |_, _| {
        let note = |name: &'static str| {
            let calls = calls.clone();
            move |id: &str, _: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
                calls.push(format!("{name} {id}"))
            }
        };
        let (add, edit) = (calls.clone(), calls.clone());
        RunButton::new("run", RunButtonProps::default())
            .targets(targets.borrow().clone())
            .default_open(default_open)
            .on_run(note("run"))
            .on_stop(note("stop"))
            .on_open(note("open"))
            .on_clear(note("clear"))
            .on_add(move |way, _, _| add.push(format!("add {}", way.as_str())))
            .on_edit(move |_, _| edit.push("edit"))
            .into_any_element()
    }
}

/// The names of the open list's lines, in order.
fn names(cx: &mut VisualTestContext, all: &[&str]) -> Vec<String> {
    harness::texts(cx)
        .into_iter()
        .filter(|line| all.contains(&line.as_str()))
        .collect()
}

/// The open list, which is its own dialog.
fn listed(cx: &mut VisualTestContext) -> bool {
    harness::has(cx, Role::Button, "Add something to run")
}

/// Whether a line of text was painted.
fn says(cx: &mut VisualTestContext, text: &str) -> bool {
    harness::texts(cx).iter().any(|line| line == text)
}

/// Only opens the list on a press: nothing runs until it is picked.
#[test]
fn only_opens_the_list_on_a_press_nothing_runs_until_it_is_picked() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let targets = Rc::new(RefCell::new(vec![named("dev"), named("test")]));
    let cx = harness::open(&mut app, button(targets, false, &calls));
    assert!(!listed(cx));
    harness::press(cx, Role::Button, "Run");
    assert!(listed(cx));
    assert!(calls.get().is_empty());
    harness::press(cx, Role::Button, "Run dev");
    assert_eq!(calls.get(), vec!["run dev"]);
}

/// Is the short command where it has no name, the whole command its tooltip.
#[test]
fn is_the_short_command_where_it_has_no_name_the_whole_command_its_tooltip() {
    assert_eq!(
        label_of(&target("one", None, LONG_COMMAND, None)),
        "zypak-wrapper electron apps/desktop --no-sandbox"
    );
    let (calls, mut app) = (Calls::default(), harness::app());
    let targets = Rc::new(RefCell::new(vec![target("one", None, LONG_COMMAND, None)]));
    let cx = harness::open(&mut app, button(targets, true, &calls));
    // The web's tooltip is no node of GPUI's tree, and the name and the command beside it are cut to their
    // columns: each is painted from its start.
    let lines = harness::texts(cx);
    assert!(lines.iter().any(|line| line.starts_with("zypak-wrapper")));
    assert!(lines.iter().any(|line| line.starts_with("export PATH=")));
}

/// Says it starts, with nothing to stop until a run exists.
#[test]
fn says_it_starts_with_nothing_to_stop_until_a_run_exists() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let pending = RunTargetRun {
        pending: true,
        ..run(RunState::Starting)
    };
    let targets = Rc::new(RefCell::new(vec![running("Mobile", pending)]));
    let cx = harness::open(&mut app, button(targets.clone(), true, &calls));
    assert!(says(cx, "Starting…") || says(cx, "Starting"));
    assert!(!harness::has(cx, Role::Button, "Stop Mobile"));
    *targets.borrow_mut() = vec![running("Mobile", run(RunState::Starting))];
    harness::frame(cx);
    assert!(harness::has(cx, Role::Button, "Stop Mobile"));
}

/// Lists what runs first, in an order fixed while it is open.
#[test]
fn lists_what_runs_first_in_an_order_fixed_while_it_is_open() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let docs = RunTargetRun {
        url: Some("localhost:4321".into()),
        ..run(RunState::Running)
    };
    let targets = Rc::new(RefCell::new(vec![
        named("dev"),
        named("test"),
        running("docs", docs.clone()),
    ]));
    let cx = harness::open(&mut app, button(targets.clone(), true, &calls));
    let all = ["dev", "test", "docs"];
    assert_eq!(names(cx, &all), vec!["docs", "dev", "test"]);
    *targets.borrow_mut() = vec![
        named("dev"),
        running("test", run(RunState::Starting)),
        running("docs", docs),
    ];
    harness::frame(cx);
    assert_eq!(names(cx, &all), vec!["docs", "dev", "test"]);
}

/// Says each state in place, with its way out.
#[test]
fn says_each_state_in_place_with_its_way_out() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let targets = Rc::new(RefCell::new(vec![
        running(
            "dev",
            RunTargetRun {
                url: Some("localhost:5310".into()),
                since: Some("3m".into()),
                ..run(RunState::Running)
            },
        ),
        running(
            "test",
            RunTargetRun {
                code: Some(1.),
                since: Some("8m ago".into()),
                ..run(RunState::Ended)
            },
        ),
        running(
            "pr",
            RunTargetRun {
                why: Some("Althar couldn’t reach origin.".into()),
                ..run(RunState::Unfetched)
            },
        ),
        running(
            "lint",
            RunTargetRun {
                stopped: true,
                since: Some("just now".into()),
                ..run(RunState::Ended)
            },
        ),
        running("docs", run(RunState::Fetching)),
    ]));
    let cx = harness::open(&mut app, button(targets, true, &calls));
    harness::press(cx, Role::Button, "localhost:5310");
    harness::press(cx, Role::Button, "Stop dev");
    assert!(says(cx, "Exited 1"));
    harness::press(cx, Role::Button, "Run again");
    assert!(says(cx, "Althar couldn’t reach origin."));
    harness::press(cx, Role::Button, "Try again");
    harness::press(cx, Role::Button, "Clear test");
    assert_eq!(
        calls.get(),
        vec!["open dev", "stop dev", "run test", "run pr", "clear test"]
    );
    assert!(says(cx, "Stopped just now"));
    assert!(says(cx, "Fetching…"));
    assert!(!harness::has(cx, Role::Button, "Stop docs"));
}

/// Says a run on a worker opens its preview, with the worker as where it runs.
#[test]
fn says_a_run_on_a_worker_opens_its_preview_with_the_worker_as_where_it_runs() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let on = Some("Linux worker 3f9a2c".into());
    let targets = Rc::new(RefCell::new(vec![
        running(
            "web",
            RunTargetRun {
                url: Some("preview".into()),
                on: on.clone(),
                since: Some("3m".into()),
                ..run(RunState::Running)
            },
        ),
        running(
            "api",
            RunTargetRun {
                on,
                since: Some("1m".into()),
                ..run(RunState::Running)
            },
        ),
    ]));
    let cx = harness::open(&mut app, button(targets, true, &calls));
    harness::press(cx, Role::Button, "preview");
    assert_eq!(calls.get(), vec!["open web"]);
    assert!(says(cx, "on Linux worker 3f9a2c"));
    assert!(says(cx, "Running on Linux worker 3f9a2c"));
}

/// Opens a long list on a field: it finds, and Enter runs the one pointed at.
#[test]
fn opens_a_long_list_on_a_field_it_finds_and_enter_runs_the_one_pointed_at() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let many: Vec<RunTarget> = (0..12).map(|n| named(&format!("app{n}"))).collect();
    let all: Vec<String> = many.iter().map(|one| one.id.to_string()).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let targets = Rc::new(RefCell::new(many.clone()));
    let cx = harness::open(&mut app, button(targets, true, &calls));
    // Focus is on the field as it opens: what is typed lands in it.
    harness::type_in("app1", cx);
    // The first "app1" painted is the field's own.
    assert_eq!(names(cx, &all)[1..], ["app1", "app10", "app11"]);
    harness::keys("down enter", cx);
    assert_eq!(calls.get(), vec!["run app10"]);
    // Past what matches, it says so (typed in a list opened afresh: the field takes no select-all here).
    let mut app = harness::app();
    let targets = Rc::new(RefCell::new(many));
    let cx = harness::open(&mut app, button(targets, true, &calls));
    harness::type_in("nothing", cx);
    assert!(says(cx, "Nothing to run matches “nothing”"));
}

/// Moved to with the arrows, a line stays the one Enter runs where one above it goes.
#[test]
fn stays_on_the_line_moved_to_where_one_above_it_goes() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let targets: Vec<RunTarget> = (0..12).map(|n| named(&format!("app{n}"))).collect();
    let targets = Rc::new(RefCell::new(targets));
    let cx = harness::open(&mut app, button(targets.clone(), true, &calls));
    harness::keys("down down", cx);
    targets.borrow_mut().remove(0);
    harness::frame(cx);
    harness::keys("enter", cx);
    assert_eq!(calls.get(), vec!["run app2"]);
}

/// Has no field for a short list.
#[test]
fn has_no_field_for_a_short_list() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let targets = Rc::new(RefCell::new(vec![named("dev")]));
    let cx = harness::open(&mut app, button(targets, true, &calls));
    assert!(
        !harness::nodes(cx)
            .iter()
            .any(|node| node.node.role() == Role::TextInput)
    );
}

/// Adds and edits from its foot, closing as it does.
#[test]
fn adds_and_edits_from_its_foot_closing_as_it_does() {
    let (calls, mut app) = (Calls::default(), harness::app());
    let targets = Rc::new(RefCell::new(vec![named("dev")]));
    let cx = harness::open(&mut app, button(targets, true, &calls));
    harness::press(cx, Role::Button, "Add something to run");
    assert_eq!(calls.get(), vec!["add type"]);
    assert!(!listed(cx));
}

/// Is the command as it was where it has no parts.
#[test]
fn is_the_command_as_it_was_where_it_has_no_parts() {
    assert_eq!(short_command(" ; "), ";");
}
