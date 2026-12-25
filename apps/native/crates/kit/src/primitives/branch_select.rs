//! `primitives/BranchSelect`: a branch, picked from a repository's branches (ADR-093): what a project's tasks work
//! toward, or one task. It opens on a field: typing finds a branch by any part of its name, the arrows move, Enter
//! picks, Escape closes. A name the list doesn't have is offered last, to make from `from`, where the consumer can
//! (`on_create`); one git wouldn't take says why in its place. Branches are set in mono, as code; the default one says
//! so, quietly.
//!
//! The web's field is a `combobox` naming the row the keys are on (`aria-activedescendant`); the kit's field is a text
//! field, which GPUI can't give another role or an active descendant. The web's button shows the whole name on hover
//! (`title`); GPUI has no native tooltip of that kind.

use std::rc::Rc;

use crate::primitives::kept_row::KeptRow;
use crate::primitives::reveal::{Reveal, Revealed};

use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Refineable, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{FOCUS_OFFSET, Pointer, eased_over, focus_ring},
    fonts::Family,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe,
    primitives::{
        Field, OpenWith, Opening, Popover, SelectVariant, handlers::On, select::field_look,
    },
    text::Typed,
    theme::colour,
};

/// What git takes as a branch's name, near enough for a list: no spaces or odd marks, nothing that ends in / or . or
/// starts with - . /
pub fn branch_nameable(name: &str) -> bool {
    let marks = !name.is_empty()
        && name
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || matches!(char, '.' | '_' | '/' | '-'));
    marks
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name.ends_with(".lock")
        && name != "HEAD"
}

/// How the button looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BranchVariant {
    /// Quiet text until pointed at, for a value in a row.
    #[default]
    Quiet,
    /// A field in a settings row.
    Filled,
    /// None of its own, for one that takes the look of the choices beside it from its style.
    Bare,
}

/// What a story's JSON gives a branch select, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BranchSelectProps {
    /// What the branch is for; the button's and the list's accessible name: Work toward.
    pub label: SharedString,
    pub value: SharedString,
    /// The repository's branches, its default first.
    pub branches: Vec<SharedString>,
    /// Said of it in the list.
    pub default_branch: Option<SharedString>,
    /// Where a new branch starts: the default branch, unless said.
    pub from: Option<SharedString>,
    pub variant: BranchVariant,
    /// A line under the list: what picking one changes, and what it leaves.
    pub note: Option<SharedString>,
    pub disabled: bool,
    pub open: Option<bool>,
    pub default_open: bool,
}

/// A row of the list: a branch it has, or the name typed, to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Branch(SharedString),
    Create(SharedString),
}

/// The rows for `typed`: the branches whose names hold it, ignoring case, and the name typed last where it is new and
/// the consumer can make one. `value` is among the branches even where the list doesn't have it.
pub fn rows(
    branches: &[SharedString],
    value: &SharedString,
    typed: &str,
    can_create: bool,
) -> Vec<Row> {
    let typed = typed.trim();
    let mut known: Vec<SharedString> = branches.to_vec();
    if !known.contains(value) {
        known.push(value.clone());
    }
    let lower = typed.to_lowercase();
    let mut rows: Vec<Row> = known
        .iter()
        .filter(|branch| branch.to_lowercase().contains(&lower))
        .map(|branch| Row::Branch(branch.clone()))
        .collect();
    if can_create && !typed.is_empty() && !known.iter().any(|branch| branch == typed) {
        rows.push(Row::Create(typed.to_owned().into()));
    }
    rows
}

/// What a branch select keeps: whether it is open, what is typed, and which row the keys are on.
#[derive(Default)]
struct Finding {
    open: Option<bool>,
    query: String,
    row: KeptRow<Row>,
    /// Brings the row the keys moved to into sight.
    reveal: Reveal,
}

/// A branch, picked from a repository's branches.
#[derive(IntoElement)]
pub struct BranchSelect {
    id: ElementId,
    props: BranchSelectProps,
    on_change: Option<On<SharedString>>,
    on_create: Option<On<SharedString>>,
    on_open_change: Option<On<bool>>,
    style: StyleRefinement,
}

