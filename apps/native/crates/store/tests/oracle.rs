//! The store held to a fresh read (packages/client-store/tests/sync/oracle.test.ts): a workspace changed at random, the
//! feed sent now and then, reads landing behind it and out of order, logs restarted, the watch refused or broken, the
//! workspace upgraded, the client closed and opened again on what it kept, screens holding and letting go of
//! collections, more at once than a call reads, and pressing. After every step, each press held shows, and one let go
//! shows nothing older than what it caused; at the end every collection the store holds current is what a read of it
//! now gives, from where its part begins. Each seed makes the same run every time.
//!
//! The runs are this store's own, drawn from the same seeds as the TypeScript test's: its executor and clock are not
//! Effect's, so a run takes its turns in an order of its own. The vectors (tests/vectors.rs) hold the store to the
//! TypeScript one step for step.

mod support;

use std::collections::{BTreeMap, HashSet};

use althar_store::store::{CollectionView, Press, Shown, Start, WAITS};
use althar_store::sync::{Driver, GATHER, LET_GO, Options};
use althar_store::testing::{ChangeOptions, FakeWorkspace, Fault, MemoryKept, Random, TestRuntime};
use althar_store::wire::{
    CollectionKey, FeedObject, ObjectKind, Refusal, compare_places, place_in,
};
use indexmap::IndexMap;
use serde_json::Value;
use std::rc::Rc;
use support::*;

const SEEDS: u32 = 24;
const STEPS: usize = 90;

fn keys_of(fake: &FakeWorkspace) -> Vec<CollectionKey> {
    let mut keys = vec![CollectionKey::Projects];
    for project_id in fake.projects() {
        keys.push(CollectionKey::open(project_id.clone()));
        keys.push(CollectionKey::settled(project_id));
    }
    keys.extend(fake.threads().into_iter().map(CollectionKey::items));
    keys
}

/// A press the test made: its task and title, where the store stood as it was made, and whether it is held.
struct Pressed {
    command_id: String,
    task: String,
    title: String,
    cursor: i64,
    held: bool,
}

/// The store as a client runs it: closed and opened again on what it kept, with what is held held again.
struct Run {
    kept: MemoryKept,
    driver: Option<Driver<FakeWorkspace>>,
    presses: Vec<Pressed>,
}

impl Run {
    fn driver(&self) -> &Driver<FakeWorkspace> {
        self.driver.as_ref().expect("a store open")
    }
}

fn open_driver(
    runtime: &TestRuntime,
    fake: &FakeWorkspace,
    kept: &MemoryKept,
) -> Driver<FakeWorkspace> {
    let options = Options {
        kept: Some(Rc::new(kept.clone())),
        ..Options::default()
    };
    runtime.at_once(Driver::open(fake.clone(), runtime.runtime(), options))
}

fn hold(
    runtime: &TestRuntime,
    run: &Run,
    holding: &mut IndexMap<String, usize>,
    key: CollectionKey,
) {
    *holding.entry(key.name()).or_insert(0) += 1;
    runtime.start(run.driver().hold(key));
}

struct Count {
    presses: u64,
    projections: i64,
}

