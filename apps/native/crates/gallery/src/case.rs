//! `case.json`, as conformance/README.md lays it out: a story as it was drawn, what is on it read by `althar-case`.

pub use althar_case::*;
use serde::Serialize;

#[derive(Serialize)]
pub struct Case<'a> {
    pub story: &'a str,
    pub theme: &'static str,
    pub scale: f32,
    pub viewport: Size,
    pub layout: &'static str,
    pub root: Rect,
    pub settled: bool,
    pub nodes: Vec<Node>,
    pub texts: Vec<Text>,
    /// How the story's play went, where it has one (`crate::plays`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play: Option<crate::plays::Played>,
}
