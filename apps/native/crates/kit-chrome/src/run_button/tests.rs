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
