//! `primitives/Problem`: `<Problem size? banner? action?>{words}</Problem>`.

use althar_kit::primitives::{Problem, ProblemProps};
use gpui_kit::{AnyElement, App, IntoElement, Window, div, prelude::*};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Problem/Problem.tsx", "Problem", problem);
}

fn problem(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut problem = Problem::new(props.id(), div().children(props.children()))
        .props(props.de::<ProblemProps>());
    if let Some(action) = props.node("action") {
        problem = problem.action(action);
    }
    problem.into_any_element()
}
