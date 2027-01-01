//! The functions on a task's folders and the record at once, over a profile's store of the case's own, called by the name
//! recordVectors.test.ts calls them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::system::Variables;
use althar_domain::MovePolicy;
use althar_git::Git;
use althar_kit::background::{AfterOpen, Background, Scope};
use althar_kit::clock::{Clock as _, SystemClock};
use althar_record::{Ledger, Making, Options, Store};
use althar_rt_place::setups::{self, Setups};
use althar_rt_place::worktrees::bases_found::find_bases_again;
use althar_rt_place::worktrees::bring_back::{self, Folders};
use althar_rt_place::worktrees::first_write::{Writes, branch_on_first_write, unbranched};
use althar_rt_place::worktrees::local::{self, Local};
use althar_rt_place::worktrees::repair::{self, Mends, Repaired, WorktreeRepair};
use althar_rt_place::worktrees::room::Room;
use althar_rt_store::{ActError, Instance, Lane, Reads};
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::calls::{git_failed, maybe, read_failed, strings, told};
use crate::local_calls;

pub const PERSON: &str = "act_00000000000000000000000000000001";

/// A launch over a store: what is let go of as the next one starts.
struct Launched {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    repair: Arc<WorktreeRepair>,
    folders: Arc<Folders>,
    local: Local,
    _mends: Mends,
    scope: Scope,
}

/// The store a case keeps, as it was last opened.
#[derive(Default)]
pub struct OnRecord(Mutex<Option<Launched>>);

pub fn act_failed(failed: ActError) -> Value {
    match failed {
        ActError::Refused(code) => told(&code),
        ActError::Read(failed) => read_failed(failed),
        other => panic!("{other}"),
    }
}

fn repaired(of: Repaired) -> Value {
    let said = (!of.said.contains('\n')).then_some(of.said);
    json!({
        "folderId": of.folder_id, "taskId": of.task_id, "folder": of.folder, "copy": of.copy, "why": of.why.as_str(),
        "repaired": of.repaired, "said": said,
        "words": of.words.map(|words| json!({ "title": words.title, "description": words.description })),
    })
}

fn launch(git: &Git, file: &Path, worktree_root: PathBuf, rows: &[String]) -> Launched {
    let store = Store::open(Options::file(file)).expect("a store");
    let connection = Connection::open(file).expect("the store’s file");
    for row in rows {
        connection.execute(row, []).expect("a row");
    }
    let making = Making::new(
        Arc::new(|| SystemClock.now_millis()),
        MovePolicy::for_runtime(false),
    );
    let ledger = Ledger::new(store.clone(), making, || {});
    let instance = Instance {
        workspace_id: String::new(),
        device_id: "dev_00000000000000000000000000000001".to_owned(),
        person_id: PERSON.to_owned(),
        system_id: "act_00000000000000000000000000000002".to_owned(),
        coordinator_id: String::new(),
    };
    let clock: althar_kit::clock::SharedClock = Arc::new(SystemClock);
    let repair = WorktreeRepair::new(repair::Parts {
        git: git.clone(),
        ledger: ledger.clone(),
        instance: instance.clone(),
        worktree_root: worktree_root.clone().into(),
        clock: clock.clone(),
    });
    let scope = Scope::new();
    // Its own look at the links is left out: a case asks for it.
    let (gate, _) = AfterOpen::gate();
    let background = Background::new(clock);
    let mends = repair.begin(&background, &scope, gate);
    let folders = Arc::new(Folders::new(bring_back::Parts {
        git: git.clone(),
        ledger: ledger.clone(),
        instance: instance.clone(),
        worktree_root: worktree_root.clone().into(),
        room: Room::default(),
    }));
    let setups = Setups::new(setups::Parts {
        ledger: ledger.clone(),
        instance: instance.clone(),
        workers: std::sync::Arc::new(althar_rt_workers::enrolled::NoWorkers),
        launch: "rt_00000000000000000000000000000001".into(),
        processes: Processes::new(&background, Variables::of_this_process()),
        shell: None,
        within: None,
        teardown_within: None,
        background: background.clone(),
        scope: scope.child(),
    });
    let local = Local::new(local::Parts {
        git: git.clone(),
        ledger: ledger.clone(),
        instance: instance.clone(),
        worktree_root: worktree_root.into(),
        room: Room::default(),
        folders: folders.clone(),
        setups,
    });
    Launched {
        reads: Reads::new(store),
        ledger,
        instance,
        repair,
        folders,
        local,
        _mends: mends,
        scope,
    }
}

