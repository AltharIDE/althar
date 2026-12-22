//! `tests/renderer/shared/items/images.test.tsx`, ported where it checks what the model gives: the images in the thread.
//!
//! Not ported (a canvas, a `File` and the composer's own model): `reading an image to send` (5 cases: `readImage`'s bytes
//! believed, hashed and drawn smaller), `drawing an image smaller in the window` (3: `shrinkInWindow`'s `OffscreenCanvas`)
//! and `the images waiting in a composer` (13: `useAttachments`, the composer's, with its undo and its host). `takesImages`
//! and `sentWith` are the composer's too.

use althar_contract::Picture;
use althar_window::shared::items::images::{AttachmentKind, Previews, SentImage, sent_of};
use serde_json::json;

fn pictures(value: serde_json::Value) -> Vec<Picture> {
    serde_json::from_value(value).unwrap()
}

#[test]
fn images_in_the_thread_draws_what_this_window_sent_from_its_own_bytes_the_newest_few_and_the_rest_from_the_store()
 {
    let mut previews = Previews::default();
    let a = "a".repeat(64);
    previews.remember(&a, "data:image/png;base64,AAAA");
    assert_eq!(previews.preview_of(&a), Some("data:image/png;base64,AAAA"));
    for n in 0..40 {
        previews.remember(&format!("{n:064x}"), "data:,");
    }
    assert_eq!(previews.preview_of(&a), None);
    let zero = "0".repeat(64);
    previews.remember(&zero, "data:image/png;base64,BBBB");
    let sent = previews.sent_attachments(&pictures(json!([
        { "digest": zero, "mediaType": "image/png", "bytes": 2048, "width": 640, "height": 400, "name": "shot.png", "unkept": null },
        { "digest": "b".repeat(64), "mediaType": "image/jpeg", "bytes": 300, "width": null, "height": null, "name": null, "unkept": null },
        { "digest": null, "mediaType": "image/png", "bytes": 0, "width": null, "height": null, "name": null, "unkept": "unkept" },
    ])));
    let [own, kept, unkept] = &sent[..] else {
        panic!("three attachments")
    };
    assert_eq!(own.id, format!("{zero}:0"));
    assert_eq!(own.kind, AttachmentKind::Image);
    assert_eq!(own.name, "shot.png");
    assert_eq!(own.meta, "640 × 400 · 2 KB");
    assert_eq!(own.src.as_deref(), Some("data:image/png;base64,BBBB"));
    assert_eq!(own.thumb.as_deref(), Some("data:image/png;base64,BBBB"));
    // Saved from the store, whatever the window drew it from.
    assert_eq!(own.original, Some(format!("althar-picture://shot/{zero}")));
    assert_eq!((own.width, own.height), (Some(640.0), Some(400.0)));
    // The app's own smaller copy of what it sent is the small one alone: opened, it is the picture itself.
    let small = format!("althar-picture://shot/{zero}?w=1120");
    previews.remember(&zero, &small);
    let again = previews.sent_attachments(&pictures(json!([
        { "digest": zero, "mediaType": "image/png", "bytes": 2048, "width": 2000, "height": 1000, "name": "wide.png", "unkept": null },
    ])));
    assert_eq!(again[0].thumb.as_ref(), Some(&small));
    assert_eq!(again[0].src, Some(format!("althar-picture://shot/{zero}")));
    assert_eq!(kept.name, "Image 2");
    assert_eq!(
        kept.src,
        Some(format!("althar-picture://shot/{}", "b".repeat(64)))
    );
    assert_eq!(kept.meta, "300 B");
    assert_eq!(
        kept.thumb,
        Some(format!("althar-picture://shot/{}?w=1120", "b".repeat(64)))
    );
    assert_eq!(unkept.name, "Image 3");
    assert!(unkept.failed);
}

#[test]
fn images_in_the_thread_sends_an_image_by_its_bytes_or_by_its_digest_where_the_store_keeps_it() {
    let digest = "c".repeat(64);
    assert_eq!(
        sent_of(Some("AAAA"), &digest, "a.png"),
        SentImage::Data {
            data: "AAAA".into(),
            name: "a.png".into()
        }
    );
    assert_eq!(
        sent_of(None, &digest, "a.png"),
        SentImage::Digest {
            digest: digest.clone(),
            name: "a.png".into()
        }
    );
}
