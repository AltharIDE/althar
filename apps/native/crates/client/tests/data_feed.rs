//! The window's cache beside its store (`data/feed.test.ts`): what a change the store hears ends, read again gathered
//! or only marked, a read under way when a change came read once more, what happens now as it comes, and the screens
//! hearing every change from when they listen.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::reads::{Again, Feed, Read, ReadKey, Reads};
use althar_client::reads::{GATHER, Heard, SAID_KEPT, Touching};
use althar_client::testing::FakeCalls;
use althar_contract::{
    AutomationSnapshot, CloudPlace, CoordinatorSnapshot, Lane, NoPayload, PlanUsage,
    ThreadSnapshot, calls,
};
use althar_store::testing::TestRuntime;
use futures_lite::future::FutureExt;
use serde_json::json;

/// The workspace's id, which names its own log.
const HOME: &str = "home_11111111111111111111111111111111";

struct Bed {
    rt: TestRuntime,
    fake: FakeCalls,
    reads: Reads,
    feed: Feed,
    /// Every read a probe made, by its label and the lane it went in.
    log: Rc<RefCell<Vec<(String, Lane)>>>,
    shown: RefCell<Vec<Box<dyn Any>>>,
}

fn bed() -> Bed {
    let rt = TestRuntime::new();
    let fake = FakeCalls::new();
    fake.answer_with::<calls::GetCloudPlaces>(Vec::<CloudPlace>::new());
    let reads = Reads::new(fake.calls(), rt.runtime());
    let feed = Feed::new(&reads, &rt.runtime());
    // The watch of what happens now starts listening for the first time: nothing is read again for it.
    feed.watch_started();
    Bed {
        rt,
        fake,
        reads,
        feed,
        log: Rc::default(),
        shown: RefCell::default(),
    }
}

fn key(name: &'static str, of: &[&str]) -> ReadKey {
    of.iter()
        .fold(ReadKey::new(name), |key, part| key.and(part))
}

fn label(key: &ReadKey) -> String {
    let of: Vec<String> = key.of.iter().flatten().cloned().collect();
    if of.is_empty() {
        key.name.to_owned()
    } else {
        format!("{}:{}", key.name, of.join(":"))
    }
}

fn change(kind: &str, id: &str, thread: Option<&str>, project: Option<&str>) -> Heard {
    Heard::changed(Touching::new(kind, id, thread, project))
}

impl Bed {
    /// A read that answers at once with `data`, noting each time it is read and in which lane.
    fn read<T: Clone + 'static>(&self, name: &'static str, of: &[&str], data: T) -> Read<T> {
        let key = key(name, of);
        let log = self.log.clone();
        Read::new(key.clone(), move |_, lane| {
            log.borrow_mut().push((label(&key), lane));
            let data = data.clone();
            async move { Ok(data) }.boxed_local()
        })
    }

    fn plain(&self, name: &'static str, of: &[&str]) -> Read<()> {
        self.read(name, of, ())
    }

    /// A read the test lets answer (`let_go`): every one of them is the fake's one call.
    fn held(&self, name: &'static str, of: &[&str]) -> Read<Vec<CloudPlace>> {
        Read::call::<calls::GetCloudPlaces>(key(name, of), NoPayload)
    }

    /// How many times a probe was read.
    fn count(&self, label_of: &str) -> usize {
        self.log
            .borrow()
            .iter()
            .filter(|(read, _)| read == label_of)
            .count()
    }

    fn lanes(&self, label_of: &str) -> Vec<Lane> {
        self.log
            .borrow()
            .iter()
            .filter(|(read, _)| read == label_of)
            .map(|(_, lane)| *lane)
            .collect()
    }

    /// What the cache holds of a read: it is read once, as a screen first asks.
    fn have<T: 'static>(&self, read: &Read<T>) {
        let reads = self.reads.clone();
        let read = read.clone();
        self.rt
            .finish(async move { reads.ensure(&read).await.map(|_| ()) })
            .ok();
    }

    /// A screen shows it.
    fn show<T: 'static>(&self, read: &Read<T>) -> usize {
        let watch = self.reads.watch(read, true, || {});
        self.rt.run();
        let mut shown = self.shown.borrow_mut();
        shown.push(Box::new(watch));
        shown.len() - 1
    }

    /// Every screen stops showing what it showed.
    fn hide(&self) {
        self.shown.borrow_mut().clear();
    }

    fn emit(&self, event: Heard) {
        self.feed.heard(&event);
    }

    fn settle(&self) {
        self.rt.adjust(GATHER + 10);
    }

    fn stale(&self, key: &ReadKey) -> bool {
        self.reads.standing(key).expect("it is held").stale
    }

    /// Reads it anew, so it is not marked.
    fn fresh<T: 'static>(&self, read: &Read<T>) {
        self.reads.remove(&read.key);
        self.have(read);
    }

    fn made(&self) -> usize {
        self.fake.made_of("GetCloudPlaces").len()
    }
}

fn thread_of(project: &str) -> ThreadSnapshot {
    let mut snapshot = ThreadSnapshot::default();
    snapshot.project.id = project.to_owned();
    snapshot
}

