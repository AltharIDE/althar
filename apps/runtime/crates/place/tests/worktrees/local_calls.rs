//! The functions that place a task and move it, called by the name localVectors.test.ts calls them.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use althar_domain::{ChangeTarget, WorksIn};
use althar_git::Git;
use althar_rt_place::worktrees::local::{
    Agreed, CheckoutConsent, CheckoutSeen, Given, Kind, Local, MoveConsent, Moved, Placed,
    Settling, Spot, To, checkouts_held, local_tasks_in, moves_waiting, settled_holding,
    tasks_holding,
};
use althar_rt_place::worktrees::making::{
    Binding, Planned, StartCommit, branch_name, has_branch, prepare_worktree, start_commit_of,
    toward_here, toward_in,
};
use althar_rt_place::worktrees::room::Room;
use althar_rt_store::{Lane, Reads};
use althar_wire::generated::CheckoutAskHoldup;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::calls::{git_failed, maybe, strings};
use crate::record_calls::{PERSON, act_failed};

const DEVICE: &str = "dev_00000000000000000000000000000001";
const PROJECT: &str = "proj_00000000000000000000000000000001";

fn started(of: StartCommit) -> Value {
    json!({ "baseRef": of.base_ref, "baseCommit": of.base_commit, "fetched": of.fetched })
}

/// Those that need no record; none for a name that isn't one of them.
pub async fn making(git: &Git, name: &str, args: &[Value]) -> Option<Result<Value, Value>> {
    let text = |at: usize| args[at].as_str().expect("text");
    let at = Path::new(args.first()?.as_str().unwrap_or_default());
    let yes = |at: usize| args[at] == true;
    Some(match name {
        "branchName" => {
            let remotes = strings(&args[1]);
            let remotes: Vec<&str> = remotes.iter().map(String::as_str).collect();
            Ok(branch_name(text(0), &remotes).into())
        }
        "towardIn" => {
            let of = &args[0];
            let (repository, base) = (maybe(&of["repository"]), maybe(&of["base"]));
            let binding = Binding {
                repository: Path::new(repository.as_deref().expect("a repository")),
                base: base.as_deref(),
                change_target: maybe(&of["changeTarget"])
                    .and_then(|target| target.parse::<ChangeTarget>().ok()),
            };
            Ok(toward_in(git, &binding, args[1].as_str()).await.into())
        }
        "hasBranch" => Ok(has_branch(git, at, text(1), text(2), yes(3)).await.into()),
        "towardHere" => {
            toward_here(git, at, text(1), text(2)).await;
            Ok(Value::Null)
        }
        "startCommitOf" => {
            let start = start_commit_of(git, at, text(1), text(2), yes(3)).await;
            start.map(started).map_err(git_failed)
        }
        "prepareWorktree" => {
            let named = |key: &str| args[2][key].as_str().expect("text");
            let planned = Planned {
                repository: at,
                base: text(1),
                from: text(3),
                worktree: Path::new(named("worktree")),
                branch: named("branch"),
                plain: yes(4),
                fetch: yes(5),
            };
            let made = prepare_worktree(git, &Room::default(), planned).await;
            made.map_err(act_failed).map(|made| {
                let mut said = started(made.start);
                said["worktree"] = json!(made.worktree);
                said["branch"] = made.branch.into();
                if made.plain {
                    said["plain"] = true.into();
                }
                said
            })
        }
        _ => return None,
    })
}

fn placed(of: Placed) -> Value {
    match of {
        Placed::Ready => json!({ "kind": "ready" }),
        Placed::Taken { task_id, title } => {
            json!({ "kind": "taken", "by": { "taskId": task_id, "title": title } })
        }
        Placed::Asks { ask, seen } => json!({
            "kind": "asks", "ask": ask, "seen": { "spotId": seen.spot_id, "branch": seen.branch, "head": seen.head }
        }),
        Placed::Changes { repository, midway } => {
            let mut said = json!({ "kind": "changes", "repository": repository });
            if let Some(midway) = midway {
                said["midway"] = midway.as_str().into();
            }
            said
        }
        Placed::Overwrites { repository, files } => {
            json!({ "kind": "overwrites", "repository": repository, "files": files })
        }
    }
}

fn moved(of: Moved) -> Value {
    match of {
        Moved::Moved => json!({ "kind": "moved" }),
        Moved::Waits(why) => json!({ "kind": "waits", "why": why }),
        Moved::Asks { ask, seen } => json!({
            "kind": "asks", "ask": ask, "seen": { "branch": seen.branch, "head": seen.head }
        }),
    }
}

fn consent(of: &Value) -> CheckoutConsent {
    CheckoutConsent {
        seen: CheckoutSeen {
            spot_id: maybe(&of["spotId"]).expect("a folder"),
            branch: maybe(&of["branch"]),
            head: maybe(&of["head"]).expect("a commit"),
        },
        holdup: match of["holdup"].as_str() {
            Some("changes") => CheckoutAskHoldup::Changes,
            _ => CheckoutAskHoldup::Branch,
        },
        answer: match of["answer"].as_str() {
            Some("wait") => Agreed::Wait,
            Some("switch") => Agreed::Switch,
            _ => Agreed::FromBranch,
        },
    }
}

