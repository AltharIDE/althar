//! `foundations/ProjectMark`: `<ProjectMark seed ink size? running? yours? quiet? />`, the yours dot ringed in
//! `--project-mark-ground` as set above it (the stories' sheet sets it to the panel's).

use althar_kit::foundations::{ProjectMark, ProjectMarkProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::colour_of;
use crate::tree::{Props, Registry};

const CSS: [(&str, &str); 15] = [
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#row",
        "display: flex; align-items: center; gap: 16px",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#list",
        "display: flex; flex-direction: column; gap: 18px; margin: 0; padding: 6px; list-style: none",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#item",
        "display: flex; align-items: center; gap: 14px",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#name",
        "font: 600 15px/1.2 var(--font-display); letter-spacing: -0.016em; color: var(--t-1)",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#grid",
        "display: grid; grid-template-columns: repeat(4, 150px); gap: 18px 14px; margin: 0; padding: 0; \
         list-style: none",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#seed",
        "display: flex; align-items: center; gap: 10px",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#seedName",
        "font: 500 11.5px/1.2 var(--mono); color: var(--t-2)",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#uses",
        "display: flex; flex-direction: column; gap: 12px",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#line",
        "display: flex; align-items: center; gap: 8px; margin: 0; font-size: 11.5px",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#kind",
        "font-weight: 600; color: var(--signal)",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#project",
        "display: inline-flex; align-items: center; gap: 6px; font-weight: 500; color: var(--t-2)",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#ref",
        "font: 500 11px/1 var(--mono); color: var(--t-3)",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#meta",
        "color: var(--t-3)",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#bar",
        "display: flex; align-items: center; gap: 9px; width: 260px; height: 38px; margin: 4px 0 0; \
         padding: 0 14px; border-radius: 8px; background: var(--chrome); font-size: 12.5px; font-weight: 600; \
         color: var(--t-1)",
    ),
    (
        "src/foundations/ProjectMark/ProjectMark.stories.module.css#sheet",
        "--project-mark-ground: var(--n-1); display: inline-block; padding: 14px; border-radius: 10px; \
         background: var(--n-1); box-shadow: inset 0 0 0 1px var(--line-2)",
    ),
];

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/foundations/ProjectMark/ProjectMark.tsx",
        "ProjectMark",
        project_mark,
    );
    for (class, css) in CSS {
        registry.class(class, css);
    }
}

fn project_mark(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut mark = ProjectMark::from_props(props.de::<ProjectMarkProps>());
    if let Some(ground) = props
        .var("--project-mark-ground")
        .and_then(|ground| colour_of(props, &ground))
    {
        mark = mark.ground(ground);
    }
    mark.into_any_element()
}
