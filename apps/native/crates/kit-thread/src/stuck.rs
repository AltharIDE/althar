//! `thread/Stuck`: a step that couldn't finish, and what the person can do about it: tell the lead what to do
//! instead, hand it to another agent, run it again, or give it up. Answered, it folds to a line saying which.
//!
//! The card is the kit's `AskCard`, which is no element of the kit's CSS: in a thread it stands in a plain block
//! ([`IntoEl`]), which the thread spaces as any part with no rhythm of its own.

use std::rc::Rc;

use althar_kit::half_written::half_written;
use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    dom::refocus,
    foundations::{Icon, IconName, vocabulary::StuckAnswer},
    primitives::{
        AskAnswered, AskCard, AskFoot, AskNote, Button, ButtonVariant, HeadingLevel, LinkButton,
        Menu, MenuItem, MenuSeparator, Model, ModelInfo, NoteForm, NoteFormText,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{part::IntoEl, terminal::Terminal};

static STYLES: Module = Module::new("thread/Stuck/Stuck.module.css");

/// One thing the agent tried, and how it went.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct StuckAttempt {
    pub id: SharedString,
    pub what: SharedString,
    pub result: SharedString,
}

/// What the failing command printed.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct StuckOutput {
    pub command: Option<SharedString>,
    pub lines: Vec<String>,
    pub exit: Option<f64>,
}

/// One of the ways out a stuck step offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StuckWay {
    Tell,
    Retry,
    Again,
    Abandon,
}

/// How the person answered.
#[derive(Clone, Debug, PartialEq)]
pub enum StuckResult {
    Told { note: SharedString },
    Retried { agent: ModelInfo },
    Again,
    Abandoned,
}

impl StuckResult {
    pub fn kind(&self) -> StuckAnswer {
        match self {
            StuckResult::Told { .. } => StuckAnswer::Told,
            StuckResult::Retried { .. } => StuckAnswer::Retried,
            StuckResult::Again => StuckAnswer::Again,
            StuckResult::Abandoned => StuckAnswer::Abandoned,
        }
    }
}

/// How a step handed to an agent says so, by the agent's short name.
#[derive(Clone, Copy, Debug)]
pub struct Retried(pub fn(&str) -> String);

/// The words a stuck step says, where the consumer's differ from the kit's.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StuckWords {
    pub kicker: Option<SharedString>,
    pub tell_placeholder: Option<SharedString>,
    pub send: Option<SharedString>,
    pub again: Option<SharedString>,
    pub retry: Option<SharedString>,
    pub retry_label: Option<SharedString>,
    pub abandon: Option<SharedString>,
    pub trying_again: Option<SharedString>,
    pub tell: Option<SharedString>,
    pub abandoned: Option<SharedString>,
    pub told: Option<SharedString>,
    /// Handed to an agent, by its short name.
    #[serde(skip)]
    pub retried: Option<Retried>,
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnTell = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type OnUndo = Rc<dyn Fn(&StuckResult, &mut Window, &mut App)>;
type OnBrowse = Rc<dyn Fn(HandTo, &mut Window, &mut App)>;
type Give = Rc<dyn Fn(StuckResult, &mut Window, &mut App)>;
type Fill = Box<dyn FnOnce(El) -> El>;
type HandTo = Rc<dyn Fn(ModelInfo, &mut Window, &mut App)>;

/// Handing the step to another agent: the models offered, and what takes the one picked.
#[derive(Clone)]
pub struct StuckHandOn {
    pub models: Vec<ModelInfo>,
    pub on_hand_on: HandTo,
    /// Opens every model, given what hands the step to the one picked there.
    pub on_browse: Option<OnBrowse>,
    pub count: Option<f64>,
}

/// A step that couldn't finish.
#[derive(IntoElement)]
pub struct Stuck {
    id: ElementId,
    step: SharedString,
    what: AnyElement,
    said: Option<SharedString>,
    tried: Vec<StuckAttempt>,
    tries: Option<f64>,
    read: Option<(ModelInfo, Fill)>,
    output: Option<StuckOutput>,
    hand_on: Option<StuckHandOn>,
    on_tell: Option<OnTell>,
    unsent: Option<SharedString>,
    memory: Option<SharedString>,
    on_again: Option<Then>,
    primary: Option<StuckWay>,
    fix: Option<(SharedString, Then)>,
    on_abandon: Option<Then>,
    on_report: Option<Then>,
    on_undo: Option<OnUndo>,
    result: Option<Option<StuckResult>>,
    default_result: Option<StuckResult>,
    heading_level: HeadingLevel,
    text: StuckWords,
}

