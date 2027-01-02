//! A new project, in a tab of its own (the renderer's `features/newProject`): named first, then where its code comes from,
//! where it lives and where its issues go. Made, its tab becomes the project's.

pub mod draft;
pub mod model;
pub mod setup;
#[cfg(feature = "views")]
pub mod side_view;
#[cfg(feature = "views")]
pub mod view;
