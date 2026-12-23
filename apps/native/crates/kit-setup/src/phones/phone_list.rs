//! `setup/PhoneList`: the phones a workspace has paired, as rows: the name each gave itself pairing, when it paired,
//! and Remove on hover. Removing asks first, then takes the phone off at once: the workspace no longer accepts its
//! key, and it can't open the workspace again until it pairs again. Where the window may let phones approve, each
//! says under its name whether it does ([`phone_approval_part`]), and one that does has Stop approvals beside Remove.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    control::focus_handle,
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::ObservePart as _,
    primitives::{Button, ButtonVariant, Dialog, LinkButton, Pressable},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::phone_approval::{
    PhoneApproval, PhoneApprovalActions, StopApprovals, phone_approval_part,
};

static STYLES: Module = Module::new("setup/Phones/PhoneList.module.css");
/// The module `AddTile` (`setup/ToolTiles/ToolParts`) is drawn on.
static TILES: Module = Module::new("setup/ToolTiles/ToolTiles.module.css");

/// A paired phone.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PairedPhone {
    pub id: SharedString,
    pub name: SharedString,
    /// When it paired, in words: "3 Nov", "Today".
    pub paired: SharedString,
    /// Paired in this window, a moment ago.
    pub fresh: bool,
    /// Whether it approves; left out where the window can't let it.
    pub approval: Option<PhoneApproval>,
}

/// What a story's JSON gives the list beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PhoneListProps {
    /// The workspace, as the window names it.
    pub workspace: SharedString,
    pub phones: Vec<PairedPhone>,
    pub dense: bool,
}

type Pressed = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Done = Rc<dyn Fn(&mut Window, &mut App)>;
type ById = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Where a workspace has paired no phone yet: a tile to pair one, saying what a phone is for.
///
/// `AddTile` (`setup/ToolTiles/ToolParts`) is another session's port, not here yet: this draws what it renders, on
/// the same classes, and is to be replaced by it.
#[derive(IntoElement)]
pub struct PairPhoneTile {
    id: ElementId,
    on_click: Option<Pressed>,
    title: Option<SharedString>,
    line: Option<SharedString>,
}

impl PairPhoneTile {
    pub fn new(id: impl Into<ElementId>) -> PairPhoneTile {
        PairPhoneTile {
            id: id.into(),
            on_click: None,
            title: None,
            line: None,
        }
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> PairPhoneTile {
        self.on_click = Some(Rc::new(on));
        self
    }

    /// Words in place of the kit's.
    pub fn text(
        mut self,
        title: Option<SharedString>,
        line: Option<SharedString>,
    ) -> PairPhoneTile {
        self.title = title;
        self.line = line;
        self
    }
}

impl RenderOnce for PairPhoneTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.phone_list;
        let title: SharedString = self.title.unwrap_or_else(|| said.pair.into());
        let line: SharedString = self.line.unwrap_or_else(|| said.pair_line.into());
        let (root, pointer) = Pressable {
            on_click: self.on_click,
            ..Pressable::new(
                ElementId::from((self.id.clone(), "add")),
                format!("{title} {line}").into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&STYLES, "empty").child(
            el(&TILES, "add")
                .class(&STYLES, "pair")
                .tag("button")
                .id((self.id.clone(), "add"))
                .pointer(pointer)
                .on(root)
                .observed()
                .child(
                    el(&TILES, "addCircle")
                        .tag("span")
                        .glyph(Icon::new(IconName::Plus).size(16.)),
                )
                .child(
                    el(&TILES, "addWords").tag("span").child(
                        el(&STYLES, "pairWords")
                            .tag("span")
                            .child(El::new().tag("span").text(title))
                            .child(el(&STYLES, "pairLine").tag("span").text(line)),
                    ),
                ),
        )
    }
}

/// Asks before a phone is taken off.
#[derive(IntoElement)]
pub struct RemovePhone {
    id: ElementId,
    workspace: SharedString,
    phone: SharedString,
    on_close: Done,
    on_remove: Done,
}

impl RemovePhone {
    pub fn new(
        id: impl Into<ElementId>,
        workspace: impl Into<SharedString>,
        phone: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        on_remove: impl Fn(&mut Window, &mut App) + 'static,
    ) -> RemovePhone {
        RemovePhone {
            id: id.into(),
            workspace: workspace.into(),
            phone: phone.into(),
            on_close: Rc::new(on_close),
            on_remove: Rc::new(on_remove),
        }
    }
}

