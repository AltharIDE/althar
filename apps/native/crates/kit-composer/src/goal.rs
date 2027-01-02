//! `composer/Goal`: the objective the agent works toward, as a line over the composer: what it is and how it stands,
//! and who set it where that isn't the person, as a window on another computer sets one.
//!
//! Pressed, the line opens its details (what it is in full, how far it got, how many turns of its limit it has used)
//! with what can be done to it where the window may: Pause or Resume beside the line, Edit and Clear in the details.
//! Whether it is open is the consumer's (`expanded`, `on_expand`), as on the web; what is being edited is kept here.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    forced::{self, Kind},
    observe::Observe as _,
    primitives::{Field, LinkButton, Pressable},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/Goal/Goal.module.css");
static ACTION: Module = Module::new("primitives/ActionButton/ActionButton.module.css");

/// How the goal stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalStatus {
    #[default]
    Active,
    Paused,
    Blocked,
    Complete,
    Limited,
}

/// Who set it, where its home says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetBy {
    Person,
    AnotherConnection,
    /// One a newer workspace says that this client doesn't know, and none at all: it says nothing more.
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalView {
    pub objective: SharedString,
    pub status: GoalStatus,
    pub rounds: f64,
    pub round_limit: f64,
    pub progress: Option<SharedString>,
    pub detail: Option<SharedString>,
    pub waiting: bool,
    pub set_by: Option<SetBy>,
}

/// What a story's JSON gives a goal, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalProps {
    pub goal: GoalView,
    pub objective_limit: f64,
    pub expanded: bool,
}

type On = Rc<dyn Fn(&mut Window, &mut App)>;
type OnExpand = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnEdit = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The goal's line and details ([module docs](self)).
#[derive(IntoElement)]
pub struct Goal {
    id: ElementId,
    props: GoalProps,
    on_expand: Option<OnExpand>,
    on_pause: Option<On>,
    on_resume: Option<On>,
    on_edit: Option<OnEdit>,
    /// What the person changed it to, where that didn't hold.
    unsent: Option<SharedString>,
    on_put_back: Option<On>,
    on_clear: Option<On>,
}

impl Goal {
    pub fn new(id: impl Into<ElementId>, props: GoalProps) -> Goal {
        Goal {
            id: id.into(),
            props,
            on_expand: None,
            on_pause: None,
            on_resume: None,
            on_edit: None,
            unsent: None,
            on_put_back: None,
            on_clear: None,
        }
    }

