//! `setup/Computers/WorkerUpdateStrip`: the workers' update as one strip flat on Computers' sheet, as a workspace's
//! update sits in its Settings: at the head of Workers for all of them, and over a worker opened out for that one. Its
//! press; waiting for a task or a connection, with Cancel, and for a task, Update anyway, which stops that work and
//! updates now; its steps under way, or how many are done of all; why it stopped, with Try again; done, a tick. Where
//! the window can't ask (an older worker, or one set up by hand) or the update failed, the command that runs it on the
//! worker, folded away under it.
//!
//! The strip's own `title` on its line (the whole line, where it is cut) isn't drawn: GPUI shows no tooltip of that kind.
//! `StepTrack`'s name is the kit's words, not the fleet's title the web gives it.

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
                _ => tile.element(Icon::new(tile_of(state)).size(16.)),
            });
        let text = el(&STYLES, "updateText")
            .tag("span")
            .child(
                el(&STYLES, "updateTitle")
                    .tag("span")
                    .text(fleet.title.clone()),
            )
            .when(!fleet.line.is_empty(), |text| {
                text.child(
                    el(&STYLES, "updateLine")
                        .tag("span")
                        .text(fleet.line.clone()),
                )
            });
        let end = el(&STYLES, "updateEnd").tag("span").map(|end| match state {
            FleetState::Running => match &fleet.step {
                Some(step) => {
                    let names = step.names.iter().map(String::as_str).collect::<Vec<_>>();
                    end.child(el(&STYLES, "updateTrack").styling(StepTrack::new(
                        sub(&id, "track"),
                        track_of(&names, step.at, step.at, false),
                    )))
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
