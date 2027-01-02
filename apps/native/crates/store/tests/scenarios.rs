//! The Rust driver held to the TypeScript one: tests/vectors/scenarios.json is the TypeScript driver run through
//! scenarios on the fake workspace and a test clock (apps/native/scripts/storeVectors.ts says how), each read it asked,
//! each watch it opened and each write of what changed traced with when, and at each `obs` what the store showed and
//! said of itself where it moved. This runs each scenario on the Rust driver, traced the same, and requires the same.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use althar_store::kept::{Kept, KeptError};
use althar_store::store::{Edit, KeptChanges, KeptState, Press, Projections};
use althar_store::sync::{Clock, Driver, Options, Pages, Watch, Workspace};
use althar_store::testing::{ChangeOptions, FakeWorkspace, Fault, MemoryKept, TestRuntime};
use althar_store::wire::{
    CollectionAsk, CollectionKey, CollectionsRead, FeedPositions, KeptObject, ObjectKind,
    ObjectsWanted, Refusal,
};
use futures_lite::future::{self, BoxedLocal, FutureExt};
use serde_json::{Map, Value, json};

type Trace = Rc<RefCell<Vec<Value>>>;

/// The text with each short id padded back to its 32 hex digits (`~1f` for `0000…001f`), as tests/vectors.rs reads it.
fn expand(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
            continue;
        }
        let mut hex = String::new();
        while let Some(&digit) = chars.peek() {
            if !digit.is_ascii_hexdigit() || digit.is_ascii_uppercase() {
                break;
            }
            hex.push(digit);
            chars.next();
        }
        out.push_str(&"0".repeat(32 - hex.len()));
        out.push_str(&hex);
    }
    out
}

/// The fake workspace, each read and watch traced, and its reads failing while it is down.
#[derive(Clone)]
struct Traced {
    fake: FakeWorkspace,
    trace: Trace,
    runtime: TestRuntime,
    down: Rc<Cell<bool>>,
}

impl Workspace for Traced {
    type Error = Fault;

    fn get_collections(
        &self,
        asks: Vec<CollectionAsk>,
    ) -> BoxedLocal<Result<CollectionsRead, Fault>> {
        let listed: Vec<Value> = asks
            .iter()
            .map(|ask| {
                let how = match (&ask.since, &ask.before) {
                    (Some(since), _) => format!("since {}", since.cursor),
                    (None, Some(_)) => "older".into(),
                    (None, None) => "newest".into(),
                };
                json!([ask.key.name(), how])
            })
            .collect();
        self.trace
            .borrow_mut()
            .push(json!(["get", self.runtime.now(), listed]));
        if self.down.get() {
            return future::ready(Err(Fault::Broke("down".into()))).boxed_local();
        }
        self.fake.get_collections(asks)
    }

    fn watch_from(&self, positions: FeedPositions, objects: ObjectsWanted) -> Watch<Fault> {
        let threads = self.fake.threads();
        let wanted: Vec<i64> = objects
            .threads
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|thread| index_in(&threads, thread))
            .collect();
        self.trace
            .borrow_mut()
            .push(json!(["watch", self.fake.cursor(), wanted]));
        self.fake.watch_from(positions, objects)
    }

    fn projections(&self) -> BoxedLocal<Result<Option<Projections>, Fault>> {
        self.fake.projections()
    }
}

/// What the store keeps, each write traced.
struct TracedKept {
    kept: MemoryKept,
    trace: Trace,
    runtime: TestRuntime,
}

impl Kept for TracedKept {
    fn read(&self) -> BoxedLocal<Result<Option<KeptState>, KeptError>> {
        self.kept.read()
    }

    fn write(&self, changes: KeptChanges) -> BoxedLocal<Result<(), KeptError>> {
        self.trace.borrow_mut().push(json!([
            "write",
            self.runtime.now(),
            changes.whole,
            changes.objects.len(),
            changes.collections.len()
        ]));
        self.kept.write(changes)
    }

