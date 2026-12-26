//! When an automation runs, as its card's first rows (`AutomationWhen`). When reads as a sentence of two picks: what
//! starts it (On a schedule, A pull request), then which of its times or events (opens, gets new commits), so neither
//! menu is long; an event that asks for a label takes it right after. Only if narrows an event: a line each, a field, how
//! it is compared and what with, all of which must hold.
//!
//! The picks always say what was picked last, though it isn't kept yet: a label not named, or a time being set, holds
//! nothing until it is said, and picking anything else drops it. A line half written isn't kept either, and says what it
//! lacks once it is left.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, el},
    foundations::{Icon, IconName},
    primitives::{
        Field, FieldError, Form, IconButton, IconButtonSize, LinkButton, Provide, Select,
        SelectOption, SelectVariant, after_frame,
    },
    theme::colour,
};
use althar_words::types::AutomationCardText;
use gpui_kit::{
    App, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement as _, IntoElement as _,
    KeyDownEvent, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div, px,
};
use serde::Deserialize;

use super::{
    Act, ActWith, AutomationChoice, AutomationTime, STYLES, another::AnotherTime, contents, named,
    pick, row, was,
};

/// What starts an automation, with its times or events: one of these is picked first, then one of its choices.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationStart {
    pub value: SharedString,
    pub label: SharedString,
    pub choices: Vec<AutomationChoice>,
    /// Its choices are times: it offers Another time… after them, where the card takes one.
    pub timed: bool,
}

/// What a filter compares, by the consumer's own words for the field and the match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationFilter {
    pub field: SharedString,
    #[serde(rename = "match")]
    pub compare: SharedString,
    pub value: SharedString,
}

/// A label an event asks for: how it is compared, and what with.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationLabel {
    #[serde(rename = "match")]
    pub compare: SharedString,
    pub value: SharedString,
}

/// A label not said yet: it is the one named.
impl Default for AutomationLabel {
    fn default() -> AutomationLabel {
        AutomationLabel {
            compare: "is".into(),
            value: SharedString::default(),
        }
    }
}

/// How something is compared: contains, is, matches regex.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationMatch {
    pub value: SharedString,
    pub label: SharedString,
    /// What it takes is a pattern: written in mono, and shown an example.
    pub pattern: Option<SharedString>,
}

/// What narrows an event: the filters it has, and what one can be.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationOnly {
    pub filters: Vec<AutomationFilter>,
    /// What of the event can be compared: none, and there is nothing to narrow it by.
    pub fields: Vec<SelectOption>,
    pub matches: Vec<AutomationMatch>,
    /// How many it takes.
    pub most: usize,
}

/// Why what something is compared with won't do, in a sentence: a pattern that doesn't read.
pub type AutomationWrong = Rc<dyn Fn(&AutomationLabel) -> Option<SharedString>>;

impl AutomationFilter {
    fn compared(&self) -> AutomationLabel {
        AutomationLabel {
            compare: self.compare.clone(),
            value: self.value.clone(),
        }
    }
}

/// A filter being written: what it says so far, and whether it was left as it is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    pub id: i64,
    pub filter: AutomationFilter,
    pub left: bool,
}

/// What a line or a label lacks.
type Lacks<'a> = &'a dyn Fn(&AutomationLabel) -> Option<SharedString>;

/// The filters as they are written: those kept, and a line half written beside them. What they are changed to elsewhere,
/// or as another event is picked, takes their place.
#[derive(Clone, Debug, Default)]
pub(super) struct Lines {
    on: SharedString,
    said: Vec<AutomationFilter>,
    pub lines: Vec<Line>,
    ids: i64,
    read: bool,
}

impl Lines {
    fn of(filters: &[AutomationFilter]) -> Vec<Line> {
        let first = -(filters.len() as i64);
        (filters.iter().zip(first..))
            .map(|(filter, id)| Line {
                id,
                filter: filter.clone(),
                left: true,
            })
            .collect()
    }

    /// Those that say something, as they are kept.
    fn kept(&self, lacks: Lacks) -> Vec<AutomationFilter> {
        (self.lines.iter())
            .filter(|line| lacks(&line.filter.compared()).is_none())
            .map(|line| AutomationFilter {
                value: line.filter.value.trim().to_owned().into(),
                ..line.filter.clone()
            })
            .collect()
    }

