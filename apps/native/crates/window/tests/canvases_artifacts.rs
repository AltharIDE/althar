//! A project's Artifacts and the open one's own chat, their view model (the renderer's `artifactsView.test.tsx` and
//! `artifactRoom.test.tsx`, but how they are drawn).
mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{
    CanvasAnchor, CanvasAnchorWhole, ErrorCode, ErrorCodeNotFound, PlanStep, PlanStepKey,
};
use althar_window::features::canvases::artifacts::{ArtifactsModel, OpenArtifact, by_of, is_new};
use althar_window::features::canvases::opening::ask_to_open;
use althar_window::shared::composer::attachments::{Attachments, Receiver};
use althar_window::shared::composer::comments::{CanvasSpot, CommentOn, GatheredComment};
use althar_window::shared::composer::drafts::draft_key;
use althar_window::shared::conversation::composer::take_message;
use althar_window::shared::conversation::live_thread::Composing;
use althar_window::state::Saved;
use serde_json::{Value, json};
use support::{Opened, opened};

const PROJECT: &str = "proj_1";

fn canvas(id: &str, latest: u32, seen: Option<u32>, chat: Value) -> Value {
    let mut canvas = json!({
        "id": id, "projectId": PROJECT, "name": id, "group": null,
        "latest": {
            "number": latest, "base": null, "title": format!("The {id}"), "kind": "markdown", "entry": "README.md",
            "manifest": "1".repeat(64), "entrySha256": "e".repeat(64), "note": null, "files": 1, "bytes": 120,
            "by": { "role": "lead", "taskId": "task_1", "taskTitle": "Redesign sign-in" },
            "at": "2026-09-29T12:00:00.000Z",
        },
        "versions": latest, "openComments": 0, "archived": false, "seen": seen,
    });
    if !chat.is_null() {
        canvas["chat"] = chat;
    }
    canvas
}

fn drawing(task: &str) -> Value {
    json!({
        "projectId": PROJECT, "startedAt": "2026-09-29T12:00:00.000Z", "taskId": task,
        "threadId": format!("thr_of_{task}"), "title": "Drawn still",
    })
}

struct Bed {
    opened: Opened,
    model: ArtifactsModel,
}

impl Bed {
    fn run(&self) {
        self.opened.runtime.run();
    }

    fn ids(&self) -> Vec<String> {
        (self.model.canvases().iter())
            .map(|one| one.id.clone())
            .collect()
    }
}

fn bed(canvases: Vec<Value>, drawn: Vec<Value>) -> Bed {
    let opened = opened();
    let kept = Rc::new(RefCell::new(canvases));
    (opened.calls).answer("ListCanvases", move |_| Ok(json!(*kept.borrow())));
    (opened.calls).answer("ListArtifactsDrawing", move |_| Ok(json!(drawn)));
    let model = ArtifactsModel::new(opened.workspace.clone(), PROJECT, &opened.scope);
    model.set_shown(true);
    let bed = Bed { opened, model };
    bed.run();
    bed
}

fn refused() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

fn lead() -> PlanStep {
    PlanStep {
        agent_id: "claude".into(),
        effort: None,
        key: PlanStepKey::Implement,
        model: Some("small".into()),
        skipped: false,
        extra: Default::default(),
    }
}

/// A chat started, as the workspace answers `StartTask`.
fn started(asked: &Value) -> Value {
    json!({
        "id": asked["taskId"], "threadId": format!("thr_of_{}", asked["taskId"].as_str().unwrap_or_default()),
        "projectId": PROJECT, "title": asked["title"], "slug": "sign-in", "state": "running", "waiting": 0,
        "createdAt": "2026-09-29T12:00:00.000Z", "updatedAt": "2026-09-29T12:00:00.000Z",
    })
}