impl OnRecord {
    /// Reads what is free on the disk as `room` has it, from now on.
    pub async fn with_room(&self, git: &Git, room: Room) {
        let mut on = self.0.lock().await;
        let on = on.as_mut().expect("a launch");
        on.folders = Arc::new(Folders::new(bring_back::Parts {
            git: git.clone(),
            ledger: on.ledger.clone(),
            instance: on.instance.clone(),
            worktree_root: PathBuf::new().into(),
            room,
        }));
    }

    /// Brings a task's folders back, holding nothing another call waits for.
    pub async fn back(&self, task: &str) -> Result<bool, Value> {
        let folders = (self.0.lock().await.as_ref()).map(|on| on.folders.clone());
        let back = folders.expect("a launch");
        back.bring_back(task, PERSON).await.map_err(act_failed)
    }

    /// Moves a task to Local, Althar stopping once `begun` is there: how that failed.
    pub async fn cut_short(&self, task: &str, begun: &Path) -> String {
        let on = self.0.lock().await;
        let on = on.as_ref().expect("a launch");
        let moving = on.local.move_to_local(task, None, None);
        let (moved, ()) = tokio::join!(moving, async {
            while !begun.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            on.scope.close().await;
        });
        moved.expect_err("it was cut short").to_string()
    }

    pub async fn call(&self, git: &Git, name: &str, args: &[Value]) -> Result<Value, Value> {
        let mut on = self.0.lock().await;
        let text = |at: usize| args[at].as_str().expect("text");
        if name == "launch" {
            if let Some(before) = on.take() {
                before.scope.close().await;
            }
            let rows = strings(&args[2]);
            *on = Some(launch(git, Path::new(text(0)), text(1).into(), &rows));
            return Ok(Value::Null);
        }
        let on = on.as_ref().expect("a launch");
        match name {
            "rows" => {
                let query = text(0).to_owned();
                let read = move |connection: &Connection| {
                    let rows = althar_rt_store::reads::rows(connection, &query, [], |row| {
                        row.get::<_, String>(0)
                    })?;
                    Ok(rows)
                };
                let rows = on.reads.run(Lane::Interactive, read).await;
                let rows = rows.map_err(read_failed)?.into_iter();
                let json = |row: String| serde_json::from_str::<Value>(&row).expect("JSON");
                Ok(rows.map(json).collect())
            }
            "sweep" => {
                let done = on.repair.sweep().await.map_err(read_failed)?;
                Ok(done.into_iter().map(repaired).collect())
            }
            "mend" => Ok(on.repair.mend(Path::new(text(0)), 0).await.into()),
            "git" => {
                let said = git.git(Path::new(text(0)), strings(&args[1])).await;
                said.map(Value::from).map_err(git_failed)
            }
            "bringBack" => {
                let back = on.folders.bring_back(text(0), PERSON).await;
                back.map(Value::from).map_err(act_failed)
            }
            "unbranched" => {
                let (task, device) = (text(0).to_owned(), on.instance.device_id.clone());
                let read = move |connection: &Connection| unbranched(connection, &device, &task);
                let read = on.reads.run(Lane::Interactive, read).await;
                read.map(Value::from).map_err(read_failed)
            }
            "branchOnFirstWrite" => {
                let handed = args[1].as_array().expect("pictures").iter();
                let handed: Vec<(PathBuf, String)> = handed
                    .map(|one| {
                        let text = |key: &str| maybe(&one[key]).expect("text");
                        (text("worktree").into(), text("file"))
                    })
                    .collect();
                let writes = Writes {
                    task_id: text(0),
                    handed: &handed,
                    made: args[2] == true,
                };
                let made = branch_on_first_write(git, &on.ledger, &on.instance, &writes).await;
                made.map(Value::from).map_err(act_failed)
            }
            "findBasesAgain" => {
                let of = (on.instance.device_id.as_str(), args[0].as_str());
                let found = find_bases_again(git, &on.ledger, of, PERSON, args[1] == true).await;
                let found = found.map_err(act_failed)?.into_iter().map(|one| {
                    json!({ "folderId": one.folder_id, "name": one.name, "was": one.was, "base": one.base, "toward": one.toward })
                });
                Ok(found.collect())
            }
            other => local_calls::call(&on.local, &on.reads, other, args).await,
        }
    }
}
