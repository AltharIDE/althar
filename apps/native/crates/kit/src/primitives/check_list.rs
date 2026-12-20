//! `primitives/CheckList`: a few independent switches, each a row you can click anywhere on.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, Refineable, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{FOCUS_OFFSET, eased, edge, focus_ring},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{form_row::control_name, pressable::Pressable},
    theme::colour,
};

/// One switch in the list.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CheckItem {
    pub id: SharedString,
    pub label: SharedString,
}

type ChangeHandler = Rc<dyn Fn(Vec<SharedString>, &mut Window, &mut App)>;

/// A few independent switches, each a row you can click anywhere on: checkboxes in a group, so disabling the list
/// disables each one. Named by its own label, or by the [`crate::primitives::FormRow`] around it.
///
/// Radix's checkbox ignores Enter, as WAI-ARIA's does; a GPUI part that is pressed takes Enter as Space, so Enter
/// switches a row here too.
#[derive(IntoElement)]
pub struct CheckList {
    id: ElementId,
    label: Option<SharedString>,
    items: Vec<CheckItem>,
    value: Vec<SharedString>,
    on_change: Option<ChangeHandler>,
    disabled: bool,
    keep_one: bool,
    /// The first row's forced states (`label:first-of-type`, and its box's focus).
    forced_row: Forced,
    forced_box: Forced,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl CheckList {
    pub fn new(
        id: impl Into<ElementId>,
        items: Vec<CheckItem>,
        value: Vec<SharedString>,
    ) -> CheckList {
        CheckList {
            id: id.into(),
            label: None,
            items,
            value,
            on_change: None,
            disabled: false,
            keep_one: false,
            forced_row: forced::take(Kind::new("label")),
            forced_box: forced::take(Kind::new("button").role("checkbox")),
            style: StyleRefinement::default(),
        }
    }

    /// What the list is, for a screen reader. Leave it out inside a FormRow, which names it.
    pub fn label(mut self, label: impl Into<SharedString>) -> CheckList {
        self.label = Some(label.into());
        self
    }

    /// Called with the ids that are on, in the list's order, whatever order they were switched on in.
    pub fn on_change(
        mut self,
        on_change: impl Fn(Vec<SharedString>, &mut Window, &mut App) + 'static,
    ) -> CheckList {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// The whole list, while something else overrides it.
    pub fn disabled(mut self, disabled: bool) -> CheckList {
        self.disabled = disabled;
        self
    }

    /// At least one stays on: the last one on can't be turned off.
    pub fn keep_one(mut self, keep_one: bool) -> CheckList {
        self.keep_one = keep_one;
        self
    }
}

impl Styled for CheckList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The ids on once `id` is switched to `on`, in the list's order.
pub fn toggled(
    items: &[CheckItem],
    value: &[SharedString],
    id: &SharedString,
    on: bool,
) -> Vec<SharedString> {
    items
        .iter()
        .filter(|item| match &item.id == id {
            true => on,
            false => value.contains(&item.id),
        })
        .map(|item| item.id.clone())
        .collect()
}

impl RenderOnce for CheckList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let (name, description) = control_name(self.label.clone());
        let disabled = self.disabled;
        let items = Rc::new(self.items);
        let value = Rc::new(self.value);

        // Which row the pointer is over, so the hairlines either side of it go.
        let hovered =
            window.use_keyed_state((self.id.clone(), "hovered"), cx, |_, _| None::<usize>);
        let over = match (*hovered.read(cx), self.forced_row.hover) {
            (Some(at), _) => Some(at),
            (None, true) => Some(0),
            (None, false) => None,
        }
        .filter(|_| !disabled);

        let mut list = div()
            .id(self.id.clone())
            .role(Role::Group)
            .when_some(name, |list, name| list.aria_label(name))
            .when_some(description, |list, description| {
                list.aria_description(description)
            })
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w(px(0.))
            .when(disabled, |list| list.opacity(0.5));
        list.style().refine(&self.style);

        let rows = items.iter().enumerate().map(|(i, item)| {
            let row_id = ElementId::from((self.id.clone(), item.id.clone()));
            let on = value.contains(&item.id);
            let locked = disabled || (self.keep_one && on && value.len() == 1);
            let switch = {
                let (items, value, id) = (items.clone(), value.clone(), item.id.clone());
                let on_change = self.on_change.clone();
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    if let Some(on_change) = &on_change {
                        on_change(toggled(&items, &value, &id, !on), window, cx);
                    }
                })
            };
            let first = i == 0;
            let (checkbox, pointer) = Pressable {
                pressed: Some(on),
                disabled: locked,
                on_click: Some({
                    let switch = switch.clone();
                    // The row hears it otherwise, and would switch it back.
                    Rc::new(move |_, window, cx| {
                        cx.stop_propagation();
                        switch(window, cx);
                    })
                }),
                ..Pressable::new(
                    (row_id.clone(), "box").into(),
                    item.label.clone(),
                    if first { self.forced_box } else { Forced::NONE },
                )
            }
            .build(window, cx);
            let checkbox = checkbox
                .role(Role::CheckBox)
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .mt(px(2.))
                .size(px(14.))
                .rounded(px(4.))
                .map(|checkbox| match on {
                    true => checkbox
                        .bg(colour(theme.ink_fill))
                        .text_color(colour(theme.on_ink)),
                    false => checkbox
                        .bg(colour(theme.paper))
                        .shadow(vec![edge(1.5, colour(theme.t_3))]),
                })
                .when(on, |checkbox| {
                    checkbox.child(Icon::new(IconName::Check).size(10.))
                })
                .when(pointer.focus_visible, |checkbox| {
                    checkbox.child(focus_ring(4., FOCUS_OFFSET, cx))
                })
                .aria(Aria {
                    disabled: locked,
                    ..Aria::default()
                })
                .observe();

            let row_hovered = over == Some(i);
            let wash = eased(
                (row_id.clone(), "wash"),
                match row_hovered {
                    true => colour(theme.hover_paper),
                    false => colour(theme.hover_paper).opacity(0.),
                },
                window,
                cx,
            );
            let hovered = hovered.clone();
            div()
                .id(row_id.clone())
                .relative()
                .flex()
                .flex_none()
                .items_start()
                .gap(px(10.))
                .min_h(px(30.))
                .px(px(10.))
                .py(px(6.))
                .line_height(px(18.))
                .rounded(px(7.))
                .text_size(px(13.))
                .text_color(colour(theme.t_1))
                .bg(wash)
                .when(!disabled, |row| row.cursor_pointer())
                .on_hover(move |over, window, cx| {
                    let now = *hovered.read(cx);
                    let next = match (*over, now) {
                        (true, _) => Some(i),
                        (false, Some(at)) if at == i => None,
                        (false, now) => now,
                    };
                    if next != now {
                        hovered.update(cx, |hovered, _| *hovered = next);
                        window.refresh();
                    }
                })
                // A click anywhere on the row is a click on its box, as a `<label>`'s is.
                .when(!locked, |row| {
                    row.on_click(move |_, window, cx| switch(window, cx))
                })
                // A hairline between rules, inset to the text, that a hovered row covers.
                .when(i > 0 && over != Some(i) && over != Some(i - 1), |row| {
                    row.child(
                        div()
                            .absolute()
                            .top(px(-1.5))
                            .left(px(10.))
                            .right(px(10.))
                            .h(px(1.))
                            .bg(colour(theme.line)),
                    )
                })
                .child(checkbox)
                .child(div().min_w(px(0.)).child(item.label.clone()))
        });
        // A disabled `<fieldset>` disables its checkboxes; Chromium doesn't say it of the group itself.
        list.children(rows.collect::<Vec<_>>()).observe()
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckItem, toggled};

    #[test]
    fn the_ids_come_back_in_the_lists_order() {
        let items: Vec<CheckItem> = ["prod", "main", "people"]
            .iter()
            .map(|id| CheckItem {
                id: (*id).into(),
                label: (*id).into(),
            })
            .collect();
        assert_eq!(
            toggled(&items, &["people".into()], &"prod".into(), true),
            ["prod", "people"]
        );
        assert_eq!(
            toggled(
                &items,
                &["prod".into(), "main".into()],
                &"prod".into(),
                false
            ),
            ["main"]
        );
    }
}

