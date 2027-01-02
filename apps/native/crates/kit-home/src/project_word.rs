//! `home/ProjectWord`: a project where a line of work names it, on the home: its mark, then its name. Every line about
//! work across projects says whose it is this way, so the eye learns the marks.

use althar_kit::{
    css::{El, Module, el},
    foundations::{ProjectInk, ProjectMark},
};
use gpui_kit::{App, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Window};
use serde::Deserialize;

static STYLES: Module = Module::new("home/ProjectWord/ProjectWord.module.css");

/// Its mark's size, as its `<ProjectMark size={15}>` says it.
const MARK: f32 = 15.;

/// A project as the home draws it: what its mark is drawn from, and its name.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRef {
    /// What stays when the project is renamed, such as its id.
    pub seed: SharedString,
    pub ink: ProjectInk,
    pub name: SharedString,
}

/// A project's mark and name, in a line about its work.
#[derive(IntoElement)]
pub struct ProjectWord {
    project: ProjectRef,
    style: StyleRefinement,
}

impl ProjectWord {
    pub fn new(project: ProjectRef) -> ProjectWord {
        ProjectWord {
            project,
            style: StyleRefinement::default(),
        }
    }

    /// Its tree, for a part that gives it a class of its own (`<ProjectWord className={s.project}>`).
    pub fn el(self) -> El {
        el(&STYLES, "word")
            .tag("span")
            .refine(&self.style)
            .element(ProjectMark::new(self.project.seed, self.project.ink).size(MARK))
            .text(self.project.name)
    }
}

impl Styled for ProjectWord {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ProjectWord {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el()
    }
}
