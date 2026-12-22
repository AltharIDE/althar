//! `thread/RateLimit`: an agent's account reached its usage limit, and the project says to ask (ADR-013). The work it
//! paused waits on you, so it is violet like every ask: whose limit and until when, the models free now to move the
//! work to, each with how it is reached, and waiting for the reset; or, where the agent didn't say when that is,
//! trying it again; and, for a review, going on without it. Where the work waits for the reset on its own (`held`),
//! the same choices are a way on, not an ask, and the card is in ink. Once answered it folds to one line; work that
//! waits on its own, kept waiting, can be opened again from there, since it still can be moved on.
//!
//! The card is the kit's `AskCard`, which is no element of the kit's CSS: in a thread it stands in a plain block
//! ([`IntoEl`]). A model in the menu's choices is drawn as its name, without its mark (the menu's items take words).

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::{IconName, vocabulary::LimitAnswer},
    primitives::{
        Align, AskAnswered, AskCard, AskFoot, AskNote, Button, ButtonVariant, Menu, MenuRadioGroup,
        MenuRadioItem, Model, ModelInfo, SplitButton,
    },
    theme::colour,
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled as _, Window, div, px,
};
use serde::Deserialize;

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/RateLimit/RateLimit.module.css");

/// A model the paused work could move to.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RateLimitOption {
    /// Which choice it is, where two share a model, as two accounts of one agent do. The model's id without one.
    pub id: Option<SharedString>,
    pub model: ModelInfo,
    /// How it is reached, or why it can't take the work: via Codex · work.
    pub note: SharedString,
    /// Can't take the work now: out of usage itself.
    pub busy: bool,
}

impl RateLimitOption {
    /// What names this choice.
    pub fn key(&self) -> SharedString {
        self.id.clone().unwrap_or_else(|| self.model.id.clone())
    }
}

/// Work the limit paused: the lead, a step, a sub-agent.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PausedWork {
    pub id: SharedString,
    pub label: SharedString,
    pub model: ModelInfo,
}

/// What you told the paused work to do.
#[derive(Clone, Debug, PartialEq)]
pub enum RateLimitResult {
    Moved { model: Box<ModelInfo> },
    Waiting,
    Again,
    Skipped,
}

