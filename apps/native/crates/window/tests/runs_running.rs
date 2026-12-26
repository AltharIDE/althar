//! What a project runs, from its front and in a task: where it runs, what the button says of each, and a press before the
//! runtime shows its launch (`runs.test.tsx` and `runStarting.test.tsx`, the parts of them that are the models').

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{ApiError, Launch, ProjectRepository, Runnable};
use althar_window::features::runs::places::{
    Attempt, Attempts, BranchChoice, PlaceKind, RunPlace, STARTING_FOR, Target, TargetRun,
    attempt_key, main_of, place_of_launch, runs_at, searchable, targets_of,
};
use althar_window::features::runs::running::{Have, RunRepository, Running, RunsFor};
use althar_window::state::Saved;
use futures_lite::future::BoxedLocal;
use serde_json::{Value, json};

use support::{Opened, opened};

const NOW: &str = "2026-10-14T09:10:00.000Z";

fn with(mut base: Value, more: Value) -> Value {
    let all = base.as_object_mut().expect("an object");
    all.extend(more.as_object().expect("an object").clone());
    base
}

fn launch(more: Value) -> Launch {
    let base = json!({
        "id": "proc_1", "taskId": null, "runnableId": "rnbl_dev", "where": "main", "command": "bun run dev",
        "url": null, "startedAt": "2026-10-14T09:00:00.000Z", "ended": null,
    });
    serde_json::from_value(with(base, more)).expect("a launch")
}

fn runnables() -> Vec<Runnable> {
    serde_json::from_value(json!([
        { "id": "rnbl_dev", "name": null, "command": "bun run dev", "repository": "kestrel-api",
          "from": "repository", "own": false },
        { "id": "rnbl_storybook", "name": "Storybook", "command": "bun --filter @kestrel/ui storybook",
          "repository": "kestrel-api", "from": "person", "own": true },
    ]))
    .expect("what it runs")
}

fn repository(id: &str, name: &str, default: Option<&str>, toward: Option<&str>) -> Value {
    json!({
        "id": id, "name": name, "path": format!("/code/{name}"), "folder": null, "branch": "main", "host": null,
        "role": "service", "fork": null, "tasks": 1, "setup": null, "defaultBranch": default, "workToward": toward,
    })
}

fn repositories(all: &[(&str, &str, Option<&str>)]) -> Vec<ProjectRepository> {
    let all: Vec<Value> = all
        .iter()
        .map(|(name, default, toward)| repository(name, name, Some(default), *toward))
        .collect();
    serde_json::from_value(json!(all)).expect("repositories")
}

/// What a screen was asked to do, each start answered as the test says: whether it went, or never.
#[derive(Default)]
struct Asked {
    made: RefCell<Vec<String>>,
    refused: Cell<bool>,
    ref_refused: RefCell<Option<&'static str>>,
}

impl RunsFor for Asked {
    fn run(&self, runnable_id: &str, task_id: Option<&str>) -> BoxedLocal<bool> {
        self.made
            .borrow_mut()
            .push(format!("run {runnable_id} {task_id:?}"));
        let went = !self.refused.get();
        Box::pin(async move { went })
    }

    fn run_ref(
        &self,
        runnable_id: &str,
        at: &BranchChoice,
    ) -> Option<BoxedLocal<Result<(), Failed>>> {
        self.made
            .borrow_mut()
            .push(format!("run {runnable_id} on {}", at.key()));
        let refused = *self.ref_refused.borrow();
        Some(Box::pin(async move {
            match refused {
                None => Ok(()),
                Some(why) => {
                    let mut error = ApiError::request_failed(why);
                    error.code = None;
                    error.message = why.to_owned();
                    Err(Failed::of(error))
                }
            }
        }))
    }

    fn runs_refs(&self) -> bool {
        true
    }

    fn stop(&self, launch_id: &str) {
        self.made.borrow_mut().push(format!("stop {launch_id}"));
    }

    fn clear(&self, launch_id: &str) {
        self.made.borrow_mut().push(format!("clear {launch_id}"));
    }
}

struct Screen {
    opened: Opened,
    asked: Rc<Asked>,
    saved: Saved,
    running: Running,
}

impl Screen {
    fn new(all: Vec<Value>, task_id: Option<&str>) -> Screen {
        let opened = opened();
        opened
            .calls
            .answer("GetRepositories", move |_| Ok(json!(all)));
        let (asked, saved) = (Rc::new(Asked::default()), Saved::in_memory());
        let running = Running::new(
            opened.workspace.clone(),
            &saved,
            "p1",
            task_id,
            asked.clone(),
            &opened.scope,
        );
        opened.runtime.run();
        let screen = Screen {
            opened,
            asked,
            saved,
            running,
        };
        screen.tell(vec![]);
        screen
    }

