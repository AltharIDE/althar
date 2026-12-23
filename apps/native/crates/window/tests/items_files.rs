//! The files a message was sent with, as its chips (`tests/main/places/attachments.test.ts`, its part).

use althar_client::command_id;
use althar_contract::AttachedFile;
use althar_window::shared::items::files::file_attachments;
use althar_window::shared::items::model::is_sending;
use serde_json::json;

#[test]
fn a_file_opens_only_once_its_message_is_stored() {
    let sent: AttachedFile = serde_json::from_value(json!({
        "id": "sending:1:0", "name": "spec.pdf", "kind": "file", "mediaType": null, "bytes": 1, "entries": null,
        "path": "/t/spec.pdf",
    }))
    .unwrap();
    let opens = |stored| {
        format!(
            "{:?}",
            file_attachments(std::slice::from_ref(&sent), stored, |_| true)
        )
    };
    assert!(opens(true).contains("opens: true"), "{}", opens(true));
    assert!(opens(false).contains("opens: false"), "{}", opens(false));
}

/// A conversation's own copy goes by its command's id (`shared::conversation::model`): one read as the store's opened a file by no id of it.
#[test]
fn a_message_that_goes_by_its_command_is_still_on_its_way() {
    assert!(is_sending(&command_id()));
    assert!(is_sending("sending:1"));
    assert!(!is_sending("item_01a2a2efc2a275f688cddf73ada82648"));
}
