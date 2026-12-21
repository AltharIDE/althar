//! `setup/SettingsNav`: the sections of a page of settings, down its side.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{Pressable, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/SettingsNav/SettingsNav.module.css");

/// A section's and the action's glyph, as their `<Icon size={14}>` says it.
const GLYPH: f32 = 14.;

/// One section: its id, its name and its icon.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSection {
    pub id: SharedString,
    pub title: SharedString,
    pub icon: IconName,
    /// Something in it waits on the person: a violet dot after its name.
    #[serde(default)]
    pub yours: bool,
}

/// The sections of one group: bare, or under a heading of their own, which says what they are all about (the
/// workspace they change) and, quieter, a note (what it runs).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum SettingsGroup {
    Plain(Vec<SettingsSection>),
    Headed {
        title: SharedString,
        #[serde(default)]
        note: Option<SharedString>,
        sections: Vec<SettingsSection>,
    },
}

/// Something to do from the side, not a section: it opens what does it, such as a dialog that asks first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsNavAction {
    pub title: SharedString,
    pub icon: IconName,
    /// It takes something away: in red.
    #[serde(default)]
    pub danger: bool,
}

/// The words a consumer may say in place of the kit's (`words.kit.setup.settingsNav`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingsNavText {
    pub yours: Option<SharedString>,
}

/// What a story's JSON gives the sections.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsNavProps {
    /// What the list is, for a screen reader: Settings.
    pub label: SharedString,
    /// The sections, in groups a little apart; a group may have a heading.
    pub groups: Vec<SettingsGroup>,
    /// The section open.
    pub value: SharedString,
    /// One thing to do, at the foot.
    #[serde(default)]
    pub action: Option<SettingsNavAction>,
    #[serde(default)]
    pub text: SettingsNavText,
}

type Change = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Select = Rc<dyn Fn(&mut Window, &mut App)>;