#[cfg(all(test, feature = "test-support"))]
mod plays {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement, SharedString, VisualTestContext, accesskit};

    use super::{CheckItem, CheckList};
    use crate::primitives::harness::{app, click, keys, nodes, open};

    fn items(names: &[(&str, &str)]) -> Vec<CheckItem> {
        names
            .iter()
            .map(|(id, label)| CheckItem {
                id: (*id).into(),
                label: (*label).into(),
            })
            .collect()
    }

    fn drawn<'a>(
        list: Vec<CheckItem>,
        value: &[&str],
        keep_one: bool,
        app: &'a mut gpui_kit::TestAppContext,
    ) -> (Rc<RefCell<Vec<SharedString>>>, &'a mut VisualTestContext) {
        let value = Rc::new(RefCell::new(
            value
                .iter()
                .map(|id| SharedString::from(*id))
                .collect::<Vec<_>>(),
        ));
        let on = value.clone();
        let cx = open(app, move |_, _| {
            let (on, now) = (on.clone(), on.borrow().clone());
            CheckList::new("list", list.clone(), now)
                .label("Always ask me")
                .keep_one(keep_one)
                .on_change(move |next, _, _| *on.borrow_mut() = next)
                .into_any_element()
        });
        (value, cx)
    }

    fn checkbox(name: &str, cx: &mut VisualTestContext) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == accesskit::Role::CheckBox && node.node.label() == Some(name)
            })
            .unwrap_or_else(|| panic!("a checkbox named {name}"))
            .bounds
    }

    fn disabled(name: &str, cx: &mut VisualTestContext) -> bool {
        nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == accesskit::Role::CheckBox && node.node.label() == Some(name)
            })
            .is_some_and(|node| node.node.is_disabled())
    }

    /// `Default`'s play: the label is part of the target, and Space switches the focused box back.
    #[test]
    fn a_click_on_its_words_switches_it_and_space_switches_it_back() {
        let mut app = app();
        let list = items(&[
            ("deploys", "Deploys"),
            ("main", "Pushing to main"),
            ("people", "Messages to people"),
        ]);
        let (value, cx) = drawn(list, &[], false, &mut app);
        let row = checkbox("Messages to people", cx);
        // Well to the right of the box, on its words.
        click(
            gpui_kit::point(row.right() + gpui_kit::px(40.), row.center().y),
            cx,
        );
        assert_eq!(*value.borrow(), ["people"]);
        click(row.center(), cx);
        assert!(value.borrow().is_empty());
        keys("space", cx);
        assert_eq!(*value.borrow(), ["people"]);
    }

    /// `KeepingOne`: the last one on can't be turned off.
    #[test]
    fn the_last_one_on_stays_on() {
        let mut app = app();
        let list = items(&[
            ("prod", "Deploys to production"),
            ("main", "Pushing to main"),
        ]);
        let (value, cx) = drawn(list, &["prod", "main"], true, &mut app);
        click(checkbox("Pushing to main", cx).center(), cx);
        assert_eq!(*value.borrow(), ["prod"]);
        assert!(disabled("Deploys to production", cx));
        click(checkbox("Pushing to main", cx).center(), cx);
        assert_eq!(*value.borrow(), ["prod", "main"]);
        assert!(!disabled("Deploys to production", cx));
    }
}