/// One thing the workspace, the feed, the client or a screen does.
fn step(
    random: &mut Random,
    fake: &FakeWorkspace,
    runtime: &TestRuntime,
    run: &mut Run,
    holding: &mut IndexMap<String, usize>,
    count: &mut Count,
) {
    let options = if random.chance(0.1) {
        ChangeOptions::unknown()
    } else {
        ChangeOptions::default()
    };
    let project_id = random.pick(&fake.projects());
    let task = random.pick(&fake.tasks());
    let thread_id = random.pick(&fake.threads());
    let roll = random.below(100);
    if roll < 3 {
        fake.add_project(&format!("project {roll}"), options);
    } else if let Some(project_id) = project_id.as_deref().filter(|_| roll < 12) {
        fake.add_task(project_id, &format!("task {}", random.below(1000)), options);
    } else if let Some(task) = task.as_deref().filter(|_| roll < 18) {
        fake.rename(task, &format!("renamed {}", random.below(1000)), options);
    } else if let Some(task) = task.as_deref().filter(|_| roll < 22) {
        fake.settle(task, options);
    } else if let Some(task) = task.as_deref().filter(|_| roll < 25) {
        fake.reopen(task, options);
    } else if let Some(task) = task.as_deref().filter(|_| roll < 27) {
        fake.remove(task, options);
    } else if let Some(thread_id) = thread_id.as_deref().filter(|_| roll < 40) {
        fake.say(thread_id, &format!("said {}", random.below(1000)), options);
    } else if let Some(thread_id) = thread_id.as_deref().filter(|_| roll < 43) {
        if let Some(one) = random.pick(&fake.items_of(thread_id)) {
            fake.withdraw(&one, options);
        }
    } else if let Some(thread_id) = thread_id.as_deref().filter(|_| roll < 45) {
        if let Some(one) = random.pick(&fake.items_of(thread_id)) {
            fake.hide(&one, options);
        }
    } else if let Some(thread_id) = thread_id.as_deref().filter(|_| roll < 46) {
        if let Some(one) = random.pick(&fake.items_of(thread_id)) {
            fake.edit(&one, &format!("edited {}", random.below(1000)), options);
        }
    } else if let Some(thread_id) = thread_id.as_deref().filter(|_| roll < 47) {
        fake.rewrite(thread_id, options);
    } else if let Some(thread_id) = thread_id.as_deref().filter(|_| roll < 50) {
        fake.touch(thread_id);
    } else if let Some(project_id) = project_id.as_deref().filter(|_| roll < 52) {
        fake.rename_project(
            project_id,
            &format!("project {}", random.below(1000)),
            options,
        );
    } else if roll < 65 {
        fake.deliver();
    } else if roll < 72 {
        if let Some(key) = random.pick(&keys_of(fake)) {
            hold(runtime, run, holding, key);
        }
    } else if roll < 77 {
        let names: Vec<String> = holding.keys().cloned().collect();
        let name = random.pick(&names);
        let key = keys_of(fake)
            .into_iter()
            .find(|one| Some(one.name()) == name);
        if let (Some(name), Some(key)) = (name, key) {
            let left = holding.get(&name).copied().unwrap_or(1) - 1;
            if left == 0 {
                holding.shift_remove(&name);
            } else {
                holding.insert(name, left);
            }
            run.driver().release(&key);
        }
    } else if roll < 80 {
        let names: Vec<String> = holding.keys().cloned().collect();
        let name = random.pick(&names);
        if let Some(key) = keys_of(fake)
            .into_iter()
            .find(|one| Some(one.name()) == name)
        {
            runtime.start(run.driver().older(&key));
        }
    } else if let Some(task) = task.filter(|_| roll < 85) {
        press(random, fake, runtime, run, count, task);
    } else if roll < 88 {
        fake.pause_reads();
    } else if roll < 91 {
        if random.chance(0.5) {
            fake.resume_reads_in(|held| random.shuffle(held));
        } else {
            fake.resume_reads();
        }
    } else if let Some(project_id) = project_id.as_deref().filter(|_| roll < 92) {
        fake.restart_log(project_id, "moved");
    } else if roll < 96 {
        runtime.adjust(u64::from(random.below(LET_GO as u32 * 3 / 2)));
    } else if roll < 97 {
        // Every collection at once: more than one call reads.
        for key in keys_of(fake) {
            hold(runtime, run, holding, key);
        }
    } else if roll < 98 {
        // The workspace upgraded, working a kind out anew: the watch breaks, and the next finds it.
        count.projections += 1;
        fake.set_projections(BTreeMap::from([
            ("card".to_owned(), count.projections),
            ("item".to_owned(), 1),
            ("project".to_owned(), 1),
        ]));
        fake.end_watches();
    } else if roll < 99 {
        // Another database where the store stood: a log restarted elsewhere, or the watch refused whole.
        if random.chance(0.5)
            && let Some(project_id) = &project_id
        {
            fake.restart_log(project_id, "elsewhere");
        } else {
            fake.refuse_watches();
        }
    } else {
        reopen(runtime, run, fake, holding);
    }
    for _ in 0..4 {
        runtime.run();
    }
    runtime.adjust(u64::from(random.below(30)));
}

