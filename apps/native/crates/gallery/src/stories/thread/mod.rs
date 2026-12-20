//! `packages/ui/src/thread`' stories, whose components are `crates/kit-thread`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

// Group `lines` (feature `thread-wip-lines`).

// Group `turn` (feature `thread-wip-turn`).

// Group `asks` (feature `thread-wip-asks`).

// Group `thread` (feature `thread-wip-thread`).

// Group `panels` (feature `thread-wip-panels`).

// The thread, second half, group by group behind the switches its porter builds with while each is written.
#[cfg(feature = "wip-thread-steps")]
pub mod graph;
#[cfg(feature = "wip-thread-steps")]
pub mod plan;
#[cfg(feature = "wip-thread-steps")]
pub mod review;
#[cfg(feature = "wip-thread-steps")]
pub mod step;
#[cfg(feature = "wip-thread-steps")]
pub mod step_graph;
#[cfg(feature = "wip-thread-steps")]
pub mod work_step;
#[cfg(feature = "wip-thread-reviews")]
pub mod merge_line;
#[cfg(feature = "wip-thread-reviews")]
pub mod push_request;
#[cfg(feature = "wip-thread-reviews")]
pub mod review_draft;
#[cfg(feature = "wip-thread-reviews")]
pub mod review_line;
#[cfg(feature = "wip-thread-reviews")]
pub mod review_offer;
#[cfg(feature = "wip-thread-reviews")]
pub mod round;
#[cfg(feature = "wip-thread-asks")]
pub mod checkout_ask;
#[cfg(feature = "wip-thread-asks")]
pub mod permission;
#[cfg(feature = "wip-thread-asks")]
pub mod question;
#[cfg(feature = "wip-thread-asks")]
pub mod small_change;
#[cfg(feature = "wip-thread-cards")]
pub mod asides;
#[cfg(feature = "wip-thread-cards")]
pub mod file_artifact;
#[cfg(feature = "wip-thread-cards")]
pub mod run_card;
#[cfg(feature = "wip-thread-canvas")]
pub mod canvas;

pub fn register(#[allow(unused_variables)] registry: &mut Registry) {
    // Group `lines`.

    // Group `turn`.

    // Group `asks`.

    // Group `thread`.

    // Group `panels`.

    // The thread, second half.
    #[cfg(feature = "wip-thread-steps")]
    {
        graph::register(registry);
        plan::register(registry);
        review::register(registry);
        step::register(registry);
        step_graph::register(registry);
        work_step::register(registry);
    }
    #[cfg(feature = "wip-thread-reviews")]
    {
        merge_line::register(registry);
        push_request::register(registry);
        review_draft::register(registry);
        review_line::register(registry);
        review_offer::register(registry);
        round::register(registry);
    }
    #[cfg(feature = "wip-thread-asks")]
    {
        checkout_ask::register(registry);
        permission::register(registry);
        question::register(registry);
        small_change::register(registry);
    }
    #[cfg(feature = "wip-thread-cards")]
    {
        asides::register(registry);
        file_artifact::register(registry);
        run_card::register(registry);
    }
    #[cfg(feature = "wip-thread-canvas")]
    {
        canvas::register(registry);
    }
}