impl BranchSelect {
    pub fn new(id: impl Into<ElementId>, props: BranchSelectProps) -> BranchSelect {
        BranchSelect {
            id: id.into(),
            props,
            on_change: None,
            on_create: None,
            on_open_change: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> BranchSelect {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Makes a branch the list doesn't have, from `from`; the list closes on it. Without it, only a branch listed can
    /// be picked.
    pub fn on_create(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> BranchSelect {
        self.on_create = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> BranchSelect {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl Styled for BranchSelect {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for BranchSelect {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let theme = cx.theme().tokens;
        let text = &words().kit.primitives.branch_select;
        let finding = window.use_keyed_state((id.clone(), "finding"), cx, |_, _| Finding {
            open: Some(props.default_open),
            ..Finding::default()
        });
        let open = props.open.or(finding.read(cx).open).unwrap_or(false) && !props.disabled;
        let typed = finding.read(cx).query.trim().to_owned();
        let rows = Rc::new(rows(
            &props.branches,
            &props.value,
            &typed,
            self.on_create.is_some(),
        ));
        let at = finding.update(cx, |finding, _| finding.row.among(rows.iter()));
        let start = props
            .from
            .clone()
            .or(props.default_branch.clone())
            .or(props.branches.first().cloned());

        let set_open: On<bool> = {
            let (finding, on_open_change) = (finding.clone(), self.on_open_change.clone());
            let (branches, value) = (props.branches.clone(), props.value.clone());
            Rc::new(move |next, window, cx| {
                finding.update(cx, |finding, _| {
                    finding.open = Some(next);
                    // Opens on the branch chosen, with nothing typed.
                    if next {
                        finding.query.clear();
                        let at = branches.iter().position(|branch| *branch == value);
                        let on = Row::Branch(value.clone());
                        finding.row.move_to(at.unwrap_or(0), Some(on));
                    }
                });
                if let Some(on) = &on_open_change {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };
        let choose: On<usize> = {
            let (rows, set_open) = (rows.clone(), set_open.clone());
            let (on_change, on_create, value) = (
                self.on_change.clone(),
                self.on_create.clone(),
                props.value.clone(),
            );
            Rc::new(move |index, window, cx| {
                let Some(row) = rows.get(index) else {
                    return;
                };
                match row {
                    Row::Create(name) => {
                        if !branch_nameable(name) {
                            return;
                        }
                        if let Some(on) = &on_create {
                            on(name.clone(), window, cx);
                        }
                    }
                    Row::Branch(name) if *name != value => {
                        if let Some(on) = &on_change {
                            on(name.clone(), window, cx);
                        }
                    }
                    Row::Branch(_) => {}
                }
                set_open(false, window, cx);
            })
        };

        let trigger = {
            let (button_id, value, variant, disabled) = (
                (id.clone(), "button").into(),
                props.value.clone(),
                props.variant,
                props.disabled,
            );
            let name: SharedString = text.named(&props.label, &props.value).into();
            let style = self.style.clone();
            OpenWith(Box::new(move |opening| {
                let button = Button {
                    id: button_id,
                    name,
                    value,
                    variant,
                    disabled,
                    opening,
                    style,
                };
                (button.into_any_element(), true)
            }))
        };

        let field = {
            let (keys, rows, choose) = (finding.clone(), rows.clone(), choose.clone());
            let typing = finding.clone();
            div()
                .pt(px(6.))
                .px(px(6.))
                .pb(px(4.))
                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.modified() {
                        return;
                    }
                    let last = rows.len().saturating_sub(1);
                    let at = keys.read(cx).row.at().min(last);
                    if matches!(key.key.as_str(), "down" | "up") {
                        keys.read(cx).reveal.ask();
                    }
                    match key.key.as_str() {
                        "down" | "up" => {
                            let to = match key.key.as_str() {
                                "down" => (at + 1).min(last),
                                _ => at.saturating_sub(1),
                            };
                            let on = rows.get(to).cloned();
                            keys.update(cx, |finding, _| finding.row.move_to(to, on));
                        }
                        "enter" => choose(at, window, cx),
                        _ => return,
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    window.refresh();
                })
                .child(
                    Field::new((id.clone(), "find"))
                        .spell_check(false)
                        .combobox()
                        .placeholder(text.find)
                        .aria_label(text.find)
                        .w_full()
                        .on_change(move |query, window, cx| {
                            typing.update(cx, |finding, _| {
                                finding.query = query.to_string();
                                finding.row.first();
                            });
                            window.refresh();
                        }),
                )
        };

        let reveal = finding.read(cx).reveal.clone();
        let items: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let (hover, press) = (finding.clone(), choose.clone());
                let pointed = row.clone();
                let item = div()
                    .id((id.clone(), format!("row-{index}")))
                    .role(Role::ListBoxOption)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .text_size(px(12.5))
                    .text_color(colour(theme.t_1))
                    .when(index == at, |item| item.bg(colour(theme.hover_paper)))
                    .on_mouse_move(move |_, window, cx| {
                        if hover.read(cx).row.at() != index {
                            let on = Some(pointed.clone());
                            hover.update(cx, |finding, _| finding.row.move_to(index, on));
                            window.refresh();
                        }
                    })
                    // A press picks it; focus stays in the field, which owns the keys.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |_, window, cx| press(index, window, cx));
                let name = |branch: &SharedString, chosen: bool| {
                    div()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .family(Family::Mono)
                        .text_size(px(12.))
                        .when(chosen, |name| name.font_weight(FontWeight::SEMIBOLD))
                        .child(branch.clone())
                };
                let hint = |words: SharedString| {
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(colour(theme.t_3))
                        .child(words)
                };
                let item = match row {
                    Row::Branch(branch) => {
                        let chosen = *branch == props.value;
                        let default = props.default_branch.as_ref() == Some(branch);
                        let label: SharedString = match default {
                            true => format!("{branch} {}", text.default_branch).into(),
                            false => branch.clone(),
                        };
                        item.aria_label(label)
                            .aria_selected(chosen)
                            .cursor_pointer()
                            // Select's `.item[aria-selected]`, for what is beside its name.
                            .when(chosen, |item| item.font_weight(FontWeight(550.)))
                            .child(name(branch, chosen))
                            .when(default, |item| item.child(hint(text.default_branch.into())))
                            .when(chosen, |item| {
                                item.child(
                                    div()
                                        .flex()
                                        .ml_auto()
                                        .child(Icon::new(IconName::Check).size(11.)),
                                )
                            })
                            .observe()
                            .into_any_element()
                    }
                    Row::Create(typed) => {
                        let takes = branch_nameable(typed);
                        let label: SharedString = match (takes, &start) {
                            (false, _) => text.unnameable.into(),
                            (true, Some(start)) => {
                                format!("{} {typed} {}", text.create, text.from(start)).into()
                            }
                            (true, None) => format!("{} {typed}", text.create).into(),
                        };
                        item.aria_label(label)
                            .aria_selected(false)
                            .text_color(colour(theme.t_2))
                            .when(takes, |item| item.cursor_pointer())
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .text_color(colour(theme.t_3))
                                    .child(Icon::new(IconName::Plus).size(11.)),
                            )
                            .map(|item| match takes {
                                true => item
                                    .child(div().flex_none().child(text.create))
                                    .child(name(typed, false))
                                    .when_some(start.clone(), |item, start| {
                                        item.child(hint(text.from(&start).into()))
                                    }),
                                false => item.child(div().flex_none().child(text.unnameable)),
                            })
                            .aria(Aria {
                                disabled: !takes,
                                ..Aria::default()
                            })
                            .observe()
                            .into_any_element()
                    }
                };
                Revealed::new(item, index == at, &reveal).into_any_element()
            })
            .collect();
        let list = div()
            .id((id.clone(), "options"))
            .role(Role::ListBox)
            .aria_label(props.label.clone())
            .flex()
            .flex_col()
            .max_h(px(280.))
            .px(px(4.))
            .pb(px(4.))
            .overflow_y_scroll()
            .track_scroll(reveal.scroll())
            .children(items)
            .when(rows.is_empty(), |list| {
                list.child(
                    div()
                        .py(px(6.))
                        .px(px(8.))
                        .text_size(px(12.5))
                        .text_color(colour(theme.t_3))
                        .child(text.none(&typed)),
                )
            })
            .observe();
        let set = set_open.clone();
        Popover::new(id.clone(), trigger, props.label.clone())
            .padded(false)
            .open(open)
            .on_open_change(move |next, window, cx| set(next, window, cx))
            .min_w(px(280.))
            .max_w(px(360.))
            .child(field)
            .child(list)
            .when_some(props.note.clone(), |popover, note| {
                popover.child(
                    div()
                        .pt(px(8.))
                        .px(px(12.))
                        .pb(px(10.))
                        .border_t_1()
                        .border_color(colour(theme.line))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(colour(theme.t_3))
                        .child(note),
                )
            })
    }
}

/// The button that opens the list: the branch in mono, cut short, with a chevron.
#[derive(IntoElement)]
struct Button {
    id: ElementId,
    name: SharedString,
    value: SharedString,
    variant: BranchVariant,
    disabled: bool,
    opening: Opening,
    style: StyleRefinement,
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let open = self.opening.expanded == Some(true);
        let focus = self.opening.focus.clone();
        let forced = forced::take(Kind::new("button"));
        let pointer = Pointer::read(&self.id, &focus, forced, window, cx);
        let bare = self.variant == BranchVariant::Bare;
        let quiet = self.variant == BranchVariant::Quiet;
        let looks = match self.variant {
            BranchVariant::Filled => SelectVariant::Filled,
            _ => SelectVariant::Quiet,
        };
        let (background, edge_ink, ink) = field_look(
            looks,
            self.disabled,
            pointer.hovered,
            pointer.held,
            open,
            cx,
        );
        let background = eased_over(
            (self.id.clone(), "background"),
            colour(background),
            tokens::FAST,
            tokens::EASE,
            window,
            cx,
        );
        let edge_ink = eased_over(
            (self.id.clone(), "edge"),
            colour(edge_ink),
            tokens::FAST,
            tokens::EASE,
            window,
            cx,
        );
        let mut button = div()
            .id(self.id.clone())
            .role(Role::Button)
            .aria_label(self.name)
            .aria_expanded(open)
            .when(!self.disabled, |button| {
                button
                    .track_focus(&focus.clone().tab_stop(true))
                    .cursor_pointer()
            })
            .relative()
            .flex()
            .items_center()
            .min_w(px(0.))
            .max_w(px(260.))
            .when(!bare, |button| {
                button
                    .justify_between()
                    .gap(px(6.))
                    .h(px(24.))
                    .pl(px(7.))
                    .pr(px(6.))
                    .rounded(px(tokens::R))
                    .text_size(px(12.5))
                    .whitespace_nowrap()
                    .text_color(colour(ink))
                    .bg(background)
                    .shadow(vec![crate::control::edge(1., edge_ink)])
                    .when(quiet, |button| button.ml(px(-7.)))
                    .when(!quiet, |button| button.font_weight(FontWeight::MEDIUM))
            })
            .child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .family(Family::Mono)
                    .text_size(px(12.))
                    .child(self.value.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .text_color(colour(theme.t_3))
                    .child(Icon::new(IconName::ChevronD).size(if bare { 10. } else { 9. })),
            )
            .when(pointer.focus_visible, |button| {
                // Bare has no corners of its own to round: only the line's `className` dresses it.
                button.child(focus_ring(
                    if bare { 0. } else { tokens::R },
                    FOCUS_OFFSET,
                    cx,
                ))
            });
        button.style().refine(&self.style);
        let title = self.value;
        let button = Pointer::track(&self.id, button, window, cx)
            .aria(Aria {
                disabled: self.disabled,
                has_popup: self.opening.popup,
                ..Aria::default()
            })
            .observe();
        crate::css::titled::titled(button, (self.id.clone(), "title").into(), &title)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::SharedString;

    use super::{Row, branch_nameable, rows};

    /// The story's `Names`: the names git takes, near enough for a list.
    #[test]
    fn names_are_taken_as_git_takes_them() {
        for name in ["release/0.9.0", "fix/a.b", "v1"] {
            assert!(branch_nameable(name), "{name}");
        }
        for name in [
            "my branch",
            "release/",
            "a..b",
            "-x",
            ".x",
            "x.lock",
            "HEAD",
            "a@{1}",
            "",
        ] {
            assert!(!branch_nameable(name), "{name}");
        }
    }

    /// The story's `Finding` and `OnlyListed`: what holds the words typed, then the name typed, to make.
    #[test]
    fn typing_finds_by_any_part_and_offers_a_new_name_last() {
        let branches: Vec<SharedString> = [
            "main",
            "release/0.8.0",
            "release/0.7.x",
            "feature/onboarding",
        ]
        .into_iter()
        .map(SharedString::from)
        .collect();
        let main = SharedString::from("main");
        assert_eq!(
            rows(&branches, &main, "release", true),
            [
                Row::Branch("release/0.8.0".into()),
                Row::Branch("release/0.7.x".into()),
                Row::Create("release".into()),
            ]
        );
        assert_eq!(
            rows(&branches, &main, "RELEASE/0.8", false),
            [Row::Branch("release/0.8.0".into())]
        );
        assert_eq!(rows(&branches, &main, "release/0.9.0", false), []);
        assert_eq!(
            rows(&branches, &main, " main ", true),
            [Row::Branch("main".into())]
        );
        // The value is among them even where the list hasn't got it.
        assert_eq!(
            rows(&branches, &"old".into(), "ol", false),
            [Row::Branch("old".into())]
        );
    }
}

/// Its stories' plays (`BranchSelect.stories.tsx`), as the app's window draws it.
#[cfg(all(test, feature = "test-support"))]
mod plays {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::{IntoElement as _, SharedString, VisualTestContext, accesskit};

    use super::{BranchSelect, BranchSelectProps};
    use crate::harness::{after, app, keys, nodes, open};

    fn options(cx: &mut VisualTestContext) -> Vec<accesskit::Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == accesskit::Role::ListBoxOption)
            .map(|node| node.node)
            .collect()
    }

    /// `Creating`: a name git won't take is offered disabled, and Enter makes nothing; one it takes is made.
    #[test]
    fn only_a_name_git_takes_is_made() {
        let made = Rc::new(RefCell::new(Vec::<SharedString>::new()));
        let app = Box::leak(Box::new(app()));
        let seen = made.clone();
        let cx = open(app, move |_, _| {
            let seen = seen.clone();
            BranchSelect::new(
                "toward",
                BranchSelectProps {
                    label: "Work toward".into(),
                    value: "main".into(),
                    branches: ["main", "release/0.8.0"].map(SharedString::from).to_vec(),
                    default_branch: Some("main".into()),
                    default_open: true,
                    ..BranchSelectProps::default()
                },
            )
            .on_create(move |name, _, _| seen.borrow_mut().push(name))
            .into_any_element()
        });
        after(Duration::from_secs(1), cx);
        cx.simulate_input("my branch");
        after(Duration::from_millis(100), cx);
        let offered = options(cx);
        let last = offered.last().expect("the name typed, offered");
        assert!(last.is_disabled(), "{:?}", last.label());
        keys("enter", cx);
        assert!(made.borrow().is_empty());
        for _ in 0.."my branch".len() {
            keys("backspace", cx);
        }
        cx.simulate_input("release/0.9.0");
        after(Duration::from_millis(100), cx);
        keys("enter", cx);
        assert_eq!(*made.borrow(), [SharedString::from("release/0.9.0")]);
    }

    /// Moved to with the arrows, a branch stays the one Enter picks where another takes its place.
    #[test]
    fn stays_on_the_branch_moved_to_where_the_list_changes() {
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;

        use gpui_kit::IntoElement as _;

        use crate::harness::{after, app, frame, keys, open};

        let (more, told) = (Rc::new(Cell::new(false)), Rc::new(RefCell::new(Vec::new())));
        let (now, tells) = (more.clone(), told.clone());
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let tells = tells.clone();
            let mut branches: Vec<SharedString> = vec!["main".into(), "release/0.8".into()];
            if now.get() {
                branches.insert(1, "fix/login".into());
            }
            let props = super::BranchSelectProps {
                label: "Work toward".into(),
                value: "main".into(),
                branches,
                ..Default::default()
            };
            super::BranchSelect::new("toward", props)
                .on_change(move |branch, _, _| tells.borrow_mut().push(branch.to_string()))
                .into_any_element()
        });
        cx.update(|window, cx| window.focus_next(cx));
        keys("enter", cx);
        after(std::time::Duration::from_millis(400), cx);
        keys("down", cx);
        more.set(true);
        frame(cx);
        keys("enter", cx);
        assert_eq!(*told.borrow(), ["release/0.8"]);
    }
}