impl Stuck {
    /// The step that stopped, and what stopped it, in a line.
    pub fn new(
        id: impl Into<ElementId>,
        step: impl Into<SharedString>,
        what: impl IntoElement,
    ) -> Stuck {
        Stuck {
            id: id.into(),
            step: step.into(),
            what: what.into_any_element(),
            said: None,
            tried: Vec::new(),
            tries: None,
            read: None,
            output: None,
            hand_on: None,
            on_tell: None,
            unsent: None,
            memory: None,
            on_again: None,
            primary: None,
            fix: None,
            on_abandon: None,
            on_report: None,
            on_undo: None,
            result: None,
            default_result: None,
            heading_level: HeadingLevel::H4,
            text: StuckWords::default(),
        }
    }

    /// What the agent said as it stopped, in its own words.
    pub fn said(mut self, said: impl Into<SharedString>) -> Stuck {
        self.said = Some(said.into());
        self
    }

    pub fn tried(mut self, tried: Vec<StuckAttempt>) -> Stuck {
        self.tried = tried;
        self
    }

    /// How many times it tried, where that is more than the attempts listed.
    pub fn tries(mut self, tries: f64) -> Stuck {
        self.tries = Some(tries);
        self
    }

    /// Another agent's read of what went wrong: who read it, and the paragraph to fill with what it says, after
    /// its name.
    pub fn read(mut self, by: ModelInfo, says: impl FnOnce(El) -> El + 'static) -> Stuck {
        self.read = Some((by, Box::new(says)));
        self
    }

    pub fn output(mut self, output: StuckOutput) -> Stuck {
        self.output = Some(output);
        self
    }

    pub fn hand_on(mut self, hand_on: StuckHandOn) -> Stuck {
        self.hand_on = Some(hand_on);
        self
    }

