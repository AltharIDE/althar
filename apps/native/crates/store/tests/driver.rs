//! Keeping the store current with its workspace (packages/client-store/tests/sync/driver.test.ts), one for one, on a
//! clock and an executor the test steps.

mod support;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use althar_store::kept::{Kept, KeptError};
use althar_store::store::{KeptChanges, KeptState, Need, Press, Projections, Store, WAITS, Want};
use althar_store::sync::{
    AGAIN, Busy, Driver, GATHER, GetCollectionsInput, KEEP_AFTER, KEPT_UNHELD, LET_GO, Loader,
    Options, Pages, ReadFailed, Tasks, Watch, WatchFromInput, Workspace, WorkspaceCalls,
    workspace_of,
};
use althar_store::testing::{ChangeOptions, FakeWorkspace, Fault, MemoryKept, TestRuntime};
use althar_store::wire::{
    COLLECTION_PAGE, CollectionAsk, CollectionKey, CollectionsRead, ConnectionInfo, FeedPositions,
    ObjectsWanted, Refusal,
};
use futures_lite::StreamExt;
use futures_lite::future::{self, BoxedLocal, FutureExt};
use serde_json::json;
use support::*;

fn none() -> ChangeOptions {
    ChangeOptions::default()
}

fn open_driver<W: Workspace>(runtime: &TestRuntime, workspace: W, options: Options) -> Driver<W> {
    runtime.at_once(Driver::open(workspace, runtime.runtime(), options))
}

fn with_kept(kept: impl Kept + 'static) -> Options {
    Options {
        kept: Some(Rc::new(kept)),
        ..Options::default()
    }
}

fn view<W: Workspace>(
    driver: &Driver<W>,
    name: &str,
) -> Option<std::sync::Arc<althar_store::store::CollectionView>> {
    driver.snapshot().collections.get(name).cloned()
}

fn titles_in<W: Workspace>(driver: &Driver<W>, name: &str) -> Vec<String> {
    view(driver, name)
        .map(|view| titles(&view.members))
        .unwrap_or_default()
}

/// What a collection shows, as JSON, beside what a read of all of it gives now.
fn shows_fresh<W: Workspace>(
    driver: &Driver<W>,
    fake: &FakeWorkspace,
    key: &CollectionKey,
) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    let shown = view(driver, &key.name())
        .map(|view| json_of(&view.members))
        .unwrap_or_default();
    (shown, fresh_json(&fake.fresh(key)))
}

fn pick<W: Workspace>(driver: &Driver<W>, name: &str) -> (Option<bool>, Option<bool>) {
    let view = view(driver, name);
    (
        view.as_ref().map(|view| view.read),
        view.as_ref().map(|view| view.failed),
    )
}

fn presses<W: Workspace>(driver: &Driver<W>) -> Vec<String> {
    driver.snapshot().presses.to_vec()
}

fn asked_lengths(fake: &FakeWorkspace) -> Vec<usize> {
    fake.asked().iter().map(Vec::len).collect()
}

/// A workspace with a project and two tasks, and a store of it.
struct Started {
    fake: FakeWorkspace,
    runtime: TestRuntime,
    driver: Driver<FakeWorkspace>,
    project_id: String,
    first: String,
    second: String,
    open: CollectionKey,
}

fn started() -> Started {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    let first = fake.add_task(&project_id, "first", none());
    let second = fake.add_task(&project_id, "second", none());
    fake.deliver();
    let runtime = TestRuntime::new();
    let driver = open_driver(&runtime, fake.clone(), Options::default());
    let open = CollectionKey::open(project_id.clone());
    Started {
        fake,
        runtime,
        driver,
        project_id,
        first,
        second,
        open,
    }
}

/// The fake, whose reads fail while it is down.
#[derive(Clone)]
struct Flaky {
    fake: FakeWorkspace,
    down: Rc<Cell<bool>>,
}

impl Workspace for Flaky {
    type Error = Fault;

    fn get_collections(
        &self,
        asks: Vec<CollectionAsk>,
    ) -> BoxedLocal<Result<CollectionsRead, Fault>> {
        if self.down.get() {
            return future::ready(Err(Fault::Broke("down".into()))).boxed_local();
        }
        self.fake.get_collections(asks)
    }

    fn watch_from(&self, positions: FeedPositions, objects: ObjectsWanted) -> Watch<Fault> {
        self.fake.watch_from(positions, objects)
    }

    fn projections(&self) -> BoxedLocal<Result<Option<Projections>, Fault>> {
        self.fake.projections()
    }
}

