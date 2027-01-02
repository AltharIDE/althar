//! A thread as its screens draw it: its items made into turns and what stands between them ([`blocks`]), a task's into
//! rounds ([`rounds`]), each turn's parts ([`parts`]), the cards the person answers ([`cards`]), and the views that draw
//! them on the kit ([`view`], [`cards_view`]). [`kit`] hands a model's values to the kit's parts.

#[cfg(feature = "views")]
pub mod artifact_view;
pub mod blocks;
pub mod cards;
#[cfg(feature = "views")]
pub mod cards_view;
pub mod evidence;
#[cfg(feature = "views")]
pub mod host_view;
#[cfg(feature = "views")]
pub mod kit;
pub mod lines;
pub mod model;
pub mod parts;
pub mod pasted;
pub mod rounds;
pub mod rows;
#[cfg(feature = "views")]
pub mod save_pictures;
#[cfg(feature = "views")]
pub mod table_document;
pub mod tool_words;
pub mod turn_time;
#[cfg(feature = "views")]
pub mod view;
pub mod r#virtual;
#[cfg(feature = "views")]
pub mod workbench_view;
pub mod writing;