fn automation_of(id: &str, project: &str) -> AutomationSnapshot {
    serde_json::from_value(json!({
        "cursor": 6,
        "automation": {
            "id": id, "projectId": project, "name": "", "prompt": "",
            "schedule": {"every": "pullRequestMerged"}, "work": "task", "state": "on",
            "pausedBy": null, "pauseReason": null, "nextAt": null, "latest": [], "runs": [],
            "allPaused": false, "postsReviews": false,
            "definition": {
                "name": "", "prompt": "", "schedule": {"every": "changesRequested"}, "zone": "UTC",
                "lead": {"agentId": "a", "model": "m"}, "work": {"kind": "review", "reviewRequested": null},
                "allowEverything": true, "minutes": 6, "late": "once"
            }
        }
    }))
    .expect("an automation page")
}

#[test]
fn hears_what_the_workspace_says_and_passes_every_change_to_whoever_listens_from_then_on() {
    let bed = bed();
    let heard = Rc::new(RefCell::new(Vec::new()));
    bed.emit(change("task", "t0", None, None));
    let into = heard.clone();
    let id = bed.feed.listen(move |event| {
        into.borrow_mut().push(match event {
            Heard::Changed { touching, .. } => touching.aggregate_id.clone(),
            Heard::Other { thread_id } => thread_id.clone().unwrap_or_default(),
            _ => "other".to_owned(),
        })
    });
    bed.emit(change("task", "t1", None, None));
    bed.emit(Heard::Other {
        thread_id: Some("i1".into()),
    });
    bed.feed.unlisten(id);
    bed.emit(change("task", "t2", None, None));
    assert_eq!(*heard.borrow(), ["t1", "i1"]);
}

#[test]
fn puts_plan_usage_in_the_cache_as_it_comes_whole_and_tells_whoever_listens() {
    let bed = bed();
    let heard = Rc::new(Cell::new(0));
    let into = heard.clone();
    bed.feed.listen(move |event| {
        if matches!(event, Heard::PlanUsage(_)) {
            into.set(into.get() + 1)
        }
    });
    let usage = PlanUsage {
        endings: Some(Vec::new()),
        ..Default::default()
    };
    let plan = key("planUsage", &[]);
    bed.emit(Heard::PlanUsage(usage.clone()));
    assert_eq!(bed.reads.get::<PlanUsage>(&plan).as_deref(), Some(&usage));
    bed.emit(Heard::PlanUsage(PlanUsage::default()));
    assert_eq!(
        bed.reads.get::<PlanUsage>(&plan).as_deref(),
        Some(&PlanUsage::default())
    );
    assert_eq!(heard.get(), 2);
    // Nothing is read: what it carries is all there is.
    assert_eq!(bed.made(), 0);
}

#[test]
fn reads_plan_usage_again_when_the_watch_starts_listening_again_not_the_first_time() {
    let bed = bed();
    let plan = bed.plain("planUsage", &[]);
    bed.have(&plan);
    assert_eq!(bed.count("planUsage"), 1);
    bed.feed.watch_started();
    bed.rt.run();
    assert_eq!(bed.count("planUsage"), 1);
    // Off screen it is only marked, for its next visit.
    assert!(bed.stale(&plan.key));
}

#[test]
fn refreshes_visible_task_folders_when_a_project_run_ends() {
    let bed = bed();
    let folders = bed.plain("folders", &[]);
    bed.have(&folders);
    bed.show(&folders);
    bed.emit(Heard::Launches {
        project_id: "p1".into(),
    });
    bed.settle();
    assert_eq!(bed.count("folders"), 2);
}

// Off screen, these used to be read again too, on every card an agent's edit moved: every board the window ever opened,
// on the runtime's one thread. They are marked instead, and read as the person goes back.
#[test]
fn reads_again_what_a_change_ends_while_it_shows_gathered_marks_what_doesnt_for_its_next_visit_and_nothing_else()
 {
    let bed = bed();
    let projects = bed.plain("projects", &[]);
    let home = bed.plain("home", &[]);
    let connections = bed.plain("connections", &[]);
    for read in [&projects, &home, &connections] {
        bed.have(read);
    }
    bed.show(&projects);
    bed.show(&home);
    // A burst of changes to tasks in p1, two of whose cards came out different, reads each once.
    bed.emit(change("task", "t1", Some("th1"), Some("p1")));
    bed.emit(change("run", "r1", Some("th1"), Some("p1")));
    bed.emit(change("card", "t1", Some("th1"), Some("p1")));
    bed.emit(change("card", "t2", Some("th2"), Some("p1")));
    bed.settle();
    assert_eq!(bed.count("projects"), 2);
    assert_eq!(bed.count("home"), 2);
    assert_eq!(bed.count("connections"), 1);

    // A change of a task that left its card as it was reads nothing of Home, whatever it is of.
    for kind in [
        "thread_item",
        "node_attempt",
        "external_link",
        "conflict_resolution",
        "finding",
    ] {
        bed.emit(change(kind, &format!("{kind}1"), Some("th1"), Some("p1")));
    }
    bed.settle();
    assert_eq!(bed.count("home"), 2);

    // A connection reads the connections again, which show in other windows too, on screen or not.
    bed.emit(change("connection", "c1", None, None));
    bed.settle();
    assert_eq!(bed.count("connections"), 2);

    // Off screen, the same burst only marks them, for their next visit.
    bed.hide();
    let listed = bed.count("projects");
    bed.emit(change("card", "t1", Some("th1"), Some("p1")));
    bed.emit(change("card", "t2", Some("th2"), Some("p2")));
    bed.settle();
    assert_eq!(bed.count("projects"), listed);
    assert_eq!(bed.count("home"), 2);
    assert!(bed.stale(&projects.key) && bed.stale(&home.key));
}