    fn one(toward: Option<&str>) -> Screen {
        Screen::new(
            vec![repository("repo_api", "kestrel-api", Some("main"), toward)],
            None,
        )
    }

    fn tell(&self, launches: Vec<Launch>) {
        self.running.tell(Have {
            project: "Kestrel".to_owned(),
            runnables: runnables(),
            launches,
            tasks: Some(vec![("t1".to_owned(), "Fix the login timeout".to_owned())]),
            now: NOW.to_owned(),
        });
    }

    fn run_of(&self, id: &str) -> Option<TargetRun> {
        let targets = self.running.targets();
        targets.into_iter().find(|one| one.id == id)?.run
    }

    fn made(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.made.borrow_mut())
    }

    /// The remotes' answer, and to words typed, another.
    fn offers(&self, offered: Value, found: Value) {
        self.opened
            .calls
            .answer("GetRunnableRefs", move |asked| match asked.get("text") {
                None => Ok(offered.clone()),
                Some(_) => Ok(found.clone()),
            });
    }
}

fn refs(repository: &str, pulls: Value, branches: &[&str], more: bool) -> Value {
    json!({
        "repository": repository, "pullRequests": pulls, "branches": branches, "note": null, "unconnected": null,
        "more": more,
    })
}

fn pull(number: u64, title: &str) -> Value {
    json!({
        "number": number, "name": format!("PR #{number}"), "title": title, "branch": "feature/x", "author": "mira",
        "draft": false, "fork": false,
    })
}

fn branch(name: &str, repository: Option<&str>) -> RunPlace {
    let run = launch(json!({ "branch": name, "where": name }));
    place_of_launch(&run, repository)
}

/* ---- where Run runs with no task, by name ---- */

#[test]
fn sums_up_repositories_that_go_different_ways_naming_the_one_moved_off_its_default() {
    let label = |all: &[(&str, &str, Option<&str>)]| main_of(&repositories(all), &[]).label;
    let (one, two, three) = (
        ("engine", "main", None),
        ("api", "develop", None),
        ("docs", "master", None),
    );
    let all = main_of(&repositories(&[one, two, three]), &[]);
    assert_eq!(
        (all.label.as_str(), all.several, all.kind),
        ("Default branches", Some(true), PlaceKind::Main)
    );
    let fixes = ("engine", "main", Some("fix/redirects"));
    assert_eq!(
        label(&[fixes, two, three]),
        "engine: fix/redirects · 2 on defaults"
    );
    assert_eq!(label(&[fixes, two]), "engine: fix/redirects · 1 on default");
    let (a, b) = (("engine", "main", Some("a")), ("api", "develop", Some("b")));
    assert_eq!(label(&[a, b, three]), "2 moved · 1 on default");
    assert_eq!(label(&[a, b]), "2 repositories moved");
    // The same branch in each is its name, however it got there; one worked toward that is the default's own is no move.
    assert_eq!(
        label(&[
            ("engine", "main", Some("release")),
            ("api", "develop", Some("release"))
        ]),
        "release"
    );
    assert_eq!(
        label(&[("engine", "main", Some("main")), ("frontend", "main", None)]),
        "main"
    );
    assert_eq!(main_of(&[], &[]), RunPlace::main());
}

#[test]
fn names_the_branch_a_run_there_runs_while_it_runs_though_work_toward_moved_since() {
    let screen = Screen::one(Some("release/0.8.0"));
    assert_eq!(screen.running.place().label, "release/0.8.0");
    screen.tell(vec![launch(json!({ "where": "main" }))]);
    assert_eq!(screen.running.place().label, "main");
    let ended = json!({ "ended": { "at": "2026-10-14T09:05:00.000Z", "code": 0 } });
    screen.tell(vec![launch(ended)]);
    assert_eq!(screen.running.place().label, "release/0.8.0");
}

#[test]
fn does_not_take_a_branch_of_the_same_name_in_another_repository_for_the_same_place() {
    let run = launch(json!({ "branch": "PR #41 · feature/x", "where": "PR #41 · feature/x" }));
    let (engine, frontend) = (
        place_of_launch(&run, Some("engine")),
        place_of_launch(&run, Some("frontend")),
    );
    assert!(runs_at(&run, &engine, Some("engine")));
    assert!(!runs_at(&run, &frontend, Some("engine")));
    assert!(runs_at(&run, &engine, None));
    let none = place_of_launch(&run, None);
    assert_eq!(none.choice.expect("a choice").repository(), None);
}

