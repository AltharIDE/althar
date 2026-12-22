//! The renderer's `tests/renderer/shared/composer/composerCommandsOf.test.ts`: each command as a composer's slash offers
//! it, by where things stand: a goal's options by its status, what Enter does with the words typed, and a command left
//! out where it can't be done now.

#[allow(
    dead_code,
    reason = "each file that takes the fixtures uses some of them"
)]
mod models_fixtures;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{Runnable, RunnableFrom, SessionSummary, ThreadGoal, ThreadGoalStatus};
use althar_window::shared::composer::composer_commands::{
    ComposerCommand, aside_command_of, commands_of, compact_command_of, coordinator_goal_of,
    goal_command_of, interrupt_command_of, model_command_of, press_of, rename_command_of,
    run_command_of,
};
use althar_window::shared::models::choice::Choice;
use althar_words::words;
use serde_json::json;

type Said = Rc<RefCell<Vec<String>>>;

/// Each run asked, by the way it runs (none: the project's own).
type Ran = Rc<RefCell<Vec<Option<String>>>>;

/// What a run command is given to run with.
type OnRun = Rc<dyn Fn(Option<&str>)>;

/// What a command is given to say with.
type Says = Rc<dyn Fn(&str)>;

fn recording() -> (Said, Says) {
    let said: Said = Rc::default();
    let kept = said.clone();
    (
        said,
        Rc::new(move |body: &str| kept.borrow_mut().push(body.to_owned())),
    )
}

fn goal(change: impl FnOnce(&mut ThreadGoal)) -> ThreadGoal {
    let mut goal = ThreadGoal {
        revision: 1,
        objective: "Staging runs on the new database".to_owned(),
        status: ThreadGoalStatus::Active,
        rounds: 2,
        round_limit: 12,
        progress: None,
        detail: None,
        waiting: false,
        set_by: None,
        extra: Default::default(),
    };
    change(&mut goal);
    goal
}

fn option_names(command: &ComposerCommand) -> Vec<String> {
    command
        .options
        .iter()
        .flatten()
        .map(|one| one.name.clone())
        .collect()
}

fn action(command: &ComposerCommand, words: &str) -> Option<String> {
    command.action.as_ref().and_then(|action| action(words))
}

#[test]
fn goal_in_a_task_offers_by_the_goals_status_what_can_be_done_to_it() {
    let (_, on_goal) = recording();
    assert!(option_names(&goal_command_of(None, on_goal.clone())).is_empty());
    assert_eq!(
        option_names(&goal_command_of(Some(&goal(|_| {})), on_goal.clone())),
        ["pause", "edit", "clear"]
    );
    let paused = goal(|goal| goal.status = ThreadGoalStatus::Paused);
    assert_eq!(
        option_names(&goal_command_of(Some(&paused), on_goal.clone())),
        ["resume", "edit", "clear"]
    );
    let complete = goal(|goal| goal.status = ThreadGoalStatus::Complete);
    assert_eq!(
        option_names(&goal_command_of(Some(&complete), on_goal)),
        ["edit", "clear"]
    );
}

#[test]
fn goal_in_a_task_says_the_goal_as_it_stands_waiting_included_with_its_latest_word() {
    let (_, on_goal) = recording();
    let waiting = goal(|goal| {
        goal.waiting = true;
        goal.progress = Some("Moved the schema".to_owned());
    });
    let waiting = goal_command_of(Some(&waiting), on_goal.clone());
    assert_eq!(waiting.now.as_deref(), Some("Waiting"));
    let detail = waiting.detail.unwrap_or_default();
    assert_eq!(detail.now, "Waiting · 2 of 12 turns");
    assert_eq!(detail.note.as_deref(), Some("Moved the schema"));
    let blocked = goal(|goal| {
        goal.status = ThreadGoalStatus::Blocked;
        goal.detail = Some("No access".to_owned());
        goal.progress = Some("Half done".to_owned());
    });
    let detail = goal_command_of(Some(&blocked), on_goal.clone())
        .detail
        .unwrap_or_default();
    assert_eq!(detail.note.as_deref(), Some("No access"));
    let plain = goal_command_of(Some(&goal(|_| {})), on_goal.clone())
        .detail
        .unwrap_or_default();
    assert_eq!(plain.note, None);
    let unset = goal_command_of(None, on_goal).detail.unwrap_or_default();
    assert_eq!(unset.now, "Not set");
}