#[test]
fn turns_a_shown_projects_ring_as_its_chats_turn_starts_and_stops_it_as_the_turn_ends_with_nothing_opened_again()
 {
    let bed = bed();
    // The runtime counts the project working only while an agent is at a turn.
    let working = Rc::new(Cell::new(0));
    let of = working.clone();
    let log = bed.log.clone();
    let projects: Read<i32> = Read::new(key("projects", &[]), move |_, lane| {
        log.borrow_mut().push(("projects".to_owned(), lane));
        let now = of.get();
        async move { Ok(now) }.boxed_local()
    });
    bed.show(&projects);
    bed.settle();
    // An idle chat, its lead waiting for the person: still.
    let ring = || bed.reads.get::<i32>(&projects.key).map(|n| *n > 0);
    assert_eq!(ring(), Some(false));
    // Spoken to: its turn is delivered, and the ring turns.
    working.set(1);
    bed.emit(change("turn_delivery", "d1", Some("th1"), Some("p1")));
    bed.settle();
    assert_eq!(ring(), Some(true));
    // Its reply over: still again.
    working.set(0);
    bed.emit(change("turn_delivery", "d1", Some("th1"), Some("p1")));
    bed.settle();
    assert_eq!(ring(), Some(false));
    assert_eq!(bed.count("projects"), 3);
}