    pub fn on_tell(mut self, on: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Stuck {
        self.on_tell = Some(Rc::new(on));
        self
    }

    /// What the person told the agent, where it didn't go through: there again, to be sent.
    pub fn unsent(mut self, note: Option<SharedString>) -> Stuck {
        self.unsent = note;
        self
    }

    /// What is half written in it is kept under this name while it isn't drawn, its own among every card's.
    pub fn memory(mut self, memory: impl Into<SharedString>) -> Stuck {
        self.memory = Some(memory.into());
        self
    }

    pub fn on_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Stuck {
        self.on_again = Some(Rc::new(on));
        self
    }

    /// The way out offered first, in signal, where it is offered.
    pub fn primary(mut self, primary: StuckWay) -> Stuck {
        self.primary = Some(primary);
        self
    }

    /// A fix the host can make itself, offered before the rest.
    pub fn fix(
        mut self,
        label: impl Into<SharedString>,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Stuck {
        self.fix = Some((label.into(), Rc::new(on)));
        self
    }

    pub fn on_abandon(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Stuck {
        self.on_abandon = Some(Rc::new(on));
        self
    }

    pub fn on_report(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Stuck {
        self.on_report = Some(Rc::new(on));
        self
    }

    pub fn on_undo(mut self, on: impl Fn(&StuckResult, &mut Window, &mut App) + 'static) -> Stuck {
        self.on_undo = Some(Rc::new(on));
        self
    }

    /// How it was answered, said from outside: `None` for not yet.
    pub fn result(mut self, result: Option<StuckResult>) -> Stuck {
        self.result = Some(result);
        self
    }

    pub fn default_result(mut self, result: Option<StuckResult>) -> Stuck {
        self.default_result = result;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> Stuck {
        self.heading_level = level;
        self
    }

    pub fn text(mut self, text: StuckWords) -> Stuck {
        self.text = text;
        self
    }
}

impl IntoEl for Stuck {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        El::new().element(self)
    }
}

/// What a stuck step keeps: how it was answered, where nothing outside says; whether the note is being written; and
/// whether it was answered here, so its line takes focus as it lands.
struct Kept {
    result: Option<StuckResult>,
    telling: bool,
    answered_here: bool,
}

/// Which way out is offered first: the one asked for where it is offered, else the first of tell, retry and again.
fn chosen(primary: Option<StuckWay>, offered: impl Fn(StuckWay) -> bool) -> Option<StuckWay> {
    primary.filter(|way| offered(*way)).or_else(|| {
        [StuckWay::Tell, StuckWay::Retry, StuckWay::Again]
            .into_iter()
            .find(|way| offered(*way))
    })
}

/// How a way's button looks: the chosen one in signal unless a fix is, giving up quiet, the rest plain.
fn variant(way: StuckWay, chosen: Option<StuckWay>, fix: bool) -> ButtonVariant {
    if Some(way) != chosen {
        return match way {
            StuckWay::Abandon => ButtonVariant::Quiet,
            _ => ButtonVariant::Default,
        };
    }
    match fix {
        true => ButtonVariant::Default,
        false => ButtonVariant::Signal,
    }
}

/// A section's label: a heading at the level the consumer's outline gives it, in `.label`'s small capitals, named as
/// it is drawn, as a browser names a heading by its text after `text-transform`.
fn label(id: impl Into<ElementId>, level: HeadingLevel, words: &'static str) -> El {
    el(&STYLES, "label")
        .tag("h4")
        .on(div()
            .id(id)
            .role(Role::Heading)
            .aria_level(level.rank())
            .aria_label(words.to_uppercase()))
        .observed()
        .text(words)
}

impl RenderOnce for Stuck {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kit = words().kit.thread.stuck;
        let id = self.id.clone();
        let default_result = self.default_result.clone();
        let half = half_written::<SharedString>(self.memory.as_ref());
        let telling = self.unsent.is_some() || half.is_some();
        let kept = window.use_keyed_state((id.clone(), "stuck"), cx, move |_, _| Kept {
            result: default_result,
            telling,
            answered_here: false,
        });
        let controlled = self.result.is_some();
        let result = match &self.result {
            Some(result) => result.clone(),
            None => kept.read(cx).result.clone(),
        };
        let text = &self.text;
        let say = |own: &Option<SharedString>, kit: &'static str| -> SharedString {
            own.clone().unwrap_or(kit.into())
        };

        if let Some(result) = result {
            let said: SharedString = match &result {
                StuckResult::Told { .. } => say(&text.told, kit.told),
                StuckResult::Retried { agent } => match text.retried {
                    Some(Retried(own)) => own(&agent.short).into(),
                    None => kit.retried(&agent.short).into(),
                },
                StuckResult::Again => say(&text.trying_again, kit.trying_again),
                StuckResult::Abandoned => say(&text.abandoned, kit.abandoned),
            };
            let note: Option<SharedString> = match &result {
                StuckResult::Told { note } => Some(format!("· {note}").into()),
                StuckResult::Retried { .. } => {
                    kit.retried_note.map(|note| format!("· {note}").into())
                }
                StuckResult::Again => None,
                StuckResult::Abandoned => kit.abandoned_note.map(|note| format!("· {note}").into()),
            };
            let mut line = AskAnswered::new(id, said)
                .denied(matches!(result, StuckResult::Abandoned))
                .undo(kit.undo)
                .focus_on_mount(kept.read(cx).answered_here);
            if let Some(on_undo) = self.on_undo {
                line = line.on_undo(move |window, cx| {
                    kept.update(cx, |kept, _| {
                        kept.answered_here = false;
                        if !controlled {
                            kept.result = None;
                        }
                    });
                    on_undo(&result, window, cx);
                    window.refresh();
                });
            }
            return match note {
                Some(note) => line.child(AskNote::new(note)).into_any_element(),
                None => line.into_any_element(),
            };
        }

        let give: Give = {
            let kept = kept.clone();
            Rc::new(move |result, window, cx| {
                kept.update(cx, |kept, _| {
                    kept.answered_here = true;
                    kept.telling = false;
                    if !controlled {
                        kept.result = Some(result);
                    }
                });
                window.refresh();
            })
        };
        let retrying = self.hand_on.is_some();
        let (tells, agains, abandons) = (
            self.on_tell.is_some(),
            self.on_again.is_some(),
            self.on_abandon.is_some(),
        );
        let offered = |way: StuckWay| match way {
            StuckWay::Tell => tells,
            StuckWay::Retry => retrying,
            StuckWay::Again => agains,
            StuckWay::Abandon => abandons,
        };
        let first = chosen(self.primary, offered);
        let has_fix = self.fix.is_some();

        let mut ways: Vec<(StuckWay, AnyElement)> = Vec::new();
        if tells {
            let telling = kept.read(cx).telling;
            let tell = focus_handle(&(id.clone(), "tell").into(), window, cx);
            refocus((id.clone(), "refocus"), telling, &tell, window, cx);
            let kept = kept.clone();
            ways.push((
                StuckWay::Tell,
                Button::new((id.clone(), "tell"), say(&text.tell, kit.tell))
                    .variant(variant(StuckWay::Tell, first, has_fix))
                    .track_focus(&tell)
                    .on_click(move |_, window, cx| {
                        kept.update(cx, |kept, _| kept.telling = true);
                        window.refresh();
                    })
                    .into_any_element(),
            ));
        }
        if let Some(hand_on) = self.hand_on.clone() {
            let hand_to: HandTo = {
                let (give, on_hand_on) = (give.clone(), hand_on.on_hand_on.clone());
                Rc::new(move |model: ModelInfo, window, cx| {
                    on_hand_on(model.clone(), window, cx);
                    give(StuckResult::Retried { agent: model }, window, cx);
                })
            };
            let mut menu = Menu::new(
                (id.clone(), "retry"),
                Button::new((id.clone(), "retry-button"), say(&text.retry, kit.retry))
                    .variant(variant(StuckWay::Retry, first, has_fix))
                    .icon(IconName::Agents),
                say(&text.retry_label, kit.retry_label),
            )
            .width(300.);
            let some = !hand_on.models.is_empty();
            for model in hand_on.models {
                let hand_to = hand_to.clone();
                let picked = model.clone();
                let shown = Model::new(
                    (id.clone(), SharedString::from(format!("to-{}", model.id))),
                    model.clone(),
                );
                menu = menu.child(
                    MenuItem::new(model.name.clone())
                        .content(shown)
                        .on_select(move |_, window, cx| hand_to(picked.clone(), window, cx)),
                );
            }
            if let Some(on_browse) = hand_on.on_browse {
                if some {
                    menu = menu.child(MenuSeparator::new());
                }
                let mut all = MenuItem::new(kit.all)
                    .on_select(move |_, window, cx| on_browse(hand_to.clone(), window, cx));
                if let Some(count) = hand_on.count {
                    all = all.hint(format!("{count}"));
                }
                menu = menu.child(all);
            }
            ways.push((StuckWay::Retry, menu.into_any_element()));
        }
        if let Some(on_again) = self.on_again.clone() {
            let give = give.clone();
            ways.push((
                StuckWay::Again,
                Button::new((id.clone(), "again"), say(&text.again, kit.again))
                    .variant(variant(StuckWay::Again, first, has_fix))
                    .on_click(move |_, window, cx| {
                        on_again(window, cx);
                        give(StuckResult::Again, window, cx);
                    })
                    .into_any_element(),
            ));
        }
        if let Some(on_abandon) = self.on_abandon.clone() {
            let give = give.clone();
            ways.push((
                StuckWay::Abandon,
                Button::new((id.clone(), "abandon"), say(&text.abandon, kit.abandon))
                    .variant(variant(StuckWay::Abandon, first, has_fix))
                    .on_click(move |_, window, cx| {
                        on_abandon(window, cx);
                        give(StuckResult::Abandoned, window, cx);
                    })
                    .into_any_element(),
            ));
        }
        // The fix, then the chosen way, then the rest in their order.
        let mut buttons: Vec<AnyElement> = Vec::new();
        if let Some((label, on_fix)) = self.fix {
            buttons.push(
                Button::new((id.clone(), "fix"), label)
                    .variant(ButtonVariant::Signal)
                    .on_click(move |_, window, cx| on_fix(window, cx))
                    .into_any_element(),
            );
        }
        if let Some(at) = ways.iter().position(|(way, _)| Some(*way) == first) {
            buttons.push(ways.remove(at).1);
        }
        buttons.extend(ways.into_iter().map(|(_, button)| button));

        let tries = self.tries.unwrap_or(self.tried.len() as f64);
        let mut card = AskCard::new(
            id.clone(),
            IconName::Stop,
            say(&self.text.kicker, kit.kicker),
        )
        .who(SharedString::from(kit.after(&self.step, tries)))
        .what(self.what);
        if let Some(said) = self.said {
            card = card.child(el(&STYLES, "said").tag("p").text(said));
        }
        // When it came straight to you, as when the agent couldn't start, there is nothing it tried.
        if !self.tried.is_empty() {
            let attempts = self.tried.into_iter().enumerate().map(|(at, attempt)| {
                el(&STYLES, "attempt")
                    .tag("li")
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("attempt-{at}"))))
                        .role(Role::ListItem))
                    .observed()
                    .child(
                        el(&STYLES, "failed")
                            .tag("svg")
                            .styling(Icon::new(IconName::Close).size(10.)),
                    )
                    .child(el(&STYLES, "what").tag("span").text(attempt.what))
                    .child(el(&STYLES, "result").tag("span").text(attempt.result))
            });
            card = card.child(
                el(&STYLES, "section")
                    .tag("section")
                    .child(label((id.clone(), "tried"), self.heading_level, kit.tried))
                    .child(
                        el(&STYLES, "tried")
                            .tag("ol")
                            .on(div().id((id.clone(), "attempts")).role(Role::List))
                            .observed()
                            .children(attempts),
                    ),
            );
        }
        if let Some((by, says)) = self.read {
            card = card.child(
                el(&STYLES, "section")
                    .tag("section")
                    .child(label((id.clone(), "read"), self.heading_level, kit.read))
                    .child(says(
                        el(&STYLES, "read").tag("p").child(
                            // `.model` is a flex row of its own, in the paragraph's line.
                            El::new()
                                .style("display", "inline-flex")
                                .styling(Model::new((id.clone(), "read-by"), by).short(true)),
                        ),
                    )),
            );
        }
        if let Some(output) = self.output {
            let mut terminal = Terminal::new((id.clone(), "output"), output.lines);
            if let Some(command) = output.command {
                terminal = terminal.command(command);
            }
            if let Some(exit) = output.exit {
                terminal = terminal.exit(exit);
            }
            card = card.child(el(&STYLES, "output").element(terminal));
        }
        let telling = kept.read(cx).telling;
        match (telling, self.on_tell) {
            (true, Some(on_tell)) => {
                let (give, kept) = (give.clone(), kept.clone());
                card = card.child(
                    el(&STYLES, "tell").element(
                        NoteForm::new(
                            (id.clone(), "note"),
                            move |note: SharedString, window, cx| {
                                on_tell(note.clone(), window, cx);
                                give(StuckResult::Told { note }, window, cx);
                            },
                            move |window, cx| {
                                kept.update(cx, |kept, _| kept.telling = false);
                                window.refresh();
                            },
                        )
                        .when_some(self.unsent, |form, note| form.unsent(note))
                        .memory(self.memory)
                        .text(NoteFormText {
                            placeholder: Some(say(&text.tell_placeholder, kit.tell_placeholder)),
                            submit: Some(say(&text.send, kit.send)),
                            cancel: Some(kit.cancel.into()),
                            empty: Some(kit.empty.into()),
                        }),
                    ),
                );
            }
            _ if !buttons.is_empty() || self.on_report.is_some() => {
                let last = self.on_report.as_ref().and_then(|_| buttons.pop());
                let mut foot = AskFoot::new().children(buttons);
                if let Some(on_report) = self.on_report {
                    let report: ElementId = (id.clone(), "report").into();
                    let mut tail = el(&STYLES, "tail").tag("span");
                    if let Some(last) = last {
                        tail = tail.element(last);
                    }
                    foot = foot.child(
                        tail.child(
                            el(&STYLES, "report")
                                .style("display", "inline-flex")
                                .styling(
                                    LinkButton::new(report, kit.report)
                                        .on_click(move |_, window, cx| on_report(window, cx)),
                                ),
                        ),
                    );
                }
                // `.foot`: the row wraps where its buttons don't fit.
                card = card.child(
                    el(&STYLES, "foot")
                        .style("display", "flex")
                        .holding()
                        .styling(foot),
                );
            }
            _ => {}
        }
        div().child(card).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::primitives::ButtonVariant;

    use super::{StuckWay, chosen, variant};

    #[test]
    fn the_way_asked_for_comes_first_where_it_is_offered() {
        let offered = |way| matches!(way, StuckWay::Tell | StuckWay::Again);
        assert_eq!(
            chosen(Some(StuckWay::Again), offered),
            Some(StuckWay::Again)
        );
        // Not offered: the first of tell, retry and again that is.
        assert_eq!(chosen(Some(StuckWay::Retry), offered), Some(StuckWay::Tell));
        assert_eq!(chosen(None, offered), Some(StuckWay::Tell));
    }

    #[test]
    fn giving_up_is_never_chosen_by_itself() {
        let offered = |way| way == StuckWay::Abandon;
        assert_eq!(chosen(None, offered), None);
        assert_eq!(
            chosen(Some(StuckWay::Abandon), offered),
            Some(StuckWay::Abandon)
        );
    }

    #[test]
    fn the_chosen_way_is_in_signal_unless_a_fix_is() {
        let first = Some(StuckWay::Tell);
        assert_eq!(variant(StuckWay::Tell, first, false), ButtonVariant::Signal);
        assert_eq!(variant(StuckWay::Tell, first, true), ButtonVariant::Default);
        assert_eq!(
            variant(StuckWay::Again, first, false),
            ButtonVariant::Default
        );
        assert_eq!(
            variant(StuckWay::Abandon, first, false),
            ButtonVariant::Quiet
        );
    }
}