fn other(spot: Option<Spot>) -> Value {
    spot.map_or(
        Value::Null,
        |spot| json!({ "taskId": spot.task_id, "title": spot.title }),
    )
}

async fn who(local: &Local, reads: &Reads, task: &str, repository: &Path) -> Value {
    let read = |connection: &Connection| {
        let moving = moves_waiting(connection, DEVICE)?.into_iter().map(|one| {
            json!({ "taskId": one.task_id, "movingTo": one.to.as_str(), "change": one.change })
        });
        let settled = settled_holding(connection, DEVICE)?.into_iter();
        Ok(json!({
            "held": checkouts_held(connection, DEVICE)?,
            "holding": tasks_holding(connection, DEVICE)?,
            "settled": settled.map(|spot| spot.id).collect::<Vec<_>>(),
            "inProject": local_tasks_in(connection, DEVICE, PROJECT)?,
            "moving": moving.collect::<Vec<_>>(),
        }))
    };
    let mut said = reads.run(Lane::Interactive, read).await.expect("a read");
    said["holder"] = other(local.holder_of(repository, task).await.expect("a holder"));
    said["taken"] = other(local.local_taken_for(task).await.expect("a task"));
    let spots = local.spots(task).await.expect("its folders");
    said["local"] = spots.iter().any(|spot| spot.kind == Kind::Checkout).into();
    said
}

pub async fn call(
    local: &Local,
    reads: &Reads,
    name: &str,
    args: &[Value],
) -> Result<Value, Value> {
    let text = |at: usize| args[at].as_str().expect("text");
    let over = args.last().cloned().unwrap_or_default();
    let told = over["told"] == true;
    let at_work: HashSet<String> = strings(&over["atWork"]).into_iter().collect();
    let settling = Settling {
        told: &move |_| told,
        at_work: &move || at_work.clone(),
    };
    let spot = async |id: &str| {
        let spots = local.spots(text(0)).await.expect("its folders");
        let found = spots.into_iter().find(|spot| spot.id == id);
        found.expect("the folder")
    };
    let answer = match name {
        "place" => {
            let works_in = match text(1) {
                "checkout" => WorksIn::Checkout,
                _ => WorksIn::Worktree,
            };
            let consents = args[2].as_array().expect("answers").iter();
            let consents: Vec<CheckoutConsent> = consents.map(consent).collect();
            let at = local.place(text(0), works_in, &consents, &settling).await;
            at.map(placed)
        }
        "leaveCheckouts" => {
            let waits = args[1] == true;
            let left = local.leave_checkouts(text(0), std::future::ready(Ok(waits)));
            left.await.map(|()| Value::Null)
        }
        "settled" => {
            let gave = local.give_back(&spot(text(1)).await, &settling).await;
            gave.map(|gave| match gave {
                Given::Back => "back".into(),
                Given::Held => "held".into(),
                Given::Left => "left".into(),
                Given::Changes => "changes".into(),
            })
        }
        "reopened" => {
            let spot = spot(text(1)).await;
            let on = local.reopened(&spot, "when it was settled").await;
            on.map(|()| Value::Null)
        }
        "placeBroughtBack" => local.place_brought_back(text(0)).await.map(Value::from),
        "foldersBackFor" => {
            let back = local.folders_back_for(text(0), PERSON).await;
            back.map(Value::from)
        }
        "moveToLocal" => {
            let consent = args[2].is_object().then(|| MoveConsent {
                branch: maybe(&args[2]["branch"]),
                head: maybe(&args[2]["head"]).expect("a commit"),
            });
            let change = args[1].as_str();
            let went = local.move_to_local(text(0), change, consent.as_ref()).await;
            went.map(moved)
        }
        "moveToWorktree" => {
            let went = local.move_to_worktree(text(0), args[1].as_str()).await;
            went.map(moved)
        }
        "waitMove" => {
            let to = match text(2) {
                "checkout" => To::Checkout,
                _ => To::Worktree,
            };
            let waits = local.wait_move(text(0), args[1].as_str(), to, text(3));
            waits.await.map(|()| Value::Null)
        }
        "dropMove" => local.drop_move(text(0)).await.map(|()| Value::Null),
        "madeHere" => {
            let made = local.made_here(text(0), &PathBuf::from(text(1))).await;
            made.map(Value::from)
        }
        "leftIn" => {
            let left = local.left_in(text(0), &PathBuf::from(text(1))).await;
            left.map(Value::from)
        }
        "who" => Ok(who(local, reads, text(0), Path::new(text(1))).await),
        other => panic!("no function is named {other}"),
    };
    answer.map_err(act_failed)
}
