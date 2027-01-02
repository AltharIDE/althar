//! What a place, or a part of a page, shows while it is read (the renderer's `shared/window/Pending.tsx`): the shape of
//! what is coming, never an empty screen that might read as nothing there. Its words are for those who can't see it.

use althar_kit::css::{El, Module, el};
use althar_kit::primitives::{Skeleton, SkeletonShape, Width};
use althar_kit_thread::{thread::ThreadMeasure, thread_skeleton::ThreadSkeleton};
use althar_words::words;
use gpui_kit::{
    InteractiveElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, div,
};

static STYLES: Module = Module::new("renderer/shared/window/Pending.module.css");

pub fn part_pending(id: &'static str, label: impl Into<SharedString>) -> El {
    let line = |part: usize| Skeleton::new((id, part));
    el(&STYLES, "part")
        .tag("output")
        .on(div().id(id).aria_label(label.into()))
        .observed()
        .element(line(1).width(Width::Share(0.36)))
        .element(line(2).shape(SkeletonShape::Block))
        .element(
            line(3)
                .shape(SkeletonShape::Block)
                .width(Width::Share(0.82)),
        )
}

/// A place with a thread: a task's, or a project's coordinator (`ThreadPending`).
pub fn thread_pending() -> El {
    let reading = words().app.shared.pending.thread;
    el(&STYLES, "window").child(
        el(&STYLES, "thread")
            .element(ThreadMeasure::new().child(ThreadSkeleton::new("thread-pending", reading))),
    )
}

/// The home: what waits on the person, as cards, and the projects beside it (`WorkspacePending`).
pub fn workspace_pending() -> El {
    let part = |at: usize| Skeleton::new(("home-pending", at));
    let stream = el(&STYLES, "stream")
        .element(part(1).width(Width::Share(0.18)))
        .element(part(2).shape(SkeletonShape::Sheet))
        .element(part(3).shape(SkeletonShape::Sheet))
        .element(part(4).width(Width::Share(0.14)))
        .element(part(5).shape(SkeletonShape::Block));
    let side = el(&STYLES, "side")
        .element(part(6).width(Width::Share(0.4)))
        .element(part(7).shape(SkeletonShape::Block))
        .element(part(8).shape(SkeletonShape::Block));
    let home = output("home-pending", "home", words().app.shared.pending.home);
    el(&STYLES, "window").child(home.child(stream).child(side))
}

/// A page of settings or rules: its heading and a few lines (`PagePending`).
pub fn page_pending() -> El {
    let part = |at: usize| Skeleton::new(("page-pending", at));
    let page = output("page-pending", "page", words().app.shared.pending.page)
        .element(part(1).width(Width::Share(0.32)).height(14.))
        .element(part(2).width(Width::Share(0.9)))
        .element(part(3).width(Width::Share(0.76)))
        .element(part(4).shape(SkeletonShape::Block))
        .element(part(5).shape(SkeletonShape::Block));
    el(&STYLES, "window").child(page)
}

/// An `<output>` named by what it reads.
fn output(id: &'static str, class: &'static str, label: &'static str) -> El {
    el(&STYLES, class)
        .tag("output")
        .on(div().id(id).role(Role::Status).aria_label(label))
        .observed()
}