    /// Reads the filters the card has now, `on` the event it is on.
    /// Whether they were read again.
    pub fn hear(&mut self, on: &SharedString, filters: &[AutomationFilter], lacks: Lacks) -> bool {
        if self.read && self.on == *on && self.said == filters {
            return false;
        }
        // Kept as they were written, they stay as they are, a half written one too; changed by another, they are read
        // again.
        let again = !self.read || self.on != *on || self.kept(lacks) != filters;
        if again {
            self.lines = Lines::of(filters);
        }
        (self.on, self.said, self.read) = (on.clone(), filters.to_vec(), true);
        again
    }

    /// What to change the filters to, where what is written now says something else than what is kept. One half written
    /// over what was kept leaves that as it was: nothing widens it but taking it away.
    fn change(&self, lacks: Lacks) -> Option<Vec<AutomationFilter>> {
        let half = |line: &Line| line.left && lacks(&line.filter.compared()).is_some();
        if self.lines.iter().any(half) {
            return None;
        }
        let kept = self.kept(lacks);
        (kept != self.said).then_some(kept)
    }

    pub fn add(&mut self, field: SharedString, compare: SharedString) {
        self.ids += 1;
        self.lines.push(Line {
            id: self.ids,
            filter: AutomationFilter {
                field,
                compare,
                value: SharedString::default(),
            },
            left: false,
        });
    }

    /// Writes a line, and, where `keep` says and it says something, what the filters are then.
    pub fn set(
        &mut self,
        id: i64,
        filter: AutomationFilter,
        keep: bool,
        lacks: Lacks,
    ) -> Option<Vec<AutomationFilter>> {
        let says = lacks(&filter.compared()).is_none();
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            line.filter = filter;
        }
        (keep && says).then(|| self.change(lacks)).flatten()
    }

    pub fn leave(&mut self, id: i64) {
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            line.left = true;
        }
    }

    pub fn remove(&mut self, id: i64, lacks: Lacks) -> Option<Vec<AutomationFilter>> {
        self.lines.retain(|line| line.id != id);
        self.change(lacks)
    }

    fn filter(&self, id: i64) -> Option<AutomationFilter> {
        (self.lines.iter().find(|line| line.id == id)).map(|line| line.filter.clone())
    }
}

/// What was picked and isn't kept yet.
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    /// A time being set.
    Time,
    /// The choice that asks for a label, by its value, until it has one.
    Asks(SharedString),
}

/// A label as it is written: what is kept, until it is changed here, or elsewhere.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    /// The choice it is of, whether that is being picked, and what was kept as it was read.
    said: Option<(SharedString, bool, AutomationLabel)>,
    draft: AutomationLabel,
    left: bool,
}

/// What When keeps across frames.
#[derive(Default)]
pub(super) struct Kept {
    pending: Option<Pending>,
    label: Draft,
    lines: Lines,
    /// Which opening of Another time… this is: what is set in place starts afresh with each.
    opening: usize,
    /// Which picking of a label this is, its field one of its own.
    asking: usize,
    /// How often what is written was read again from what is kept: a field is given its value again only then.
    given: usize,
    /// Whether it was last said to be half written.
    unfinished: bool,
    /// Fields asked to take focus as they are next drawn, by their own names.
    focus: HashMap<SharedString, Rc<Cell<bool>>>,
    /// Focus heard going out of each field.
    heard: HashMap<SharedString, Subscription>,
    away: Rc<Cell<bool>>,
}

impl Kept {
    fn asks_focus(&mut self, key: &str) {
        (self.focus.entry(key.to_owned().into()).or_default()).set(true);
    }
}

/// When's rows, given what the card is given.
pub(super) struct When {
    pub id: ElementId,
    pub starts: Vec<AutomationStart>,
    pub value: SharedString,
    pub said: SharedString,
    pub time: Option<AutomationTime>,
    pub label: Option<AutomationLabel>,
    pub label_matches: Vec<AutomationMatch>,
    pub only: Option<AutomationOnly>,
    pub was: Option<SharedString>,
    pub next: Option<SharedString>,
    /// Something was asked of it while it was half written: each part says what it lacks.
    pub asked: bool,
    pub wrong: Option<AutomationWrong>,
    pub on_change: Option<ActWith<SharedString>>,
    pub on_start: Option<ActWith<SharedString>>,
    pub on_time: Option<ActWith<AutomationTime>>,
    pub on_label: Option<ActWith<AutomationLabel>>,
    pub on_only: Option<ActWith<Vec<AutomationFilter>>>,
    /// Part of it is half written, so what is kept isn't what it shows.
    pub on_unfinished: ActWith<bool>,
    pub text: AutomationCardText,
}