#[test]
fn goal_in_a_task_says_what_enter_does_with_the_words_and_does_each_option_as_the_words_would() {
    let (said, on_goal) = recording();
    let none = goal_command_of(None, on_goal.clone());
    let set = goal_command_of(Some(&goal(|_| {})), on_goal);
    assert_eq!(action(&none, "Ship it").as_deref(), Some("Set the goal"));
    assert_eq!(action(&set, "Ship it").as_deref(), Some("Replace the goal"));
    assert_eq!(
        action(&set, "edit Ship it today").as_deref(),
        Some("Save the goal")
    );
    assert_eq!(action(&set, "pause"), None);
    assert_eq!(action(&set, ""), None);
    for option in set.options.iter().flatten() {
        if let Some(run) = &option.run {
            run();
        }
    }
    assert_eq!(*said.borrow(), ["/goal pause", "/goal clear"]);
    let edit = set.options.iter().flatten().find(|one| one.name == "edit");
    assert_eq!(
        edit.and_then(|one| one.fill.as_deref()),
        Some("edit Staging runs on the new database")
    );
    (set.run)("Ship it");
    assert_eq!(
        said.borrow().last().map(String::as_str),
        Some("/goal Ship it")
    );
}

#[test]
fn goal_in_the_coordinator_says_an_objective_to_it_and_nothing_without_one() {
    let (said, on_goal) = recording();
    let command = coordinator_goal_of(on_goal);
    assert_eq!(action(&command, "  "), None);
    assert_eq!(
        action(&command, "Ship it").as_deref(),
        Some("Start a task toward it")
    );
    (command.run)("  ");
    assert!(said.borrow().is_empty());
    (command.run)(" Ship it ");
    assert_eq!(*said.borrow(), ["/goal Ship it"]);
}

#[test]
fn commands_that_take_words_rename_and_aside_do_nothing_without_words() {
    let (renamed, on_rename) = recording();
    let rename = rename_command_of(on_rename);
    assert_eq!(action(&rename, ""), None);
    assert_eq!(
        action(&rename, "Faster board").as_deref(),
        Some("Rename the task")
    );
    (rename.run)("");
    (rename.run)("Faster board");
    assert_eq!(*renamed.borrow(), ["Faster board"]);

    let (asked, on_ask) = recording();
    let aside = aside_command_of(on_ask);
    assert_eq!(action(&aside, ""), None);
    assert_eq!(action(&aside, "Why?").as_deref(), Some("Start the aside"));
    (aside.run)("");
    (aside.run)("Why?");
    assert_eq!(*asked.borrow(), ["Why?"]);
}

fn session(context: serde_json::Value) -> SessionSummary {
    serde_json::from_value(json!({
        "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "model": "opus", "effort": "high",
        "models": [], "held": true, "state": "idle", "turnRunning": false, "turnStartedAt": null,
        "turnEndedAt": null, "background": [], "account": null, "context": context,
    }))
    .unwrap_or_else(|failed| panic!("a session: {failed}"))
}

#[test]
fn commands_there_when_they_can_be_done_compact_where_there_is_a_context_said_as_full_as_it_is() {
    let nothing: Rc<dyn Fn()> = Rc::new(|| {});
    assert!(compact_command_of(None, nothing.clone()).is_none());
    assert!(compact_command_of(Some(&session(json!(null))), nothing.clone()).is_none());
    assert!(
        compact_command_of(
            Some(&session(json!({ "used": 0, "size": 0 }))),
            nothing.clone()
        )
        .is_none()
    );
    let command = compact_command_of(Some(&session(json!({ "used": 50, "size": 200 }))), nothing);
    assert_eq!(command.and_then(|one| one.now).as_deref(), Some("25% full"));
}

#[test]
fn commands_there_when_they_can_be_done_interrupt_while_at_work_and_the_list_leaves_out_what_isnt_there()
 {
    let nothing: Rc<dyn Fn()> = Rc::new(|| {});
    let interrupt = interrupt_command_of(true, "lead", nothing.clone());
    assert_eq!(
        interrupt.as_ref().map(|one| one.does.as_str()),
        Some("Interrupt the lead")
    );
    assert!(interrupt_command_of(false, "lead", nothing.clone()).is_none());
    let done = press_of("done", "Mark it done", "check", nothing.clone(), None);
    assert_eq!(done.now, None);
    assert_eq!(
        press_of("ship", "Send it up", "check", nothing, Some("2 commits"))
            .now
            .as_deref(),
        Some("2 commits")
    );
    let names: Vec<String> = commands_of(vec![interrupt, None, Some(done)])
        .into_iter()
        .map(|one| one.name)
        .collect();
    assert_eq!(names, ["interrupt", "done"]);
}