/// The sections of a page of settings, down its side: each by its icon and its name, in groups a little apart, the
/// one open lifted as the tab with the window is. A violet dot after a name says something in that section waits on
/// the person. Pressing one opens it; which is open is the consumer's to keep. Under them, apart and under a rule,
/// can go one thing to do rather than a section to open, in red where it takes something away. A group can carry a
/// heading, where the sections are of different things.
#[derive(IntoElement)]
pub struct SettingsNav {
    id: ElementId,
    props: SettingsNavProps,
    on_change: Option<Change>,
    on_select: Option<Select>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl SettingsNav {
    pub fn new(id: impl Into<ElementId>, props: SettingsNavProps) -> SettingsNav {
        SettingsNav {
            id: id.into(),
            props,
            on_change: None,
            on_select: None,
            style: StyleRefinement::default(),
        }
    }

    /// Hears the section the person opens, by its id.
    pub fn on_change(
        mut self,
        on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> SettingsNav {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// Hears the action at the foot pressed.
    pub fn on_select(mut self, on_select: impl Fn(&mut Window, &mut App) + 'static) -> SettingsNav {
        self.on_select = Some(Rc::new(on_select));
        self
    }
}

impl Styled for SettingsNav {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A heading's words as a screen reader hears them and as its `title` says them.
fn heading_name(title: &SharedString, note: Option<&SharedString>) -> (SharedString, SharedString) {
    match note {
        None => (title.clone(), title.clone()),
        Some(note) => (
            format!("{title} , {note}").into(),
            format!("{title} · {note}").into(),
        ),
    }
}

impl RenderOnce for SettingsNav {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SettingsNavProps {
            label,
            groups,
            value,
            action,
            text,
        } = self.props;
        let yours = text
            .yours
            .unwrap_or_else(|| words().kit.setup.settings_nav.yours.into());
        let id = self.id;
        let mut nav = el(&STYLES, "nav")
            .tag("nav")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::Navigation)
                .aria_label(label))
            .observed()
            .refine(&self.style);

        for (index, group) in groups.into_iter().enumerate() {
            let (heading, sections) = match group {
                SettingsGroup::Plain(sections) => (None, sections),
                SettingsGroup::Headed {
                    title,
                    note,
                    sections,
                } => (Some((title, note)), sections),
            };
            let named = heading
                .as_ref()
                .map(|(title, note)| heading_name(title, note.as_ref()));
            let mut list = div().id((id.clone(), SharedString::from(format!("group-{index}"))));
            list = list.role(Role::List);
            if let Some((name, _)) = &named {
                list = list.aria_label(name.clone());
            }
            let mut list = el(&STYLES, "group").tag("ul").on(list).observed();
            for section in sections {
                let open = section.id == value;
                let item_id: ElementId = (id.clone(), section.id.clone()).into();
                let name: SharedString = if section.yours {
                    format!("{} , {yours}", section.title).into()
                } else {
                    section.title.clone()
                };
                let on_change = self.on_change.clone();
                let section_id = section.id.clone();
                let (root, pointer) = Pressable {
                    on_click: on_change.map(|on_change| {
                        Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            on_change(&section_id, window, cx)
                        }) as _
                    }),
                    ..Pressable::new(
                        (item_id.clone(), "press").into(),
                        name,
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                let mut button = el(&STYLES, "section")
                    .tag("button")
                    .when(open, |button| {
                        button.class(&STYLES, "open").attr("aria-current", "page")
                    })
                    .id((item_id.clone(), "press"))
                    .pointer(pointer)
                    .on(root)
                    .finish(move |button| {
                        button
                            .aria(Aria {
                                current: open.then_some(AriaCurrent::Page),
                                ..Aria::default()
                            })
                            .observe()
                            .into_any_element()
                    })
                    .child(glyph(section.icon))
                    .child(el(&STYLES, "title").tag("span").text(section.title));
                if section.yours {
                    button = button
                        .child(el(&STYLES, "dot").tag("span").attr("aria-hidden", "true"))
                        .element(VisuallyHidden::new(format!(", {yours}")));
                }
                list = list.child(
                    El::new()
                        .tag("li")
                        .on(div().id(item_id).role(Role::ListItem))
                        .observed()
                        .child(button),
                );
            }
            nav = match (heading, named) {
                (Some((title, note)), Some((_, tip))) => nav.child(
                    el(&STYLES, "headed")
                        .child(
                            el(&STYLES, "heading")
                                .tag("p")
                                .attr("title", tip)
                                .child(el(&STYLES, "headingTitle").tag("span").text(title))
                                .when_some(note, |heading, note| {
                                    heading.child(
                                        el(&STYLES, "headingNote")
                                            .tag("span")
                                            .element(VisuallyHidden::new(", "))
                                            .text(note),
                                    )
                                }),
                        )
                        .child(list),
                ),
                _ => nav.child(list),
            };
        }

        if let Some(action) = action {
            let press_id: ElementId = (id.clone(), "action").into();
            let on_select = self.on_select.clone();
            let (root, pointer) = Pressable {
                on_click: on_select.map(|on_select| {
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        on_select(window, cx)
                    }) as _
                }),
                ..Pressable::new(
                    press_id.clone(),
                    action.title.clone(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            nav = nav.child(
                el(&STYLES, "foot").child(
                    el(&STYLES, "section")
                        .tag("button")
                        .when(action.danger, |button| button.class(&STYLES, "danger"))
                        .id(press_id)
                        .pointer(pointer)
                        .on(root)
                        .finish(|button| button.observe().into_any_element())
                        .child(glyph(action.icon))
                        .child(el(&STYLES, "title").tag("span").text(action.title)),
                ),
            );
        }
        nav
    }
}

/// `<Icon size={14} className={s.icon} />`.
fn glyph(icon: IconName) -> El {
    el(&STYLES, "icon")
        .tag("svg")
        .styling(Icon::new(icon).size(GLYPH))
}