#[test]
fn lists_what_there_is_and_never_says_there_are_none_before_both_reads_answer() {
    let bed = bed(
        vec![
            canvas("cnv_a", 3, Some(2), Value::Null),
            canvas("cnv_b", 1, Some(1), Value::Null),
        ],
        vec![drawing("task_9")],
    );
    assert!(!bed.model.loading() && !bed.model.unanswered());
    assert_eq!(bed.ids(), ["cnv_a", "cnv_b"]);
    let canvases = bed.model.canvases();
    assert!(is_new(&canvases[0]) && !is_new(&canvases[1]));
    assert_eq!(by_of(&canvases[0]), "Lead of Redesign sign-in");

    let failing = opened();
    failing.calls.refuse("ListCanvases", refused());
    failing
        .calls
        .answer("ListArtifactsDrawing", |_| Ok(json!([])));
    let model = ArtifactsModel::new(failing.workspace.clone(), PROJECT, &failing.scope);
    model.set_shown(true);
    failing.runtime.run();
    assert!(model.unanswered() && !model.loading() && model.error().is_some());
}

#[test]
fn one_deleted_leaves_at_once_and_comes_back_with_why_where_it_wasnt() {
    let bed = bed(
        vec![canvas("cnv_a", 1, None, Value::Null)],
        vec![drawing("task_9")],
    );
    bed.opened.calls.refuse("DeleteCanvas", refused());
    bed.opened.calls.accept("AbandonTask");
    bed.model.remove("cnv_a");
    assert!(bed.ids().is_empty());
    bed.run();
    assert_eq!(bed.ids(), ["cnv_a"]);
    assert!(bed.model.error().is_some());
    // One still being drawn is only its chat.
    bed.model.remove("task_9");
    assert!(bed.model.drawing().is_empty() && bed.model.error().is_none());
    bed.run();
    assert_eq!(
        bed.opened.calls.made_of("AbandonTask")[0]["taskId"],
        "task_9"
    );
}

#[test]
fn one_marked_seen_is_no_longer_new() {
    let bed = bed(vec![canvas("cnv_a", 3, Some(2), Value::Null)], Vec::new());
    bed.opened.calls.accept("SeeCanvas");
    bed.model.see("cnv_a");
    assert!(!is_new(&bed.model.canvases()[0]));
    bed.run();
    assert_eq!(bed.opened.calls.made_of("SeeCanvas")[0]["version"], 3);
}

#[test]
fn one_asked_for_opens_once_and_only_in_its_project() {
    let bed = bed(vec![canvas("cnv_a", 1, None, Value::Null)], Vec::new());
    let workspace = bed.model.workspace().id.clone();
    ask_to_open(&workspace, "proj_2", "cnv_z");
    assert!(!bed.model.is_open());
    ask_to_open(&workspace, PROJECT, "cnv_a");
    assert_eq!(
        bed.model.shown().map(|shown| shown.title()),
        Some("The cnv_a".into())
    );
    bed.model.open(None);
    let again = ArtifactsModel::new(bed.opened.workspace.clone(), PROJECT, &bed.opened.scope);
    assert!(!again.is_open(), "taken once");
}

#[test]
fn one_drawing_its_first_version_has_its_chat_and_stays_open_as_its_canvas_arrives() {
    let chat = json!({ "taskId": "task_9", "threadId": "thr_of_task_9" });
    let still = bed(Vec::new(), vec![drawing("task_9")]);
    still.model.open(Some(OpenArtifact::latest("task_9")));
    let shown = still.model.shown().unwrap();
    assert_eq!(
        (shown.id(), shown.title().as_str()),
        ("task_9", "Drawn still")
    );
    assert_eq!(shown.chat.unwrap().thread_id, "thr_of_task_9");
    let arrived = bed(vec![canvas("cnv_a", 1, None, chat)], Vec::new());
    arrived.model.open(Some(OpenArtifact::latest("task_9")));
    let shown = arrived.model.shown().unwrap();
    assert_eq!(shown.id(), "cnv_a");
    assert_eq!(shown.chat.unwrap().thread_id, "thr_of_task_9");
}

/// What is written to the artifact: its words, and a comment on it.
struct Written {
    composing: Composing,
    draft: String,
    images: Attachments,
}

