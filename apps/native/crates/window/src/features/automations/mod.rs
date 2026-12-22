//! A project's automations (the renderer's `features/automations`): work that starts by itself, at a time or as
//! something happens. [`model`] is what the room and an automation's own page read and change; [`thread`] is an
//! automation's card in the coordinator's thread; [`words`] is what every part says of one; [`lead`] is who leads a new
//! one's runs, to begin with.

pub mod lead;
pub mod model;
pub mod thread;
pub mod words;