impl RenderOnce for RemovePhone {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.phone_list;
        let close = self.on_close.clone();
        let (close_here, remove_close, remove) = (
            self.on_close.clone(),
            self.on_close.clone(),
            self.on_remove.clone(),
        );
        Dialog::new(
            self.id.clone(),
            said.remove_title(&self.phone),
            move |w, cx| close(w, cx),
        )
        .description(said.remove_note(&self.workspace))
        .actions([
            Button::new((self.id.clone(), "cancel"), said.cancel)
                .on_click(move |_, w, cx| close_here(w, cx))
                .into_any_element(),
            Button::new((self.id.clone(), "remove"), said.remove)
                .variant(ButtonVariant::Danger)
                .on_click(move |_, w, cx| {
                    remove_close(w, cx);
                    remove(w, cx);
                })
                .into_any_element(),
        ])
    }
}

/// The phones, as rows.
#[derive(IntoElement)]
pub struct PhoneList {
    id: ElementId,
    props: PhoneListProps,
    on_remove: Option<ById>,
    approvals: Option<PhoneApprovalActions>,
    style: StyleRefinement,
}

impl PhoneList {
    pub fn new(id: impl Into<ElementId>, props: PhoneListProps) -> PhoneList {
        PhoneList {
            id: id.into(),
            props,
            on_remove: None,
            approvals: None,
            style: StyleRefinement::default(),
        }
    }