#[cfg(test)]
mod window_tests {
    use gpui_kit::{IntoElement as _, ParentElement as _, Role, Styled as _, div, px};

    use std::time::Duration;

    use super::{Stuck, StuckAttempt, StuckResult};
    use crate::flow_test::{Count, after, app, named, names, open, press, says};
    use crate::thread::Thread;

    fn tried() -> Vec<StuckAttempt> {
        vec![StuckAttempt {
            id: "again".into(),
            what: "Ran it again".into(),
            result: "failed the same way".into(),
        }]
    }

    /// In a thread, the room over it is its own: neither its foot's nor its Undo's, which keep theirs.
    #[test]
    fn a_thread_spaces_the_card_and_not_what_is_in_it() {
        let card = |answered: bool| {
            let mut card = Stuck::new("stuck", "Verify", "The checkout tests keep failing.")
                .tried(tried())
                .on_again(|_, _| {})
                .on_undo(|_, _, _| {});
            if answered {
                card = card.default_result(Some(StuckResult::Again));
            }
            card
        };
        for (answered, button) in [(false, "Try again"), (true, "Undo")] {
            let top = |thread: bool| {
                let mut app = app();
                let cx = open(&mut app, move |_, _| {
                    let drawn = if thread {
                        Thread::new("thread", "Thread")
                            .child(div().h(px(10.)))
                            .child(card(answered))
                            .into_any_element()
                    } else {
                        card(answered).into_any_element()
                    };
                    div().w(px(600.)).child(drawn).into_any_element()
                });
                after(Duration::from_millis(600), cx);
                named(Role::Button, button, cx)
                    .unwrap_or_else(|| panic!("{button}, among {:?}", names(Role::Button, cx)))
                    .bounds
                    .top()
            };
            // The part before it, and the thread's 30 px.
            assert_eq!(top(true) - top(false), px(40.), "{button}");
        }
    }