/// A press of a task's title: taken; refused by a code; lost on the way, never run; or run, and its answer lost.
fn press(
    random: &mut Random,
    fake: &FakeWorkspace,
    runtime: &TestRuntime,
    run: &mut Run,
    count: &mut Count,
    task: String,
) {
    count.presses += 1;
    let command_id = format!("cmd_{:032x}", count.presses);
    let title = format!("pressed {}", count.presses);
    let cursor = run.driver().store().cursor();
    run.presses.push(Pressed {
        command_id: command_id.clone(),
        task: task.clone(),
        title: title.clone(),
        cursor,
        held: true,
    });
    let how = random.below(10);
    let edits = vec![renaming(&task, &title)];
    let (workspace, named) = (fake.clone(), command_id.clone());
    let send = async move {
        if how < 7 {
            workspace.rename(&task, &title, ChangeOptions::command(named));
            Ok(())
        } else if how < 8 {
            Err(Fault::Refused(Refusal::new("NotFound")))
        } else if how < 9 {
            Err(Fault::Broke("lost".into()))
        } else {
            workspace.rename(&task, &title, ChangeOptions::command(named));
            Err(Fault::Refused(Refusal::new("ConnectionClosed")))
        }
    };
    let _ = runtime.at_once(run.driver().press(Press { command_id, edits }, send));
}

/// The client closes, keeping what it holds, and opens again on it; its screens hold what they held.
fn reopen(
    runtime: &TestRuntime,
    run: &mut Run,
    fake: &FakeWorkspace,
    holding: &IndexMap<String, usize>,
) {
    if let Some(driver) = run.driver.take() {
        runtime.finish(driver.close());
    }
    run.driver = Some(open_driver(runtime, fake, &run.kept));
    run.presses.clear();
    runtime.start(run.driver().hold(CollectionKey::Projects));
    for (name, times) in holding {
        if let Some(key) = keys_of(fake).into_iter().find(|one| one.name() == *name) {
            for _ in 0..*times {
                runtime.start(run.driver().hold(key.clone()));
            }
        }
    }
}

/// A card as a collection read and current shows it, where one does.
fn shown_current(driver: &Driver<FakeWorkspace>, task: &str) -> Option<Shown> {
    let snapshot = driver.snapshot();
    for view in snapshot.collections.values() {
        if !view.read || view.stale {
            continue;
        }
        if let Some(card) = view
            .members
            .iter()
            .find(|member| member.kind() == ObjectKind::Card && member.id() == task)
        {
            return Some(card.clone());
        }
    }
    None
}

/// Each press held shows: its card, where one is shown, has its title, or a later press's of the same task. One let go
/// since shows nothing older than it caused, or than the store stood at as it was pressed, where a collection read and
/// current shows its card and no press of the task is held.
fn presses_hold(fake: &FakeWorkspace, run: &mut Run, seed: u32, at: usize) {
    let snapshot = run.driver().snapshot();
    let held: HashSet<&String> = snapshot.presses.iter().collect();
    for index in 0..run.presses.len() {
        let press = &run.presses[index];
        let shown = snapshot.cards.get(&press.task);
        let latest = run
            .presses
            .iter()
            .rev()
            .find(|one| one.task == press.task && held.contains(&one.command_id));
        if held.contains(&press.command_id) {
            if let Some(shown) = shown.filter(|shown| shown.has_task()) {
                assert_eq!(
                    Some(title_of(shown)),
                    latest.map(|one| one.title.clone()),
                    "seed {seed}, step {at}: {} not shown",
                    press.command_id
                );
            }
            continue;
        }
        if !press.held {
            continue;
        }
        let later = latest.is_some();
        let (task, command_id, cursor) =
            (press.task.clone(), press.command_id.clone(), press.cursor);
        run.presses[index].held = false;
        if later {
            continue;
        }
        let Some(current) = shown_current(run.driver(), &task).filter(|card| card.has_task())
        else {
            continue;
        };
        let since = fake.titles_since(
            &task,
            fake.applied_at(&command_id).unwrap_or(cursor.max(0) as u64),
        );
        assert!(
            since.contains(&title_of(&current)),
            "seed {seed}, step {at}: {command_id} let go to an older title"
        );
    }
}

/// An object as a screen reads it: where it was made is the store's to keep, of two alike.
fn shown_as(mut object: Value) -> Value {
    if let Value::Object(fields) = &mut object {
        fields.remove("at");
    }
    object
}