/// How something is compared, then what with: kept as the match changes, and once the field is left or Enter is pressed.
struct Compared {
    /// Its own among the card's lines.
    key: SharedString,
    compared: AutomationLabel,
    matches: Vec<AutomationMatch>,
    /// The field's name: Label, or the filter's own.
    name: SharedString,
    placeholder: SharedString,
    /// How long what it is compared with may be.
    longest: usize,
    /// How wide the match is.
    wide: f32,
    /// What it lacks, once it says so.
    error: Option<SharedString>,
    /// What was typed so far.
    on_draft: ActWith<SharedString>,
    /// The match was changed.
    on_match: ActWith<SharedString>,
    /// Keep what is written; and whether the field was left for something else than its match.
    on_keep: ActWith<bool>,
    text: AutomationCardText,
}

impl Compared {
    fn el(self, id: &ElementId, state: &Entity<Kept>, window: &mut Window, cx: &mut App) -> El {
        let key = self.key.clone();
        let field_id = named(id, format!("{key}-value"));
        let line = window.use_keyed_state(named(id, format!("{key}-line")), cx, |_, cx| {
            cx.focus_handle()
        });
        let line = line.read(cx).clone();
        let within = field_focus(id, &key, window, cx);
        if !state.read(cx).heard.contains_key(&key) {
            let (keep, whole) = (state.downgrade(), line.clone());
            // What is kept as it goes is what is written then: the handlers are the last drawn's.
            let latest = window.use_keyed_state(named(id, format!("{key}-kept")), cx, |_, _| {
                None::<ActWith<bool>>
            });
            let subscription = window.on_focus_out(&within, cx, move |_, window, cx| {
                if keep.upgrade().is_none() {
                    return;
                }
                // Tab goes on to its match, which is still this line; pressed, its match opens a list, which isn't.
                let gone = !window.last_input_was_keyboard() || !whole.contains_focused(window, cx);
                if let Some(on_keep) = latest.read(cx).clone() {
                    on_keep(gone, window, cx);
                }
            });
            state.update(cx, |kept, _| kept.heard.insert(key.clone(), subscription));
        }
        let latest = window.use_keyed_state(named(id, format!("{key}-kept")), cx, |_, _| {
            None::<ActWith<bool>>
        });
        latest.update(cx, |latest, _| *latest = Some(self.on_keep.clone()));

        let theme = *cx.theme();
        let pattern = (self.matches.iter())
            .find(|one| one.value == self.compared.compare)
            .and_then(|one| one.pattern.clone());
        let options = (self.matches.iter())
            .map(|one| SelectOption {
                value: one.value.clone(),
                label: one.label.clone(),
                disabled: false,
            })
            .collect();
        let on_match = self.on_match;
        let compare = Select::new(
            named(id, format!("{key}-match")),
            options,
            Some(self.compared.compare.clone()),
        )
        .variant(SelectVariant::Filled)
        .label(self.text.compared(&self.name))
        .width(self.wide)
        .on_change(move |value, window, cx| on_match(value.clone(), window, cx))
        .flex_none()
        .h(px(26.))
        .font_weight(FontWeight::NORMAL)
        .bg(colour(theme.tokens.paper));

        let focus = state.update(cx, |kept, _| {
            kept.focus.entry(key.clone()).or_default().clone()
        });
        let typed = self.on_draft;
        let mut field = Field::new(field_id)
            .spell_check(false)
            .default_value(self.compared.value.to_string())
            // Changed by another, or put back, it is given again; typed here, it is what it holds.
            .given_again_on(state.read(cx).given.to_string())
            .aria_label(self.name.to_string())
            .placeholder(pattern.clone().unwrap_or(self.placeholder).to_string())
            .max_length(self.longest)
            .invalid(self.error.is_some())
            .focus_when(focus)
            .on_change(move |value, window, cx| {
                typed(value.clone(), window, cx);
                window.refresh();
            })
            .flex_1()
            .min_w(px(90.))
            .h(px(26.));
        if pattern.is_some() {
            field = field
                .font_family("JetBrains Mono Variable")
                .text_size(px(12.));
        }
        if let Some(error) = &self.error {
            field = field.description(error.clone());
        }
        // Enter in the field keeps it, and leaves it.
        let on_keep = self.on_keep;
        let enter: Act = Rc::new(move |window, cx| on_keep(true, window, cx));
        el(&STYLES, "compared")
            .tag("span")
            .on(div()
                .id(named(id, format!("{key}-compared")))
                .track_focus(&line))
            .element(compare)
            .child(
                El::new()
                    .tag("span")
                    .style("display", "flex")
                    .style("flex", "1 1 0")
                    .style("min-width", "90px")
                    .on(div()
                        .id(named(id, format!("{key}-field")))
                        .track_focus(&within))
                    .element(Provide::new(
                        Rc::new(Form::new(enter)),
                        field.into_any_element(),
                    )),
            )
    }
}