#[test]
fn commands_there_when_they_can_be_done_ship_says_whether_a_review_runs_first_and_how_many_commits_go()
 {
    let ship = &words().app.conversation.composer_commands.ship;
    assert_eq!(
        [ship.does(true), ship.does(false)],
        ["Review it and send it up", "Send it up"]
    );
    assert_eq!(
        [ship.commits(1.0), ship.commits(3.0)],
        ["1 commit", "3 commits"]
    );
}

fn runnable(change: impl FnOnce(&mut Runnable)) -> Runnable {
    let mut runnable = Runnable {
        id: "r1".to_owned(),
        name: None,
        command: "bun run dev".to_owned(),
        repository: "althar".to_owned(),
        own: true,
        from: RunnableFrom::Repository,
        extra: Default::default(),
    };
    change(&mut runnable);
    runnable
}

#[test]
fn run_runs_the_project_as_it_runs_by_default_with_nothing_to_pick() {
    let ran: Ran = Rc::default();
    let kept = ran.clone();
    let on_run: OnRun = Rc::new(move |id| kept.borrow_mut().push(id.map(str::to_owned)));
    let only = run_command_of(&[runnable(|_| {})], on_run.clone());
    assert!(only.options.is_none());
    assert_eq!(only.now.as_deref(), Some("bun run dev"));
    (only.run)("");
    assert_eq!(*ran.borrow(), [None]);
    assert_eq!(run_command_of(&[], on_run).now, None);
}

#[test]
fn run_offers_each_way_to_run_it_named_as_it_is_named() {
    let ran: Ran = Rc::default();
    let kept = ran.clone();
    let on_run: OnRun = Rc::new(move |id| kept.borrow_mut().push(id.map(str::to_owned)));
    let command = run_command_of(
        &[
            runnable(|_| {}),
            runnable(|one| {
                one.id = "r2".to_owned();
                one.name = Some("Story book".to_owned());
                one.command = "storybook dev".to_owned();
                one.own = false;
                one.from = RunnableFrom::Person;
            }),
            runnable(|one| {
                one.id = "r3".to_owned();
                one.command = "bun lab".to_owned();
                one.own = false;
            }),
        ],
        on_run,
    );
    let listed: Vec<(String, Option<String>, String)> = command
        .options
        .iter()
        .flatten()
        .map(|one| (one.name.clone(), one.label.clone(), one.does.clone()))
        .collect();
    assert_eq!(
        listed,
        [
            (
                "althar".to_owned(),
                None,
                "althar’s own way to run".to_owned()
            ),
            (
                "story-book".to_owned(),
                Some("Story book".to_owned()),
                "storybook dev".to_owned()
            ),
            ("bun-lab".to_owned(), None, "bun lab".to_owned()),
        ]
    );
    if let Some(run) = command
        .options
        .iter()
        .flatten()
        .nth(1)
        .and_then(|one| one.run.as_ref())
    {
        run();
    }
    assert_eq!(*ran.borrow(), [Some("r2".to_owned())]);
    (command.run)("");
    assert_eq!(ran.borrow().len(), 1);
}

#[test]
fn offers_every_model_there_is_the_current_one_said_and_picks_one_as_the_picker_does() {
    let picked: Rc<RefCell<Vec<Choice>>> = Rc::default();
    let kept = picked.clone();
    let on = Choice::new("claude-code", Some("opus"), Some("high"));
    let (models, agents) = (models_fixtures::models(), models_fixtures::signed_in());
    let command = model_command_of(
        &models,
        "the coordinator",
        &agents,
        &on,
        Rc::new(move |choice| kept.borrow_mut().push(choice)),
    )
    .expect("a command");
    assert_eq!(command.name, "model");
    assert!(
        command
            .now
            .as_ref()
            .is_some_and(|now| now.ends_with(" · High")),
        "{:?}",
        command.now
    );
    let options = command.options.as_ref().expect("its models");
    // The one it is on says so, and no other.
    let current: Vec<&str> = (options.iter())
        .filter(|one| one.now.is_some())
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(current.len(), 1);
    assert!(options.iter().all(|one| !one.name.contains(' ')));
    // Another of the same agent keeps the effort in use, where it offers it; another agent's starts on its own.
    let sonnet = (options.iter())
        .find(|one| one.name.contains("sonnet"))
        .expect("Sonnet");
    (sonnet.run.as_ref().expect("a pick"))();
    assert_eq!(
        *picked.borrow(),
        [Choice::new("claude-code", Some("sonnet"), Some("high"))]
    );
    // With no agent that can work, there is none to pick.
    assert!(model_command_of(&models, "the lead", &[], &on, Rc::new(|_| {})).is_none());
}