/* ---- what the button says of each ---- */

fn first(launches: &[Launch], place: &RunPlace, attempts: &Attempts) -> Option<TargetRun> {
    let all: Vec<Target> = targets_of(&runnables(), launches, place, NOW, attempts);
    all[0].run.clone()
}

#[test]
fn takes_one_that_says_nothing_of_where_it_answers_as_starting_then_as_running() {
    let ago = |ms: i64| {
        let at: jiff::Timestamp = NOW.parse().expect("a time");
        let at = jiff::Timestamp::from_millisecond(at.as_millisecond() - ms).expect("a time");
        launch(json!({ "startedAt": at.to_string() }))
    };
    let none = Attempts::new();
    let main = RunPlace::main();
    assert_eq!(
        first(&[ago(STARTING_FOR / 2)], &main, &none),
        Some(TargetRun::Starting { pending: false })
    );
    let running = |url: Option<&str>, since: &str| TargetRun::Running {
        url: url.map(str::to_owned),
        on: None,
        since: since.to_owned(),
    };
    assert_eq!(
        first(&[ago(STARTING_FOR * 2)], &main, &none),
        Some(running(None, "20s"))
    );
    let ended = launch(json!({ "ended": { "at": "2026-10-14T09:05:00.000Z", "code": 1 } }));
    assert_eq!(
        first(&[ended], &main, &none),
        Some(TargetRun::Ended {
            code: Some(1.),
            since: "5m ago".to_owned()
        })
    );
    let in_task = launch(json!({ "taskId": "t1", "url": "http://localhost:5174/" }));
    let task = RunPlace::task("t1", "Fix the login timeout");
    assert_eq!(first(std::slice::from_ref(&in_task), &main, &none), None);
    assert_eq!(
        first(&[in_task], &task, &none),
        Some(running(Some("localhost:5174"), "10m"))
    );
}

#[test]
fn says_what_runs_at_the_place_picked() {
    let all = [
        launch(json!({ "taskId": "t1", "where": "Fix the login timeout" })),
        launch(json!({ "branch": "PR #41 · feature/x", "where": "PR #41 · feature/x" })),
        launch(json!({ "branch": "feature/x", "where": "feature/x" })),
    ];
    let places: Vec<RunPlace> = all.iter().map(|one| place_of_launch(one, None)).collect();
    assert_eq!(
        (places[0].key.as_str(), places[0].label.as_str()),
        ("task:t1", "Fix the login timeout")
    );
    assert_eq!(
        (
            places[1].kind,
            places[1].label.as_str(),
            places[1].detail.as_deref()
        ),
        (PlaceKind::Pull, "PR #41", Some("feature/x"))
    );
    assert_eq!(
        (places[2].kind, places[2].label.as_str()),
        (PlaceKind::Branch, "feature/x")
    );
    for (at, one) in all.iter().enumerate() {
        assert!(!runs_at(one, &RunPlace::main(), None));
        for (of, place) in places.iter().enumerate() {
            assert_eq!(runs_at(one, place, None), at == of);
        }
    }
}

#[test]
fn says_a_fetch_on_its_way_or_what_went_wrong_with_it_over_the_last_run_there() {
    let on = json!({
        "branch": "PR #41 · feature/x", "ended": { "at": "2026-10-14T09:05:00.000Z", "code": 1 },
    });
    let ended = [launch(on)];
    let place = place_of_launch(&ended[0], None);
    let of = |attempt| Attempts::from([(attempt_key(&place, "rnbl_dev"), attempt)]);
    assert_eq!(
        first(&ended, &place, &of(Attempt::Fetching)),
        Some(TargetRun::Fetching)
    );
    let unfetched = Attempt::Unfetched {
        why: "offline".to_owned(),
        at: "2026-10-14T09:09:00.000Z".to_owned(),
    };
    assert_eq!(
        first(&ended, &place, &of(unfetched)),
        Some(TargetRun::Unfetched {
            why: "offline".to_owned(),
            since: "1m ago".to_owned()
        })
    );
}

/* ---- a press ---- */

