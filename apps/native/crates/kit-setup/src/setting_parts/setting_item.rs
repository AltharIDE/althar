//! `SettingItem`: what a settings page keeps, one item a line, on a panel of their own: repositories, what Run
//! starts, commands with a rule.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::Pressable,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::PARTS;
use crate::said::Said;

/// Things a page keeps, one [`SettingItem`] each.
#[derive(IntoElement)]
pub struct SettingItems {
    id: ElementId,
    /// What the list holds, for a screen reader.
    label: Option<SharedString>,
    items: Vec<AnyElement>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
    /// Classes a consumer's module gives the list, as a `className` does.
    classes: Vec<(&'static althar_kit::css::Module, &'static str)>,
}

impl SettingItems {
    pub fn new(id: impl Into<ElementId>) -> SettingItems {
        SettingItems {
            id: id.into(),
            label: None,
            items: Vec::new(),
            style: StyleRefinement::default(),
            classes: Vec::new(),
        }
    }

    /// A class of the consumer's module, as a `className` does.
    pub fn class(
        mut self,
        module: &'static althar_kit::css::Module,
        class: &'static str,
    ) -> SettingItems {
        self.classes.push((module, class));
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> SettingItems {
        self.label = Some(label.into());
        self
    }

    pub fn item(mut self, item: impl IntoElement) -> SettingItems {
        self.items.push(item.into_any_element());
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = impl IntoElement>) -> SettingItems {
        self.items
            .extend(items.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl Styled for SettingItems {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingItems {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let classes = self.classes;
        let list = classes
            .into_iter()
            .fold(el(&PARTS, "list"), |list, (module, class)| {
                list.class(module, class)
            });
        let mut list = list
            .tag("ul")
            .on(div()
                .id(self.id)
                .role(Role::List)
                .when_some(self.label, |list, label| list.aria_label(label)))
            .observed()
            .refine(&self.style);
        for item in self.items {
            list = list.element(item);
        }
        list
    }
}

/// What a story's JSON gives an item beside its words, its pictures and its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingItemProps {
    /// Its picture: an icon of what it is, on a round of ink.
    pub icon: Option<IconName>,
    /// The fact under its name is code (a command, a path): in mono.
    pub mono: bool,
    /// Folded open, where it folds.
    pub opened: bool,
    /// Just added: lit a moment where it landed.
    pub fresh: bool,
}

type Open = Rc<dyn Fn(&mut Window, &mut App)>;

/// One thing a page keeps: a module, as Computers draws one: a round picture, its name and one fact under it, a quiet
/// word at its end, and what it can do on hover, over that word, so the ends stay in one column. One that opens goes
/// in, to the right (`SettingDrill`); one that folds opens under itself, flat, never a card in a card.
///
/// The web turns a folding item's chevron half a turn over `--enter` (`transform: rotate(180deg)`), which the kit's
/// CSS doesn't draw: here it is the chevron pointing up once open, the same drawing turned, with nothing between.
#[derive(IntoElement)]
pub struct SettingItem {
    id: ElementId,
    name: Said,
    /// Its name as a screen reader hears its head, where it opens: its words, joined.
    heard: Option<SharedString>,
    props: SettingItemProps,
    /// A mark with its own colours, on a round of paper, in place of an icon.
    mark: Option<AnyElement>,
    detail: Option<Said>,
    /// What its fact says, as its button's name has it, where that is drawn as more than words.
    detail_heard: Option<SharedString>,
    aside: Option<Said>,
    actions: Option<AnyElement>,
    control: Option<AnyElement>,
    on_open: Option<Open>,
    focus: Option<FocusHandle>,
    open: Option<AnyElement>,
    /// Classes a consumer's module gives it, as a `className` does.
    classes: Vec<(&'static althar_kit::css::Module, &'static str)>,
    style: StyleRefinement,
}

impl SettingItem {
    pub fn new(id: impl Into<ElementId>, name: impl Into<Said>) -> SettingItem {
        SettingItem {
            id: id.into(),
            name: name.into(),
            heard: None,
            props: SettingItemProps::default(),
            mark: None,
            detail: None,
            detail_heard: None,
            aside: None,
            actions: None,
            control: None,
            on_open: None,
            focus: None,
            open: None,
            classes: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Adds a class of the consumer's module, as `className={s.yours}` does.
    pub fn class(
        mut self,
        module: &'static althar_kit::css::Module,
        class: &'static str,
    ) -> SettingItem {
        self.classes.push((module, class));
        self
    }

    pub fn props(mut self, props: SettingItemProps) -> SettingItem {
        self.props = props;
        self
    }

    pub fn icon(mut self, icon: IconName) -> SettingItem {
        self.props.icon = Some(icon);
        self
    }

    pub fn mark(mut self, mark: impl IntoElement) -> SettingItem {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// One fact under its name.
    pub fn detail(mut self, detail: impl Into<Said>) -> SettingItem {
        self.detail = Some(detail.into());
        self
    }

    /// A fact drawn as more than words, which say it in its button's name.
    pub fn detail_saying(
        mut self,
        words: impl Into<SharedString>,
        detail: impl Into<Said>,
    ) -> SettingItem {
        self.detail_heard = Some(words.into());
        self.detail(detail)
    }

    pub fn mono(mut self, mono: bool) -> SettingItem {
        self.props.mono = mono;
        self
    }

    /// A quiet word at its end.
    pub fn aside(mut self, aside: impl Into<Said>) -> SettingItem {
        self.aside = Some(aside.into());
        self
    }

    /// What it can do, on hover or focus, over its aside.
    pub fn actions(mut self, actions: impl IntoElement) -> SettingItem {
        self.actions = Some(actions.into_any_element());
        self
    }

    /// A control at its end, always shown.
    pub fn control(mut self, control: impl IntoElement) -> SettingItem {
        self.control = Some(control.into_any_element());
        self
    }

    /// Goes in, to the right, as a module opens; or, with [`SettingItem::open`], folds.
    pub fn on_open(mut self, on_open: impl Fn(&mut Window, &mut App) + 'static) -> SettingItem {
        self.on_open = Some(Rc::new(on_open));
        self
    }

    /// The focus of its head, which opened it: back from what it opened, focus goes there.
    pub fn focus(mut self, focus: &FocusHandle) -> SettingItem {
        self.focus = Some(focus.clone());
        self
    }

    /// What it folds open under itself, flat.
    pub fn open(mut self, open: impl IntoElement) -> SettingItem {
        self.open = Some(open.into_any_element());
        self
    }

    pub fn opened(mut self, opened: bool) -> SettingItem {
        self.props.opened = opened;
        self
    }

    pub fn fresh(mut self, fresh: bool) -> SettingItem {
        self.props.fresh = fresh;
        self
    }

    /// What a screen reader hears of its head, where its words aren't plain words.
    pub fn heard(mut self, heard: impl Into<SharedString>) -> SettingItem {
        self.heard = Some(heard.into());
        self
    }
}

impl Styled for SettingItem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SettingItemProps {
            icon,
            mono,
            opened,
            fresh,
        } = self.props;
        let picture = icon.is_some() || self.mark.is_some();
        let folds = self.open.is_some();
        let opens = self.on_open.is_some();
        // A button's name is its words, each part's a space apart, as a browser joins them.
        let heard = self.heard.unwrap_or_else(|| {
            [
                self.name.words(),
                (self.detail_heard.as_ref()).or_else(|| self.detail.as_ref().and_then(Said::words)),
                self.aside.as_ref().and_then(Said::words),
            ]
            .into_iter()
            .flatten()
            .map(|words| words.as_ref())
            .collect::<Vec<_>>()
            .join(" ")
            .into()
        });

        let mut parts: Vec<El> = Vec::new();
        if picture {
            let round = el(&PARTS, "itemPicture")
                .tag("span")
                .attr("aria-hidden", "true");
            parts.push(match (self.mark, icon) {
                (Some(mark), _) => round.attr("data-mark", "true").element(mark),
                (None, Some(icon)) => round.glyph(Icon::new(icon).size(15.)),
                (None, None) => round,
            });
        }
        parts.push(
            el(&PARTS, "itemWords")
                .tag("span")
                .child(self.name.into(el(&PARTS, "itemName").tag("span")))
                .when_some(self.detail, |words, detail| {
                    words.child(
                        detail.into(
                            el(&PARTS, if mono { "itemCode" } else { "itemDetail" }).tag("span"),
                        ),
                    )
                }),
        );
        if let Some(aside) = self.aside {
            // Named as the web's motion names it, by its class: it fades while the item's actions show.
            parts.push(
                aside.into(
                    el(&PARTS, "itemAside")
                        .tag("span")
                        .on(div().id((self.id.clone(), "aside")))
                        .finish(|aside| aside.part("itemAside").into_any_element()),
                ),
            );
        }
        if opens {
            let chevron = match (folds, folds && opened) {
                (true, true) => IconName::ChevronU,
                (true, false) => IconName::ChevronD,
                (false, _) => IconName::Chevron,
            };
            parts.push(
                el(&PARTS, "itemChevron")
                    .tag("svg")
                    .styling(Icon::new(chevron).size(12.)),
            );
        }

        let head = match self.on_open {
            Some(on_open) => {
                let press: ElementId = (self.id.clone(), "head").into();
                let (root, pointer) = Pressable {
                    expanded: folds.then_some(opened),
                    focus: self.focus,
                    on_click: Some(Rc::new(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            on_open(window, cx)
                        },
                    )),
                    ..Pressable::new(press.clone(), heard, forced::take(Kind::new("button")))
                }
                .build(window, cx);
                el(&PARTS, "itemHead")
                    .tag("button")
                    .when(folds, |head| {
                        head.attr("aria-expanded", if opened { "true" } else { "false" })
                    })
                    .id(press)
                    .pointer(pointer)
                    .on(root)
                    .finish(|head| head.observe().into_any_element())
            }
            None => el(&PARTS, "itemHead"),
        }
        .children(parts);

        let actions_id = self.id.clone();
        self.classes
            .into_iter()
            .fold(el(&PARTS, "item"), |item, (module, class)| {
                item.class(module, class)
            })
            .tag("li")
            .when(folds && opened, |item| item.attr("data-opened", "true"))
            .when(picture, |item| item.attr("data-picture", "true"))
            .when(self.actions.is_some(), |item| {
                item.attr("data-actions", "true")
            })
            .when(opens, |item| item.attr("data-opens", "true"))
            .when(fresh, |item| item.attr("data-fresh", "true"))
            .id(self.id.clone())
            .on(div().id(self.id).role(Role::ListItem))
            .observed()
            .refine(&self.style)
            .child(head)
            .when(self.actions.is_some() || self.control.is_some(), |item| {
                item.child(
                    el(&PARTS, "itemEnd")
                        .tag("span")
                        .when_some(self.actions, |end, actions| {
                            // Named as the web's motion names it, by its class: it shows under the pointer.
                            end.child(
                                el(&PARTS, "itemActions")
                                    .tag("span")
                                    .on(div().id((actions_id, "actions")))
                                    .finish(|actions| {
                                        actions.part("itemActions").into_any_element()
                                    })
                                    .element(actions),
                            )
                        })
                        .when_some(self.control, |end, control| end.element(control)),
                )
            })
            .when_some(self.open.filter(|_| opened), |item, open| {
                item.child(el(&PARTS, "itemOpen").element(open))
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role, div};

    use super::SettingItem;
    use crate::{
        Said,
        harness::{app, named, open},
    };

    /// A fact drawn as more than words is still in its button's name, as a browser reads it from what it holds.
    #[test]
    fn a_fact_drawn_in_its_own_colour_is_in_its_buttons_name() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            SettingItem::new("notion", "notion")
                .detail_saying("Failed to start", Said::element(div()))
                .aside("Claude Code")
                .on_open(|_, _| {})
                .into_any_element()
        });
        assert!(named(cx, Role::Button, "notion Failed to start Claude Code").is_some());
    }
}
