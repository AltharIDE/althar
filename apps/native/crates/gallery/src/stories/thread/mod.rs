//! `packages/ui/src/thread`' stories, whose components are `crates/kit-thread`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

pub mod artifact_drawing;
pub mod artifact_head;
pub mod artifact_picture;
pub mod canvas;
pub mod checkout_ask;
pub mod doc_panel;
pub mod document;
pub mod external;
pub mod file_artifact;
pub mod gallery;
pub mod merge_line;
pub mod permission;
pub mod permission_answers;
pub mod push_request;
pub mod question;
pub mod review;
pub mod review_draft;
pub mod review_line;
pub mod review_offer;
pub mod reviewer;
pub mod run_card;
pub mod save_to_repo;
pub mod small_change;
pub mod table_panel;

pub fn register(registry: &mut Registry) {
    checkout_ask::register(registry);
    doc_panel::register(registry);
    document::register(registry);
    push_request::register(registry);
    review_line::register(registry);
    review_offer::register(registry);
    reviewer::register(registry);
    gallery::register(registry);
    table_panel::register(registry);
    merge_line::register(registry);
    external::register(registry);
    question::register(registry);
    small_change::register(registry);
    run_card::register(registry);
    file_artifact::register(registry);
    permission::register(registry);
    artifact_drawing::register(registry);
    artifact_picture::register(registry);
    canvas::register(registry);
    permission_answers::register(registry);
    artifact_head::register(registry);
    save_to_repo::register(registry);
    review::register(registry);
    review_draft::register(registry);
}
