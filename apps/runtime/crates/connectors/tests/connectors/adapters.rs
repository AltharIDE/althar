//! An adapter's calls, as the vectors name them: a code host's and its releases', and a tracker's.

use althar_connectors::code_hosts::releases::{HostReleases, Publishing, ReleaseUpload};
use althar_connectors::credentials::AdapterOptions;
use althar_connectors::model::{
    Asked, ChangeRequest, CodeHost, PictureUpload, Repository, Tracker,
};
use althar_connectors::products::Adapter;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::{Value, json};

use crate::replay::{Play, Step, ended, read, target};

/// An adapter being played.
pub struct Made(pub Adapter);

impl Made {
    pub fn by(make: fn(AdapterOptions) -> Adapter, options: AdapterOptions) -> Box<dyn Play> {
        Box::new(Self(make(options)))
    }
}

/// What an adapter says it can do, as a tracker, a code host, or both at once.
pub fn capabilities(made: &Adapter) -> Value {
    let tracker = made.tracker.as_ref();
    let host = made.host.as_ref();
    let mut all = tracker.map_or_else(|| json!({}), |tracker| json!(tracker.capabilities()));
    let host = host.map_or(Value::Null, |host| json!(host.capabilities()));
    for (name, value) in host.as_object().into_iter().flatten() {
        all[name] = value.clone();
    }
    all
}

/// Bytes, as the vectors hold them.
pub fn bytes(kept: &Value) -> Vec<u8> {
    let kept = kept["$bytes"].as_str().expect("bytes");
    STANDARD.decode(kept).expect("base64")
}

pub fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

/// What a call ended as.
async fn end<T: Serialize>(asked: Asked<'_, T>) -> Option<Value> {
    ended(asked.await)
}

/// What one an adapter may be without ended as.
async fn may<T: Serialize>(asked: Option<Asked<'_, T>>) -> Option<Value> {
    ended(asked?.await)
}

impl Play for Made {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        Box::pin(async move {
            if let Some(host) = &self.0.host {
                if let Some(said) = Box::pin(of_host(host.as_ref(), step)).await {
                    return Some(said);
                }
                if let Some(said) = Box::pin(of_releases(host.as_ref(), step)).await {
                    return Some(said);
                }
            }
            of_tracker(self.0.tracker.as_deref()?, step).await
        })
    }
}

/// An input after the first, where it is given.
fn given(step: &Step, at: usize) -> Option<&Value> {
    step.input.get(at).filter(|given| !given.is_null())
}

/// What a merge gave, with what a listed change said beside a change's own: the TypeScript spreads the change it is given,
/// whatever else it says, where the Rust has a change alone.
fn carried(given: &Value, mut merged: Value) -> Value {
    let own = json!(read::<ChangeRequest>(given));
    let given = given.as_object().into_iter().flatten();
    if let Some(said) = merged.get_mut("ok").and_then(Value::as_object_mut) {
        for (name, value) in given.filter(|(name, _)| own.get(name).is_none()) {
            said.entry(name).or_insert_with(|| value.clone());
        }
    }
    merged
}

