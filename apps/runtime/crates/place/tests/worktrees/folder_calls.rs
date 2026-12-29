//! The functions on the folders beside a task's own, called by the name folderVectors.test.ts calls them.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_git::{Git, Target};
use althar_kit::clock::SystemClock;
use althar_rt_place::worktrees::coordinator_folder::{ReadsFrom, reads_of};
use althar_rt_place::worktrees::copies::{Copies, CopyOf, NotSigned, SignIns};
use althar_rt_place::worktrees::other_tasks::{Place, TaskChange, change_of, shared_paths};
use althar_rt_place::worktrees::other_tasks_words::{DiffAsked, diff_words, touched_words};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::calls::{git_failed, maybe, read_failed, strings};

/// Althar's own sign-in: the address it reaches the host by, none, or `fails`.
struct Signed(Option<String>);

impl SignIns for Signed {
    fn reaches<'a>(
        &'a self,
        _: &'a Path,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<Target>, NotSigned>> {
        Box::pin(async move {
            match self.0.as_deref() {
                Some("fails") => Err("no".into()),
                Some(url) => Ok(Some(Target {
                    url: url.to_owned(),
                    header: None,
                })),
                None => Ok(None),
            }
        })
    }
}

fn path(value: &Value) -> PathBuf {
    value.as_str().expect("a path").into()
}

fn place(value: &Value) -> Place {
    let text = |key: &str| value[key].as_str().expect("text").to_owned();
    Place {
        slug: text("slug"),
        name: text("name"),
        path: text("path").into(),
        branch: text("branch"),
        base_ref: maybe(&value["baseRef"]),
        base_commit: maybe(&value["baseCommit"]),
        toward: maybe(&value["toward"]),
        branched: value["branched"] == 1,
        local: value["kind"] == "checkout",
        ready: value["state"] == "ready",
        cleaned: value["state"] == "cleaned",
        returned: !value["returnedAt"].is_null(),
        root: maybe(&value["root"]).map(PathBuf::from),
    }
}

async fn change(git: &Git, places: &Value) -> Result<TaskChange, Value> {
    let places: Vec<Place> = places
        .as_array()
        .expect("places")
        .iter()
        .map(place)
        .collect();
    change_of(git, &places).await.map_err(read_failed)
}

async fn fresh(git: &Git, args: &[Value]) -> Result<Value, Value> {
    let (repository, at) = (path(&args[0]), path(&args[1]));
    let from = maybe(&args[3]).map_or_else(|| repository.clone(), PathBuf::from);
    let remote = maybe(&args[4]).unwrap_or_else(|| "origin".to_owned());
    let copy = CopyOf {
        repository: &repository,
        path: &at,
        from: &from,
        remote: &remote,
    };
    let signed = args.get(5).map(|url| Signed(maybe(url)));
    let signed = signed.as_ref().map(|signed| signed as &dyn SignIns);
    let copies = Copies::new(git.clone(), Arc::new(SystemClock));
    let base = args[2].as_str().expect("a branch");
    let made = copies.fresh(copy, base, signed).await.map_err(git_failed)?;
    Ok(json!({
        "fetched": made.fetched.as_str(),
        "lastFetched": made.last_fetched.map(|_| "a time"),
        "hosted": made.hosted,
    }))
}

fn reads(of: &Value) -> Value {
    let objects: Vec<PathBuf> = strings(&of["objects"])
        .into_iter()
        .map(Into::into)
        .collect();
    let reads = reads_of(ReadsFrom {
        home: &path(&of["home"]),
        xdg_config: of["xdgConfig"].as_str(),
        folder: &path(&of["folder"]),
        mirrors: &path(&of["mirrors"]),
        objects: &objects,
    });
    json!({ "allowed": reads.allowed, "denied": reads.denied })
}

/// Calls a function by its name there.
pub async fn call(git: &Git, name: &str, args: &[Value]) -> Result<Value, Value> {
    match name {
        "freshCopy" => fresh(git, args).await,
        "copyAt" => {
            let (repository, at) = (path(&args[0]), path(&args[1]));
            let copy = CopyOf {
                repository: &repository,
                path: &at,
                from: &repository,
                remote: "origin",
            };
            let copies = Copies::new(git.clone(), Arc::new(SystemClock));
            let commit = args[2].as_str().expect("a commit");
            let made = copies.at(copy, commit).await;
            made.map(|()| Value::Null).map_err(git_failed)
        }
        "textOf" => Ok(fs::read_to_string(path(&args[0])).expect("a text").into()),
        "readsOf" => Ok(reads(&args[0])),
        "taskDiff" => {
            let change = change(git, &args[0]).await?;
            let asked = DiffAsked {
                paths: strings(&args[1]["paths"]),
                page: args[1]["page"].as_f64(),
            };
            let shown = usize::try_from(args[2].as_u64().expect("a number")).expect("a number");
            let words = diff_words(git, ("pay", "Go for payments"), &change, &asked).await;
            let words = words.map_err(git_failed)?;
            Ok(json!({ "touched": touched_words(&change, shown), "words": words }))
        }
        "sharedPaths" => {
            let (mine, theirs) = (change(git, &args[0]).await?, change(git, &args[1]).await?);
            Ok(shared_paths(&mine, &theirs).into())
        }
        other => panic!("no function is named {other}"),
    }
}