#[test]
fn never_makes_a_place_the_person_has_been_wait_what_it_read_shows_at_once_as_they_go_back_and_is_read_again_behind_it()
 {
    let bed = bed();
    let rules = bed.held("rules", &["p1"]);
    bed.fake.hold("GetCloudPlaces");
    let reads = bed.reads.clone();
    let first = bed.rt.start({
        let rules = rules.clone();
        async move { reads.ensure(&rules).await.map(|_| ()) }
    });
    bed.rt.run();
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();
    assert!(first.take().is_ok());
    bed.emit(change("policy", "pol1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.made(), 1);
    // Going back: what was read shows at once, while the runtime reads it again.
    assert!(bed.reads.get::<Vec<CloudPlace>>(&rules.key).is_some());
    bed.show(&rules);
    assert_eq!(bed.made(), 2);
    assert!(
        bed.reads.get::<Vec<CloudPlace>>(&rules.key).is_some(),
        "still there as it is read again"
    );
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();
    assert!(!bed.stale(&rules.key));
}

#[test]
fn reads_again_at_once_what_shows_and_behind_where_a_press_goes_past_only_what_reads_off_screen_too()
 {
    let bed = bed();
    let projects = bed.plain("projects", &[]);
    let thread = bed.read("thread", &["th1"], thread_of("p1"));
    let connections = bed.plain("connections", &[]);
    // As a screen first reads them: not behind.
    bed.have(&projects);
    bed.have(&thread);
    bed.have(&connections);
    bed.show(&projects);
    bed.show(&thread);
    bed.log.borrow_mut().clear();
    // As the feed reads them again: a project renamed.
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.settle();
    // What shows is read at once: the projects, and the thread, which says its project's name. The connections, which
    // the project's change moves and no screen shows, behind.
    assert_eq!(bed.lanes("projects"), [Lane::Immediate]);
    assert_eq!(bed.lanes("thread:th1"), [Lane::Immediate]);
    assert_eq!(bed.lanes("connections"), [Lane::Background]);
}

#[test]
fn reads_the_connections_again_when_a_project_changes_which_says_where_its_code_is() {
    let bed = bed();
    let connections = bed.plain("connections", &[]);
    bed.have(&connections);
    // Repositories added or left out, a rename, a removal: each is a project's change.
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.count("connections"), 2);
}

#[test]
fn reads_the_projects_and_the_home_again_as_a_project_is_archived_which_comes_on_its_own_log_alone()
{
    let bed = bed();
    let projects = bed.plain("projects", &[]);
    let home = bed.plain("home", &[]);
    bed.show(&projects);
    bed.show(&home);
    bed.settle();
    let before = (bed.count("projects"), bed.count("home"));
    // The project's change, on the project's log: the workspace's holds none of a project's.
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.settle();
    assert_eq!(
        (bed.count("projects"), bed.count("home")),
        (before.0 + 1, before.1 + 1)
    );
}

#[test]
fn reads_the_home_again_only_while_it_shows_for_a_permission_the_rules_answered_too_off_screen_on_its_next_visit()
 {
    let bed = bed();
    let home = bed.plain("home", &[]);
    bed.have(&home);
    bed.emit(change("decision", "d1", Some("th1"), Some("p1")));
    bed.settle();
    assert_eq!(bed.count("home"), 1);
    assert!(bed.stale(&home.key));
    // Gathered with a change that moves more of it, it is still only marked off screen.
    bed.emit(change("decision", "d2", Some("th1"), Some("p1")));
    bed.emit(change("card", "t1", Some("th1"), Some("p1")));
    bed.settle();
    assert_eq!(bed.count("home"), 1);
    // Shown, it reads what it was marked for, and after that each change at once.
    bed.show(&home);
    assert_eq!(bed.count("home"), 2);
    bed.emit(change("decision", "d3", Some("th1"), Some("p1")));
    bed.settle();
    assert_eq!(bed.count("home"), 3);
}

#[test]
fn marks_a_thread_out_of_date_for_its_next_visit_without_reading_it_now() {
    let bed = bed();
    let one = bed.read("thread", &["th1"], thread_of("p1"));
    let two = bed.read("thread", &["th2"], thread_of("p1"));
    bed.have(&one);
    bed.have(&two);
    bed.emit(change("thread_item", "i1", Some("th1"), None));
    bed.settle();
    assert!(bed.stale(&one.key));
    assert!(!bed.stale(&two.key));
    assert_eq!(bed.log.borrow().len(), 2);
    // The next visit reads it, and it is current again.
    bed.show(&one);
    assert_eq!(bed.count("thread:th1"), 2);
    assert!(!bed.stale(&one.key));
}

#[test]
fn marks_a_coordinator_by_its_own_thread_its_projects_cards_and_any_connection() {
    let bed = bed();
    let head = CoordinatorSnapshot {
        thread_id: "coordinator-thread".into(),
        ..Default::default()
    };
    let coordinator = bed.read("coordinator", &["p1"], head);
    let marks = |event: Heard| {
        bed.fresh(&coordinator);
        assert!(!bed.stale(&coordinator.key));
        bed.emit(event);
        bed.stale(&coordinator.key)
    };
    assert!(marks(change(
        "thread_item",
        "i1",
        Some("coordinator-thread"),
        None
    )));
    assert!(marks(change("run", "r1", Some("th9"), Some("p1"))));
    assert!(marks(change("connection", "c1", None, None)));
    assert!(!marks(change("run", "r1", Some("th9"), Some("p2"))));
    assert!(!marks(change("thread_item", "i1", Some("th9"), Some("p1"))));
}

#[test]
fn reads_a_projects_repositories_again_only_while_they_show_as_a_connection_changes_too_and_marks_its_threads_when_it_is_renamed()
 {
    let bed = bed();
    // A task on screen reads its project's new name at once.
    let thread = bed.read("thread", &["th1"], thread_of("p1"));
    bed.show(&thread);
    assert_eq!(bed.count("thread:th1"), 1);
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.rt.run();
    assert_eq!(bed.count("thread:th1"), 2);
    bed.hide();

    let repositories = bed.plain("repositories", &["p1"]);
    let coordinator = bed.read("coordinator", &["p1"], CoordinatorSnapshot::default());
    bed.have(&repositories);
    bed.have(&coordinator);
    bed.show(&repositories);
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.count("repositories:p1"), 2);
    // The thread and the coordinator say the project's name: read again on their next visit.
    assert!(bed.stale(&thread.key));
    assert!(bed.stale(&coordinator.key));
    // Another project's change touches neither.
    bed.fresh(&thread);
    bed.emit(change("project", "p2", None, Some("p2")));
    bed.settle();
    assert!(!bed.stale(&thread.key));
    assert_eq!(bed.count("repositories:p1"), 2);
    // A code host connected, which no project names, says where any project's work goes.
    bed.emit(change("connection", "c1", None, None));
    bed.settle();
    assert_eq!(bed.count("repositories:p1"), 3);
    bed.hide();
    // Off screen, a task made in it marks them for the next visit.
    bed.emit(change("task", "t1", Some("th1"), Some("p1")));
    bed.settle();
    assert_eq!(bed.count("repositories:p1"), 3);
    assert!(bed.stale(&repositories.key));
}

#[test]
fn reads_the_skills_again_when_one_changes_on_screen_or_not_so_another_window_shows_it_too() {
    let bed = bed();
    let skills = bed.plain("skills", &[]);
    bed.have(&skills);
    bed.emit(change("skill", "brainstorming", None, None));
    bed.settle();
    assert_eq!(bed.count("skills"), 2);
    // Nothing else reads them again.
    bed.emit(change("task", "t1", Some("th1"), Some("p1")));
    bed.settle();
    assert_eq!(bed.count("skills"), 2);
}