impl RateLimitResult {
    pub fn kind(&self) -> LimitAnswer {
        match self {
            RateLimitResult::Moved { .. } => LimitAnswer::Moved,
            RateLimitResult::Waiting => LimitAnswer::Waiting,
            RateLimitResult::Again => LimitAnswer::Again,
            RateLimitResult::Skipped => LimitAnswer::Skipped,
        }
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnSwap = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Give = Rc<dyn Fn(RateLimitResult, &mut Window, &mut App)>;

/// A model as its menu names it: with how it is reached, which its drawn name keeps for its tooltip.
fn said_of(model: &ModelInfo) -> SharedString {
    match &model.via {
        None => model.name.clone(),
        Some(via) => format!("{}, {via}", model.name).into(),
    }
}

/// An agent's account reached its usage limit.
#[derive(IntoElement)]
pub struct RateLimit {
    id: ElementId,
    runtime: SharedString,
    resets: Option<SharedString>,
    step: Option<SharedString>,
    options: Vec<RateLimitOption>,
    affects: Vec<PausedWork>,
    on_swap: Option<OnSwap>,
    on_wait: Option<Then>,
    on_again: Option<Then>,
    on_skip: Option<Then>,
    held: bool,
    pick: Option<SharedString>,
    default_pick: Option<SharedString>,
    on_pick_change: Option<OnSwap>,
    result: Option<Option<RateLimitResult>>,
    default_result: Option<RateLimitResult>,
    what: Option<SharedString>,
}

impl RateLimit {
    /// Whose limit: the agent, with the account where it has several; and when it resets, in words, none where it
    /// didn't say.
    pub fn new(
        id: impl Into<ElementId>,
        runtime: impl Into<SharedString>,
        resets: Option<SharedString>,
    ) -> RateLimit {
        RateLimit {
            id: id.into(),
            runtime: runtime.into(),
            resets,
            step: None,
            options: Vec::new(),
            affects: Vec::new(),
            on_swap: None,
            on_wait: None,
            on_again: None,
            on_skip: None,
            held: false,
            pick: None,
            default_pick: None,
            on_pick_change: None,
            result: None,
            default_result: None,
            what: None,
        }
    }

    /// The step it paused, at the right of the head.
    pub fn step(mut self, step: impl Into<SharedString>) -> RateLimit {
        self.step = Some(step.into());
        self
    }

    pub fn options(mut self, options: Vec<RateLimitOption>) -> RateLimit {
        self.options = options;
        self
    }

    /// Everything the limit paused, where it is more than the step: the lead, steps, their sub-agents.
    pub fn affects(mut self, affects: Vec<PausedWork>) -> RateLimit {
        self.affects = affects;
        self
    }

    /// Move the paused work to a model, by its option's id. Without it there is no model to choose.
    pub fn on_swap(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> RateLimit {
        self.on_swap = Some(Rc::new(on));
        self
    }

    /// Keep the work's place until the reset. Offered only where the reset is known.
    pub fn on_wait(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RateLimit {
        self.on_wait = Some(Rc::new(on));
        self
    }

    /// Try the same agent again: for one that didn't say when it resets.
    pub fn on_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RateLimit {
        self.on_again = Some(Rc::new(on));
        self
    }

    /// Go on without the step: a review, skipped.
    pub fn on_skip(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RateLimit {
        self.on_skip = Some(Rc::new(on));
        self
    }

    /// The work waits for the reset by itself, as the project said or because nothing else was free: the models are
    /// a way on, not an ask, so the card is drawn in ink, not violet.
    pub fn held(mut self, held: bool) -> RateLimit {
        self.held = held;
        self
    }

    /// The option the button offers, by id, when the consumer holds it.
    pub fn pick(mut self, pick: impl Into<SharedString>) -> RateLimit {
        self.pick = Some(pick.into());
        self
    }

    /// The option offered first. By default, the first that is not busy.
    pub fn default_pick(mut self, pick: impl Into<SharedString>) -> RateLimit {
        self.default_pick = Some(pick.into());
        self
    }

    pub fn on_pick_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> RateLimit {
        self.on_pick_change = Some(Rc::new(on));
        self
    }

    /// The answer, when the consumer holds it: `None` for not yet answered.
    pub fn result(mut self, result: Option<RateLimitResult>) -> RateLimit {
        self.result = Some(result);
        self
    }

    /// Start already answered, when the component holds the answer: from history.
    pub fn default_result(mut self, result: Option<RateLimitResult>) -> RateLimit {
        self.default_result = result;
        self
    }

    /// What it says of the limit, where the consumer's words differ from the kit's.
    pub fn what(mut self, what: impl Into<SharedString>) -> RateLimit {
        self.what = Some(what.into());
        self
    }
}

impl IntoEl for RateLimit {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        El::new().element(self)
    }
}

/// Which free option the button offers: the one picked, or, where the consumer doesn't hold the pick, the first that
/// is free when the one picked has gone out. Its index among `free`.
pub fn picked(free: &[&RateLimitOption], pick: &str, held_by_consumer: bool) -> Option<usize> {
    free.iter()
        .position(|option| option.key() == pick)
        .or_else(|| (!held_by_consumer && !free.is_empty()).then_some(0))
}

/// How a way on's button looks: in signal where it is the one way offered first, plain beside another, and the
/// work that waits on its own offers every way as plain.
pub fn variant(earlier: bool, held: bool) -> ButtonVariant {
    match earlier || held {
        true => ButtonVariant::Default,
        false => ButtonVariant::Signal,
    }
}

/// A button's own size of type (`.button { font-size: 12.5px }`).
const BUTTON_TEXT: f32 = 12.5;

/// What a rate limit keeps: the option offered, how it was answered, and whether that was here.
struct Kept {
    pick: SharedString,
    result: Option<RateLimitResult>,
    answered_here: bool,
}

impl RenderOnce for RateLimit {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.thread.rate_limit;
        let theme = cx.theme().tokens;
        let id = self.id.clone();
        let free: Vec<&RateLimitOption> = self.options.iter().filter(|o| !o.busy).collect();
        let first = self
            .default_pick
            .clone()
            .or_else(|| free.first().map(|o| o.key()))
            .unwrap_or_default();
        let default_result = self.default_result.clone();
        let kept = window.use_keyed_state((id.clone(), "rate-limit"), cx, move |_, _| Kept {
            pick: first,
            result: default_result,
            answered_here: false,
        });
        let pick = self
            .pick
            .clone()
            .unwrap_or_else(|| kept.read(cx).pick.clone());
        let controlled = self.result.is_some();
        let result = match &self.result {
            Some(result) => result.clone(),
            None => kept.read(cx).result.clone(),
        };
        let at = picked(&free, &pick, self.pick.is_some());
        let picked = at.map(|at| free[at].clone());
        let several = self.affects.len() > 1;
        let resets = self.resets.clone();

        if let Some(result) = result {
            let line = |said: SharedString| {
                AskAnswered::new(id.clone(), said).focus_on_mount(kept.read(cx).answered_here)
            };
            let note =
                |note: Option<&'static str>| note.map(|note| AskNote::new(format!("· {note}")));
            return match result {
                RateLimitResult::Moved { model } => {
                    let line = line(t.moved(&model.short).into());
                    match note(t.moved_note) {
                        Some(note) => line.child(note).into_any_element(),
                        None => line.into_any_element(),
                    }
                }
                RateLimitResult::Waiting => {
                    let mut line = line(t.waiting(resets.as_deref().unwrap_or("")).into());
                    if self.held {
                        let kept = kept.clone();
                        line = line.undo(t.reopen).on_undo(move |window, cx| {
                            kept.update(cx, |kept, _| {
                                kept.answered_here = false;
                                if !controlled {
                                    kept.result = None;
                                }
                            });
                            window.refresh();
                        });
                    }
                    match note(t.waiting_note) {
                        Some(note) => line.child(note).into_any_element(),
                        None => line.into_any_element(),
                    }
                }
                RateLimitResult::Again => {
                    line(t.trying_again(&self.runtime).into()).into_any_element()
                }
                RateLimitResult::Skipped => {
                    let line = line(t.skipped.into());
                    match note(t.skipped_note) {
                        Some(note) => line.child(note).into_any_element(),
                        None => line.into_any_element(),
                    }
                }
            };
        }

        let give: Give = {
            let kept = kept.clone();
            Rc::new(move |result, window, cx| {
                kept.update(cx, |kept, _| {
                    kept.answered_here = true;
                    if !controlled {
                        kept.result = Some(result);
                    }
                });
                window.refresh();
            })
        };
        let moving = self.on_swap.is_some() && picked.is_some();
        let waiting = self.on_wait.is_some() && resets.is_some();
        let held = self.held;
        let what = match self.what {
            Some(what) => what,
            None => t.what(&self.runtime, resets.as_deref()).into(),
        };
        let mut card = AskCard::new(id.clone(), IconName::Clock, t.kicker)
            .who(self.step.unwrap_or_default())
            .what(what)
            .quiet(held);

        if !self.affects.is_empty() {
            let count = self.affects.len();
            // Each paused piece of work, as the words and the model among them, in the line the sentence is.
            let mut items: Vec<Result<String, ModelInfo>> = Vec::new();
            for (at, work) in self.affects.iter().enumerate() {
                let before = match at {
                    0 => String::new(),
                    at => t.separator(at as f64, count as f64),
                };
                items.push(Ok(format!("{before}{} (", work.label)));
                items.push(Err(work.model.clone()));
                items.push(Ok(")".to_owned()));
            }
            let mut meta = el(&STYLES, "meta").tag("p");
            for part in t.paused(items) {
                meta =
                    match part {
                        Part::Words(words) => meta.text(words.to_string()),
                        Part::Item(items) => items.into_iter().enumerate().fold(
                            meta,
                            |meta, (at, item)| match item {
                                Ok(words) => meta.text(words),
                                Err(model) => meta.inline(
                                    Model::new(
                                        (id.clone(), SharedString::from(format!("paused-{at}"))),
                                        model,
                                    )
                                    .short(true),
                                ),
                            },
                        ),
                    };
            }
            card = card.child(meta);
        }
        if self.on_swap.is_some() && picked.is_none() {
            card = card.child(el(&STYLES, "meta").tag("p").text(t.none_free));
        }
        let mut buttons: Vec<AnyElement> = Vec::new();
        if let (Some(on_swap), Some(picked)) = (self.on_swap.clone(), picked.clone()) {
            let mut label = String::new();
            let mut model = None;
            for part in t.continue_with(picked.model.clone()) {
                match part {
                    Part::Words(words) => label.push_str(&words),
                    Part::Item(model_of) => model = Some(model_of),
                }
            }
            let mut split = SplitButton::new((id.clone(), "swap"), label.clone(), t.choose)
                .variant(variant(false, held));
            if let Some(model) = model {
                // `.picked { font-size: inherit; color: inherit }`: on the button's fill, the model reads as the
                // button's own words. What a part is drawn inside a button of the kit doesn't inherit by the
                // engine, so its size and ink are the button's, said here.
                let ink = if held { theme.t_1 } else { theme.on_signal };
                split = split
                    .name(format!("{} {}", label.trim_end(), model.short))
                    .inline(
                        el(&STYLES, "picked")
                            .style("display", "inline-flex")
                            .styling(
                                Model::new((id.clone(), "picked"), model)
                                    .short(true)
                                    .text_size(px(BUTTON_TEXT))
                                    .text_color(colour(ink)),
                            ),
                    );
            }
            let (options, current, kept_pick, on_pick, menu_id) = (
                self.options.clone(),
                picked.key(),
                kept.clone(),
                self.on_pick_change.clone(),
                (id.clone(), "menu"),
            );
            let give = give.clone();
            let model_moved = picked.model.clone();
            let key = picked.key();
            split = split
                .on_click(move |_, window, cx| {
                    on_swap(key.clone(), window, cx);
                    give(
                        RateLimitResult::Moved {
                            model: Box::new(model_moved.clone()),
                        },
                        window,
                        cx,
                    );
                })
                .menu(move |chevron| {
                    let heading = t.menu(several);
                    let mut group = MenuRadioGroup::new(heading.clone(), current).on_change(
                        move |value, window, cx| {
                            kept_pick.update(cx, |kept, _| kept.pick = value.clone());
                            if let Some(on) = &on_pick {
                                on(value, window, cx);
                            }
                            window.refresh();
                        },
                    );
                    for option in options {
                        group = group.child(
                            MenuRadioItem::new(option.key(), said_of(&option.model))
                                .content(Model::new(
                                    (ElementId::from(menu_id.clone()), option.key()),
                                    option.model.clone(),
                                ))
                                .description(option.note.clone())
                                .disabled(option.busy),
                        );
                    }
                    let mut menu = Menu::new(menu_id, chevron, heading)
                        .align(Align::Start)
                        .width(320.);
                    if let Some(note) = t.note(several) {
                        menu = menu.note(note);
                    }
                    menu.child(group).into_any_element()
                });
            buttons.push(split.into_any_element());
        }
        if let (Some(on_wait), Some(resets)) = (self.on_wait.clone(), resets.as_deref()) {
            let give = give.clone();
            buttons.push(
                Button::new((id.clone(), "wait"), t.wait(resets))
                    .variant(variant(moving, held))
                    .on_click(move |_, window, cx| {
                        on_wait(window, cx);
                        give(RateLimitResult::Waiting, window, cx);
                    })
                    .into_any_element(),
            );
        }
        if let Some(on_again) = self.on_again.clone() {
            let give = give.clone();
            buttons.push(
                Button::new((id.clone(), "again"), t.again(&self.runtime))
                    .variant(variant(moving || waiting, held))
                    .on_click(move |_, window, cx| {
                        on_again(window, cx);
                        give(RateLimitResult::Again, window, cx);
                    })
                    .into_any_element(),
            );
        }
        if let Some(on_skip) = self.on_skip.clone() {
            let give = give.clone();
            buttons.push(
                Button::new((id.clone(), "skip"), t.skip)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| {
                        on_skip(window, cx);
                        give(RateLimitResult::Skipped, window, cx);
                    })
                    .into_any_element(),
            );
        }
        if !buttons.is_empty() {
            card = card.child(AskFoot::new().children(buttons));
        }
        div().child(card).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(id: &str, busy: bool) -> RateLimitOption {
        RateLimitOption {
            model: ModelInfo {
                id: id.into(),
                ..ModelInfo::default()
            },
            busy,
            ..RateLimitOption::default()
        }
    }

    #[test]
    fn offers_the_next_free_model_when_the_one_it_offered_goes_out() {
        let options = [option("codex", false), option("gemini", false)];
        let free: Vec<&RateLimitOption> = options.iter().filter(|o| !o.busy).collect();
        assert_eq!(picked(&free, "codex", false), Some(0));

        let options = [option("codex", true), option("gemini", false)];
        let free: Vec<&RateLimitOption> = options.iter().filter(|o| !o.busy).collect();
        // `codex` was offered, and is out now: the first that is free is.
        assert_eq!(picked(&free, "codex", false), Some(0));
        assert_eq!(free[0].key(), "gemini");
        // A pick the consumer holds stays theirs: nothing is offered in its place.
        assert_eq!(picked(&free, "codex", true), None);
    }

    #[test]
    fn work_that_waits_on_its_own_offers_every_way_plain() {
        assert_eq!(variant(false, false), ButtonVariant::Signal);
        assert_eq!(variant(true, false), ButtonVariant::Default);
        assert_eq!(variant(false, true), ButtonVariant::Default);
    }

    #[test]
    fn two_accounts_of_one_model_are_two_choices() {
        let one = RateLimitOption {
            id: Some("codex:work".into()),
            ..option("codex", false)
        };
        let two = RateLimitOption {
            id: Some("codex:personal".into()),
            ..option("codex", false)
        };
        assert_ne!(one.key(), two.key());
        assert_eq!(option("codex", false).key(), "codex");
    }
}

#[cfg(test)]
mod window_tests {
    //! The cases of the web's `RateLimit.test.tsx`, all four.

    use althar_kit::primitives::ModelInfo;
    use gpui_kit::{IntoElement as _, Role};

    use super::{RateLimit, RateLimitOption};
    use crate::flow_test::{Count, app, named, names, open, press, says};

    fn option(id: &str, name: &str, note: &str, busy: bool) -> RateLimitOption {
        RateLimitOption {
            model: ModelInfo {
                id: id.to_owned().into(),
                name: name.to_owned().into(),
                short: name.to_owned().into(),
                ..Default::default()
            },
            note: note.to_owned().into(),
            busy,
            ..Default::default()
        }
    }

    fn options(codex_busy: bool) -> Vec<RateLimitOption> {
        vec![
            option("codex", "Codex", "via Codex", codex_busy),
            option("gemini", "Gemini 3 Pro", "via Gemini CLI", false),
        ]
    }

    /// The buttons named as `^Continue with .*{model}`.
    fn continuing(model: &str, cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        names(Role::Button, cx)
            .into_iter()
            .filter(|name| name.starts_with("Continue with ") && name.contains(model))
            .collect()
    }

    #[test]
    fn it_offers_the_next_free_model_when_the_one_it_offered_goes_out() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            RateLimit::new("limit", "Claude Code", Some("14:00".into()))
                .options(options(false))
                .on_swap(|_, _, _| {})
                .into_any_element()
        });
        assert_eq!(continuing("Codex", cx).len(), 1);

        let mut app = crate::flow_test::app();
        let cx = open(&mut app, |_, _| {
            RateLimit::new("limit", "Claude Code", Some("14:00".into()))
                .options(options(true))
                .on_swap(|_, _, _| {})
                .into_any_element()
        });
        assert_eq!(continuing("Gemini", cx).len(), 1);
        assert!(!says("No other model is free now.", cx));
    }

