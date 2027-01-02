//! Every function a case names, called by the name the TypeScript's vectors call it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_domain::ChangeTarget;
use althar_git::{Git, GitFailed};
use althar_kit::clock::SystemClock;
use althar_kit::errors::{ErrorCode, gone};
use althar_rt_place::worktrees::base_again::{Recorded, base_found_again};
use althar_rt_place::worktrees::checkouts::{
    Checkout, GaveBack, give_back, read_checkout, switch_refused, take_checkout,
};
use althar_rt_place::worktrees::code::{
    Asked, CodeRoot, CodeRoots, find_code, named_in, read_code, read_code_image,
};
use althar_rt_place::worktrees::diffs::{
    base_of, changed_between, changed_files, file_diff, review_base_of, target_ref_of,
    unchanged_file_diff,
};
use althar_rt_place::worktrees::file_bytes::{HeldFiles, PieceAsked, blob_piece, disk_piece};
use althar_rt_place::worktrees::removal::{Stayed, remove_worktree};
use althar_rt_place::worktrees::review_copy::snapshot_for_review;
use althar_rt_place::worktrees::room::{Room, files_of};
use althar_rt_store::ReadError;
use serde::Serialize;
use serde_json::{Value, json};

use crate::record_calls::OnRecord;

pub struct Functions {
    git: Git,
    held: HeldFiles,
    on_record: OnRecord,
}

/// A failure by its code, as a client is told it.
pub fn told(code: &ErrorCode) -> Value {
    serde_json::to_value(code).expect("JSON")
}

pub fn git_failed(failed: GitFailed) -> Value {
    told(&failed.error_code())
}

pub fn read_failed(failed: ReadError) -> Value {
    match failed {
        ReadError::NotFound { kind, .. } => {
            let mut said = json!({ "_tag": "NotFound" });
            if let Some(what) = gone(kind) {
                said["what"] = what.as_str().into();
            }
            said
        }
        ReadError::Coded(code) => told(&code),
        ReadError::Git(failed) => git_failed(failed),
        ReadError::Owed(part) => json!({ "owed": part }),
        other => panic!("{other}"),
    }
}

fn answered<T: Serialize>(answer: Result<T, ReadError>) -> Result<Value, Value> {
    answer.map(value_of).map_err(read_failed)
}

fn value_of<T: Serialize>(answer: T) -> Value {
    serde_json::to_value(answer).expect("JSON")
}

pub fn strings(value: &Value) -> Vec<String> {
    let all = value.as_array().into_iter().flatten();
    all.map(|one| one.as_str().expect("text").to_owned())
        .collect()
}

fn paths(value: &Value) -> Vec<PathBuf> {
    strings(value).into_iter().map(PathBuf::from).collect()
}

pub fn maybe(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn place(value: &Value) -> CodeRoots {
    let roots = value["roots"].as_array().expect("roots").iter();
    let text = |value: &Value| value.as_str().expect("text").to_owned();
    CodeRoots {
        in_task: value["kind"] == "task",
        roots: roots
            .map(|root| CodeRoot {
                slug: text(&root["slug"]),
                name: text(&root["name"]),
                branch: text(&root["branch"]),
                path: text(&root["path"]).into(),
                commit: maybe(&root["commit"]),
                base: maybe(&root["base"]),
                within: maybe(&root["within"]),
                seen: paths(&root["seen"]),
                editor: text(&root["editor"]).into(),
            })
            .collect(),
    }
}

fn asked(value: &Value) -> PieceAsked {
    PieceAsked {
        offset: value["offset"].as_u64().expect("an offset"),
        length: value["length"].as_u64().expect("a length"),
        version: maybe(&value["version"]),
    }
}

fn recorded(value: &Value) -> Recorded {
    Recorded {
        base_commit: maybe(&value["baseCommit"]).expect("a commit"),
        base_ref: maybe(&value["baseRef"]),
        toward: maybe(&value["toward"]),
        change_target: maybe(&value["changeTarget"]).map(|target| match target.as_str() {
            "fork" => ChangeTarget::Fork,
            "upstream" => ChangeTarget::Upstream,
            "upstream_branch" => ChangeTarget::UpstreamBranch,
            other => panic!("{other}"),
        }),
    }
}

fn checkout(of: Checkout) -> Value {
    json!({
        "branch": of.branch,
        "head": of.head,
        "uncommitted": of.uncommitted,
        "untracked": of.untracked,
        "midway": of.midway.map(|midway| midway.as_str()),
    })
}

fn gave_back(of: GaveBack) -> Value {
    match of {
        GaveBack::Back => json!({ "kind": "back" }),
        GaveBack::Moved => json!({ "kind": "moved" }),
        GaveBack::Changes(files) => json!({ "kind": "changes", "files": files }),
        GaveBack::Overwrites(files) => json!({ "kind": "overwrites", "files": files }),
    }
}

/// A piece's version, but where it is the disk's, which is another each time.
fn versioned(piece: Value) -> Value {
    let mut piece = piece;
    let version = piece["version"].as_str().expect("a version");
    if version.len() != 40 || !version.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        piece["version"] = "of the disk".into();
    }
    piece
}

impl Functions {
    pub fn new(git: Git) -> Self {
        Self {
            git,
            held: HeldFiles::new(Arc::new(SystemClock)),
            on_record: OnRecord::default(),
        }
    }

