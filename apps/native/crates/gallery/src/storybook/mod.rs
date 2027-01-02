//! What `packages/ui/src/storybook` holds for the stories: the frames they are drawn in, which the gallery has its own
//! of. `lane.tsx`'s decorators need nothing here: the export writes what each returns (a div 340px wide, or
//! `BoardList`, the board's own).

pub mod pictures;
pub mod states;
pub mod thread_frame;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    registry.component("src/storybook/States.tsx", "States", states::build);
    registry.component(
        "src/storybook/ThreadFrame.tsx",
        "ThreadFrame",
        thread_frame::build,
    );
}
