//! What a project runs with no agent (the renderer's `features/runs`): the list its screens keep, and the dialogs that add
//! one and change one. Not ported: the Run button and its place (`Runs.tsx`), a project's header's own.

#[cfg(feature = "views")]
pub mod dialogs_view;
pub mod model;