    /// Git as Althar runs it, asked while another is.
    pub async fn on_git(&self, folder: PathBuf, args: Value) -> Result<Value, Value> {
        let said = self.git.git(&folder, strings(&args)).await;
        said.map(Value::from).map_err(git_failed)
    }

    /// What is free on the disk, from now on.
    pub async fn with_room(&self, room: Room) {
        self.on_record.with_room(&self.git, room).await;
    }

    /// Moves a task to Local, Althar stopping once `begun` is there: how that failed.
    pub async fn cut_short(&self, task: &str, begun: &Path) -> String {
        self.on_record.cut_short(task, begun).await
    }

    /// Brings a task's folders back, asked while another is.
    pub async fn back(&self, task: &str) -> Result<bool, Value> {
        self.on_record.back(task).await
    }

    /// Calls a function by its name in the TypeScript.
    pub async fn call(&self, name: &str, args: &[Value]) -> Result<Value, Value> {
        let git = &self.git;
        let maybe = |at: usize| args.get(at).and_then(Value::as_str);
        let text = |at: usize| maybe(at).expect("text");
        let at = Path::new(maybe(0).unwrap_or_default());
        if let Some(made) = crate::local_calls::making(git, name, args).await {
            return made;
        }
        match name {
            "readCheckout" => {
                let read = read_checkout(git, at).await;
                read.map(checkout).map_err(git_failed)
            }
            "takeCheckout" => {
                let taken = take_checkout(git, at, text(1), text(2)).await;
                let said = |taken: althar_rt_place::worktrees::checkouts::TakenCheckout| json!({ "branch": taken.branch, "returnsTo": taken.returns_to });
                taken.map(said).map_err(git_failed)
            }
            "giveBack" => {
                let given = give_back(git, at, text(1), text(2)).await;
                given.map(gave_back).map_err(git_failed)
            }
            "switchRefused" => Ok(switch_refused(git, at, text(1)).await.into()),
            "removeWorktree" => match remove_worktree(git, at, Path::new(text(1))).await {
                Ok(()) => Ok(Value::Null),
                Err(Stayed::Git(failed)) => Err(git_failed(failed)),
                Err(Stayed::Left(failed)) => panic!("{failed}"),
            },
            "filesOf" => Ok(files_of(git, at, text(1)).await.into()),
            "baseOf" => Ok(base_of(git, at, maybe(1), text(2)).await.into()),
            "reviewBaseOf" => Ok(review_base_of(git, at, maybe(1), maybe(2)).await.into()),
            "targetRefOf" => {
                let (toward, default) = (args[1]["toward"].as_str(), &args[1]["defaultBranch"]);
                let default = default.as_str().expect("a branch");
                Ok(target_ref_of(git, at, toward, default).await.into())
            }
            "changedFiles" => answered(changed_files(git, at, text(1)).await),
            "changedBetween" => answered(changed_between(git, at, text(1), text(2)).await),
            "fileDiff" => answered(file_diff(git, at, text(1), text(2), maybe(3)).await),
            "unchangedFileDiff" => answered(unchanged_file_diff(git, at, text(1)).await),
            "baseFoundAgain" => {
                let always = args.get(2).is_some_and(|always| *always == true);
                let found = base_found_again(git, at, &recorded(&args[1]), always).await;
                Ok(found.map_or(
                    Value::Null,
                    |found| json!({ "base": found.base, "toward": found.toward, "gone": found.gone }),
                ))
            }
            "snapshotForReview" => {
                let round = args[1].as_i64().expect("a round");
                let taken = snapshot_for_review(git, at, round)
                    .await
                    .map_err(git_failed)?;
                Ok(json!({ "copy": taken.copy, "commit": taken.commit, "tree": taken.tree }))
            }
            "findCode" => {
                let messages = args[1].as_array().expect("messages").iter();
                let messages: Vec<Asked> = messages
                    .map(|message| Asked {
                        at: message["at"].as_str().map(str::to_owned),
                        names: strings(&message["names"]),
                    })
                    .collect();
                Ok(value_of(find_code(git, &place(&args[0]), &messages).await))
            }
            "readCode" => {
                let line = args[3].as_i64();
                answered(read_code(git, &place(&args[0]), text(1), maybe(2), line).await)
            }
            "readCodeImage" => answered(read_code_image(git, &place(&args[0]), text(1)).await),
            "namedIn" => Ok(named_in(&place(&args[0]), text(1)).into()),
            "diskPiece" => {
                let piece = disk_piece(at, &paths(&args[1]), &asked(&args[2])).await;
                answered(piece).map(versioned)
            }
            "blobPiece" => {
                let asked = asked(&args[3]);
                let piece = blob_piece(git, &self.held, at, text(1), text(2), &asked).await;
                answered(piece).map(versioned)
            }
            "launch" | "rows" | "sweep" | "mend" | "git" | "bringBack" | "unbranched"
            | "branchOnFirstWrite" | "findBasesAgain" | "place" | "settled" | "reopened"
            | "placeBroughtBack" | "foldersBackFor" | "moveToLocal" | "moveToWorktree"
            | "leaveCheckouts" | "waitMove" | "dropMove" | "madeHere" | "leftIn" | "who" => {
                self.on_record.call(git, name, args).await
            }
            _ => crate::folder_calls::call(git, name, args).await,
        }
    }
}
