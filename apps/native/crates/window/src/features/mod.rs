//! Each screen and what only it uses, a folder each: its view models GPUI-free, and its views beside them behind the
//! `views` feature. What two features use goes in `crate::shared`.

pub mod accounts;
pub mod automations;
pub mod board;
pub mod browser;
pub mod canvases;
pub mod connections;
pub mod edge;
pub mod elsewhere;
pub mod feature_flags;
pub mod finder;
pub mod foot;
pub mod home;
pub mod new_project;
pub mod news;
pub mod phones;
pub mod project;
pub mod project_settings;
pub mod quit;
pub mod report;
pub mod repositories;
pub mod rules;
pub mod runs;
pub mod settings;
pub mod start;
pub mod tabs;
pub mod task;
pub mod team;
pub mod updates;
pub mod usage;
pub mod workspaces;