impl When {
    /// What `compared` lacks: words, or a pattern that reads.
    fn lacks(&self) -> AutomationWrong {
        let (none, wrong) = (self.text.no_filter, self.wrong.clone());
        Rc::new(move |compared| match compared.value.trim().is_empty() {
            true => Some(none.into()),
            false => wrong.as_ref().and_then(|wrong| wrong(compared)),
        })
    }

    /// Its rows, in the card's list.
    pub fn rows(self, window: &mut Window, cx: &mut App) -> Vec<El> {
        let (id, t) = (self.id.clone(), self.text);
        let state = window.use_keyed_state(named(&id, "when-kept"), cx, |_, _| Kept::default());
        let lacks = self.lacks();

        // What was picked and isn't kept yet: once it is, it is no longer pending.
        state.update(cx, |kept, _| {
            if kept.pending == Some(Pending::Asks(self.value.clone())) {
                kept.pending = None;
            }
        });
        let pending = state.read(cx).pending.clone();
        let asks = match &pending {
            Some(Pending::Asks(value)) => Some(value.clone()),
            _ => None,
        };
        let setting =
            pending == Some(Pending::Time) && self.time.is_some() && self.on_time.is_some();
        let on = asks.clone().unwrap_or_else(|| self.value.clone());

        let kept_label = match &asks {
            None => self.label.clone().unwrap_or_default(),
            Some(_) => AutomationLabel::default(),
        };
        let filters = (self.only.as_ref())
            .filter(|_| asks.is_none())
            .map(|only| only.filters.clone())
            .unwrap_or_default();
        state.update(cx, |kept, _| {
            let said = Some((on.clone(), asks.is_none(), kept_label.clone()));
            if kept.label.said != said {
                kept.label = Draft {
                    said,
                    draft: kept_label.clone(),
                    left: false,
                };
                kept.given += 1;
            }
            if kept.lines.hear(&on, &filters, &*lacks) {
                kept.given += 1;
            }
        });
        let (draft, lines) = {
            let kept = state.read(cx);
            (kept.label.clone(), kept.lines.lines.clone())
        };

        let start = (self.starts.iter())
            .find(|one| one.choices.iter().any(|choice| choice.value == on))
            .or(self.starts.first())
            .cloned();
        let labelled = self.on_label.is_some()
            && start.as_ref().is_some_and(|start| {
                (start.choices.iter()).any(|one| one.value == on && one.asks.is_some())
            });
        let label_lacks = match (labelled, draft.draft.value.trim().is_empty()) {
            (false, _) => None,
            (true, true) => Some(SharedString::from(t.no_label)),
            (true, false) => self.wrong.as_ref().and_then(|wrong| wrong(&draft.draft)),
        };
        let label_error = label_lacks.clone().filter(|_| self.asked || draft.left);

        let unfinished = setting
            || label_lacks.is_some()
            || (lines.iter()).any(|line| lacks(&line.filter.compared()).is_some());
        if state.read(cx).unfinished != unfinished {
            state.update(cx, |kept, _| kept.unfinished = unfinished);
            let tell = self.on_unfinished.clone();
            after_frame(window, cx, move |window, cx| tell(unfinished, window, cx));
        }

        let note = match (&self.was, &self.next) {
            (Some(value), _) => Some(was(value, &t)),
            (None, Some(next)) => Some(
                El::new()
                    .style("display", "contents")
                    .text(t.next(&t.untimed(next, &self.said))),
            ),
            (None, None) => None,
        };
        let (Some(on_change), Some(start)) = (self.on_change.clone(), start) else {
            let plain = el(&STYLES, "plain").tag("span").text(self.said.clone());
            return vec![row(&id, "when", IconName::Clock, t.when, plain, note, None)];
        };

        let away = state.read(cx).away.clone();
        let pend = {
            let state = state.clone();
            move |pending: Option<Pending>, window: &mut Window, cx: &mut App| {
                state.update(cx, |kept, cx| {
                    match &pending {
                        Some(Pending::Time) => kept.opening += 1,
                        Some(Pending::Asks(_)) => {
                            kept.asking += 1;
                            kept.label = Draft::default();
                            let key = label_key(kept.asking);
                            kept.asks_focus(&key);
                        }
                        None => {}
                    }
                    kept.pending = pending;
                    cx.notify();
                });
                window.refresh();
            }
        };

        let mut who = el(&STYLES, "who").tag("span");
        if let Some(on_start) = self.on_start.clone().filter(|_| self.starts.len() > 1) {
            let (pend, at) = (pend.clone(), start.value.clone());
            who = who.child(
                pick::Pick {
                    id: named(&id, "start"),
                    label: t.start_menu.into(),
                    value: start.value.clone(),
                    shown: None,
                    options: (self.starts.iter())
                        .map(|one| AutomationChoice {
                            value: one.value.clone(),
                            label: one.label.clone(),
                            ..AutomationChoice::default()
                        })
                        .collect(),
                    on_change: Some(Rc::new(move |picked: SharedString, window, cx| {
                        pend(None, window, cx);
                        if picked != at {
                            on_start(picked, window, cx);
                        }
                    })),
                    another: None,
                    away: away.clone(),
                }
                .el(),
            );
        }
        let another = (start.timed && self.time.is_some() && self.on_time.is_some()).then(|| {
            let pend = pend.clone();
            let open: Act = Rc::new(move |window, cx| pend(Some(Pending::Time), window, cx));
            (t.another.into(), open)
        });
        who = who.child(
            pick::Pick {
                id: named(&id, "when"),
                label: t.when_menu.into(),
                value: if setting {
                    SharedString::default()
                } else {
                    on.clone()
                },
                shown: setting.then(|| t.another.into()),
                options: start.choices.clone(),
                on_change: Some({
                    let (pend, value) = (pend.clone(), self.value.clone());
                    let choices = start.choices.clone();
                    Rc::new(move |picked: SharedString, window, cx| {
                        let asking = picked != value
                            && (choices.iter())
                                .any(|one| one.value == picked && one.asks.is_some());
                        pend(asking.then(|| Pending::Asks(picked.clone())), window, cx);
                        if !asking && picked != value {
                            on_change(picked, window, cx);
                        }
                    })
                }),
                another,
                away: away.clone(),
            }
            .el(),
        );
        if labelled {
            who = who.child(self.label_field(
                &state,
                draft.draft.clone(),
                kept_label,
                label_error.clone(),
                window,
                cx,
            ));
        }

        let cell = |class| el(&STYLES, class).tag("span");
        let mut why = cell("why");
        // When it runs next is of what is kept, not of what is being picked.
        if let Some(note) = note.filter(|_| asks.is_none() && !setting) {
            why = why.child(note);
        }
        let mut line = el(&STYLES, "row").class(&STYLES, "whenRow").tag("li");
        let mut host = div().id(named(&id, "row-when")).role(Role::ListItem);
        if asks.is_some() {
            // Its Escape, not a panel's round it: what was picked is dropped.
            line = line.attr("data-own-escape", "");
            let key = label_key(state.read(cx).asking);
            let field = field_focus(&id, &key, window, cx);
            let pend = pend.clone();
            host = host.capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && field.contains_focused(window, cx) {
                    cx.stop_propagation();
                    pend(None, window, cx);
                }
            });
        }
        let mut line = line
            .on(host)
            .observed()
            .child(cell("rowIcon").child(glyph(IconName::Clock)))
            .child(cell("label").text(t.when))
            .child(who)
            .child(why);
        if let Some(error) = label_error {
            line = line.child(
                cell("filterError").element(FieldError::new(named(&id, "label-error"), error)),
            );
        }
        let mut rows = vec![line];

        if let (true, Some(time), Some(on_time)) = (setting, &self.time, self.on_time.clone()) {
            let opening = state.read(cx).opening;
            let (shut, cancel) = (pend.clone(), pend.clone());
            rows.push(
                AnotherTime {
                    id: named(&id, format!("another-{opening}")),
                    start: time.clone(),
                    asked: self.asked,
                    on_cancel: Rc::new(move |window, cx| cancel(None, window, cx)),
                    on_set: Rc::new(move |chosen, window, cx| {
                        shut(None, window, cx);
                        on_time(chosen, window, cx);
                    }),
                    text: t,
                }
                .el(window, cx),
            );
        }
        if let Some(only) = self.only.as_ref().filter(|only| !only.fields.is_empty())
            && asks.is_none()
        {
            rows.extend(self.only_if(only, &state, &lines, lacks, window, cx));
        }
        rows
    }

    /// The label's field: one of its own for each choice that asks as it is picked.
    fn label_field(
        &self,
        state: &Entity<Kept>,
        draft: AutomationLabel,
        kept: AutomationLabel,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let t = self.text;
        // Kept where it says something else than what is.
        let keep = {
            let (lacks, on_label) = (self.lacks(), self.on_label.clone());
            move |compared: AutomationLabel, window: &mut Window, cx: &mut App| {
                let changed = AutomationLabel {
                    value: compared.value.trim().to_owned().into(),
                    ..compared
                };
                if lacks(&changed).is_none()
                    && changed != kept
                    && let Some(on_label) = &on_label
                {
                    on_label(changed, window, cx);
                }
            }
        };
        let (typing, matching, leaving) = (state.clone(), state.clone(), state.clone());
        let kept_on_match = keep.clone();
        let said = state.read(cx).label.said.clone();
        Compared {
            key: label_key(state.read(cx).asking),
            compared: draft,
            matches: self.label_matches.clone(),
            name: t.label.into(),
            placeholder: t.label.into(),
            longest: 100,
            wide: 118.,
            error,
            on_draft: Rc::new(move |value, _, cx| {
                typing.update(cx, |kept, _| kept.label.draft.value = value);
            }),
            on_match: Rc::new(move |compare, window, cx| {
                let draft = matching.update(cx, |kept, _| {
                    kept.label.draft.compare = compare;
                    kept.label.draft.clone()
                });
                kept_on_match(draft, window, cx);
                window.refresh();
            }),
            on_keep: Rc::new(move |gone, window, cx| {
                // Dropped, its field goes and focus with it: what the card holds then isn't what was written here.
                let draft = leaving.update(cx, |kept, _| {
                    (kept.label.said == said).then(|| {
                        kept.label.left |= gone;
                        kept.label.draft.clone()
                    })
                });
                let Some(draft) = draft else {
                    return;
                };
                keep(draft, window, cx);
                window.refresh();
            }),
            text: t,
        }
        .el(&self.id, state, window, cx)
    }

    /// What narrows the event: none yet, with the way to add one; or a line for each.
    fn only_if(
        &self,
        only: &AutomationOnly,
        state: &Entity<Kept>,
        lines: &[Line],
        lacks: AutomationWrong,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<El> {
        let (id, t) = (&self.id, self.text);
        let tell = {
            let on_only = self.on_only.clone();
            move |changed: Option<Vec<AutomationFilter>>, window: &mut Window, cx: &mut App| {
                if let (Some(changed), Some(on_only)) = (changed, &on_only) {
                    on_only(changed, window, cx);
                }
                window.refresh();
            }
        };
        let addition = (lines.len() < only.most).then(|| {
            let state = state.clone();
            // Another field than those compared already, where there is one.
            let field = (only.fields.iter())
                .find(|one| !lines.iter().any(|line| line.filter.field == one.value))
                .or(only.fields.first())
                .map(|one| one.value.clone());
            let compare = only.matches.first().map(|one| one.value.clone());
            contents(
                LinkButton::new(named(id, "add-filter"), t.add_filter).on_click(
                    move |_, window, cx| {
                        let (Some(field), Some(compare)) = (field.clone(), compare.clone()) else {
                            return;
                        };
                        state.update(cx, |kept, cx| {
                            kept.lines.add(field, compare);
                            let key = line_key(kept.lines.ids);
                            kept.asks_focus(&key);
                            cx.notify();
                        });
                        window.refresh();
                    },
                ),
            )
        });
        if lines.is_empty() {
            let none = el(&STYLES, "none").tag("span").text(t.anything);
            return vec![row(
                id,
                "only",
                IconName::Filter,
                t.only,
                none,
                None,
                addition,
            )];
        }
        let theme = *cx.theme();
        let cell = |class| el(&STYLES, class).tag("span");
        let mut rows: Vec<El> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let line_id = line.id;
            let error = lacks(&line.filter.compared()).filter(|_| self.asked || line.left);
            let name = (only.fields.iter())
                .find(|field| field.value == line.filter.field)
                .map_or(&line.filter.field, |field| &field.label)
                .clone();
            // Writes what the line says then, by what it says now.
            let write = {
                let (state, lacks, tell) = (state.clone(), lacks.clone(), tell.clone());
                Rc::new(
                    move |change: &dyn Fn(&mut AutomationFilter),
                          keep: bool,
                          window: &mut Window,
                          cx: &mut App| {
                        let changed = state.update(cx, |kept, _| {
                            let mut filter = kept.lines.filter(line_id)?;
                            change(&mut filter);
                            kept.lines.set(line_id, filter, keep, &*lacks)
                        });
                        tell(changed, window, cx);
                    },
                )
            };
            let (picking, typing, matching, keeping) =
                (write.clone(), write.clone(), write.clone(), write);
            let field = Select::new(
                named(id, format!("{}-field", line_key(line_id))),
                only.fields.clone(),
                Some(line.filter.field.clone()),
            )
            .variant(SelectVariant::Filled)
            .label(t.field)
            .width(118.)
            .on_change(move |value, window, cx| {
                picking(&|filter| filter.field = value.clone(), true, window, cx);
            })
            .h(px(26.))
            .font_weight(FontWeight::NORMAL)
            .bg(colour(theme.tokens.paper));
            let leaving = state.clone();
            let compared = Compared {
                key: line_key(line_id),
                compared: line.filter.compared(),
                matches: only.matches.clone(),
                name: name.clone(),
                placeholder: t.filter_text.into(),
                longest: 200,
                wide: 122.,
                error: error.clone(),
                on_draft: Rc::new(move |value, window, cx| {
                    typing(&|filter| filter.value = value.clone(), false, window, cx);
                }),
                on_match: Rc::new(move |compare, window, cx| {
                    matching(&|filter| filter.compare = compare.clone(), true, window, cx);
                }),
                on_keep: Rc::new(move |gone, window, cx| {
                    keeping(&|_| {}, true, window, cx);
                    if gone {
                        leaving.update(cx, |kept, _| kept.lines.leave(line_id));
                    }
                }),
                text: t,
            }
            .el(id, state, window, cx);
            let (removing, lacks, tell) = (state.clone(), lacks.clone(), tell.clone());
            let remove = IconButton::new(
                named(id, format!("{}-remove", line_key(line_id))),
                IconName::Close,
                t.remove_filter(&name),
            )
            .size(IconButtonSize::Small)
            .on_click(move |_, window, cx| {
                let changed = removing.update(cx, |kept, _| {
                    kept.heard.remove(&line_key(line_id));
                    kept.focus.remove(&line_key(line_id));
                    kept.lines.remove(line_id, &*lacks)
                });
                tell(changed, window, cx);
            });

            let mut mark = cell("rowIcon");
            if i == 0 {
                mark = mark.child(glyph(IconName::Filter));
            }
            let mut drawn = el(&STYLES, "row")
                .class(&STYLES, "filter")
                .tag("li")
                .on(div()
                    .id(named(id, format!("row-{}", line_key(line_id))))
                    .role(Role::ListItem))
                .observed()
                .child(mark)
                .child(match i {
                    0 => cell("label").text(t.only),
                    _ => cell("and").text(t.and),
                })
                .child(cell("who").element(field).child(compared).element(remove));
            if let Some(error) = error {
                drawn = drawn.child(cell("filterError").element(FieldError::new(
                    named(id, format!("{}-error", line_key(line_id))),
                    error,
                )));
            }
            rows.push(drawn);
        }
        if let Some(addition) = addition {
            rows.push(
                el(&STYLES, "row")
                    .class(&STYLES, "filter")
                    .class(&STYLES, "addition")
                    .tag("li")
                    .on(div().id(named(id, "row-addition")).role(Role::ListItem))
                    .observed()
                    .child(
                        // Its own box, for the grid to place.
                        El::new().style("display", "flex").child(addition),
                    ),
            );
        }
        rows
    }
}

