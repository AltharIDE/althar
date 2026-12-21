//! `primitives/KeyValues`: a few named values, keys on the left: a description list.

use gpui_kit::{
    AnyElement, App, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Window,
};

use crate::css::{El, Module, el};

static STYLES: Module = Module::new("primitives/KeyValues/KeyValues.module.css");

/// A few named values, keys on the left: `KeyValues::new([("Branch", "main".into_any_element())])`. Each pair is a row
/// of the list's two columns, the keys' as wide as `key_width` (90px unless told), the values' the rest.
#[derive(IntoElement)]
pub struct KeyValues {
    items: Vec<(SharedString, AnyElement)>,
    key_width: f32,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl KeyValues {
    pub fn new(items: impl IntoIterator<Item = (SharedString, AnyElement)>) -> KeyValues {
        KeyValues {
            items: items.into_iter().collect(),
            key_width: 90.,
            style: StyleRefinement::default(),
        }
    }

    /// The width of the keys' column, in px.
    pub fn key_width(mut self, width: f32) -> KeyValues {
        self.key_width = width;
        self
    }
}

impl Styled for KeyValues {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for KeyValues {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // `grid-template-columns: var(--key) 1fr`: each pair a `div` that is `display: contents`, its key and its
        // value the grid's own cells.
        el(&STYLES, "kv")
            .tag("dl")
            .style("--key", format!("{}px", self.key_width))
            .refine(&self.style)
            .children(self.items.into_iter().map(|(key, value)| {
                El::new()
                    .child(El::new().tag("dt").text(key))
                    .child(El::new().tag("dd").element(value))
            }))
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{
        AnyElement, InteractiveElement, IntoElement, ParentElement, Role,
        StatefulInteractiveElement, Styled, div, px,
    };

    use super::KeyValues;
    use crate::{
        observe::Observe,
        primitives::harness::{app, nodes, open},
    };

    /// The module's `grid-template-columns: var(--key) 1fr; gap: 5px 14px`, each pair's `div` out of the way
    /// (`display: contents`): every value starts past the keys' column and the gap, and fills the rest.
    #[test]
    fn its_pairs_are_the_cells_of_one_grid() {
        fn value(id: &'static str) -> AnyElement {
            div()
                .id(id)
                .role(Role::Image)
                .h(px(10.))
                .observe()
                .into_any_element()
        }
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    KeyValues::new([
                        ("Branch".into(), value("branch")),
                        ("Base".into(), value("base")),
                    ])
                    .key_width(80.),
                )
                .into_any_element()
        });
        let nodes = nodes(cx);
        let values: Vec<_> = nodes
            .iter()
            .filter(|node| node.node.role() == Role::Image)
            .map(|node| node.bounds)
            .collect();
        let [first, second] = values.as_slice() else {
            panic!("{} values drawn", values.len());
        };
        // The harness draws 16px in from the window's corner.
        for value in [first, second] {
            assert_eq!(f32::from(value.origin.x), 16. + 80. + 14.);
            assert_eq!(f32::from(value.size.width), 300. - 80. - 14.);
        }
        // The second row under the first, a row's gap between them.
        assert!(f32::from(second.origin.y - first.origin.y) >= 10. + 5.);
    }
}