/// Every collection the store holds current shows what a read of it now gives, from where its part begins.
fn held_to_fresh(fake: &FakeWorkspace, driver: &Driver<FakeWorkspace>, seed: u32) -> usize {
    let snapshot = driver.snapshot();
    let mut checked = 0;
    for view in snapshot.collections.values() {
        let view: &CollectionView = view;
        if !view.read || view.stale {
            continue;
        }
        let from = match &view.from {
            Start::At(place) => Some(place.clone()),
            _ => None,
        };
        let fresh: Vec<Value> = fake
            .fresh(&view.key)
            .into_iter()
            .filter(|object| {
                let Some(from) = &from else { return true };
                let place = match object {
                    FeedObject::Kept(kept) => place_in(&view.key, kept).unwrap_or_default(),
                    FeedObject::Gone(_) => Vec::new(),
                };
                compare_places(&place, from).is_ge()
            })
            .map(|object| shown_as(object.to_json()))
            .collect();
        let shown: Vec<Value> = view
            .members
            .iter()
            .map(|member| shown_as(member.to_json()))
            .collect();
        assert_eq!(shown, fresh, "seed {seed}: {}", view.key.name());
        checked += 1;
    }
    checked
}

#[test]
fn holds_every_collection_to_a_fresh_read() {
    for seed in 1..=SEEDS {
        let mut random = Random::seeded(seed);
        let fake = FakeWorkspace::new();
        // Enough that every collection at once is more than one call reads.
        for project in 0..5 {
            let project_id =
                fake.add_project(&format!("project {project}"), ChangeOptions::default());
            for task in 0..4 {
                fake.add_task(
                    &project_id,
                    &format!("task {project}.{task}"),
                    ChangeOptions::default(),
                );
            }
        }
        fake.set_projections(BTreeMap::from([
            ("card".to_owned(), 0),
            ("item".to_owned(), 1),
            ("project".to_owned(), 1),
        ]));
        fake.deliver();
        let runtime = TestRuntime::new();
        let kept = MemoryKept::new();
        let mut run = Run {
            driver: Some(open_driver(&runtime, &fake, &kept)),
            kept,
            presses: Vec::new(),
        };
        let mut holding: IndexMap<String, usize> = IndexMap::new();
        let mut count = Count {
            presses: 0,
            projections: 0,
        };
        // Opened cold, with its first reads under way as the workspace goes on, landing in an order of their own.
        fake.pause_reads();
        runtime.start(run.driver().hold(CollectionKey::Projects));
        for first in 0..3 {
            if let Some(key) = random.pick(&keys_of(&fake)) {
                hold(&runtime, &run, &mut holding, key);
            }
            runtime.adjust(GATHER);
            let task = random.pick(&fake.tasks()).unwrap_or_default();
            fake.rename(
                &task,
                &format!("renamed cold {first}"),
                ChangeOptions::default(),
            );
            fake.deliver();
        }
        fake.resume_reads_in(|held| random.shuffle(held));
        for at in 0..STEPS {
            step(
                &mut random,
                &fake,
                &runtime,
                &mut run,
                &mut holding,
                &mut count,
            );
            presses_hold(&fake, &mut run, seed, at);
        }
        // Everything sent and read, every press done with by its cause or its time, and every collection caught up.
        fake.resume_reads();
        fake.deliver();
        idle(run.driver(), &fake, &runtime);
        let mut round = 0;
        while round < 20 && !run.driver().snapshot().presses.is_empty() {
            runtime.adjust(WAITS.sent / 10);
            idle(run.driver(), &fake, &runtime);
            presses_hold(&fake, &mut run, seed, STEPS + round);
            round += 1;
        }
        runtime.adjust(LET_GO * 2);
        idle(run.driver(), &fake, &runtime);
        assert!(
            run.driver().snapshot().presses.is_empty(),
            "seed {seed}: presses held"
        );
        let snapshot = run.driver().snapshot();
        for name in std::iter::once("projects".to_owned()).chain(holding.keys().cloned()) {
            assert_eq!(
                snapshot.collections.get(&name).map(|view| view.stale),
                Some(false),
                "seed {seed}: {name} held out of date"
            );
        }
        assert!(
            held_to_fresh(&fake, run.driver(), seed) > 0,
            "seed {seed}: nothing held current"
        );
    }
}