    fn clear(&self) -> BoxedLocal<Result<(), KeptError>> {
        self.kept.clear()
    }
}

/// A thread's index among the workspace's, as JavaScript's `indexOf` gives it: -1 for none.
fn index_in(threads: &[String], thread: &str) -> i64 {
    threads
        .iter()
        .position(|one| one == thread)
        .map_or(-1, |index| index as i64)
}

fn nth(list: &[String], index: &Value) -> String {
    let index = index.as_u64().expect("an index") as usize;
    list.get(index % list.len().max(1))
        .cloned()
        .unwrap_or_default()
}

fn key_of(name: &str, fake: &FakeWorkspace) -> CollectionKey {
    let (of, index) = name.split_once(':').unwrap_or((name, ""));
    let index: usize = index.parse().unwrap_or(usize::MAX);
    match of {
        "projects" => CollectionKey::Projects,
        "items" => CollectionKey::items(
            fake.threads()
                .get(index)
                .cloned()
                .unwrap_or_else(|| "thread_none".into()),
        ),
        _ => {
            let project_id = fake
                .projects()
                .get(index)
                .cloned()
                .unwrap_or_else(|| "proj_none".into());
            if of == "open" {
                CollectionKey::open(project_id)
            } else {
                CollectionKey::settled(project_id)
            }
        }
    }
}

fn renaming(
    title: String,
) -> impl Fn(Option<&Arc<KeptObject>>) -> Option<Arc<KeptObject>> + Send + Sync {
    move |synced| {
        let synced = synced.filter(|one| one.kind() == ObjectKind::Card && one.has_task())?;
        let renamed = synced.with(|json| json["task"]["title"] = Value::String(title.clone()));
        Some(Arc::new(renamed.expect("a card")))
    }
}

fn options_of(trace: &Trace, runtime: &TestRuntime, ops: &[Value], kept: &MemoryKept) -> Options {
    let mut options = Options::default();
    if ops.iter().any(|op| op[0] == "kept") {
        options.kept = Some(Rc::new(TracedKept {
            kept: kept.clone(),
            trace: trace.clone(),
            runtime: runtime.clone(),
        }));
    }
    if let Some(pages) = ops.iter().find(|op| op[0] == "pages") {
        let page = |of: &str| pages[1].get(of).and_then(Value::as_i64);
        options.pages = Pages {
            items: page("items"),
            open: page("open"),
            settled: page("settled"),
            projects: page("projects"),
        };
    }
    options
}