impl Written {
    fn on(bed: &Bed) -> Written {
        let scope = &bed.opened.scope;
        let composing = Composing::of(&Saved::in_memory(), scope);
        let draft = draft_key::artifact("cnv_a");
        composing.comments.gather(
            &draft,
            GatheredComment::new(
                "canvas-1",
                "Warmer.",
                CommentOn::Canvas(CanvasSpot {
                    canvas_id: "cnv_a".into(),
                    name: "cnv_a".into(),
                    title: "The cnv_a".into(),
                    version: 1.,
                    anchor: CanvasAnchor::Whole(CanvasAnchorWhole::default()),
                    picked: None,
                }),
            ),
        );
        composing
            .drafts
            .set_text(&draft, |_| "Make it calmer".into());
        Written {
            images: Attachments::new(&draft, &composing.drafts, composing.previews.clone(), scope),
            composing,
            draft,
        }
    }

    fn text(&self) -> String {
        self.composing.drafts.text(&self.draft)
    }

    fn comments(&self) -> usize {
        self.composing.comments.comments_of(&self.draft).len()
    }

    /// Sends it, before its chat is ready.
    fn send(&self, bed: &Bed) {
        let said = self.text();
        let receiver = Receiver {
            name: "Claude".into(),
            takes: Some(true),
        };
        let Composing {
            drafts,
            comments,
            previews,
            ..
        } = &self.composing;
        let message = take_message(
            &self.draft,
            &self.images,
            comments,
            previews,
            &receiver,
            &said,
        );
        let message = message.expect("nothing holds it");
        (bed.model).send_soon(&said, message, &self.draft, drafts, Some(&lead()));
    }
}

#[test]
fn words_sent_before_its_chat_is_ready_wait_and_go_to_it_once() {
    let bed = bed(vec![canvas("cnv_a", 1, None, Value::Null)], Vec::new());
    bed.model.open(Some(OpenArtifact::latest("cnv_a")));
    bed.opened.calls.hold("StartTask");
    bed.opened.calls.accept("Send");
    let written = Written::on(&bed);
    // The person goes to its composer, then sends: one chat starts.
    drop(bed.model.start(Some(&lead())));
    written.send(&bed);
    bed.run();
    let asked = bed.opened.calls.made_of("StartTask");
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0]["chat"].clone(), asked[0]["artifact"].clone()),
        (json!(true), json!({ "canvasId": "cnv_a" }))
    );
    assert_eq!(bed.model.queued("cnv_a").as_deref(), Some("Make it calmer"));
    assert_eq!(written.text(), "");
    // Gone to another artifact, they still go to the one they were said to.
    bed.model.open(None);
    bed.opened
        .calls
        .answer("StartTask", |asked| Ok(started(asked)));
    assert!(bed.opened.calls.let_go("StartTask"));
    bed.run();
    let sent = bed.opened.calls.made_of("Send");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["threadId"],
        format!("thr_of_{}", asked[0]["taskId"].as_str().unwrap())
    );
    assert_eq!(sent[0]["canvasComments"].as_array().map(Vec::len), Some(1));
    assert!(
        sent[0]["body"]
            .as_str()
            .unwrap()
            .starts_with("Make it calmer")
    );
    assert_eq!(bed.model.queued("cnv_a"), None);
    assert_eq!(written.comments(), 0);
}

#[test]
fn words_whose_chat_couldnt_start_go_back_where_they_were_written() {
    let bed = bed(vec![canvas("cnv_a", 1, None, Value::Null)], Vec::new());
    bed.model.open(Some(OpenArtifact::latest("cnv_a")));
    bed.opened.calls.refuse("StartTask", refused());
    let written = Written::on(&bed);
    written.send(&bed);
    bed.run();
    assert_eq!(written.text(), "Make it calmer");
    assert_eq!(written.comments(), 1);
    assert_eq!(bed.model.queued("cnv_a"), None);
    assert!(bed.model.failed("cnv_a").is_some());
    // Tried again, it starts, and why it couldn't goes.
    bed.opened
        .calls
        .answer("StartTask", |asked| Ok(started(asked)));
    drop(bed.model.start(Some(&lead())));
    assert_eq!(bed.model.failed("cnv_a"), None);
    bed.run();
    assert_eq!(bed.model.failed("cnv_a"), None);
    assert!(bed.model.shown().unwrap().chat.is_some());
}
