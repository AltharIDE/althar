//! `home/WorkTicks`: a project's work in progress as still ticks, one a task: filled while an agent is on it, hollow
//! while it stands still (held for a reset, stopped, waiting). Grey, never violet, and nothing on them moves: running
//! asks nothing of the person. Past `max`, how many more, in figures. How many there are is read out, not the ticks.

use althar_kit::{
    css::{Module, el},
    foundations::vocabulary::TaskStatus,
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("home/WorkTicks/WorkTicks.module.css");

/// One task, as its tick reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Tick {
    pub status: Option<TaskStatus>,
}

/// What a story's JSON gives the ticks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkTicksProps {
    /// Each task's state, in order.
    pub tasks: Vec<Tick>,
    /// The most ticks drawn; the rest are counted.
    pub max: usize,
}

impl Default for WorkTicksProps {
    fn default() -> WorkTicksProps {
        WorkTicksProps {
            tasks: Vec::new(),
            max: 6,
        }
    }
}

/// A project's work in progress, as ticks: an image named by how many tasks there are.
#[derive(IntoElement)]
pub struct WorkTicks {
    id: ElementId,
    props: WorkTicksProps,
    style: StyleRefinement,
}

impl WorkTicks {
    pub fn new(id: impl Into<ElementId>, props: WorkTicksProps) -> WorkTicks {
        WorkTicks {
            id: id.into(),
            props,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for WorkTicks {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for WorkTicks {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let WorkTicksProps { tasks, max } = self.props;
        let label = words().kit.home.work_ticks.label(tasks.len() as f64);
        let ticks = tasks.iter().take(max).map(|task| {
            let still = task.status.unwrap_or(TaskStatus::Running) != TaskStatus::Running;
            el(&STYLES, if still { "tick still" } else { "tick" }).tag("i")
        });
        el(&STYLES, "ticks")
            .tag("span")
            .on(div().id(self.id).role(Role::Image).aria_label(label))
            .observed()
            .refine(&self.style)
            .children(ticks)
            .when(tasks.len() > max, |ticks| {
                ticks.child(
                    el(&STYLES, "more")
                        .tag("span")
                        .text(format!("+{}", tasks.len() - max)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::{Tick, WorkTicks, WorkTicksProps};
    use crate::harness::{app, nodes, open};

    #[test]
    fn it_is_read_out_as_how_many_tasks_there_are() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            WorkTicks::new(
                "ticks",
                WorkTicksProps {
                    tasks: vec![Tick::default(); 11],
                    ..WorkTicksProps::default()
                },
            )
            .into_any_element()
        });
        let nodes = nodes(cx);
        let image = nodes
            .iter()
            .find(|node| node.node.role() == Role::Image)
            .expect("the ticks are an image");
        assert_eq!(image.node.label().as_deref(), Some("11 in progress"));
    }
}