/// Runs a scenario's steps, as the TypeScript does, and gives what it traced.
fn run(ops: &[Value]) -> Vec<Value> {
    let trace: Trace = Rc::default();
    let runtime = TestRuntime::new();
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("P", ChangeOptions::default());
    fake.add_task(&project_id, "first", ChangeOptions::default());
    fake.add_task(&project_id, "second", ChangeOptions::default());
    fake.say(&fake.threads()[1], "hello", ChangeOptions::default());
    fake.deliver();
    let down = Rc::new(Cell::new(false));
    let workspace = Traced {
        fake: fake.clone(),
        trace: trace.clone(),
        runtime: runtime.clone(),
        down: down.clone(),
    };
    let kept = MemoryKept::new();
    let open = || {
        let options = options_of(&trace, &runtime, ops, &kept);
        Rc::new(runtime.at_once(Driver::open(workspace.clone(), runtime.runtime(), options)))
    };
    let mut driver = Some(open());
    let mut presses = 0;
    // What the last `obs` said, so each says only what moved.
    let mut said: HashMap<String, Value> = HashMap::new();
    for op in ops {
        let on = driver.as_ref().expect("a driver");
        match op[0].as_str().expect("a step") {
            "kept" | "pages" => {}
            "hold" => {
                let held = on.hold(key_of(op[1].as_str().expect("a key"), &fake));
                runtime.start(held);
            }
            "release" => on.release(&key_of(op[1].as_str().expect("a key"), &fake)),
            "older" => {
                let older = on.older(&key_of(op[1].as_str().expect("a key"), &fake));
                runtime.start(older);
            }
            "adjust" => runtime.adjust(op[1].as_u64().expect("a time")),
            "deliver" => {
                fake.deliver();
            }
            "say" => {
                let thread = nth(&fake.threads(), &op[1]);
                fake.say(
                    &thread,
                    op[2].as_str().expect("words"),
                    ChangeOptions::default(),
                );
            }
            "rename" => {
                let unknown =
                    op.get(3).and_then(|options| options.get("unknown")) == Some(&json!(true));
                let options = if unknown {
                    ChangeOptions::unknown()
                } else {
                    ChangeOptions::default()
                };
                fake.rename(
                    &nth(&fake.tasks(), &op[1]),
                    op[2].as_str().expect("a title"),
                    options,
                );
            }
            "down" => down.set(op[1].as_bool().expect("whether")),
            "endWatches" => fake.end_watches(),
            "refuseWatches" => fake.refuse_watches(),
            "restartLog" => {
                fake.restart_log(&nth(&fake.projects(), &op[1]), op[2].as_str().expect("why"))
            }
            "addProject" => {
                fake.add_project(op[1].as_str().expect("a name"), ChangeOptions::default());
            }
            "addTask" => {
                let project = nth(&fake.projects(), &op[1]);
                fake.add_task(
                    &project,
                    op[2].as_str().expect("a title"),
                    ChangeOptions::default(),
                );
            }
            "settle" => fake.settle(&nth(&fake.tasks(), &op[1]), ChangeOptions::default()),
            "reopen" => fake.reopen(&nth(&fake.tasks(), &op[1]), ChangeOptions::default()),
            "remove" => fake.remove(&nth(&fake.tasks(), &op[1]), ChangeOptions::default()),
            what @ ("withdraw" | "hide") => {
                if let Some(one) = fake.items_of(&nth(&fake.threads(), &op[1])).first() {
                    if what == "withdraw" {
                        fake.withdraw(one, ChangeOptions::default());
                    } else {
                        fake.hide(one, ChangeOptions::default());
                    }
                }
            }
            "rewrite" => fake.rewrite(&nth(&fake.threads(), &op[1]), ChangeOptions::default()),
            "touch" => fake.touch(&nth(&fake.threads(), &op[1])),
            "pauseReads" => fake.pause_reads(),
            "resumeReads" => fake.resume_reads(),
            "resumeReversed" => fake.resume_reads_in(|held| held.into_iter().rev().collect()),
            "setProjections" => {
                fake.set_projections(serde_json::from_value(op[1].clone()).expect("projections"))
            }
            "reopenStore" => {
                let old = Rc::try_unwrap(driver.take().expect("a driver"))
                    .ok()
                    .expect("one driver");
                runtime.start(old.close());
                runtime.run();
                driver = Some(open());
            }
            "press" => {
                presses += 1;
                let command_id = format!("cmd_{presses}");
                let task = nth(&fake.tasks(), &op[1]);
                let title = format!("pressed {presses}");
                let press = Press {
                    command_id: command_id.clone(),
                    edits: vec![Edit::new(
                        ObjectKind::Card,
                        task.clone(),
                        renaming(title.clone()),
                    )],
                };
                let how = op[2].as_str().expect("how it is sent").to_owned();
                let sleep = runtime.sleep(op.get(3).and_then(Value::as_u64).unwrap_or(0));
                let fake = fake.clone();
                let send = async move {
                    let run_it = || fake.rename(&task, &title, ChangeOptions::command(&command_id));
                    match how.as_str() {
                        "ok" => {
                            run_it();
                            Ok(())
                        }
                        "silent" => Ok(()),
                        "refused" => Err(Fault::Refused(Refusal::new("NotFound"))),
                        "lost" => Err(Fault::Broke("lost".into())),
                        "closed" => {
                            run_it();
                            Err(Fault::Refused(Refusal::new("ConnectionClosed")))
                        }
                        "delayed" => {
                            sleep.await;
                            run_it();
                            Ok(())
                        }
                        _ => future::pending::<Result<(), Fault>>().await,
                    }
                };
                runtime.start(on.press(press, send));
            }
            "obs" => {
                let snapshot = on.snapshot();
                let mut views: Vec<(String, Value)> = snapshot
                    .collections
                    .iter()
                    .map(|(name, view)| {
                        let bits: String =
                            [view.read, view.whole, view.stale, view.failed, view.missing]
                                .iter()
                                .map(|bit| if *bit { '1' } else { '0' })
                                .collect();
                        (name.clone(), json!([name, view.members.len(), bits]))
                    })
                    .collect();
                views.sort_by(|a, b| a.0.cmp(&b.0));
                let threads = fake.threads();
                let followed: Vec<Vec<i64>> = fake
                    .followed()
                    .iter()
                    .map(|list| {
                        list.iter()
                            .map(|thread| index_in(&threads, thread))
                            .collect()
                    })
                    .collect();
                let busy = on.busy();
                let store = on.store();
                let now: [(&str, Value); 8] = [
                    ("presses", json!(*snapshot.presses)),
                    (
                        "views",
                        Value::Array(views.into_iter().map(|(_, view)| view).collect()),
                    ),
                    ("followed", json!(followed)),
                    ("asked", json!(fake.asked().len())),
                    (
                        "busy",
                        json!({ "gathering": busy.gathering, "reading": busy.reading }),
                    ),
                    (
                        "holding",
                        json!(
                            store
                                .holding()
                                .iter()
                                .map(CollectionKey::name)
                                .collect::<Vec<_>>()
                        ),
                    ),
                    (
                        "kept",
                        json!(
                            store
                                .kept()
                                .iter()
                                .map(CollectionKey::name)
                                .collect::<Vec<_>>()
                        ),
                    ),
                    ("nextWait", json!(store.next_wait())),
                ];
                let mut moved = Map::new();
                for (name, value) in now {
                    if said.get(name) == Some(&value) {
                        continue;
                    }
                    said.insert(name.to_owned(), value.clone());
                    moved.insert(name.to_owned(), value);
                }
                trace
                    .borrow_mut()
                    .push(json!(["obs", runtime.now(), moved]));
            }
            other => panic!("no such step: {other}"),
        }
        runtime.run();
    }
    let driver = Rc::try_unwrap(driver.take().expect("a driver"))
        .ok()
        .expect("one driver");
    runtime.start(driver.close());
    runtime.run();
    trace.borrow().clone()
}

#[test]
fn the_driver_does_what_the_typescript_driver_does_in_every_scenario() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/scenarios.json");
    let text = std::fs::read_to_string(path).expect("tests/vectors/scenarios.json");
    let scenarios: Vec<Value> = serde_json::from_str(&expand(&text)).expect("scenarios");
    assert!(scenarios.len() >= 50, "{} scenarios", scenarios.len());
    let mut differ = Vec::new();
    for scenario in &scenarios {
        let name = scenario["name"].as_str().expect("a name");
        let wanted = scenario["trace"].as_array().expect("a trace");
        let traced = run(scenario["ops"].as_array().expect("steps"));
        let first =
            (0..wanted.len().max(traced.len())).find(|at| wanted.get(*at) != traced.get(*at));
        if let Some(at) = first {
            differ.push(format!(
                "{name}, at {at} of its trace:\n  wanted {}\n  traced {}",
                wanted.get(at).map_or("nothing".into(), Value::to_string),
                traced.get(at).map_or("nothing".into(), Value::to_string),
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} scenarios differ:\n{}",
        differ.len(),
        scenarios.len(),
        differ.join("\n")
    );
}
