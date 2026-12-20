//! `packages/ui/src/thread`' stories, whose components are `crates/kit-thread`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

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

pub fn register(_registry: &mut Registry) {
    // The thread, second half.
    #[cfg(feature = "wip-thread-steps")]
    {
        graph::register(_registry);
        plan::register(_registry);
        review::register(_registry);
        step::register(_registry);
        step_graph::register(_registry);
        work_step::register(_registry);
    }
    #[cfg(feature = "wip-thread-reviews")]
    {
        merge_line::register(_registry);
        push_request::register(_registry);
        review_draft::register(_registry);
        review_line::register(_registry);
        review_offer::register(_registry);
        round::register(_registry);
    }
    #[cfg(feature = "wip-thread-asks")]
    {
        checkout_ask::register(_registry);
        permission::register(_registry);
        question::register(_registry);
        small_change::register(_registry);
    }
    #[cfg(feature = "wip-thread-cards")]
    {
        asides::register(_registry);
        file_artifact::register(_registry);
        run_card::register(_registry);
    }
    #[cfg(feature = "wip-thread-canvas")]
    {
        canvas::register(_registry);
    }
}
