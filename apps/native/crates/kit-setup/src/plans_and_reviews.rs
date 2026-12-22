//! `setup/PlansAndReviews`: how plans start and what review does, as rows of the Settings tab: how long a plan waits
//! before it starts on its own, and what a task does when the check of its fixes reopens a finding. Each is a choice
//! from a few, kept at once; a row that isn't at today's value says so, and goes back to it in one click.

use std::rc::Rc;

use althar_kit::{
    foundations::{Icon, IconName},
    primitives::{LinkButton, Select, SelectOption},
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};
use serde::{Deserialize, Serialize};

use crate::{
    preferences::{SettingList, SettingRow},
    said::{Bit, Said},
};

/// What a task does when its rounds run out with fixes no review has seen: goes on once every finding is settled, or
/// asks the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RoundsOut {
    Settled,
    Ask,
}

impl RoundsOut {
    pub fn name(self) -> &'static str {
        match self {
            RoundsOut::Settled => "settled",
            RoundsOut::Ask => "ask",
        }
    }

    fn all() -> [RoundsOut; 2] {
        [RoundsOut::Settled, RoundsOut::Ask]
    }
}

/// What the rows hold. `countdown` is seconds a proposed plan waits (0, 10, 25 or 60); `rounds` is kept with the
/// setting and read by nothing now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlansAndReviewsValue {
    pub countdown: u32,
    pub rounds: u32,
    pub rounds_out: RoundsOut,
}

impl Default for PlansAndReviewsValue {
    /// Today's values, which a row goes back to.
    fn default() -> PlansAndReviewsValue {
        PlansAndReviewsValue {
            countdown: 25,
            rounds: 3,
            rounds_out: RoundsOut::Settled,
        }
    }
}

/// What changed; the rest stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlansAndReviewsChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub countdown: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounds_out: Option<RoundsOut>,
}

const COUNTDOWNS: [u32; 4] = [0, 10, 25, 60];

type Change = Rc<dyn Fn(PlansAndReviewsChange, &mut Window, &mut App)>;

/// The choices for how plans start, how long review goes on and what happens when it runs out.
#[derive(IntoElement)]
pub struct PlansAndReviews {
    id: ElementId,
    value: PlansAndReviewsValue,
    on_change: Option<Change>,
}

impl PlansAndReviews {
    pub fn new(id: impl Into<ElementId>, value: PlansAndReviewsValue) -> PlansAndReviews {
        PlansAndReviews {
            id: id.into(),
            value,
            on_change: None,
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(PlansAndReviewsChange, &mut Window, &mut App) + 'static,
    ) -> PlansAndReviews {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for PlansAndReviews {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.plans_and_reviews;
        let today = PlansAndReviewsValue::default();
        let (id, value, on_change) = (self.id, self.value, self.on_change);

        let countdown = {
            let (id, on_change) = (id.clone(), on_change.clone());
            let back = on_change.clone();
            let note = reset_note(
                (id.clone(), "countdown-reset"),
                t.countdown.note(f64::from(value.countdown)),
                (value.countdown != today.countdown)
                    .then(|| t.reset(&t.countdown.label(f64::from(today.countdown)))),
                move |window, cx| {
                    if let Some(back) = &back {
                        back(
                            PlansAndReviewsChange {
                                countdown: Some(today.countdown),
                                ..Default::default()
                            },
                            window,
                            cx,
                        )
                    }
                },
            );
            let options = COUNTDOWNS
                .iter()
                .map(|seconds| SelectOption {
                    value: seconds.to_string().into(),
                    label: t.countdown.label(f64::from(*seconds)).into(),
                    disabled: false,
                })
                .collect();
            SettingRow::new(
                (id.clone(), "countdown"),
                t.countdown.title,
                move |_, _, _| {
                    let mut select = Select::new(
                        (id.clone(), "countdown-select"),
                        options,
                        Some(value.countdown.to_string().into()),
                    )
                    .label(t.countdown.title)
                    .width(150.);
                    if let Some(on_change) = on_change {
                        select = select.on_change(move |next, window, cx| {
                            if let Ok(seconds) = next.parse() {
                                on_change(
                                    PlansAndReviewsChange {
                                        countdown: Some(seconds),
                                        ..Default::default()
                                    },
                                    window,
                                    cx,
                                )
                            }
                        });
                    }
                    select.into_any_element()
                },
            )
            .glyph(Icon::new(IconName::Clock).size(15.))
            .note(note)
        };

        let rounds_out = {
            let (id, on_change) = (id.clone(), on_change.clone());
            let back = on_change.clone();
            let note = reset_note(
                (id.clone(), "rounds-out-reset"),
                t.rounds_out.note(value.rounds_out.name()),
                (value.rounds_out != today.rounds_out)
                    .then(|| t.reset(&t.rounds_out.label(today.rounds_out.name()))),
                move |window, cx| {
                    if let Some(back) = &back {
                        back(
                            PlansAndReviewsChange {
                                rounds_out: Some(today.rounds_out),
                                ..Default::default()
                            },
                            window,
                            cx,
                        )
                    }
                },
            );
            let options = RoundsOut::all()
                .iter()
                .map(|choice| SelectOption {
                    value: choice.name().into(),
                    label: t.rounds_out.label(choice.name()).into(),
                    disabled: false,
                })
                .collect();
            SettingRow::new(
                (id.clone(), "rounds-out"),
                t.rounds_out.title,
                move |_, _, _| {
                    let mut select = Select::new(
                        (id.clone(), "rounds-out-select"),
                        options,
                        Some(value.rounds_out.name().into()),
                    )
                    .label(t.rounds_out.title)
                    .width(280.);
                    if let Some(on_change) = on_change {
                        select = select.on_change(move |next, window, cx| {
                            let choice = RoundsOut::all()
                                .into_iter()
                                .find(|choice| choice.name() == next.as_ref());
                            if let Some(choice) = choice {
                                on_change(
                                    PlansAndReviewsChange {
                                        rounds_out: Some(choice),
                                        ..Default::default()
                                    },
                                    window,
                                    cx,
                                )
                            }
                        });
                    }
                    select.into_any_element()
                },
            )
            .glyph(Icon::new(IconName::Hold).size(15.))
            .note(note)
        };

        SettingList::new().rows(countdown).rows(rounds_out)
    }
}

/// A row's line: its note, and, away from today's value, the way back to it.
fn reset_note(
    id: (ElementId, &'static str),
    note: String,
    reset: Option<String>,
    back: impl Fn(&mut Window, &mut App) + 'static,
) -> Said {
    match reset {
        // A line of its own, as the web's: never cut for an ⓘ.
        None => Said::Line(vec![Bit::Words(note.into())]),
        Some(label) => Said::Line(vec![
            Bit::Words(format!("{note} ").into()),
            Bit::Inline(
                LinkButton::new(id, SharedString::from(label))
                    .on_click(move |_, window, cx| back(window, cx))
                    .into_any_element(),
            ),
        ]),
    }
}

/// The settings' own words (`plansAndReviewsText`), for a consumer that writes one of them out itself.
pub fn plans_and_reviews_text() -> althar_words::types::PlansAndReviewsText {
    words().kit.setup.plans_and_reviews
}
