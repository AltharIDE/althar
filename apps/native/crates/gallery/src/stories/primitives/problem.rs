//! `primitives/Problem`: `<Problem size? banner? action?>{words}</Problem>`.

use althar_kit::{
    css::El,
    primitives::{Problem, ProblemProps},
};
use gpui_kit::{AnyElement, App, IntoElement, Window, div, prelude::*};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Problem/Problem.tsx", "Problem", problem);
}

/// What a story says went wrong (`error="…"`): words, set as the problem around them sets its own, or what it drew.
#[cfg(any(feature = "dock", feature = "outputs"))]
pub fn problem_words(props: &Props, key: &str) -> Option<AnyElement> {
    match props.str(key) {
        Some(words) => Some(
            El::new()
                .tag("span")
                .text(words.to_owned())
                .into_any_element(),
        ),
        None => props.node(key),
    }
}

fn problem(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut problem = Problem::new(props.id(), div().children(props.children()))
        .props(props.de::<ProblemProps>());
    if let Some(action) = props.node("action") {
        problem = problem.action(action);
    }
    problem.into_any_element()
}
