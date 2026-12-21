//! A document's pictures follow it: one replaced at the same path while the page is open is read again
//! (`shared/code/filePicture.test.tsx`).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{Read, ReadKey};
use althar_contract::Lane;
use althar_window::shared::code::file_picture::{FilePicture, Pictured};
use althar_window::shared::code::finds::ImagesFollow;
use futures_lite::future::FutureExt;
use serde_json::json;

use support::{Opened, opened};

/// The picture as the runtime reads it: whatever `data` says now.
fn picture(opened: &Opened, data: Rc<RefCell<String>>) {
    opened.calls.answer("ReadCode", move |payload| {
        Ok(json!({
            "path": payload["path"], "text": "", "from": 1, "total": 1, "cut": false,
            "image": { "type": "image/png", "data": data.borrow().clone() },
        }))
    });
}

/// A page as the panel draws one: its words are a read, and its picture follows each read of them.
struct Page {
    words: Watch<String>,
    _follow: ImagesFollow,
    picture: FilePicture,
    key: ReadKey,
}

fn page(opened: &Opened) -> Page {
    let key = ReadKey::new("words");
    let read = Read::new(key.clone(), |_, _| {
        async { Ok("Same words.".to_owned()) }.boxed_local()
    });
    let words = opened.workspace.reads().watch(&read, true, || {});
    let follow = ImagesFollow::new(opened.workspace.reads(), key.clone());
    let picture = FilePicture::new(
        &opened.workspace,
        &opened.scope,
        "th1",
        "docs/flow.png",
        "flow",
        None,
        None,
    );
    Page {
        words,
        _follow: follow,
        picture,
        key,
    }
}

fn src(shown: Pictured) -> Option<String> {
    match shown {
        Pictured::Image { src, .. } => Some(src),
        Pictured::Words(_) => None,
    }
}

#[test]
fn are_read_again_when_the_document_is_read_again_with_the_very_same_words_so_a_picture_replaced_at_the_same_path_shows_as_it_is_now()
 {
    let opened = opened();
    let data = Rc::new(RefCell::new("AAAA".to_owned()));
    picture(&opened, data.clone());
    let page = page(&opened);
    assert_eq!(
        page.picture.shown(),
        Pictured::Words("flow".into()),
        "its words stand for it until it comes"
    );
    opened.runtime.run();
    assert!(page.words.data().is_some());
    assert_eq!(
        src(page.picture.shown()).as_deref(),
        Some("data:image/png;base64,AAAA")
    );
    assert_eq!(opened.calls.made_of("ReadCode").len(), 1);
    // The agent replaces the picture; the document is read again, and says what it said.
    *data.borrow_mut() = "BBBB".into();
    opened.workspace.reads().refetch(&page.key, Lane::Immediate);
    opened.runtime.run();
    assert_eq!(
        src(page.picture.shown()).as_deref(),
        Some("data:image/png;base64,BBBB")
    );
    assert_eq!(opened.calls.made_of("ReadCode").len(), 2);
}

#[test]
fn are_not_asked_for_again_by_the_document_being_read_the_first_time() {
    let opened = opened();
    picture(&opened, Rc::new(RefCell::new("AAAA".to_owned())));
    let page = page(&opened);
    opened.runtime.run();
    assert!(src(page.picture.shown()).is_some());
    assert_eq!(opened.calls.made_of("ReadCode").len(), 1);
}
