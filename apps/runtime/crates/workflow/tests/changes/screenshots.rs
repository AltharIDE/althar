//! A task's screenshots in the one comment on its pull request (packages/runtime/tests/workflow/pullRequests/
//! pullRequestScreenshots.test.ts): what goes up where its host takes no picture that large, or its answer is lost. What the
//! person sees of it is held to the TypeScript's by the harness's scenarios (packages/runtime-conformance/scenarios/
//! screenshots.ts).

use std::io::Cursor;

use althar_connectors::errors::Reason;
use althar_connectors::model::Product;
use althar_connectors::testing::{FakeFailure, FakeServiceOptions};
use althar_rt_workflow::failed::Failed;
use image::{ImageFormat, RgbImage};
use serde_json::json;

use crate::stage::{Stage, TASK, person};

/// A picture that takes more than half a megabyte as a PNG, and far less as a JPEG.
fn large() -> Vec<u8> {
    let noise = |x: u32, y: u32| {
        let seed = x.wrapping_mul(7919) ^ y.wrapping_mul(104_729);
        image::Rgb([(seed >> 3) as u8, (seed >> 5) as u8, (seed >> 7) as u8])
    };
    let mut png = Vec::new();
    RgbImage::from_fn(700, 500, noise)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    png
}

/// Its lead showed this, kept in the store.
async fn shows(stage: &Stage, bytes: Vec<u8>) {
    let kept = stage.artifact(bytes).await;
    let content = json!({
        "step": "implement",
        "evidence": [{ "kind": "screenshot", "caption": "A1 · The ledger", "picture": {
            "sha256": kept.sha256, "mediaType": "image/png", "bytes": kept.size, "width": 700, "height": 500, "name": "ledger.png",
        } }],
    });
    stage.run(&format!(
        "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
          SELECT 'item_00000000000000000000000000000077', project_id, id, 1000, 'step_result', '{content}', created_at
          FROM threads WHERE kind = 'task'"
    ));
}

async fn posts(stage: &Stage) -> Result<(), Failed> {
    let url: String = stage.one("SELECT url FROM external_links");
    let changes = &stage.changes;
    changes
        .post_screenshots(person(), TASK.to_owned(), url, Vec::new())
        .await
}

fn asked(stage: &Stage, method: &str) -> usize {
    let calls = stage.host.calls();
    calls.iter().filter(|call| *call == method).count()
}

#[tokio::test]
async fn a_picture_its_host_finds_too_large_goes_up_smaller_and_says_so() {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    let bytes = large();
    let size = bytes.len();
    shows(&stage, bytes).await;
    let failure = FakeFailure {
        status: Some(413),
        message: Some("Too large.".to_owned()),
        ..FakeFailure::default()
    };
    stage
        .host
        .fail_next("uploadPicture", Reason::Rejected, failure);
    posts(&stage).await.unwrap();
    let uploaded = stage.host.uploads();
    assert_eq!(uploaded.len(), 1);
    assert_eq!(uploaded[0].name, "ledger.jpg");
    assert_eq!(uploaded[0].media_type, "image/jpeg");
    assert!(uploaded[0].bytes < size, "{} of {size}", uploaded[0].bytes);
    let note = "SELECT shown ->> '$[0].note' FROM pull_request_pictures";
    assert_eq!(stage.one::<String>(note), "Resized for upload");
}

#[tokio::test]
async fn a_comment_whose_answer_was_lost_is_found_again_and_posted_once() {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    shows(&stage, large()).await;
    posts(&stage).await.unwrap();
    // As where Althar stopped before it kept which comment it is.
    stage.run("UPDATE pull_request_pictures SET comment_id = NULL, comment_url = NULL");
    posts(&stage).await.unwrap();
    assert_eq!(asked(&stage, "uploadPicture"), 1);
    assert_eq!(asked(&stage, "reply"), 1);
    assert_eq!(asked(&stage, "editComment"), 1);
    let kept = "SELECT comment_id IS NOT NULL FROM pull_request_pictures";
    assert!(stage.one::<bool>(kept));
}