    /// Takes a phone off, by its id; left out, the rows have no Remove.
    pub fn on_remove(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> PhoneList {
        self.on_remove = Some(Rc::new(on));
        self
    }

    /// What its approvals' presses do; left out, no row says whether its phone approves.
    pub fn approvals(mut self, approvals: PhoneApprovalActions) -> PhoneList {
        self.approvals = Some(approvals);
        self
    }
}

impl Styled for PhoneList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PhoneList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.phone_list;
        let id = self.id;
        let dense = self.props.dense;
        let asking =
            window.use_keyed_state((id.clone(), "asking"), cx, |_, _| None::<SharedString>);
        let stopping =
            window.use_keyed_state((id.clone(), "stopping"), cx, |_, _| None::<SharedString>);
        let theme = cx.theme().tokens;
        let rows = self.props.phones.iter().map(|phone| {
            let approval = self.approvals.as_ref().and(phone.approval.as_ref());
            let stops = matches!(approval, Some(PhoneApproval::On { .. }));
            let key = phone.id.to_string();
            let sub = |part: &str| {
                ElementId::from((id.clone(), SharedString::from(format!("{part}-{key}"))))
            };
            let meta: SharedString = if phone.fresh {
                said.just_now.into()
            } else {
                said.paired(&phone.paired).into()
            };
            let danger = |link: LinkButton| link.rest(colour(theme.danger), colour(theme.line_2));
            let removes = self.on_remove.is_some() || stops;
            // `.remove:focus-within`: a press on either of its buttons, or Tab to one, shows both.
            let stop_focus = focus_handle(&sub("stop-focus"), window, cx);
            let remove_focus = focus_handle(&sub("remove-focus"), window, cx);
            let within = (stops && stop_focus.is_focused(window))
                || (self.on_remove.is_some() && remove_focus.is_focused(window));
            el(&STYLES, "row")
                .tag("li")
                .when(phone.fresh, |row| row.attr("data-fresh", ""))
                .when(approval.is_some(), |row| row.attr("data-tall", ""))
                .on(div().id(sub("row")).role(Role::ListItem))
                .observed()
                .id(sub("row"))
                .child(
                    el(&STYLES, "share")
                        .tag("span")
                        .child(el(&STYLES, "icon").tag("svg").styling(
                            Icon::new(IconName::Phone).size(if dense { 13. } else { 14. }),
                        ))
                        .child(
                            el(&STYLES, "words")
                                .tag("span")
                                .child(
                                    el(&STYLES, "name")
                                        .tag("span")
                                        .attr("title", phone.name.clone())
                                        .text(phone.name.clone()),
                                )
                                .child(el(&STYLES, "meta").tag("span").text(meta))
                                .when_some(
                                    approval.zip(self.approvals.as_ref()),
                                    |words, (approval, actions)| {
                                        words.child(phone_approval_part(
                                            &id,
                                            &key,
                                            &phone.name,
                                            approval,
                                            actions,
                                        ))
                                    },
                                ),
                        ),
                )
                .when(removes, |row| {
                    row.child(
                        el(&STYLES, "remove")
                            .tag("span")
                            .state(State::FocusWithin, within)
                            .on(div().id(sub("remove-part")))
                            .finish(|host| host.part("remove").into_any_element())
                            .when(stops, |remove| {
                                let stopping = stopping.clone();
                                let phone_id = phone.id.clone();
                                remove.element(danger(
                                    LinkButton::new(
                                        sub("stop"),
                                        words().kit.setup.phone_approval.stop,
                                    )
                                    .track_focus(&stop_focus)
                                    .on_click(
                                        move |_, _, cx| {
                                            stopping.update(cx, |it, cx| {
                                                *it = Some(phone_id.clone());
                                                cx.notify();
                                            })
                                        },
                                    ),
                                ))
                            })
                            .when(self.on_remove.is_some(), |remove| {
                                let asking = asking.clone();
                                let phone_id = phone.id.clone();
                                remove.element(danger(
                                    LinkButton::new(sub("remove"), said.remove)
                                        .track_focus(&remove_focus)
                                        .on_click(move |_, _, cx| {
                                            asking.update(cx, |it, cx| {
                                                *it = Some(phone_id.clone());
                                                cx.notify();
                                            })
                                        }),
                                ))
                            }),
                    )
                })
        });
        let list = el(&STYLES, "rows")
            .tag("ul")
            .when(dense, |rows| rows.attr("data-dense", ""))
            .on(div().id(id.clone()).role(Role::List))
            .observed()
            .refine(&self.style)
            .children(rows);
        let named =
            |which: &SharedString| self.props.phones.iter().find(|phone| &phone.id == which);
        let remove_dialog = asking.read(cx).clone().and_then(|which| {
            let phone = named(&which)?;
            let on_remove = self.on_remove.clone()?;
            let (close, hide) = (asking.clone(), asking.clone());
            let phone_id = phone.id.to_string();
            Some(RemovePhone::new(
                (id.clone(), "remove-dialog"),
                self.props.workspace.clone(),
                phone.name.clone(),
                move |_, cx| {
                    close.update(cx, |it, cx| {
                        *it = None;
                        cx.notify()
                    })
                },
                move |window, cx| {
                    hide.update(cx, |it, cx| {
                        *it = None;
                        cx.notify()
                    });
                    on_remove(&phone_id, window, cx)
                },
            ))
        });
        let stop_dialog = stopping.read(cx).clone().and_then(|which| {
            let phone = named(&which)?;
            let on_stop = self.approvals.as_ref()?.on_stop.clone();
            let (close, hide) = (stopping.clone(), stopping.clone());
            let phone_id = phone.id.to_string();
            Some(StopApprovals::new(
                (id.clone(), "stop-dialog"),
                phone.name.clone(),
                move |_, cx| {
                    close.update(cx, |it, cx| {
                        *it = None;
                        cx.notify()
                    })
                },
                move |window, cx| {
                    hide.update(cx, |it, cx| {
                        *it = None;
                        cx.notify()
                    });
                    on_stop(&phone_id, window, cx)
                },
            ))
        });
        div()
            .child(list)
            .children(remove_dialog)
            .children(stop_dialog)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{IntoElement as _, Modifiers};
    use serde_json::json;

    use super::{PhoneList, PhoneListProps};
    use crate::harness::{after, app, frame, open};

    fn props() -> PhoneListProps {
        serde_json::from_value(json!({
            "workspace": "This Mac",
            "phones": [
                { "id": "a", "name": "iPhone", "paired": "Today" },
                { "id": "b", "name": "Pixel 9", "paired": "12 Oct" },
            ],
        }))
        .expect("the phones read")
    }

    #[test]
    fn remove_shows_on_a_hovered_row() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            PhoneList::new("phones", props())
                .on_remove(|_, _, _| {})
                .into_any_element()
        });
        let removes = |cx: &mut gpui_kit::VisualTestContext| -> Vec<f32> {
            cx.update(|window, _| {
                althar_kit::observe::parts(window)
                    .iter()
                    .map(|part| part.opacity)
                    .collect()
            })
        };
        assert_eq!(removes(cx), vec![0., 0.]);
        let button = crate::harness::nodes(cx)
            .into_iter()
            .filter(|node| node.node.label() == Some("Remove"))
            .nth(1)
            .expect("the second Remove");
        cx.simulate_mouse_move(button.bounds.center(), None, Modifiers::none());
        frame(cx);
        after(Duration::from_millis(300), cx);
        assert_eq!(removes(cx), vec![0., 1.]);
    }
}
