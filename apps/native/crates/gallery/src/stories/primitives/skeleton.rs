//! `primitives/Skeleton`: `<Skeleton shape? width? height? />`.

use althar_kit::primitives::{Skeleton, SkeletonShape, Width};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Skeleton/Skeleton.tsx", "Skeleton", skeleton);
}

fn skeleton(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut skeleton = Skeleton::new(props.id());
    if let Some(shape) = props.get::<SkeletonShape>("shape") {
        skeleton = skeleton.shape(shape);
    }
    // A width is a CSS length, `"60%"`, or a number of px.
    let width = props
        .f32("width")
        .map(Width::Px)
        .or_else(|| props.str("width").and_then(Width::parse));
    if let Some(width) = width {
        skeleton = skeleton.width(width);
    }
    if let Some(height) = props.f32("height") {
        skeleton = skeleton.height(height);
    }
    skeleton.into_any_element()
}