fn glyph(icon: IconName) -> El {
    El::new().tag("svg").styling(Icon::new(icon).size(13.))
}

/// What holds the focus of a line's field, or the label's: round it, as the field's own line is its alone.
fn field_focus(id: &ElementId, key: &str, window: &mut Window, cx: &mut App) -> FocusHandle {
    let kept = window.use_keyed_state(named(id, format!("{key}-focus")), cx, |_, cx| {
        cx.focus_handle()
    });
    kept.read(cx).clone()
}

fn label_key(asking: usize) -> SharedString {
    format!("label-{asking}").into()
}

fn line_key(id: i64) -> SharedString {
    format!("filter-{id}").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(field: &str, value: &str) -> AutomationFilter {
        AutomationFilter {
            field: field.to_owned().into(),
            compare: "contains".into(),
            value: value.to_owned().into(),
        }
    }

    fn lacks(compared: &AutomationLabel) -> Option<SharedString> {
        (compared.value.trim().is_empty()).then(|| "Say what".into())
    }

    fn values(lines: &Lines) -> Vec<&str> {
        (lines.lines.iter())
            .map(|line| line.filter.value.as_ref())
            .collect()
    }

    #[test]
    fn a_line_half_written_stays_beside_those_kept_and_is_kept_once_it_says_something() {
        let on = SharedString::from("pullRequestOpened");
        let mut lines = Lines::default();
        lines.hear(&on, &[filter("title", "fix")], &lacks);
        lines.add("author".into(), "contains".into());
        assert_eq!(values(&lines), ["fix", ""]);
        let id = lines.lines[1].id;
        assert_eq!(
            lines.set(id, filter("author", " ana "), false, &lacks),
            None
        );
        let kept = lines.set(id, filter("author", " ana "), true, &lacks);
        assert_eq!(
            kept,
            Some(vec![filter("title", "fix"), filter("author", "ana")])
        );
        // Heard back as it was kept, it stays as it is written.
        lines.hear(&on, &kept.unwrap(), &lacks);
        assert_eq!(values(&lines), ["fix", " ana "]);
    }

    #[test]
    fn one_emptied_over_what_was_kept_leaves_that_as_it_was_until_it_is_taken_away() {
        let on = SharedString::from("issueOpened");
        let mut lines = Lines::default();
        lines.hear(
            &on,
            &[filter("title", "fix"), filter("label", "bug")],
            &lacks,
        );
        let (first, second) = (lines.lines[0].id, lines.lines[1].id);
        assert_eq!(lines.set(first, filter("title", ""), true, &lacks), None);
        assert_eq!(lines.set(second, filter("label", "ui"), true, &lacks), None);
        assert_eq!(
            lines.remove(first, &lacks),
            Some(vec![filter("label", "ui")])
        );
    }

    #[test]
    fn filters_changed_elsewhere_or_another_event_are_read_again() {
        let mut lines = Lines::default();
        lines.hear(&"a".into(), &[filter("title", "fix")], &lacks);
        lines.add("author".into(), "contains".into());
        lines.hear(&"a".into(), &[filter("title", "feat")], &lacks);
        assert_eq!(values(&lines), ["feat"]);
        lines.add("author".into(), "contains".into());
        lines.hear(&"b".into(), &[filter("title", "feat")], &lacks);
        assert_eq!(values(&lines), ["feat"]);
    }
}