fn projections_of(pairs: &[(&str, i64)]) -> Projections {
    pairs
        .iter()
        .map(|(kind, number)| ((*kind).to_owned(), *number))
        .collect()
}

// Keeping the store current.

#[test]
fn gathers_what_is_asked_within_a_moment_into_one_read() {
    let Started {
        fake,
        runtime,
        driver,
        project_id,
        first,
        ..
    } = started();
    runtime.start(driver.hold(CollectionKey::open(project_id.clone())));
    runtime.start(driver.hold(CollectionKey::settled(project_id.clone())));
    runtime.adjust(GATHER / 2);
    runtime.start(driver.hold(CollectionKey::items(fake.thread_of(&first))));
    runtime.adjust(GATHER / 2);
    idle(&driver, &fake, &runtime);
    assert_eq!(asked_lengths(&fake), [3]);
    // What comes after the moment is read apart.
    held(&driver, &fake, &runtime, CollectionKey::Projects);
    assert_eq!(asked_lengths(&fake), [3, 1]);
}

#[test]
fn shows_what_is_held_as_the_feed_sends_it_with_no_read() {
    let Started {
        fake,
        runtime,
        driver,
        project_id,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    let reads = fake.asked().len();
    fake.add_task(&project_id, "third", none());
    delivered(&driver, &fake, &runtime);
    assert_eq!(
        titles_in(&driver, &open.name()),
        ["first", "second", "third"]
    );
    assert_eq!(fake.asked().len(), reads);
}

#[test]
fn follows_a_thread_while_it_is_held_and_a_moment_after_then_catches_it_up_from_where_it_missed() {
    let Started {
        fake,
        runtime,
        driver,
        first,
        ..
    } = started();
    let thread_id = fake.thread_of(&first);
    let key = CollectionKey::items(thread_id.clone());
    held(&driver, &fake, &runtime, key.clone());
    idle(&driver, &fake, &runtime);
    assert_eq!(fake.followed(), [vec![thread_id.clone()]]);
    fake.say(&thread_id, "one", none());
    delivered(&driver, &fake, &runtime);
    let reads = fake.asked().len();
    driver.release(&key);
    runtime.adjust(LET_GO - 100);
    assert_eq!(fake.followed(), [vec![thread_id.clone()]]);
    runtime.adjust(200);
    idle(&driver, &fake, &runtime);
    assert_eq!(fake.followed(), [Vec::<String>::new()]);
    // Unfollowed: kept, and out of date from its next change.
    fake.say(&thread_id, "two", none());
    delivered(&driver, &fake, &runtime);
    assert!(view(&driver, &key.name()).unwrap().stale);
    assert_eq!(fake.asked().len(), reads);
    held(&driver, &fake, &runtime, key.clone());
    idle(&driver, &fake, &runtime);
    assert!(
        fake.asked()
            .last()
            .and_then(|asks| asks.first())
            .is_some_and(|ask| ask.since.is_some())
    );
    assert!(!view(&driver, &key.name()).unwrap().stale);
    let (shown, fresh) = shows_fresh(&driver, &fake, &key);
    assert_eq!(shown, fresh);
}

#[test]
fn held_again_within_the_moment_a_thread_is_followed_on_with_no_new_watch() {
    let Started {
        fake,
        runtime,
        driver,
        first,
        ..
    } = started();
    let key = CollectionKey::items(fake.thread_of(&first));
    held(&driver, &fake, &runtime, key.clone());
    idle(&driver, &fake, &runtime);
    let reads = fake.asked().len();
    driver.release(&key);
    runtime.adjust(LET_GO / 2);
    held(&driver, &fake, &runtime, key.clone());
    runtime.adjust(LET_GO);
    idle(&driver, &fake, &runtime);
    assert_eq!(fake.followed(), [vec![fake.thread_of(&first)]]);
    assert_eq!(fake.asked().len(), reads);
}

#[test]
fn keeps_so_many_threads_unheld_letting_those_let_go_longest_ago_go() {
    let Started {
        fake,
        runtime,
        driver,
        project_id,
        ..
    } = started();
    let threads: Vec<String> = (0..KEPT_UNHELD + 2)
        .map(|_| fake.thread_of(&fake.add_task(&project_id, "Task", none())))
        .collect();
    fake.deliver();
    for thread_id in &threads {
        held(
            &driver,
            &fake,
            &runtime,
            CollectionKey::items(thread_id.clone()),
        );
        driver.release(&CollectionKey::items(thread_id.clone()));
        runtime.adjust(1);
    }
    runtime.adjust(LET_GO);
    idle(&driver, &fake, &runtime);
    let kept: Vec<String> = threads
        .iter()
        .filter(|thread_id| {
            driver
                .snapshot()
                .collections
                .contains_key(&format!("items:{thread_id}"))
        })
        .cloned()
        .collect();
    assert_eq!(kept, threads[2..]);
}

#[test]
fn holds_two_threads_at_once_with_one_watch_that_follows_both() {
    let Started {
        fake,
        runtime,
        driver,
        first,
        second,
        ..
    } = started();
    let mut threads = vec![fake.thread_of(&first), fake.thread_of(&second)];
    runtime.start(driver.hold(CollectionKey::items(threads[0].clone())));
    runtime.start(driver.hold(CollectionKey::items(threads[1].clone())));
    idle(&driver, &fake, &runtime);
    assert_eq!(fake.watching(), 1);
    threads.sort();
    assert_eq!(fake.followed(), [threads]);
}

#[test]
fn keeps_so_many_boards_unheld_too_and_opens_on_no_more_than_that_of_what_it_kept() {
    let fake = FakeWorkspace::new();
    let boards: Vec<CollectionKey> = (0..KEPT_UNHELD + 2)
        .map(|_| CollectionKey::open(fake.add_project("Project", none())))
        .collect();
    fake.deliver();
    let kept = MemoryKept::new();
    let runtime = TestRuntime::new();
    let driver = open_driver(&runtime, fake.clone(), with_kept(kept.clone()));
    // Held at once, every one stays; kept as they were.
    for key in &boards {
        held(&driver, &fake, &runtime, key.clone());
    }
    let opened = |driver: &Driver<FakeWorkspace>| -> Vec<String> {
        driver
            .snapshot()
            .collections
            .keys()
            .filter(|name| name.starts_with("open:"))
            .cloned()
            .collect()
    };
    assert_eq!(opened(&driver).len(), KEPT_UNHELD + 2);
    runtime.finish(driver.close());
    // Opened on them, none held, it keeps as many as it keeps unheld.
    let again = open_driver(&runtime, fake.clone(), with_kept(kept));
    assert_eq!(opened(&again).len(), KEPT_UNHELD);
    // Let go one by one, the boards let go longest ago go first.
    for key in &boards {
        held(&again, &fake, &runtime, key.clone());
    }
    for key in &boards {
        again.release(key);
        runtime.adjust(1);
    }
    assert_eq!(
        opened(&again),
        boards[2..]
            .iter()
            .map(CollectionKey::name)
            .collect::<Vec<_>>()
    );
}

#[test]
fn starts_over_where_the_workspace_refuses_the_watch_whole_reading_again_what_is_held() {
    let Started {
        fake,
        runtime,
        driver,
        project_id,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    let reads = fake.asked().len();
    fake.add_task(&project_id, "third", none());
    fake.refuse_watches();
    idle(&driver, &fake, &runtime);
    runtime.adjust(AGAIN);
    idle(&driver, &fake, &runtime);
    assert_eq!(
        fake.asked()[reads..],
        [vec![CollectionAsk::newest(open.clone())]]
    );
    let (shown, fresh) = shows_fresh(&driver, &fake, &open);
    assert_eq!(shown, fresh);
    assert_eq!(fake.watching(), 1);
    // The feed goes on from where the new read stood.
    fake.add_task(&project_id, "fourth", none());
    delivered(&driver, &fake, &runtime);
    assert_eq!(
        titles_in(&driver, &open.name()),
        ["first", "second", "third", "fourth"]
    );
}

#[test]
fn reads_what_the_workspace_works_each_kind_out_by_each_time_it_watches_again_letting_go_a_kind_it_works_out_anew()
 {
    let Started {
        fake,
        runtime,
        driver,
        open,
        ..
    } = started();
    fake.set_projections(projections_of(&[("card", 1)]));
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    let reads = fake.asked().len();
    // The workspace was upgraded meanwhile: the watch breaks, and the next finds cards worked out anew.
    fake.set_projections(projections_of(&[("card", 2)]));
    fake.end_watches();
    idle(&driver, &fake, &runtime);
    runtime.adjust(AGAIN);
    idle(&driver, &fake, &runtime);
    assert_eq!(fake.asked().len(), reads + 1);
    let (shown, fresh) = shows_fresh(&driver, &fake, &open);
    assert_eq!(shown, fresh);
}

#[test]
fn shows_a_read_that_failed_as_failed_and_asks_again_a_moment_after() {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    fake.add_task(&project_id, "first", none());
    fake.deliver();
    let down = Rc::new(Cell::new(true));
    let runtime = TestRuntime::new();
    let driver = open_driver(
        &runtime,
        Flaky {
            fake: fake.clone(),
            down: down.clone(),
        },
        Options::default(),
    );
    let open = CollectionKey::open(project_id.clone());
    held(&driver, &fake, &runtime, open.clone());
    assert_eq!(pick(&driver, &open.name()), (Some(false), Some(true)));
    down.set(false);
    runtime.adjust(AGAIN);
    idle(&driver, &fake, &runtime);
    assert_eq!(pick(&driver, &open.name()), (Some(true), Some(false)));
    let (shown, fresh) = shows_fresh(&driver, &fake, &open);
    assert_eq!(shown, fresh);
}

fn kinds_asked(fake: &FakeWorkspace) -> Vec<Vec<String>> {
    fake.asked()
        .iter()
        .map(|asks| {
            asks.iter()
                .map(|ask| ask.key.name().split(':').next().unwrap_or("").to_owned())
                .collect()
        })
        .collect()
}

#[test]
fn waits_for_a_read_under_way_that_it_needs_again_never_asking_it_twice_in_whichever_order_the_reads_land()
 {
    for reversed in [false, true] {
        let Started {
            fake,
            runtime,
            driver,
            project_id,
            open,
            ..
        } = started();
        held(&driver, &fake, &runtime, CollectionKey::Projects);
        fake.pause_reads();
        runtime.start(driver.hold(CollectionKey::settled(project_id.clone())));
        runtime.adjust(GATHER + 4);
        runtime.start(driver.hold(open.clone()));
        runtime.adjust(GATHER + 4);
        if reversed {
            fake.resume_reads_in(|held| held.into_iter().rev().collect());
        } else {
            fake.resume_reads();
        }
        idle(&driver, &fake, &runtime);
        runtime.adjust(AGAIN * 2);
        assert_eq!(
            kinds_asked(&fake),
            [vec!["projects"], vec!["settled"], vec!["open"]]
        );
    }
}

#[test]
fn asks_again_at_once_for_a_read_that_landed_behind_one_asked_after_it_never_showing_it_failed() {
    let Started {
        fake,
        runtime,
        driver,
        project_id,
        open,
        ..
    } = started();
    let settled = CollectionKey::settled(project_id.clone());
    let failed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    driver.subscribe({
        let (failed, name) = (failed.clone(), settled.name());
        move |snapshot| {
            let shows = snapshot
                .collections
                .get(&name)
                .is_some_and(|view| view.failed);
            failed.lock().expect("unpoisoned").push(shows);
        }
    });
    fake.pause_reads();
    runtime.start(driver.hold(settled.clone()));
    runtime.adjust(GATHER + 4);
    // The workspace moves on before the next read is asked, which then stands further on than the first.
    fake.add_task(&project_id, "third", none());
    runtime.start(driver.hold(open.clone()));
    runtime.adjust(GATHER + 4);
    fake.resume_reads_in(|held| held.into_iter().rev().collect());
    idle(&driver, &fake, &runtime);
    assert_eq!(
        kinds_asked(&fake),
        [vec!["settled"], vec!["open"], vec!["settled"]]
    );
    assert!(!failed.lock().expect("unpoisoned").contains(&true));
    assert!(!view(&driver, &settled.name()).expect("held").stale);
    let (shown, fresh) = shows_fresh(&driver, &fake, &settled);
    assert_eq!(shown, fresh);
}

#[test]
fn asks_again_at_once_for_a_board_whose_read_was_under_way_as_a_press_waited_out_its_time() {
    let Started {
        fake,
        runtime,
        driver,
        first,
        second,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    let press = Press {
        command_id: format!("cmd_{}", "0".repeat(31) + "1"),
        edits: vec![renaming(&first, "renamed")],
    };
    runtime
        .at_once(driver.press(press, async { Ok::<(), Fault>(()) }))
        .unwrap();
    // The board is read again before the press waits out its time, and the read is held back past it.
    runtime.adjust(WAITS.answered - GATHER * 2);
    fake.pause_reads();
    fake.rename(&second, "by another", ChangeOptions::unknown());
    fake.deliver();
    runtime.adjust(GATHER * 3);
    fake.resume_reads();
    idle(&driver, &fake, &runtime);
    assert_eq!(
        kinds_asked(&fake),
        [vec!["open"], vec!["open"], vec!["open"]]
    );
    assert_eq!(pick(&driver, &open.name()), (Some(true), Some(false)));
    assert!(presses(&driver).is_empty());
}

#[test]
fn reads_the_older_page_of_a_thread_as_a_screen_reaches_its_end() {
    let Started {
        fake,
        runtime,
        driver,
        first,
        ..
    } = started();
    let thread_id = fake.thread_of(&first);
    for said in 0..COLLECTION_PAGE.unsaid + 10 {
        fake.say(&thread_id, &format!("said {said}"), none());
    }
    fake.deliver();
    let key = CollectionKey::items(thread_id.clone());
    held(&driver, &fake, &runtime, key.clone());
    assert_eq!(
        view(&driver, &key.name()).unwrap().members.len(),
        COLLECTION_PAGE.unsaid
    );
    runtime.start(driver.older(&key));
    idle(&driver, &fake, &runtime);
    assert!(view(&driver, &key.name()).unwrap().whole);
    let (shown, fresh) = shows_fresh(&driver, &fake, &key);
    assert_eq!(shown, fresh);
    // Held whole, there is no older page to read.
    let reads = fake.asked().len();
    assert_eq!(runtime.at_once(driver.older(&key)), Ok(()));
    assert_eq!(fake.asked().len(), reads);
}

#[test]
fn reads_a_kind_in_pages_as_long_as_the_client_says_its_newest_and_each_older_one() {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    let thread_id = fake.thread_of(&fake.add_task(&project_id, "first", none()));
    for said in 0..25 {
        fake.say(&thread_id, &format!("said {said}"), none());
    }
    fake.deliver();
    let runtime = TestRuntime::new();
    let pages = Pages {
        items: Some(10),
        ..Pages::default()
    };
    let driver = open_driver(
        &runtime,
        fake.clone(),
        Options {
            pages,
            ..Options::default()
        },
    );
    let key = CollectionKey::items(thread_id.clone());
    let holding =
        |driver: &Driver<FakeWorkspace>| view(driver, &key.name()).map(|view| view.members.len());
    held(&driver, &fake, &runtime, key.clone());
    assert_eq!(holding(&driver), Some(10));
    runtime.start(driver.older(&key));
    idle(&driver, &fake, &runtime);
    assert_eq!(holding(&driver), Some(20));
    let paged: Vec<Option<i64>> = fake
        .asked()
        .concat()
        .into_iter()
        .filter(|ask| matches!(ask.key, CollectionKey::Items { .. }) && ask.since.is_none())
        .map(|ask| ask.limit)
        .collect();
    assert_eq!(paged, [Some(10), Some(10)]);
}

#[test]
fn says_why_an_older_page_failed_to_whoever_asked_for_it_and_asks_for_it_again() {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    let first = fake.add_task(&project_id, "first", none());
    let thread_id = fake.thread_of(&first);
    for said in 0..COLLECTION_PAGE.unsaid + 10 {
        fake.say(&thread_id, &format!("said {said}"), none());
    }
    fake.deliver();
    let down = Rc::new(Cell::new(false));
    let runtime = TestRuntime::new();
    let driver = open_driver(
        &runtime,
        Flaky {
            fake: fake.clone(),
            down: down.clone(),
        },
        Options::default(),
    );
    let key = CollectionKey::items(thread_id.clone());
    held(&driver, &fake, &runtime, key.clone());
    down.set(true);
    let asked = runtime.start(driver.older(&key));
    runtime.adjust(GATHER);
    assert_eq!(
        asked.take(),
        Err(ReadFailed::Workspace(Fault::Broke("down".into())))
    );
    // What it holds stays, and the page is asked again once the workspace answers.
    assert_eq!(
        view(&driver, &key.name()).unwrap().members.len(),
        COLLECTION_PAGE.unsaid
    );
    down.set(false);
    runtime.start(driver.older(&key));
    idle(&driver, &fake, &runtime);
    let (shown, fresh) = shows_fresh(&driver, &fake, &key);
    assert_eq!(shown, fresh);
}

#[test]
fn truncates_a_logs_collections_the_workspace_cant_go_on_with_and_reads_them_again() {
    let Started {
        fake,
        runtime,
        driver,
        project_id,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    fake.add_task(&project_id, "third", none());
    fake.restart_log(&project_id, "moved");
    idle(&driver, &fake, &runtime);
    let (shown, fresh) = shows_fresh(&driver, &fake, &open);
    assert_eq!(shown, fresh);
}

// Presses through the store.

#[test]
fn presses_show_at_once_and_let_go_in_the_update_the_workspace_names_them_in() {
    let Started {
        fake,
        runtime,
        driver,
        first,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    let command_id = format!("cmd_{}", "a".repeat(32));
    let (renamed, named, task) = (fake.clone(), command_id.clone(), first.clone());
    let send = async move {
        renamed.rename(&task, "renamed", ChangeOptions::command(named));
        Ok::<_, Fault>("taken")
    };
    let press = Press {
        command_id: command_id.clone(),
        edits: vec![renaming(&first, "renamed")],
    };
    let answered = runtime.at_once(driver.press(press, send));
    // Its answer is the send's own.
    assert_eq!(answered, Ok("taken"));
    assert_eq!(titles_in(&driver, &open.name()), ["renamed", "second"]);
    idle(&driver, &fake, &runtime);
    assert_eq!(presses(&driver), [command_id]);
    delivered(&driver, &fake, &runtime);
    assert!(presses(&driver).is_empty());
    assert_eq!(titles_in(&driver, &open.name()), ["renamed", "second"]);
}

#[test]
fn presses_are_taken_back_at_once_where_the_workspace_refuses_them() {
    let Started {
        fake,
        runtime,
        driver,
        first,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    let command_id = format!("cmd_{}", "b".repeat(32));
    let refusal = Fault::Refused(Refusal::new("NotFound"));
    let press = Press {
        command_id,
        edits: vec![renaming(&first, "renamed")],
    };
    let refused = refusal.clone();
    let exit = runtime.at_once(driver.press(press, async move { Err::<(), _>(refused) }));
    // The caller hears the refusal itself.
    assert_eq!(exit, Err(refusal));
    assert!(presses(&driver).is_empty());
    assert_eq!(titles_in(&driver, &open.name()), ["first", "second"]);
}

#[test]
fn presses_lost_on_the_way_or_interrupted_stay_until_their_time_is_out_then_go_with_what_is_read_again()
 {
    let Started {
        fake,
        runtime,
        driver,
        first,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    let reads = fake.asked().len();
    let lost = format!("cmd_{}", "d".repeat(32));
    let closed = Fault::Refused(Refusal::new("ConnectionClosed"));
    let press = Press {
        command_id: lost.clone(),
        edits: vec![renaming(&first, "renamed")],
    };
    let exit = runtime.at_once(driver.press(press, async move { Err::<(), _>(closed) }));
    assert!(exit.is_err());
    let hanging = format!("cmd_{}", "e".repeat(32));
    let press = Press {
        command_id: hanging.clone(),
        edits: vec![renaming(&first, "again")],
    };
    // Sent, and dropped before its send ends: interrupted.
    let sending = driver.press(press, future::pending::<Result<(), Fault>>());
    runtime.run();
    drop(sending);
    idle(&driver, &fake, &runtime);
    assert_eq!(presses(&driver), [lost.clone(), hanging.clone()]);
    assert_eq!(titles_in(&driver, &open.name()), ["again", "second"]);
    runtime.adjust(WAITS.lost - 1);
    assert_eq!(presses(&driver), [lost, hanging]);
    // Its time out, the board is read again, and they go with that read: the workspace never had them.
    runtime.adjust(1);
    idle(&driver, &fake, &runtime);
    assert!(presses(&driver).is_empty());
    assert_eq!(fake.asked().len(), reads + 1);
    assert_eq!(titles_in(&driver, &open.name()), ["first", "second"]);
}

#[test]
fn presses_that_the_workspace_took_and_names_nothing_for_go_once_their_time_is_out_with_what_is_read_again()
 {
    let Started {
        fake,
        runtime,
        driver,
        first,
        open,
        ..
    } = started();
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    let reads = fake.asked().len();
    let command_id = format!("cmd_{}", "c".repeat(32));
    let press = Press {
        command_id: command_id.clone(),
        edits: vec![renaming(&first, "renamed")],
    };
    runtime
        .at_once(driver.press(press, async { Ok::<(), Fault>(()) }))
        .unwrap();
    idle(&driver, &fake, &runtime);
    runtime.adjust(WAITS.answered - 1);
    assert_eq!(presses(&driver), std::slice::from_ref(&command_id));
    runtime.adjust(1);
    // Still shown until the read lands.
    assert_eq!(presses(&driver), [command_id]);
    idle(&driver, &fake, &runtime);
    assert!(presses(&driver).is_empty());
    assert_eq!(fake.asked().len(), reads + 1);
}

// Kept between runs.

#[test]
fn opens_on_what_it_kept_and_the_feed_goes_on_from_where_it_stood() {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    fake.add_task(&project_id, "first", none());
    fake.deliver();
    let kept = MemoryKept::new();
    let open = CollectionKey::open(project_id.clone());
    let runtime = TestRuntime::new();
    let driver = open_driver(&runtime, fake.clone(), with_kept(kept.clone()));
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    runtime.finish(driver.close());
    // Meanwhile, the workspace goes on.
    fake.add_task(&project_id, "second", none());
    fake.deliver();
    let reads = fake.asked().len();
    let again = open_driver(&runtime, fake.clone(), with_kept(kept));
    // Shown at once, as kept; current, it asks nothing.
    runtime.at_once(again.hold(open.clone()));
    assert_eq!(titles_in(&again, &open.name()), ["first"]);
    idle(&again, &fake, &runtime);
    let (shown, fresh) = shows_fresh(&again, &fake, &open);
    assert_eq!(shown, fresh);
    assert_eq!(fake.asked().len(), reads);
}

#[test]
fn lets_go_of_a_kind_the_workspace_works_out_anew_since() {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    fake.add_task(&project_id, "first", none());
    fake.deliver();
    fake.set_projections(projections_of(&[("card", 1)]));
    let kept = MemoryKept::new();
    let open = CollectionKey::open(project_id.clone());
    let runtime = TestRuntime::new();
    let driver = open_driver(&runtime, fake.clone(), with_kept(kept.clone()));
    held(&driver, &fake, &runtime, open.clone());
    idle(&driver, &fake, &runtime);
    runtime.finish(driver.close());
    fake.set_projections(projections_of(&[("card", 2)]));
    let reads = fake.asked().len();
    let again = open_driver(&runtime, fake.clone(), with_kept(kept));
    held(&again, &fake, &runtime, open.clone());
    assert_eq!(fake.asked().len(), reads + 1);
    let (shown, fresh) = shows_fresh(&again, &fake, &open);
    assert_eq!(shown, fresh);
}

/// The store kept in memory, and whether each write was whole.
struct Recording {
    memory: MemoryKept,
    wholes: Rc<RefCell<Vec<bool>>>,
}

impl Kept for Recording {
    fn read(&self) -> BoxedLocal<Result<Option<KeptState>, KeptError>> {
        self.memory.read()
    }

    fn write(&self, changes: KeptChanges) -> BoxedLocal<Result<(), KeptError>> {
        self.wholes.borrow_mut().push(changes.whole);
        self.memory.write(changes)
    }

    fn clear(&self) -> BoxedLocal<Result<(), KeptError>> {
        self.memory.clear()
    }
}

#[test]
fn writes_what_changed_a_moment_after_and_all_of_it_again_after_a_write_that_failed() {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    fake.add_task(&project_id, "first", none());
    fake.deliver();
    let memory = MemoryKept::new();
    let wholes = Rc::new(RefCell::new(Vec::new()));
    let open = CollectionKey::open(project_id.clone());
    let runtime = TestRuntime::new();
    let kept = Recording {
        memory: memory.clone(),
        wholes: wholes.clone(),
    };
    let driver = open_driver(&runtime, fake.clone(), with_kept(kept));
    held(&driver, &fake, &runtime, open.clone());
    runtime.adjust(KEEP_AFTER);
    idle(&driver, &fake, &runtime);
    fake.add_task(&project_id, "second", none());
    delivered(&driver, &fake, &runtime);
    memory.fail_next();
    runtime.adjust(KEEP_AFTER);
    fake.add_task(&project_id, "third", none());
    delivered(&driver, &fake, &runtime);
    runtime.adjust(KEEP_AFTER);
    idle(&driver, &fake, &runtime);
    // Whole the first time; what changed the second, which failed; the third whole again.
    assert_eq!(*wholes.borrow(), [true, false, true]);
    assert_eq!(memory.writes(), 2);
    let state = memory.state().unwrap();
    assert_eq!(
        state
            .collections
            .iter()
            .map(|one| one.key.clone())
            .collect::<Vec<_>>(),
        [open]
    );
}

// A workspace through the calls of its connection.

#[derive(Clone)]
struct Calls {
    asked: Rc<RefCell<Vec<Vec<CollectionAsk>>>>,
    watched: Rc<RefCell<Vec<WatchFromInput>>>,
    positions: FeedPositions,
    info: ConnectionInfo,
}

impl WorkspaceCalls for Calls {
    type Error = Fault;

    fn get_collections(
        &self,
        input: GetCollectionsInput,
    ) -> BoxedLocal<Result<CollectionsRead, Fault>> {
        self.asked.borrow_mut().push(input.collections);
        let read = CollectionsRead {
            cursor: 0,
            positions: self.positions.clone(),
            collections: Vec::new(),
        };
        future::ready(Ok(read)).boxed_local()
    }

    fn watch_from(&self, input: WatchFromInput) -> Watch<Fault> {
        self.watched.borrow_mut().push(input);
        Box::pin(futures_lite::stream::empty())
    }

    fn get_connection_info(&self) -> BoxedLocal<Result<ConnectionInfo, Fault>> {
        future::ready(Ok(self.info.clone())).boxed_local()
    }
}

#[test]
fn a_workspace_through_the_calls_of_its_connection_asks_for_collections_watches_from_where_it_stands_and_reads_how_each_kind_is_worked_out()
 {
    let positions = FeedPositions {
        workspace_id: format!("home_{}", "1".repeat(32)),
        logs: Vec::new(),
    };
    let info: ConnectionInfo = serde_json::from_value(json!({
        "identity": {
            "workspaceId": positions.workspace_id,
            "actorId": format!("act_{}", "2".repeat(32)),
            "deviceId": format!("dev_{}", "3".repeat(32)),
            "role": "window",
        },
        "hostDeviceId": format!("dev_{}", "4".repeat(32)),
        "apiVersion": 2,
        "appVersion": "1.0.0",
        "positions": positions,
        "projections": { "card": 3 },
    }))
    .unwrap();
    let calls = Calls {
        asked: Rc::default(),
        watched: Rc::default(),
        positions: positions.clone(),
        info,
    };
    let workspace = workspace_of(calls.clone());
    let runtime = TestRuntime::new();
    let ask = CollectionAsk::newest(CollectionKey::Projects);
    runtime
        .at_once(workspace.get_collections(vec![ask.clone()]))
        .unwrap();
    let wanted = ObjectsWanted {
        kinds: vec!["card".into()],
        threads: None,
    };
    let mut watch = workspace.watch_from(positions.clone(), wanted.clone());
    assert!(runtime.at_once(watch.next()).is_none());
    assert_eq!(*calls.asked.borrow(), [vec![ask]]);
    assert_eq!(
        *calls.watched.borrow(),
        [WatchFromInput {
            positions,
            objects: wanted
        }]
    );
    assert_eq!(
        runtime.at_once(workspace.projections()),
        Ok(Some(BTreeMap::from([("card".to_owned(), 3)])))
    );
}

// Reading what is asked.

/// The fake, which never answers a read.
struct Never(FakeWorkspace);

impl Workspace for Never {
    type Error = Fault;

    fn get_collections(
        &self,
        _asks: Vec<CollectionAsk>,
    ) -> BoxedLocal<Result<CollectionsRead, Fault>> {
        future::pending().boxed_local()
    }

    fn watch_from(&self, positions: FeedPositions, objects: ObjectsWanted) -> Watch<Fault> {
        self.0.watch_from(positions, objects)
    }

    fn projections(&self) -> BoxedLocal<Result<Option<Projections>, Fault>> {
        self.0.projections()
    }
}

#[test]
fn tells_whoever_waits_on_a_read_cut_short_as_the_store_stops_and_on_one_gathered_and_never_asked()
{
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Project", none());
    fake.deliver();
    // A workspace that never answers: the read is under way as the store stops.
    let runtime = TestRuntime::new();
    let parts = runtime.runtime();
    let tasks = Tasks::new(parts.spawn.clone());
    let loader = Loader::new(
        Rc::new(Never(fake)),
        Rc::new(RefCell::new(Store::new())),
        parts.clock.clone(),
        tasks.clone(),
        Box::new(|_, _, _| {}),
        Pages::default(),
    );
    let need = |key: CollectionKey| Need {
        key,
        want: Want::Newest,
    };
    let reading = runtime.start(loader.load(vec![need(CollectionKey::open(project_id.clone()))]));
    runtime.adjust(GATHER);
    assert_eq!(
        loader.busy(),
        Busy {
            gathering: false,
            reading: true
        }
    );
    let gathered =
        runtime.start(loader.load(vec![need(CollectionKey::settled(project_id.clone()))]));
    runtime.run();
    assert_eq!(
        loader.busy(),
        Busy {
            gathering: true,
            reading: true
        }
    );
    tasks.close();
    runtime.run();
    assert_eq!(reading.take(), Err(ReadFailed::Stopped));
    assert_eq!(gathered.take(), Err(ReadFailed::Stopped));
    assert_eq!(
        loader.busy(),
        Busy {
            gathering: false,
            reading: false
        }
    );
}