async fn of_host(host: &dyn CodeHost, step: &Step) -> Option<Value> {
    match step.call.as_str() {
        "account" => return end(host.account()).await,
        "allowance" => return crate::replay::ok(host.allowance()),
        "repositories" => return end(host.repositories()).await,
        "reach" => return may(host.reach()).await,
        "owners" => return end(host.owners()).await,
        "createRepository" => return end(host.create_repository(&read(&step.input[0]))).await,
        "repository" => return end(host.repository(&read::<Vec<String>>(&step.input[0]))).await,
        _ => {}
    }
    let on = step
        .input
        .first()
        .filter(|on| on.get("defaultBranch").is_some())?;
    let on: &Repository = &read(on);
    let second = || step.input.get(1).expect("a second input");
    let with = |name: &str| given(step, 2).and_then(|with| with.get(name)).cloned();
    match step.call.as_str() {
        "findChange" => {
            let from: Option<Repository> = given(step, 2).map(read);
            end(host.find_change(on, text(second()), from.as_ref())).await
        }
        "findChanges" => {
            let from: Option<Repository> = given(step, 2).map(read);
            end(host.find_changes(on, text(second()), from.as_ref())).await
        }
        "openChange" => end(host.open_change(on, &read(second()))).await,
        "change" => {
            let queue = with("queue") == Some(json!(true));
            end(host.change(on, read(second()), queue)).await
        }
        "listChanges" => end(host.list_changes(on, &read(second()))).await,
        "mergeRules" => may(host.merge_rules(on, &read(second()))).await,
        "openChanges" => may(host.open_changes(on)).await,
        "markReady" => end(host.mark_ready(on, &read(second()))).await,
        "merge" => {
            let how = given(step, 2).map(read).unwrap_or_default();
            let merged = end(host.merge(on, &read(second()), how)).await;
            merged.map(|merged| carried(second(), merged))
        }
        "mergeWithoutQueue" => may(host.merge_without_queue(on, &read(second()))).await,
        "mergeWays" => end(host.merge_ways(on, text(second()))).await,
        "enqueue" => {
            let how = given(step, 2).map(read).unwrap_or_default();
            end(host.enqueue(on, &read(second()), how)).await
        }
        "leaveQueue" => end(host.leave_queue(on, &read(second()))).await,
        "branchHead" => end(host.branch_head(on, text(second()))).await,
        "isProtected" => may(host.is_protected(on, text(second()))).await,
        "contains" => end(host.contains(on, &read(second()), text(&step.input[2]))).await,
        "madeBy" => end(host.made_by(on, text(second()))).await,
        "madeFrom" => {
            let base = given(step, 3).map(text);
            may(host.made_from(on, &read(second()), text(&step.input[2]), base)).await
        }
        "closeChange" => end(host.close_change(on, &read(second()))).await,
        "deleteBranch" => end(host.delete_branch(on, &read(second()))).await,
        "reopenChange" => end(host.reopen_change(on, &read(second()))).await,
        "editChange" => end(host.edit_change(on, &read(second()), &read(&step.input[2]))).await,
        "updateBranch" => {
            let head = with("expectedHead").expect("a head");
            end(host.update_branch(on, &read(second()), text(&head))).await
        }
        "checks" => {
            let strict = with("strict") == Some(json!(true));
            end(host.checks(on, text(second()), strict)).await
        }
        "checkLog" => {
            let whole = given(step, 2) == Some(&json!(true));
            end(host.check_log(on, &read(second()), whole)).await
        }
        "checkAnnotations" => may(host.check_annotations(on, &read(second()))).await,
        "checkSteps" => may(host.check_steps(on, &read(second()))).await,
        "checkWorkflow" => may(host.check_workflow(on, &read(second()))).await,
        "checkArtifacts" => may(host.check_artifacts(on, &read(second()))).await,
        "checkArtifact" => {
            let read = host.check_artifact(on, text(second()), read(&step.input[2]))?;
            let read = read.await;
            ended(read.map(|bytes| json!({ "$bytes": STANDARD.encode(bytes) })))
        }
        "checkReport" => may(host.check_report(on, &read(second()))).await,
        "rerun" => end(host.rerun(on, &read(second()))).await,
        "activity" => {
            let since = given(step, 2).map(text);
            end(host.activity(on, read(second()), since)).await
        }
        "reply" => end(host.reply(on, read(second()), &read(&step.input[2]))).await,
        "pushTarget" => ended(host.push_target(on).await.map(|to| target(&to))),
        "changeToReview" => end(host.change_to_review(on, read(second()))).await,
        "postReview" => end(host.post_review(on, read(second()), &read(&step.input[2]))).await,
        "uploadPicture" => {
            let picture = second();
            let picture = PictureUpload {
                bytes: bytes(&picture["bytes"]),
                name: text(&picture["name"]).to_owned(),
                media_type: text(&picture["mediaType"]).to_owned(),
            };
            may(host.upload_picture(on, &picture)).await
        }
        "editComment" => {
            let (id, body) = (text(&step.input[2]), text(&step.input[3]));
            may(host.edit_comment(on, read(second()), id, body)).await
        }
        _ => None,
    }
}

async fn of_releases(host: &(impl HostReleases + ?Sized), step: &Step) -> Option<Value> {
    let on = step
        .input
        .first()
        .filter(|on| on.get("defaultBranch").is_some())?;
    let on: &Repository = &read(on);
    let second = step.input.get(1)?;
    match step.call.as_str() {
        "commitOf" => end(host.commit_of(on, text(second))).await,
        "tag" => end(host.tag(on, text(second))).await,
        "pushTag" => end(host.push_tag(on, &read(second))).await,
        "deleteTag" => end(host.delete_tag(on, text(second))).await,
        "release" => end(host.release(on, text(second))).await,
        "publishRelease" => {
            let kept = &step.input[2];
            let files = kept["files"].as_array().map(|files| {
                let file = |file: &Value| ReleaseUpload {
                    name: text(&file["name"]).to_owned(),
                    bytes: bytes(&file["bytes"]),
                    media_type: text(&file["mediaType"]).to_owned(),
                };
                files.iter().map(file).collect()
            });
            let publishing = Publishing {
                name: kept["name"].as_str().map(str::to_owned),
                notes: kept["notes"].as_str().map(str::to_owned),
                files,
            };
            end(host.publish_release(on, text(second), &publishing)).await
        }
        "runs" => end(host.runs(on, text(second))).await,
        "approveRun" => end(host.approve_run(on, &read(second), &read(&step.input[2]))).await,
        "rerunFailed" => end(host.rerun_failed(on, &read(second))).await,
        _ => None,
    }
}

async fn of_tracker(tracker: &dyn Tracker, step: &Step) -> Option<Value> {
    let first = step.input.first();
    let first = || first.expect("an input");
    let wanted = given(step, 2).map(|with| with.get("wanted").unwrap_or(with));
    let wanted = wanted.and_then(Value::as_str);
    match step.call.as_str() {
        "account" => end(tracker.account()).await,
        "containers" => end(tracker.containers()).await,
        "issue" => end(tracker.issue(text(first()))).await,
        "mine" => {
            let which = step.input.first().map(read).unwrap_or_default();
            end(tracker.mine(&which)).await
        }
        "find" => end(tracker.find(&read(first()))).await,
        "comments" => end(tracker.comments(&read(first()), read(&step.input[1]))).await,
        "comment" => end(tracker.comment(&read(first()), text(&step.input[1]))).await,
        "link" => end(tracker.link(&read(first()), &read(&step.input[1]))).await,
        "start" => end(tracker.start(&read(first()))).await,
        "create" => end(tracker.create(text(first()), &read(&step.input[1]))).await,
        "choices" => end(tracker.choices(&read(first()), read(&step.input[1]), wanted)).await,
        "choicesIn" => end(tracker.choices_in(text(first()), read(&step.input[1]), wanted)).await,
        "update" => end(tracker.update(&read(first()), &read(&step.input[1]))).await,
        _ => None,
    }
}
