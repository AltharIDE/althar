//! What a part of a page shows while it is read (the renderer's `shared/window/Pending.tsx`, `PartPending`): the shape of
//! what is coming, never an empty part that might read as nothing there. Its words are for those who can't see it.

use althar_kit::css::{El, Module, el};
use althar_kit::primitives::{Skeleton, SkeletonShape, Width};
use gpui_kit::{InteractiveElement as _, SharedString, StatefulInteractiveElement as _, div};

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
