//! `setup/Computers/WorkerUpdateStrip`: the workers' update as one strip flat on Computers' sheet, as a workspace's
//! update sits in its Settings: at the head of Workers for all of them, and over a worker opened out for that one. Its
//! press; waiting for a task or a connection, with Cancel, and for a task, Update anyway, which stops that work and
//! updates now; its steps under way, or how many are done of all; why it stopped, with Try again; done, a tick. Where
//! the window can't ask (an older worker, or one set up by hand) or the update failed, the command that runs it on the
//! worker, folded away under it.
//!
//! The strip's own `title` on its line (the whole line, where it is cut) isn't drawn: GPUI shows no tooltip of that kind.

use std::rc::Rc;

use althar_kit::{
    css::el,
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, Disclosure, DisclosureTrigger, Fold, LinkButton,
        Spinner, SpinnerSize, StepTrack, track_of,
    },
};
use althar_words::{types::WorkerUpdateText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

use super::{
    worker_reach_strip::{STYLES, fold_trigger, line_to_run},
    worker_update::{FleetState, FleetUpdate, WORKER_UPDATE_COMMAND},
};

type Ids = Rc<dyn Fn(&[String], &mut Window, &mut App)>;
type One = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

fn tile_of(state: FleetState) -> IconName {
    match state {
        FleetState::Failed => IconName::Problem,
        FleetState::Waiting => IconName::Clock,
        FleetState::Done => IconName::Check,
        _ => IconName::Download,
    }
}

/// The workers' update, as one strip.
#[derive(IntoElement)]
pub struct WorkerUpdateStrip {
    id: ElementId,
    fleet: FleetUpdate,
    /// Asks these workers to update; without it, the strip only says where their update stands.
    on_update: Option<Ids>,
    on_cancel: Option<One>,
    /// Updates these workers now, stopping the work running there; without it, no Update anyway.
    on_anyway: Option<Ids>,
    text: WorkerUpdateText,
}

impl WorkerUpdateStrip {
    pub fn new(id: impl Into<ElementId>, fleet: FleetUpdate) -> WorkerUpdateStrip {
        WorkerUpdateStrip {
            id: id.into(),
            fleet,
            on_update: None,
            on_cancel: None,
            on_anyway: None,
            text: words().kit.setup.worker_update,
        }
    }

    pub fn on_update(
        mut self,
        on: impl Fn(&[String], &mut Window, &mut App) + 'static,
    ) -> WorkerUpdateStrip {
        self.on_update = Some(Rc::new(on));
        self
    }

    pub fn on_cancel(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> WorkerUpdateStrip {
        self.on_cancel = Some(Rc::new(on));
        self
    }

    pub fn on_anyway(
        mut self,
        on: impl Fn(&[String], &mut Window, &mut App) + 'static,
    ) -> WorkerUpdateStrip {
        self.on_anyway = Some(Rc::new(on));
        self
    }

    /// Its words, where a consumer says them its own way.
    pub fn text(mut self, text: WorkerUpdateText) -> WorkerUpdateStrip {
        self.text = text;
        self
    }
}

impl RenderOnce for WorkerUpdateStrip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (id, fleet, t) = (self.id, self.fleet, self.text);
        let state = fleet.state;
        let tile = el(&STYLES, "updateTile")
            .tag("span")
            .map(|tile| match state {
                FleetState::Running => {
                    tile.element(Spinner::new(sub(&id, "running")).size(SpinnerSize::Small))
                }
                _ => tile.glyph(Icon::new(tile_of(state)).size(16.)),
            });
        let text = el(&STYLES, "updateText")
            .tag("span")
            .live(sub(&id, "said"))
            .child(
                el(&STYLES, "updateTitle")
                    .tag("span")
                    .text(fleet.title.clone()),
            )
            .when(!fleet.line.is_empty(), |text| {
                text.child(
                    el(&STYLES, "updateLine")
                        .tag("span")
                        .attr("title", fleet.line.clone())
                        .text(fleet.line.clone()),
                )
            });
        let end = el(&STYLES, "updateEnd").tag("span").map(|end| match state {
            FleetState::Running => match &fleet.step {
                Some(step) => {
                    let names = step.names.iter().map(String::as_str).collect::<Vec<_>>();
                    end.child(
                        el(&STYLES, "updateTrack").styling(
                            StepTrack::new(
                                sub(&id, "track"),
                                track_of(&names, step.at, step.at, false),
                            )
                            .label(fleet.title.clone()),
                        ),
                    )
                }
                None => end.child(
                    el(&STYLES, "updateCount").tag("span").text(
                        t.running
                            .of(fleet.done.unwrap_or(0) as f64, fleet.of.unwrap_or(0) as f64),
                    ),
                ),
            },
            FleetState::Waiting => {
                let cancel = fleet.cancel.clone().zip(self.on_cancel.clone());
                let anyway = fleet
                    .anyway
                    .clone()
                    .filter(|anyway| !anyway.is_empty())
                    .zip(self.on_anyway.clone());
                end.when_some(cancel, |end, (which, on_cancel)| {
                    end.element(
                        LinkButton::new(sub(&id, "cancel"), t.press.cancel)
                            .on_click(move |_, window, cx| on_cancel(&which, window, cx)),
                    )
                })
                .when_some(anyway, |end, (which, on_anyway)| {
                    end.element(
                        Button::new(sub(&id, "anyway"), t.press.anyway)
                            .size(ButtonSize::Small)
                            .description(t.anyway)
                            .on_click(move |_, window, cx| on_anyway(&which, window, cx)),
                    )
                })
            }
            _ => end.when_some(
                fleet
                    .press
                    .clone()
                    .filter(|_| !fleet.ids.is_empty())
                    .zip(self.on_update.clone()),
                |end, (press, on_update)| {
                    let ids = fleet.ids.clone();
                    end.element(
                        Button::new(sub(&id, "update"), press)
                            .variant(ButtonVariant::Signal)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| on_update(&ids, window, cx)),
                    )
                },
            ),
        });
        let by_hand = fleet.by_hand.then(|| {
            let fold = sub(&id, "by-hand");
            let words = match &fleet.one {
                None => t.by_hand.many.to_string(),
                Some(one) => t.by_hand.one(&one.name),
            };
            el(&STYLES, "byHand").styling(
                Disclosure::new(fold.clone())
                    .child(DisclosureTrigger::new(fold_trigger(
                        sub(&fold, "trigger"),
                        words.into(),
                    )))
                    .child(
                        Fold::new().bleed(false).child(
                            el(&STYLES, "byHandBody")
                                .child(line_to_run(&sub(&fold, "line"), WORKER_UPDATE_COMMAND))
                                .child(el(&STYLES, "addressHint").tag("span").text(t.by_hand.note)),
                        ),
                    ),
            )
        });
        el(&STYLES, "updateStrip")
            .tag("section")
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(fleet.title.clone()))
            .observed()
            .child(
                el(&STYLES, "update")
                    .attr("data-state", state.as_str())
                    .child(tile)
                    .child(text)
                    .child(end),
            )
            .when_some(by_hand, |strip, by_hand| strip.child(by_hand))
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{Role, Styled as _, TestAppContext, VisualTestContext, div, px};
    use serde_json::json;

    use super::*;
    use crate::{
        computers::worker_update::{
            UpdatingWorker, WORKER_UPDATE_COMMAND, WorkerTask, fleet_update,
        },
        harness::{app, click, frame, named, of_role, open, painted, press},
    };

    fn hermes(update: serde_json::Value, at_work: bool) -> UpdatingWorker {
        UpdatingWorker {
            id: "wrk_hermes".into(),
            name: "hermes-box".into(),
            tasks: at_work
                .then(|| WorkerTask {
                    title: "Repair token refresh".into(),
                })
                .into_iter()
                .collect(),
            update: Some(serde_json::from_value(update).expect("an update")),
        }
    }

    fn fleet(workers: &[UpdatingWorker]) -> FleetUpdate {
        fleet_update(workers).expect("an update")
    }

    fn offer() -> serde_json::Value {
        json!({ "state": "offer", "to": "0.3.0" })
    }
    fn after_task() -> serde_json::Value {
        json!({ "state": "afterTask", "to": "0.3.0" })
    }

    /// A call made, and the workers it named.
    type Call = (&'static str, Vec<String>);

    /// What the strip is given, and what it hears: the web tests' `rerender`.
    #[derive(Clone, Default)]
    struct Shown {
        fleet: Rc<RefCell<Option<FleetUpdate>>>,
        /// Which of its calls it is given: update, cancel, anyway.
        calls: Rc<RefCell<(bool, bool, bool)>>,
        heard: Rc<RefCell<Vec<Call>>>,
    }

    fn strip<'a>(app: &'a mut TestAppContext, shown: &Shown) -> &'a mut VisualTestContext {
        let shown = shown.clone();
        open(app, move |_, _| {
            let fleet = shown.fleet.borrow().clone().expect("a fleet");
            let (update, cancel, anyway) = *shown.calls.borrow();
            let mut strip = WorkerUpdateStrip::new("strip", fleet);
            if update {
                let heard = shown.heard.clone();
                strip = strip
                    .on_update(move |ids, _, _| heard.borrow_mut().push(("update", ids.to_vec())));
            }
            if cancel {
                let heard = shown.heard.clone();
                strip = strip.on_cancel(move |id, _, _| {
                    heard.borrow_mut().push(("cancel", vec![id.to_string()]))
                });
            }
            if anyway {
                let heard = shown.heard.clone();
                strip = strip
                    .on_anyway(move |ids, _, _| heard.borrow_mut().push(("anyway", ids.to_vec())));
            }
            div().w(px(640.)).child(strip).into_any_element()
        })
    }

    fn show(
        shown: &Shown,
        next: FleetUpdate,
        calls: (bool, bool, bool),
        cx: &mut VisualTestContext,
    ) {
        *shown.fleet.borrow_mut() = Some(next);
        *shown.calls.borrow_mut() = calls;
        cx.update(|window, _| window.refresh());
        frame(cx);
        frame(cx);
    }

    fn update_button(cx: &mut VisualTestContext, name: &str) -> bool {
        named(cx, Role::Button, name).is_some()
    }

    #[test]
    fn asks_the_workers_it_names_takes_back_one_waiting_and_folds_the_command_away() {
        let shown = Shown::default();
        *shown.fleet.borrow_mut() = Some(fleet(&[hermes(offer(), false)]));
        *shown.calls.borrow_mut() = (true, true, false);
        let mut app = app();
        let cx = strip(&mut app, &shown);
        press("Update", cx);
        show(
            &shown,
            fleet(&[hermes(after_task(), true)]),
            (true, true, false),
            cx,
        );
        press("Cancel", cx);
        assert_eq!(
            *shown.heard.borrow(),
            [
                ("update", vec!["wrk_hermes".to_string()]),
                ("cancel", vec!["wrk_hermes".to_string()])
            ]
        );
        let by_itself = json!({ "state": "byItself", "to": "0.3.0" });
        show(
            &shown,
            fleet(&[hermes(by_itself, false)]),
            (true, false, false),
            cx,
        );
        assert!(!update_button(cx, "Update"));
        let how = of_role(cx, Role::Button)
            .into_iter()
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|name| name.contains("Update it on hermes-box yourself"))
            })
            .expect("how to update it by hand");
        click(how.bounds.center(), cx);
        crate::harness::after(std::time::Duration::from_secs(1), cx);
        let said: String = painted(cx).split_whitespace().collect();
        let command: String = WORKER_UPDATE_COMMAND.split_whitespace().collect();
        assert!(said.contains(&command), "{said}");
        // Said, not pressed, where the window can't ask.
        show(
            &shown,
            fleet(&[hermes(offer(), false)]),
            (false, false, false),
            cx,
        );
        assert!(!update_button(cx, "Update"));
    }

    #[test]
    fn updates_a_worker_waiting_for_its_tasks_anyway_and_none_for_one_waiting_to_connect() {
        let shown = Shown::default();
        *shown.fleet.borrow_mut() = Some(fleet(&[hermes(after_task(), true)]));
        *shown.calls.borrow_mut() = (false, true, true);
        let mut app = app();
        let cx = strip(&mut app, &shown);
        let anyway = named(cx, Role::Button, "Update anyway").expect("Update anyway");
        assert_eq!(
            anyway.node.description(),
            Some("Stops the work running there now.")
        );
        press("Update anyway", cx);
        assert_eq!(
            *shown.heard.borrow(),
            [("anyway", vec!["wrk_hermes".to_string()])]
        );
        // Several at work, and one away: anyway updates those at work alone.
        let when_online = json!({ "state": "whenOnline", "to": "0.3.0" });
        let away = UpdatingWorker {
            id: "wrk_away".into(),
            name: "away-box".into(),
            ..hermes(when_online.clone(), false)
        };
        let mixed = fleet(&[hermes(after_task(), true), away]);
        assert_eq!(mixed.anyway, Some(vec!["wrk_hermes".to_string()]));
        show(
            &shown,
            fleet(&[hermes(when_online, false)]),
            (false, false, true),
            cx,
        );
        assert!(!update_button(cx, "Update anyway"));
        // One whose updater waits for its runs whatever it's told: no Update anyway, alone or beside one it moves.
        let waits = UpdatingWorker {
            id: "wrk_older".into(),
            name: "older-box".into(),
            ..hermes(
                json!({ "state": "afterTask", "to": "0.3.0", "anyway": false }),
                true,
            )
        };
        show(
            &shown,
            fleet(std::slice::from_ref(&waits)),
            (false, true, true),
            cx,
        );
        assert!(!update_button(cx, "Update anyway"));
        let both = fleet(&[hermes(after_task(), true), waits]);
        assert_eq!(both.anyway, Some(vec!["wrk_hermes".to_string()]));
    }
}