#[test]
fn reads_a_projects_rules_again_when_they_change_as_an_answer_kept_as_a_rule_changes_them_only_while_they_show()
 {
    let bed = bed();
    let rules = bed.plain("rules", &["p1"]);
    bed.have(&rules);
    bed.show(&rules);
    bed.emit(change("policy", "pol1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.count("rules:p1"), 2);
    bed.hide();
    bed.emit(change("policy", "pol2", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.count("rules:p1"), 2);
    assert!(bed.stale(&rules.key));
}

#[test]
fn reads_a_projects_automations_again_as_one_changes_or_runs_and_the_page_of_the_one_it_is_only_while_they_show()
 {
    let bed = bed();
    let automations = bed.plain("automations", &["p1"]);
    let page =
        |id: &'static str, project: &str| bed.read("automation", &[id], automation_of(id, project));
    let (one, two, nine) = (
        page("auto1", "p1"),
        page("auto2", "p1"),
        page("auto9", "p2"),
    );
    let coordinator = bed.read("coordinator", &["p1"], CoordinatorSnapshot::default());
    bed.have(&automations);
    bed.have(&one);
    bed.have(&two);
    bed.have(&nine);
    bed.have(&coordinator);
    bed.show(&automations);
    bed.show(&one);
    bed.show(&two);
    bed.show(&nine);
    let pages = |bed: &Bed| -> Vec<String> {
        bed.log
            .borrow()
            .iter()
            .filter(|(read, _)| read.starts_with("automation:"))
            .map(|(read, _)| read.clone())
            .collect()
    };
    let before = pages(&bed).len();
    // One changed: the tab, and its own page.
    bed.emit(change("automation", "auto1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.count("automations:p1"), 2);
    assert_eq!(&pages(&bed)[before..], ["automation:auto1"]);
    // The coordinator's cards of it say where it stands.
    assert!(bed.stale(&coordinator.key));
    // One ran: the tab, and every page of the project's, as a run is said by its occurrence.
    let before = pages(&bed).len();
    bed.emit(change("automation_occurrence", "occ1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.count("automations:p1"), 3);
    let mut ran = pages(&bed)[before..].to_vec();
    ran.sort();
    assert_eq!(ran, ["automation:auto1", "automation:auto2"]);
    // A task's call opened or answered changes whether its automation needs the person.
    let before = pages(&bed).len();
    bed.emit(change("attention_request", "attn1", Some("t1"), Some("p1")));
    bed.settle();
    assert_eq!(bed.count("automations:p1"), 4);
    let mut asked = pages(&bed)[before..].to_vec();
    asked.sort();
    assert_eq!(asked, ["automation:auto1", "automation:auto2"]);
    bed.hide();
    // Off screen, only marked for the next visit.
    bed.emit(change("automation", "auto1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.count("automations:p1"), 4);
    assert!(bed.stale(&automations.key));
    assert!(bed.stale(&one.key));
}

#[test]
fn marks_a_projects_threads_when_its_rules_change_by_whose_switch_its_tasks_allow_everything() {
    let bed = bed();
    let thread = bed.read("thread", &["th1"], thread_of("p1"));
    bed.have(&thread);
    bed.emit(change("policy", "pol1", None, Some("p1")));
    bed.settle();
    // Its threads are read on their next visit; a task on screen reads its own head.
    assert!(bed.stale(&thread.key));
    assert_eq!(bed.count("thread:th1"), 1);
    // Another project's rules touch neither.
    bed.fresh(&thread);
    bed.emit(change("policy", "pol2", None, Some("p2")));
    bed.settle();
    assert!(!bed.stale(&thread.key));
}

#[test]
fn reads_again_only_what_a_log_the_workspace_cant_go_on_with_moves_a_projects_or_the_workspaces_own_the_rest_as_they_were()
 {
    let bed = bed();
    let projects = bed.plain("projects", &[]);
    let home = bed.plain("home", &[]);
    let (rules1, rules2) = (bed.plain("rules", &["p1"]), bed.plain("rules", &["p2"]));
    let connections = bed.plain("connections", &[]);
    let thread = bed.read("thread", &["th1"], thread_of("p1"));
    let coordinator = bed.read("coordinator", &["p1"], CoordinatorSnapshot::default());
    for read in [&projects, &home, &rules1, &rules2, &connections] {
        bed.have(read);
    }
    bed.have(&thread);
    bed.have(&coordinator);
    for read in [&projects, &home, &rules1, &rules2, &connections] {
        bed.show(read);
    }
    bed.show(&thread);
    // p1's: its rules, its thread whole, its coordinator for its next visit, and the projects and the home, which show
    // its cards; not p2's rules, nor the connections. Its board is the store's, which reads it again itself.
    bed.emit(Heard::SnapshotRequired { log: "p1".into() });
    bed.settle();
    assert_eq!((bed.count("rules:p1"), bed.count("rules:p2")), (2, 1));
    assert_eq!(bed.count("thread:th1"), 2);
    assert!(bed.stale(&coordinator.key));
    assert_eq!((bed.count("projects"), bed.count("home")), (2, 2));
    assert_eq!(bed.count("connections"), 1);
    // The workspace's own: the projects, the home and the connections, and no project's rules or thread.
    bed.emit(Heard::SnapshotRequired { log: HOME.into() });
    bed.settle();
    assert_eq!((bed.count("projects"), bed.count("home")), (3, 3));
    assert_eq!(bed.count("connections"), 2);
    assert_eq!(bed.count("rules:p1") + bed.count("rules:p2"), 3);
    assert_eq!(bed.count("thread:th1"), 2);
}

#[test]
fn reads_once_more_what_was_being_read_when_a_change_touched_it_while_it_shows_marks_it_where_it_doesnt()
 {
    let bed = bed();
    bed.fake.hold("GetCloudPlaces");
    let projects = bed.held("projects", &[]);
    bed.show(&projects);
    assert_eq!(bed.made(), 1);
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();
    bed.settle();
    // The first read, and one more for the change it may have missed; not a third when the gathered changes are read.
    assert_eq!(bed.made(), 2);
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();

    // A read begun after a change holds it: nothing more.
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.settle();
    assert_eq!(bed.made(), 3);
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();
    bed.settle();
    assert_eq!(bed.made(), 3);
    bed.hide();

    // Off screen, a read under way as a change touched it is marked as it lands, for the next visit.
    let reading = bed.reads.fetch(&projects, Lane::Immediate);
    let reading = bed.rt.start(async move { reading.await.map(|_| ()) });
    bed.rt.run();
    assert_eq!(bed.made(), 4);
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();
    assert!(reading.take().is_ok());
    bed.settle();
    assert_eq!(bed.made(), 4);
    assert!(bed.stale(&projects.key));
}

#[test]
fn lets_a_read_under_way_land_while_what_it_shows_keeps_changing_then_reads_it_once_more() {
    let bed = bed();
    bed.fake.hold("GetCloudPlaces");
    let projects = bed.held("projects", &[]);
    let reads = bed.reads.clone();
    let first = bed.rt.start({
        let projects = projects.clone();
        async move { reads.ensure(&projects).await.map(|_| ()) }
    });
    bed.rt.run();
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();
    assert!(first.take().is_ok());
    bed.show(&projects);
    // Its cards change, and keep changing a moment apart, longer than the board takes to read.
    for n in 1..=5 {
        bed.emit(change(
            "card",
            &format!("t{n}"),
            Some(&format!("th{n}")),
            Some("p1"),
        ));
        bed.settle();
    }
    // The read under way is let finish: what it read shows, rather than each gathered change cutting it short.
    assert_eq!(bed.made(), 2);
    bed.fake.let_go("GetCloudPlaces");
    bed.settle();
    // One read under way, and one more as it ends, for what changed while it ran.
    assert_eq!(bed.made(), 3);
    bed.fake.let_go("GetCloudPlaces");
    bed.settle();
    assert_eq!(bed.made(), 3);
}

/// Pressed again as a read begun before was landing, what it brought went back over the press.
#[test]
fn holds_a_read_back_while_a_press_that_changes_it_is_on_its_way_then_reads_it_once() {
    let bed = bed();
    let kept = Rc::new(Cell::new(1));
    let (begun, ends) = async_channel::unbounded::<()>();
    let count = Rc::new(Cell::new(0));
    let read = Read::new(key("settings", &[]), {
        let (kept, count) = (kept.clone(), count.clone());
        move |_, _| {
            count.set(count.get() + 1);
            // What the workspace says is what it kept as it was asked.
            let (says, ends) = (kept.get(), ends.clone());
            async move {
                ends.recv().await.ok();
                Ok(says)
            }
            .boxed_local()
        }
    });
    let shown = bed.show(&read);
    begun.try_send(()).unwrap();
    bed.rt.run();
    let says = || bed.reads.get::<i32>(&read.key).map(|says| *says);
    assert_eq!((shown, says(), count.get()), (0, Some(1), 1));

    // A change is heard and read; before it lands, the person presses.
    bed.reads
        .invalidate(&read.key, Again::Shown, Lane::Immediate);
    bed.rt.run();
    let (first, second) = (bed.reads.hold(&read.key), bed.reads.hold(&read.key));
    bed.reads.set::<i32>(&read.key, |_| Some(3));
    begun.try_send(()).unwrap();
    bed.rt.run();
    assert_eq!((says(), count.get()), (Some(3), 2));

    // Heard of again, it waits for both presses, then is read once, with what they changed.
    bed.reads
        .invalidate(&read.key, Again::Shown, Lane::Immediate);
    drop(first);
    bed.rt.run();
    assert_eq!((says(), count.get()), (Some(3), 2));
    kept.set(3);
    drop(second);
    begun.try_send(()).unwrap();
    bed.rt.run();
    assert_eq!((says(), count.get()), (Some(3), 3));
    assert!(!bed.stale(&read.key));
}

#[test]
fn forgets_a_read_the_cache_lets_go_so_reads_keyed_anew_each_time_dont_pile_up() {
    let bed = bed();
    let rules: Vec<_> = ["p1", "p2", "p3"]
        .iter()
        .map(|id| bed.plain("rules", &[id]))
        .collect();
    for read in &rules {
        bed.have(read);
    }
    for id in ["p1", "p2", "p3"] {
        bed.emit(change("policy", "pol1", None, Some(id)));
    }
    bed.settle();
    let all = bed.feed.remembered();
    assert!(all >= 3);
    for read in &rules {
        bed.reads.remove(&read.key);
    }
    assert_eq!(bed.feed.remembered(), all - 3);
    for key in bed.reads.all() {
        bed.reads.remove(&key);
    }
    assert_eq!(bed.feed.remembered(), 0);
}

#[test]
fn marks_a_thread_again_when_it_was_being_read_as_a_change_touched_it() {
    let bed = bed();
    bed.fake.hold("GetCloudPlaces");
    let thread = bed.held("thread", &["th1"]);
    let reads = bed.reads.clone();
    let reading = bed.rt.start({
        let thread = thread.clone();
        async move { reads.fetch(&thread, Lane::Immediate).await.map(|_| ()) }
    });
    bed.rt.run();
    bed.emit(change("thread_item", "i1", Some("th1"), None));
    bed.fake.let_go("GetCloudPlaces");
    bed.rt.run();
    assert!(reading.take().is_ok());
    assert!(bed.stale(&thread.key));
}

#[test]
fn says_what_a_screen_that_stopped_listening_missed_anything_on_its_thread_and_what_its_threads_hold_of_its_project()
 {
    let bed = bed();
    let missed = |since| bed.feed.missed(since, "th1", "p1");
    let hid = bed.feed.now();
    // Another task's thread at work, in the same project and in another, and its project's terminals: nothing of it.
    bed.emit(change("thread_item", "i1", Some("th2"), None));
    bed.emit(change("card", "t2", Some("th2"), None));
    bed.emit(change("task", "t3", Some("th3"), Some("p2")));
    bed.emit(Heard::Other {
        thread_id: Some("th2".into()),
    });
    bed.emit(Heard::Other { thread_id: None });
    bed.emit(Heard::PlanUsage(PlanUsage::default()));
    assert!(!missed(hid));
    let said = [
        change("thread_item", "i2", Some("th1"), None),
        change("card", "t1", Some("th1"), None),
        // A context, a background, a stream of the thread.
        Heard::Other {
            thread_id: Some("th1".into()),
        },
        Heard::Launches {
            project_id: "p1".into(),
        },
        change("policy", "p1", None, Some("p1")),
        change("project", "p1", None, Some("p1")),
    ];
    for event in said {
        let before = bed.feed.now();
        bed.emit(event);
        assert!(missed(before));
        // Only what came after it asks from.
        assert!(!missed(bed.feed.now()));
    }
    // Another project's rules are not its own.
    let before = bed.feed.now();
    bed.emit(change("policy", "p2", None, Some("p2")));
    assert!(!missed(before));
}

#[test]
fn says_a_screen_missed_anything_once_the_watch_broke_the_workspace_refused_it_whole_or_its_projects_log_was_read_again()
 {
    let bed = bed();
    let missed = |since| bed.feed.missed(since, "th1", "p1");
    let hid = bed.feed.now();
    bed.feed.watch_started();
    assert!(missed(hid));
    assert!(!missed(bed.feed.now()));
    // Another project's log, or the workspace's own, read again is not its own.
    let shown = bed.feed.now();
    bed.emit(Heard::SnapshotRequired { log: "p2".into() });
    bed.emit(Heard::SnapshotRequired { log: HOME.into() });
    assert!(!missed(shown));
    bed.emit(Heard::SnapshotRequired { log: "p1".into() });
    assert!(missed(shown));
    let before = bed.feed.now();
    bed.feed.refused();
    assert!(missed(before));
}

#[test]
fn starts_again_past_the_threads_it_remembers_the_last_word_of_saying_each_screen_missed_something()
{
    let bed = bed();
    let hid = bed.feed.now();
    for i in 0..=SAID_KEPT {
        bed.emit(change(
            "thread_item",
            &format!("i{i}"),
            Some(&format!("other{i}")),
            None,
        ));
    }
    assert!(bed.feed.missed(hid, "th1", "p1"));
}

#[test]
fn tells_whoever_asks_each_time_the_watch_listens_again() {
    let bed = bed();
    let told = Rc::new(Cell::new(0));
    let into = told.clone();
    let id = bed.feed.rewatched(move || into.set(into.get() + 1));
    bed.feed.watch_started();
    assert_eq!(told.get(), 1);
    bed.feed.unrewatched(id);
    bed.feed.watch_started();
    assert_eq!(told.get(), 1);
    let into = told.clone();
    bed.feed.rewatched(move || into.set(into.get() + 1));
    bed.feed.stop();
    bed.feed.watch_started();
    assert_eq!(told.get(), 1);
}

#[test]
fn stops_hearing_either_when_told_to() {
    let bed = bed();
    let projects = bed.plain("projects", &[]);
    bed.have(&projects);
    bed.show(&projects);
    let told = Rc::new(Cell::new(0));
    let into = told.clone();
    bed.feed.listen(move |_| into.set(into.get() + 1));
    bed.emit(change("project", "p1", None, Some("p1")));
    assert_eq!(told.get(), 1);
    bed.feed.stop();
    bed.emit(change("project", "p1", None, Some("p1")));
    bed.settle();
    assert_eq!(told.get(), 1);
}

#[test]
fn reads_everything_again_and_says_each_screen_missed_something_as_the_workspace_refuses_the_watch_whole()
 {
    let bed = bed();
    let projects = bed.plain("projects", &[]);
    bed.have(&projects);
    bed.show(&projects);
    let told = Rc::new(Cell::new(0));
    let into = told.clone();
    bed.feed.rewatched(move || into.set(into.get() + 1));
    let hid = bed.feed.now();
    bed.feed.refused();
    bed.rt.run();
    assert_eq!(told.get(), 1);
    assert!(bed.feed.missed(hid, "th1", "p1"));
    // What shows is read again; what doesn't is marked.
    assert_eq!(bed.count("projects"), 2);
}

#[test]
fn a_read_tells_only_of_an_answer_that_says_something_else() {
    let bed = bed();
    let answers = Rc::new(Cell::new(1));
    let read = {
        let answers = answers.clone();
        Read::new(key("load", &[]), move |_, _| {
            let answer = answers.get();
            async move { Ok(answer) }.boxed_local()
        })
        .compared()
    };
    let told = Rc::new(Cell::new(0));
    let into = told.clone();
    let watch = bed
        .reads
        .watch(&read, true, move || into.set(into.get() + 1));
    bed.settle();
    let first = told.replace(0);
    assert!(first > 0 && watch.data().as_deref() == Some(&1));
    bed.reads.refetch(&read.key, Lane::Background);
    bed.settle();
    assert_eq!(told.get(), 0);
    answers.set(2);
    bed.reads.refetch(&read.key, Lane::Background);
    bed.settle();
    assert_eq!((told.get(), watch.data().as_deref()), (1, Some(&2)));
    // Put there by a press, or by a read made apart, as a task's files are read again as it opens.
    bed.reads.set::<i32>(&read.key, |_| Some(2));
    assert_eq!(told.get(), 1);
    bed.reads.set::<i32>(&read.key, |_| Some(3));
    assert_eq!((told.get(), watch.data().as_deref()), (2, Some(&3)));
}

#[test]
fn a_read_a_screen_waits_for_never_stays_behind_one_that_waits_for_the_screen() {
    let bed = bed();
    // As the runtime holds what goes behind until the first screen shows: it never answers.
    let read: Read<i32> = {
        let log = bed.log.clone();
        Read::new(key("head", &[]), move |_, lane| {
            log.borrow_mut().push(("head".to_owned(), lane));
            async move {
                if lane == Lane::Background {
                    std::future::pending::<()>().await;
                }
                Ok(1)
            }
            .boxed_local()
        })
    };
    // A screen is made hidden, then shown at once: read once, as what is on show.
    let watch = bed.reads.watch(&read, false, || {});
    watch.set_shown(true);
    bed.settle();
    assert_eq!(bed.lanes("head"), [Lane::Immediate]);
    assert_eq!(watch.data().as_deref(), Some(&1));

    // Made ahead, and shown once its read is already behind: it is let go of for one that isn't.
    bed.reads.remove(&read.key);
    bed.log.borrow_mut().clear();
    let watch = bed.reads.watch(&read, false, || {});
    bed.settle();
    assert_eq!(bed.lanes("head"), [Lane::Background]);
    assert!(watch.data().is_none());
    watch.set_shown(true);
    bed.settle();
    assert_eq!(bed.lanes("head"), [Lane::Background, Lane::Immediate]);
    assert_eq!(watch.data().as_deref(), Some(&1));

    // The same where another part of the screen asks for it, shown from the start.
    bed.reads.remove(&read.key);
    let ahead = bed.reads.watch(&read, false, || {});
    bed.settle();
    let shown = bed.reads.watch(&read, true, || {});
    bed.settle();
    assert_eq!(shown.data().as_deref(), Some(&1));
    assert_eq!(ahead.data().as_deref(), Some(&1));
}

#[test]
fn a_read_that_is_given_up_is_let_go_of_once_nobody_wants_it() {
    // Whether the read is still under way: what it holds is dropped with it, as the call to the workspace is.
    struct Under(Rc<Cell<usize>>);
    impl Drop for Under {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }
    let bed = bed();
    let under = Rc::new(Cell::new(0));
    let asked = Rc::new(Cell::new(0));
    let held = || {
        let (under, asked) = (under.clone(), asked.clone());
        Read::<i32>::new(key("search", &[]), move |_, _| {
            under.set(under.get() + 1);
            asked.set(asked.get() + 1);
            let under = Under(under.clone());
            async move {
                let _under = under;
                std::future::pending::<()>().await;
                Ok(1)
            }
            .boxed_local()
        })
    };

    // One of two screens gone leaves it to the other; the last one gone takes it back.
    let read = held().given_up();
    let first = bed.reads.watch(&read, true, || {});
    let second = bed.reads.watch(&read, true, || {});
    bed.settle();
    assert_eq!((under.get(), asked.get()), (1, 1));
    drop(first);
    bed.settle();
    assert_eq!(under.get(), 1);
    drop(second);
    bed.settle();
    assert_eq!(under.get(), 0);

    // Wanted again, it is asked for again.
    let again = bed.reads.watch(&read, true, || {});
    bed.settle();
    assert_eq!((under.get(), asked.get()), (1, 2));
    drop(again);
    bed.settle();
    bed.reads.remove(&read.key);

    // Any other read goes on, and its answer is kept for who asks next.
    let watch = bed.reads.watch(&held(), true, || {});
    bed.settle();
    drop(watch);
    bed.settle();
    assert_eq!(under.get(), 1);
}