    #[test]
    fn it_draws_work_that_waits_on_its_own_in_ink_with_every_way_on_and_goes_on_without_a_review_as_asked()
     {
        let mut app = app();
        let skip = Count::default();
        let cx = open(&mut app, {
            let skip = skip.clone();
            move |_, _| {
                let skip = skip.clone();
                RateLimit::new("limit", "Claude Code", Some("14:00".into()))
                    .step("Review")
                    .held(true)
                    .options(options(false))
                    .on_swap(|_, _, _| {})
                    .on_wait(|_, _| {})
                    .on_skip(move |_, _| skip.bump())
                    .into_any_element()
            }
        });
        assert_eq!(continuing("Codex", cx).len(), 1);
        assert!(named(Role::Button, "Wait until 14:00", cx).is_some());
        press(Role::Button, "Skip the review", cx);
        assert_eq!(skip.get(), 1);
        assert!(says("Skipped the review", cx));
    }

    #[test]
    fn it_opens_work_that_waits_on_its_own_again_kept_waiting_so_it_can_still_be_moved_on() {
        let mut app = app();
        let swap = Count::default();
        let cx = open(&mut app, {
            let swap = swap.clone();
            move |_, _| {
                let swap = swap.clone();
                RateLimit::new("limit", "Claude Code", Some("14:00".into()))
                    .held(true)
                    .options(options(false))
                    .on_swap(move |_, _, _| swap.bump())
                    .on_wait(|_, _| {})
                    .into_any_element()
            }
        });
        press(Role::Button, "Wait until 14:00", cx);
        assert!(says("Waiting until 14:00", cx));
        press(Role::Button, "Pick another model", cx);
        let name = names(Role::Button, cx)
            .into_iter()
            .find(|name| name.starts_with("Continue with"))
            .expect("the swap again");
        press(Role::Button, &name, cx);
        assert_eq!(swap.get(), 1);
    }

    #[test]
    fn it_keeps_an_ask_answered_with_wait_folded() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            RateLimit::new("limit", "Claude Code", Some("14:00".into()))
                .options(options(false))
                .on_swap(|_, _, _| {})
                .on_wait(|_, _| {})
                .into_any_element()
        });
        press(Role::Button, "Wait until 14:00", cx);
        assert!(named(Role::Button, "Pick another model", cx).is_none());
    }
}
