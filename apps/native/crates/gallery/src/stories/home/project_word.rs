//! `home/ProjectWord`: `<ProjectWord project />`.

use althar_kit_home::{ProjectRef, ProjectWord};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/home/ProjectWord/ProjectWord.tsx",
        "ProjectWord",
        project_word,
    );
}

fn project_word(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let project: ProjectRef = props.get("project").expect("a ProjectWord has its project");
    ProjectWord::new(project).into_any_element()
}