    /// Asks to open or close the details.
    pub fn on_expand(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Goal {
        self.on_expand = Some(Rc::new(on));
        self
    }

    /// Given, Pause is beside the line of an active goal.
    pub fn on_pause(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Goal {
        self.on_pause = Some(Rc::new(on));
        self
    }

    /// Given, Resume is beside the line of a goal that isn't active or complete.
    pub fn on_resume(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Goal {
        self.on_resume = Some(Rc::new(on));
        self
    }

    /// Given, Edit is in the details, and saves the objective it is given.
    pub fn on_edit(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Goal {
        self.on_edit = Some(Rc::new(on));
        self
    }

    /// What the person changed it to, where that didn't hold: open to change, on those words, until it is saved again or
    /// put back.
    pub fn unsent(mut self, words: Option<SharedString>) -> Goal {
        self.unsent = words;
        self
    }

    /// What was being changed is put back as it was.
    pub fn on_put_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Goal {
        self.on_put_back = Some(Rc::new(on));
        self
    }

    /// Given, Clear is in the details.
    pub fn on_clear(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Goal {
        self.on_clear = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Goal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.goal;
        let id = self.id.clone();
        let GoalProps { goal, expanded, .. } = self.props;
        // What is being edited: `None` while it isn't, and what is typed so far while it is.
        let edit = window.use_keyed_state((id.clone(), "edit"), cx, |_, _| None::<SharedString>);
        let typed =
            window.use_keyed_state((id.clone(), "typed"), cx, |_, _| SharedString::default());
        if let (true, None, Some(unsent)) = (
            self.on_edit.is_some(),
            edit.read(cx).as_ref(),
            self.unsent.clone(),
        ) {
            typed.update(cx, |typed, _| *typed = unsent.clone());
            edit.update(cx, |edit, _| *edit = Some(unsent));
        }
        let editing = edit.read(cx).clone();

        let status: &str = if goal.waiting {
            t.waiting
        } else {
            match goal.status {
                GoalStatus::Active => t.status.active,
                GoalStatus::Paused => t.status.paused,
                GoalStatus::Blocked => t.status.blocked,
                GoalStatus::Complete => t.status.complete,
                GoalStatus::Limited => t.status.limited,
            }
        };
        let update = goal.detail.clone().or_else(|| goal.progress.clone());
        let another = goal.set_by == Some(SetBy::AnotherConnection);
        let details_id = format!("{:?}-details", id);

        // The line's own button, named by its content: its `<output>` is a live region, which a name leaves out.
        let mut name = vec![t.label.to_string()];
        if !expanded {
            name.push(goal.objective.to_string());
        }
        if another {
            name.push(t.from_another_connection.to_string());
        }
        let (root, pointer) = Pressable {
            expanded: Some(expanded),
            // `title` is the button's description.
            description: Some(goal.objective.clone()),
            on_click: self.on_expand.clone().map(|on| {
                Rc::new(move |_: &_, window: &mut Window, cx: &mut App| on(!expanded, window, cx))
                    as althar_kit::primitives::ClickHandler
            }),
            ..Pressable::new(
                (id.clone(), "summary").into(),
                name.join(" ").into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        let summary = el(&STYLES, "summary")
            .class(&ACTION, "action default")
            .tag("button")
            .attr("type", "button")
            .attr("aria-expanded", if expanded { "true" } else { "false" })
            .attr("aria-controls", details_id.clone())
            .attr("title", goal.objective.clone())
            .id((id.clone(), "summary"))
            .pointer(pointer)
            .on(root)
            .finish(|button| button.observe().into_any_element())
            .child(
                El::new()
                    .tag("span")
                    .child(el(&STYLES, "label").tag("span").text(t.label))
                    .child(
                        el(&STYLES, "objective")
                            .tag("span")
                            .when(!expanded, |o| o.text(goal.objective.clone())),
                    )
                    .when(another, |line| {
                        line.child(
                            el(&STYLES, "setBy")
                                .tag("span")
                                .text(t.from_another_connection),
                        )
                    })
                    .child(
                        el(&STYLES, "status")
                            .tag("output")
                            .on(div().id((id.clone(), "status")).role(Role::Status))
                            .finish(|status| {
                                status
                                    .aria(Aria {
                                        live: Some(Live::Polite),
                                        ..Aria::default()
                                    })
                                    .observe()
                                    .into_any_element()
                            })
                            .text(status),
                    ),
            );

        let link = |key: &'static str, label: &'static str, on: On| {
            El::new().element(
                LinkButton::new((id.clone(), key), label)
                    .on_click(move |_, window, cx| on(window, cx)),
            )
        };
        let beside = if goal.status == GoalStatus::Active {
            self.on_pause.clone().map(|on| link("pause", t.pause, on))
        } else if goal.status != GoalStatus::Complete {
            self.on_resume
                .clone()
                .map(|on| link("resume", t.resume, on))
        } else {
            None
        };
        let line = el(&STYLES, "line")
            .child(summary)
            .when_some(beside, |line, link| {
                // A link is a line's child as the web's `LinkButton` is: its own element.
                line.child(link)
            });

        let details = expanded.then(|| {
            let body = match editing.clone() {
                None => {
                    let can_edit = self.on_edit.is_some();
                    let actions = (can_edit || self.on_clear.is_some()).then(|| {
                        el(&STYLES, "actions")
                            .when(can_edit, |actions| {
                                let (edit, typed, objective) =
                                    (edit.clone(), typed.clone(), goal.objective.clone());
                                actions.element(
                                    LinkButton::new((id.clone(), "edit"), t.edit).on_click(
                                        move |_, window, cx| {
                                            typed.update(cx, |typed, _| *typed = objective.clone());
                                            edit.update(cx, |edit, _| {
                                                *edit = Some(objective.clone())
                                            });
                                            window.refresh();
                                        },
                                    ),
                                )
                            })
                            .when_some(self.on_clear.clone(), |actions, on| {
                                actions.element(
                                    LinkButton::new((id.clone(), "clear"), t.clear)
                                        .on_click(move |_, window, cx| on(window, cx)),
                                )
                            })
                    });
                    El::new()
                        .child(El::new().tag("p").text(goal.objective.clone()))
                        .when_some(update.clone(), |body, update| {
                            body.child(el(&STYLES, "detail").tag("p").text(update))
                        })
                        .child(
                            el(&STYLES, "detail")
                                .tag("p")
                                .text(t.turns(goal.rounds, goal.round_limit)),
                        )
                        .when_some(actions, |body, actions| body.child(actions))
                }
                Some(start) => {
                    let write = typed.clone();
                    let longest = self.props.objective_limit as usize;
                    let now = typed.read(cx).clone();
                    let (cancel, save_edit, save_typed) =
                        (edit.clone(), edit.clone(), typed.clone());
                    let (on_edit, on_put_back) = (self.on_edit.clone(), self.on_put_back.clone());
                    let blank = now.trim().is_empty();
                    El::new()
                        .child(
                            El::new()
                                .tag("label")
                                .attr("for", format!("{details_id}-edit"))
                                .text(t.objective),
                        )
                        .child(
                            El::new().tag("textarea").styling(
                                // Its edge is the textarea's own, so the kit's round it isn't drawn.
                                Field::area((id.clone(), "field"))
                                    .rows(3)
                                    .max_length(longest)
                                    .default_value(start.to_string())
                                    .aria_label(t.objective)
                                    .on_change(move |value, _, cx| {
                                        write.update(cx, |typed, _| *typed = value.clone())
                                    })
                                    .shadow(Vec::new()),
                            ),
                        )
                        .child(
                            el(&STYLES, "actions")
                                .element(
                                    LinkButton::new((id.clone(), "cancel"), t.cancel).on_click(
                                        move |_, window, cx| {
                                            cancel.update(cx, |edit, _| *edit = None);
                                            if let Some(on) = &on_put_back {
                                                on(window, cx);
                                            }
                                            window.refresh();
                                        },
                                    ),
                                )
                                .element(
                                    LinkButton::new((id.clone(), "save"), t.save)
                                        .disabled(blank)
                                        .on_click(move |_, window, cx| {
                                            save_edit.update(cx, |edit, _| *edit = None);
                                            let text = save_typed.read(cx).clone();
                                            if let Some(on) = &on_edit {
                                                on(&text, window, cx);
                                            }
                                            window.refresh();
                                        }),
                                ),
                        )
                }
            };
            el(&STYLES, "details")
                .attr("id", details_id.clone())
                .child(body)
        });

        el(&STYLES, "goal")
            .tag("section")
            .on(div().id(id.clone()).role(Role::Region).aria_label(t.label))
            .observed()
            .child(line)
            .when_some(details, |goal, details| goal.child(details))
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/Goal/Goal.test.tsx`: the line says who set the goal where that isn't the person,
    //! beside how it stands.

    use gpui_kit::accesskit::Role;

    use super::*;
    use crate::harness::{app, click, lines, open, with_role};

    fn goal(set_by: Option<SetBy>) -> GoalProps {
        GoalProps {
            goal: GoalView {
                objective: "Get checkout tests passing in every supported browser.".into(),
                status: GoalStatus::Active,
                rounds: 2.,
                round_limit: 12.,
                set_by,
                ..GoalView::default()
            },
            objective_limit: 4000.,
            expanded: false,
        }
    }

    #[test]
    fn it_says_a_goal_was_set_from_another_connection_beside_how_it_stands() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Goal::new("goal", goal(Some(SetBy::AnotherConnection))).into_any_element()
        });
        let region = with_role(Role::Region, cx);
        assert_eq!(region.len(), 1);
        assert_eq!(region[0].node.label(), Some("Goal"));
        let painted = lines(cx);
        assert!(
            painted
                .iter()
                .any(|line| line == "Set from another connection")
        );
        let status = with_role(Role::Status, cx);
        assert_eq!(status.len(), 1);
        assert!(painted.iter().any(|line| line == "Active"));
    }

    #[test]
    fn it_says_nothing_more_of_one_the_person_set_one_its_home_says_none_of_or_one_it_doesnt_know()
    {
        for set_by in [Some(SetBy::Person), None, Some(SetBy::Unknown)] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                Goal::new("goal", goal(set_by)).into_any_element()
            });
            let painted = lines(cx);
            assert!(
                !painted
                    .iter()
                    .any(|line| line == "Set from another connection")
            );
            assert!(painted.iter().any(|line| line == "Active"));
        }
    }

    #[test]
    fn a_setter_a_newer_workspace_says_is_read_as_unknown() {
        let view: GoalView = serde_json::from_value(serde_json::json!({
            "objective": "x", "status": "active", "setBy": "aSchedule"
        }))
        .unwrap();
        assert_eq!(view.set_by, Some(SetBy::Unknown));
    }

    #[test]
    fn edit_opens_the_objective_in_a_field_and_cancel_puts_it_away() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut props = goal(None);
            props.expanded = true;
            Goal::new("goal", props)
                .on_edit(|_, _, _| {})
                .on_clear(|_, _| {})
                .into_any_element()
        });
        let button = |name: &str, cx: &mut gpui_kit::VisualTestContext| {
            with_role(Role::Button, cx)
                .into_iter()
                .find(|node| node.node.label() == Some(name))
                .map(|node| node.bounds.center())
        };
        assert!(button("Clear", cx).is_some());
        click(button("Edit", cx).unwrap(), cx);
        assert!(lines(cx).iter().any(|line| line == "Objective"));
        assert!(button("Edit", cx).is_none());
        click(button("Cancel", cx).unwrap(), cx);
        assert!(button("Edit", cx).is_some());
    }

    #[test]
    fn what_didnt_hold_is_open_to_save_again_or_put_back() {
        use std::{cell::RefCell, rc::Rc};
        let unsent = Rc::new(RefCell::new(Some("In two browsers.".into())));
        let saved = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let cx = open(&mut app, {
            let (unsent, saved) = (unsent.clone(), saved.clone());
            move |_, _| {
                let mut props = goal(None);
                props.expanded = true;
                let (put_back, saves) = (unsent.clone(), saved.clone());
                Goal::new("goal", props)
                    .on_edit(move |words, _, _| saves.borrow_mut().push(words.to_owned()))
                    .unsent(unsent.borrow().clone())
                    .on_put_back(move |_, _| *put_back.borrow_mut() = None)
                    .into_any_element()
            }
        });
        let press = |name: &str, cx: &mut gpui_kit::VisualTestContext| {
            let at = (with_role(Role::Button, cx).into_iter())
                .find(|node| node.node.label() == Some(name))
                .unwrap_or_else(|| panic!("no button {name}"));
            click(at.bounds.center(), cx);
        };
        press("Save", cx);
        assert_eq!(*saved.borrow(), ["In two browsers."]);
        press("Cancel", cx);
        assert!(unsent.borrow().is_none());
        assert!(with_role(Role::MultilineTextInput, cx).is_empty());
    }

    /// The objective being changed is a field as wide as the details, in the one edge its rule draws it.
    #[test]
    fn the_objective_being_changed_is_a_field_as_wide_as_the_details() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut props = goal(None);
            props.expanded = true;
            Goal::new("goal", props)
                .on_edit(|_, _, _| {})
                .into_any_element()
        });
        let whole = with_role(Role::Region, cx)[0].bounds;
        let edit = (with_role(Role::Button, cx).into_iter())
            .find(|node| node.node.label() == Some("Edit"))
            .unwrap();
        click(edit.bounds.center(), cx);
        let field = with_role(Role::MultilineTextInput, cx)[0].bounds;
        // The card's line and the details' padding each side.
        assert_eq!(field.size.width, whole.size.width - gpui_kit::px(22.));
    }

    /// Nothing behind the task takes no room beside its goal, not the row's gap either.
    #[test]
    fn nothing_behind_the_task_takes_no_room_beside_its_goal() {
        use gpui_kit::ParentElement as _;
        let wide = |behind: bool| {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let nothing = crate::behind::Behind::new("behind", Default::default());
                let row = div().flex().gap(gpui_kit::px(6.));
                let row = row.child(Goal::new("goal", goal(None)));
                let row = row.when(behind, |row| row.child(nothing));
                div().flex().child(row).into_any_element()
            });
            with_role(Role::Region, cx)[0].bounds.size.width
        };
        assert_eq!(wide(true), wide(false));
    }
}