#[test]
fn says_starting_with_nothing_to_stop_however_long_its_launch_takes_to_show() {
    let screen = Screen::new(vec![], Some("t1"));
    screen.running.runs("rnbl_storybook");
    let pending = Some(TargetRun::Starting { pending: true });
    // Shown before its start answers.
    assert_eq!(screen.run_of("rnbl_storybook"), pending);
    assert_eq!(screen.made(), [r#"run rnbl_storybook Some("t1")"#]);
    screen.opened.runtime.adjust(5_000);
    assert_eq!(screen.run_of("rnbl_storybook"), pending);
    screen.running.stops("rnbl_storybook");
    assert_eq!(screen.made(), Vec::<String>::new());
    // Its launch shows: that tells it, and once it is cleared, nothing does.
    let shows = json!({
        "id": "proc_2", "taskId": "t1", "runnableId": "rnbl_storybook", "url": "http://localhost:6006/",
    });
    screen.tell(vec![launch(shows)]);
    assert!(matches!(
        screen.run_of("rnbl_storybook"),
        Some(TargetRun::Running { .. })
    ));
    screen.running.stops("rnbl_storybook");
    assert_eq!(screen.made(), ["stop proc_2"]);
    screen.tell(vec![]);
    assert_eq!(screen.run_of("rnbl_storybook"), None);
}

#[test]
fn starts_over_the_run_that_ended_and_lets_a_newer_one_tell() {
    let screen = Screen::one(None);
    let old = || {
        let ended =
            json!({ "id": "old", "ended": { "at": "2026-10-14T09:05:00.000Z", "code": 1 } });
        launch(ended)
    };
    screen.tell(vec![old()]);
    screen.running.runs("rnbl_dev");
    screen.tell(vec![old()]);
    assert_eq!(
        screen.run_of("rnbl_dev"),
        Some(TargetRun::Starting { pending: true })
    );
    let crashed = json!({ "id": "new", "ended": { "at": "2026-10-14T09:09:30.000Z", "code": 1 } });
    screen.tell(vec![old(), launch(crashed)]);
    assert!(matches!(
        screen.run_of("rnbl_dev"),
        Some(TargetRun::Ended { code: Some(1.), .. })
    ));
    // What is cleared is the last that ended.
    screen.made();
    screen.running.clears("rnbl_dev");
    assert_eq!(screen.made(), ["clear new"]);
}

#[test]
fn lets_go_at_once_where_its_start_was_refused_and_after_a_long_while_where_nothing_shows() {
    let screen = Screen::one(None);
    screen.asked.refused.set(true);
    screen.running.runs("rnbl_dev");
    screen.opened.runtime.run();
    assert_eq!(screen.run_of("rnbl_dev"), None);
    screen.asked.refused.set(false);
    screen.running.runs("rnbl_dev");
    screen.opened.runtime.adjust(59_000);
    assert!(screen.run_of("rnbl_dev").is_some());
    screen.opened.runtime.adjust(1_000);
    assert_eq!(screen.run_of("rnbl_dev"), None);
}

/* ---- the place picked ---- */

#[test]
fn runs_on_a_pull_request_picked_fetching_it_and_says_on_its_line_what_went_wrong() {
    let screen = Screen::one(None);
    screen.offers(
        json!([refs(
            "kestrel-api",
            json!([pull(41, "Add a services directory")]),
            &["main", "feature/gone"],
            true
        )]),
        json!([refs(
            "kestrel-api",
            json!([
                pull(41, "Add a services directory"),
                pull(12, "An older one")
            ]),
            &[],
            false
        )]),
    );
    screen.running.opens(true);
    let now = || screen.running.switcher().expect("the picker");
    assert!(now().open && now().remote.is_none(), "asked as it opens");
    screen.opened.runtime.run();
    let keys = || -> Vec<String> {
        let remote = now().remote.expect("what the remotes have");
        remote.iter().map(BranchChoice::key).collect()
    };
    assert_eq!(keys(), [":#41", ":main", ":feature/gone"]);

    // One past the listing, found on the host by its words, a moment after they rest.
    screen.running.types("older");
    assert!(now().searching);
    screen.opened.runtime.adjust(200);
    assert_eq!(screen.opened.calls.made_of("GetRunnableRefs").len(), 1);
    screen.opened.runtime.adjust(100);
    assert_eq!(
        screen.opened.calls.made_of("GetRunnableRefs")[1],
        json!({ "projectId": "p1", "text": "older" })
    );
    assert_eq!(keys(), [":#41", ":main", ":feature/gone", ":#12"]);
    assert!(!now().searching);

    let run = launch(json!({ "branch": "PR #41 · feature/x" }));
    screen.running.picks(place_of_launch(&run, None));
    assert_eq!(screen.running.place().label, "PR #41");
    *screen.asked.ref_refused.borrow_mut() = Some("origin has no pull request #41.");
    screen.running.runs("rnbl_dev");
    assert_eq!(screen.run_of("rnbl_dev"), Some(TargetRun::Fetching));
    screen.opened.runtime.run();
    assert_eq!(screen.made(), ["run rnbl_dev on :#41"]);
    assert!(matches!(
        screen.run_of("rnbl_dev"),
        Some(TargetRun::Unfetched { why, .. }) if why == "origin has no pull request #41."
    ));
    screen.running.clears("rnbl_dev");
    assert_eq!(screen.run_of("rnbl_dev"), None);
    assert_eq!(screen.made(), Vec::<String>::new());
}

#[test]
fn keeps_the_place_picked_and_goes_back_to_the_default_branch_where_its_task_is_gone() {
    let screen = Screen::one(None);
    screen
        .running
        .picks(RunPlace::task("t1", "Fix the login timeout"));
    screen.running.runs("rnbl_dev");
    assert_eq!(screen.made(), [r#"run rnbl_dev Some("t1")"#]);
    let again = Running::new(
        screen.opened.workspace.clone(),
        &screen.saved,
        "p1",
        None,
        screen.asked.clone(),
        &screen.opened.scope,
    );
    assert_eq!(again.place().key, "task:t1");
    let none = |launches| {
        again.tell(Have {
            runnables: runnables(),
            launches,
            tasks: Some(vec![]),
            now: NOW.to_owned(),
            ..Have::default()
        })
    };
    // Something of it still runs: it stays, so it can be stopped.
    none(vec![launch(json!({ "taskId": "t1" }))]);
    assert_eq!(again.place().key, "task:t1");
    none(vec![]);
    assert_eq!(again.place().key, "main");
}

#[test]
fn takes_a_branch_picked_as_the_projects_work_toward_and_makes_one_the_remote_does_not_have() {
    let screen = Screen::one(None);
    screen.opened.calls.accept("SetRepository");
    screen
        .opened
        .calls
        .answer("CreateBranch", |asked| Ok(asked["branch"].clone()));
    screen.running.picks(branch("release/0.8.0", None));
    // Run's own place runs it, at once: no fetched copy of the branch.
    let place = screen.running.place();
    assert_eq!(
        (place.kind, place.label.as_str()),
        (PlaceKind::Main, "release/0.8.0")
    );
    screen.running.runs("rnbl_dev");
    assert_eq!(screen.made(), ["run rnbl_dev None"]);
    screen.opened.runtime.run();
    let toward = |at: usize| {
        let made = screen.opened.calls.made_of("SetRepository");
        (
            made[at]["repositoryId"].clone(),
            made[at]["workToward"].clone(),
        )
    };
    assert_eq!(toward(0), (json!("repo_api"), json!("release/0.8.0")));
    screen.running.creates("release/0.9.0", None);
    assert_eq!(screen.running.place().label, "release/0.9.0");
    screen.opened.runtime.run();
    let made = screen.opened.calls.made_of("CreateBranch");
    assert_eq!(made[0]["branch"], json!("release/0.9.0"));
    assert_eq!(toward(1), (json!("repo_api"), json!("release/0.9.0")));
    // The default, picked, is none.
    screen.running.picks(branch("main", None));
    screen.opened.runtime.run();
    assert_eq!(toward(2), (json!("repo_api"), Value::Null));
}

#[test]
fn opens_at_a_branch_a_run_goes_on_so_the_run_can_be_stopped() {
    let screen = Screen::one(None);
    screen.opened.calls.accept("SetRepository");
    let goes = json!({ "branch": "release/0.8.0", "where": "release/0.8.0" });
    screen.tell(vec![launch(goes)]);
    screen.running.picks(branch("release/0.8.0", None));
    screen.opened.runtime.run();
    assert_eq!(screen.opened.calls.made_of("SetRepository").len(), 1);
    screen.running.stops("rnbl_dev");
    assert_eq!(screen.made(), ["stop proc_1"]);
}

#[test]
fn says_while_a_run_goes_on_the_old_branch_that_the_next_takes_the_new_one() {
    let screen = Screen::one(Some("release/0.8.0"));
    screen.tell(vec![launch(json!({}))]);
    let now = screen.running.switcher().expect("the picker");
    assert_eq!(
        now.note.as_deref(),
        Some("bun run dev runs on main until stopped. The next run takes release/0.8.0.")
    );
    assert_eq!(now.create_from.as_deref(), Some("main"));
    assert_eq!(now.repositories, None);
    let main = &now.places[0];
    assert_eq!(main.running, Some(vec!["bun run dev".to_owned()]));
}

#[test]
fn groups_the_picker_by_repository_and_picks_a_branch_in_one_only() {
    let screen = Screen::new(
        vec![
            repository("api", "kestrel-api", Some("main"), Some("fix/redirects")),
            repository("web", "kestrel-web", Some("develop"), None),
            repository("infra", "kestrel-infra", Some("master"), None),
        ],
        None,
    );
    screen.opened.calls.accept("SetRepository");
    let unconnected = |mut one: Value| {
        one["unconnected"] = json!("gitlab.fnt.example");
        one
    };
    screen.offers(
        json!([
            refs("kestrel-api", json!([]), &["main", "fix/redirects"], false),
            unconnected(refs(
                "kestrel-web",
                json!([]),
                &["develop", "fix/redirects"],
                false
            )),
            unconnected(refs("kestrel-infra", json!([]), &["master"], false)),
        ]),
        json!([]),
    );
    screen.running.opens(true);
    screen.opened.runtime.run();
    let now = screen.running.switcher().expect("the picker");
    assert_eq!(
        now.current.label,
        "kestrel-api: fix/redirects · 2 on defaults"
    );
    assert_eq!(now.hosts, ["gitlab.fnt.example"], "named once");
    assert_eq!(now.create_from, None, "they share no default");
    assert_eq!(
        now.repositories.expect("each repository")[0],
        RunRepository {
            name: "kestrel-api".to_owned(),
            default_branch: "main".to_owned(),
            branch: "fix/redirects".to_owned()
        }
    );
    screen
        .running
        .picks(branch("fix/redirects", Some("kestrel-web")));
    screen.opened.runtime.run();
    let made = screen.opened.calls.made_of("SetRepository");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["repositoryId"], json!("web"));
}

#[test]
fn searches_the_host_for_words_and_never_for_a_number() {
    assert!(searchable("older"));
    for none in ["a", "", "41", "#41", "!41"] {
        assert!(!searchable(none), "{none}");
    }
}

#[test]
fn searches_for_what_was_typed_before_the_remotes_answered() {
    let screen = Screen::one(None);
    screen.offers(
        json!([refs("kestrel-api", json!([]), &["main"], true)]),
        json!([refs(
            "kestrel-api",
            json!([pull(7, "Older one")]),
            &[],
            false
        )]),
    );
    screen.opened.calls.hold("GetRunnableRefs");
    screen.running.opens(true);
    screen.opened.runtime.run();
    screen.running.types("older");
    screen.opened.runtime.adjust(300);
    assert!(screen.opened.calls.let_go("GetRunnableRefs"));
    screen.opened.runtime.run();
    let asked = screen.opened.calls.made_of("GetRunnableRefs");
    assert_eq!(asked.len(), 2, "searched, now it says there is more");
    assert_eq!(asked[1]["text"], "older");
    screen.opened.calls.let_go("GetRunnableRefs");
    screen.opened.runtime.run();
    let now = screen.running.switcher().expect("on the project");
    assert!(!now.searching);
    assert!(
        now.remote
            .expect("asked")
            .iter()
            .any(|one| matches!(one, BranchChoice::Pull { number: 7, .. }))
    );
}

#[test]
fn a_dialog_kept_late_closes_none_opened_since() {
    use althar_kit_setup::runnables::AddWay;
    use althar_window::features::runs::dialogs_view::{RunDialog, RunDialogs};
    use althar_window::features::runs::model::RunsModel;
    use althar_window::model::State;

    let on = opened();
    let dialogs = RunDialogs {
        opened: Rc::default(),
        model: RunsModel::new(on.workspace.clone(), "p1", &on.scope),
        showing: State::new(None, &on.scope),
        on_ask: Rc::new(|_, _| {}),
        after_edit: None,
    };
    dialogs.show(Some(RunDialog::Add(AddWay::Type)));
    let first = dialogs.closes();
    dialogs.show(None);
    dialogs.show(Some(RunDialog::Add(AddWay::Type)));
    first();
    assert!(dialogs.showing.cloned().is_some());
    dialogs.closes()();
    assert!(dialogs.showing.cloned().is_none());
}