    #[test]
    fn it_says_what_stopped_and_what_was_tried_and_offers_the_ways_out_it_is_given() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(700.))
                .child(
                    Stuck::new("stuck", "Verify", "A reused key returns 200, not 409.")
                        .tried(tried())
                        .on_again(|_, _| {})
                        .on_abandon(|_, _| {}),
                )
                .into_any_element()
        });
        assert!(says("A reused key returns 200, not 409.", cx));
        assert!(named(Role::Heading, "WHAT IT TRIED", cx).is_some());
        assert_eq!(names(Role::ListItem, cx).len(), 1);
        assert_eq!(names(Role::Button, cx), ["Try again", "Abandon this step"]);
    }

    #[test]
    fn what_was_told_and_did_not_go_through_is_there_again() {
        use std::{cell::RefCell, rc::Rc};
        let told: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let told = told.clone();
            move |_, _| {
                let told = told.clone();
                div()
                    .w(px(700.))
                    .child(
                        Stuck::new("stuck", "Verify", "The checkout tests keep failing.")
                            .on_tell(move |note, _, _| told.borrow_mut().push(note.to_string()))
                            .unsent(Some("Keep the old cache".into())),
                    )
                    .into_any_element()
            }
        });
        let send = althar_words::words().kit.thread.stuck.send;
        press(Role::Button, send, cx);
        assert_eq!(*told.borrow(), ["Keep the old cache"]);
    }

    #[test]
    fn answered_it_folds_to_a_line_and_undo_brings_the_card_back() {
        let mut app = app();
        let (again, undone) = (Count::default(), Count::default());
        let cx = open(&mut app, {
            let (again, undone) = (again.clone(), undone.clone());
            move |_, _| {
                let (again, undone) = (again.clone(), undone.clone());
                div()
                    .w(px(700.))
                    .child(
                        Stuck::new("stuck", "Verify", "It failed.")
                            .tried(tried())
                            .on_again(move |_, _| again.bump())
                            .on_undo(move |_, _, _| undone.bump()),
                    )
                    .into_any_element()
            }
        });
        press(Role::Button, "Try again", cx);
        assert_eq!(again.get(), 1);
        assert!(says("Trying again", cx));
        assert!(named(Role::Heading, "WHAT IT TRIED", cx).is_none());
        press(Role::Button, "Undo", cx);
        assert_eq!(undone.get(), 1);
        assert!(named(Role::Heading, "WHAT IT TRIED", cx).is_some());
    }

    /// The note cancelled with the focus in it, the button that opened it has it again: Enter opens it afresh.
    #[test]
    fn a_note_cancelled_gives_the_focus_back_to_its_button() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(700.))
                .child(Stuck::new("stuck", "Verify", "It failed.").on_tell(|_, _, _| {}))
                .into_any_element()
        });
        let tell = names(Role::Button, cx).first().cloned().expect("its way");
        let noting =
            |cx: &mut gpui_kit::VisualTestContext| named(Role::Button, &tell, cx).is_none();
        press(Role::Button, &tell, cx);
        assert!(noting(cx));
        for (key, open) in [("escape", false), ("enter", true)] {
            crate::flow_test::keys(key, cx);
            crate::flow_test::frame(cx);
            assert_eq!(noting(cx), open, "{key}");
        }
    }

    /// `StuckCall.tsx`: a review handed to another agent is reviewed with it, not continued.
    #[test]
    fn a_step_handed_on_says_so_in_the_consumers_words() {
        use althar_kit::primitives::ModelInfo;
        use gpui_kit::IntoElement as _;

        use super::{Retried, Stuck, StuckResult, StuckWords};
        let said = |words: StuckWords| {
            let mut app = crate::harness::app();
            let cx = crate::harness::open(&mut app, move |_, _| {
                Stuck::new("stuck", "Review", "It stopped.")
                    .result(Some(StuckResult::Retried {
                        agent: ModelInfo {
                            short: "Codex".into(),
                            ..ModelInfo::default()
                        },
                    }))
                    .text(words.clone())
                    .into_any_element()
            });
            crate::harness::page(cx)
        };
        let own = said(StuckWords {
            retried: Some(Retried(|agent| format!("Reviewing with {agent}"))),
            ..StuckWords::default()
        });
        assert!(own.contains("Reviewing with Codex"), "{own}");
        assert!(said(StuckWords::default()).contains("Continuing with Codex"));
    }
}
