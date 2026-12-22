//! `screens/ProjectRules`' `ProjectTaskRules`: what a project's task does when it is finished, as the Finished sentence of
//! its rules, said as the rules say it and changed in place: how it ends, and how its branch and its pull request are
//! named and described. Its other sentence, what happens as an agent's usage runs out, is said where [`Limits`] are given:
//! Althar's own Tasks say it as rows, and give none.

use std::{collections::HashMap, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    foundations::{LimitPolicy, TaskEnd, device::device},
    primitives::{
        Menu, MenuCheckboxItem, MenuGroup, MenuRadioGroup, MenuRadioItem, MenuSeparator, Popover,
    },
};
use althar_kit_setup::{
    NamingRule, NamingRuleText, RepositoryNaming, RepositoryTemplate, TemplateSources,
    charter::{Charter, ChoiceWord, ChoiceWordOption, ChoiceWordProps, Clause, RuleWord},
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window};
use serde::Deserialize;

static STYLES: Module = Module::new("screens/ProjectRules/ProjectRules.module.css");

const ENDS: [TaskEnd; 4] = [
    TaskEnd::DraftPr,
    TaskEnd::ReadyPr,
    TaskEnd::PushOnly,
    TaskEnd::KeepHere,
];

const LIMITS: [LimitPolicy; 3] = [LimitPolicy::Move, LimitPolicy::Wait, LimitPolicy::Ask];

type Example = Rc<dyn Fn(&str) -> String>;
type Given = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type Limited = Rc<dyn Fn(LimitPolicy, &mut Window, &mut App)>;
type Rotated = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Allowed = Rc<dyn Fn(SharedString, Vec<SharedString>, &mut Window, &mut App)>;
type Ended = Rc<dyn Fn(TaskEnd, &mut Window, &mut App)>;

/// How branches or titles are named: the person's pattern over each repository's.
#[derive(Clone)]
pub struct Naming {
    pub value: Option<SharedString>,
    pub error: Option<SharedString>,
    pub example_of: Example,
    pub fallback: SharedString,
    pub repositories: Vec<RepositoryNaming>,
    pub on_change: Given,
}

impl Naming {
    /// The pattern every name follows; none where the repositories each say their own.
    fn shown(&self) -> Option<SharedString> {
        if self.value.is_some() {
            return self.value.clone();
        }
        let mut patterns = self.repositories.iter().map(|one| {
            one.found
                .as_ref()
                .map_or(&self.fallback, |found| &found.pattern)
        });
        let first = patterns.next().unwrap_or(&self.fallback);
        patterns.all(|one| one == first).then(|| first.clone())
    }
}

/// An agent with more than one account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AgentAccounts {
    pub id: SharedString,
    pub name: SharedString,
    pub accounts: Vec<AgentAccount>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AgentAccount {
    pub id: SharedString,
    pub label: SharedString,
}

/// What happens as an agent's usage runs out, and the accounts its work runs on.
#[derive(Clone)]
pub struct Limits {
    pub limit: LimitPolicy,
    pub on_limit: Limited,
    /// The agents with more than one account. Without any, the accounts aren't said.
    pub agents: Vec<AgentAccounts>,
    /// Whether work goes on with an agent's next account when one runs out.
    pub rotate: bool,
    pub on_rotate: Rotated,
    /// The accounts the project may use, by agent; an agent not named may use every one.
    pub allowed: HashMap<SharedString, Vec<SharedString>>,
    pub on_allowed: Allowed,
}

/// What a project's task does when it is finished.
#[derive(IntoElement)]
pub struct ProjectTaskRules {
    id: ElementId,
    heading_level: u8,
    end: TaskEnd,
    branches: Naming,
    titles: Naming,
    templates: Vec<RepositoryTemplate>,
    on_end: Option<Ended>,
    limits: Option<Limits>,
}

impl ProjectTaskRules {
    pub fn new(
        id: impl Into<ElementId>,
        end: TaskEnd,
        branches: Naming,
        titles: Naming,
        templates: Vec<RepositoryTemplate>,
    ) -> ProjectTaskRules {
        ProjectTaskRules {
            id: id.into(),
            heading_level: 2,
            end,
            branches,
            titles,
            templates,
            on_end: None,
            limits: None,
        }
    }

    /// The rank of the sentence's label, under the section's own title.
    pub fn heading_level(mut self, rank: u8) -> ProjectTaskRules {
        self.heading_level = rank;
        self
    }

    /// Says what happens as usage runs out too.
    pub fn limits(mut self, limits: Limits) -> ProjectTaskRules {
        self.limits = Some(limits);
        self
    }

    pub fn on_end_change(
        mut self,
        on: impl Fn(TaskEnd, &mut Window, &mut App) + 'static,
    ) -> ProjectTaskRules {
        self.on_end = Some(Rc::new(on));
        self
    }
}

/// What a name or a description opens: its name, what it is, then the setting.
fn opened(label: &str, note: &str, setting: impl IntoElement) -> El {
    El::new()
        .child(el(&STYLES, "popLabel").tag("span").text(label.to_owned()))
        .child(el(&STYLES, "popNote").tag("span").text(note.to_owned()))
        .element(setting)
}

/// A name as the sentence has it: what the pattern makes for an example task, in the code's type; or, where the
/// repositories each say their own, that. It opens the pattern, with where each repository's comes from.
fn name_word(id: ElementId, rule: Naming, each: &str, label: &str, note: &str) -> Popover {
    let shown = rule.shown();
    let word = match &shown {
        None => each.to_owned(),
        Some(pattern) => (rule.example_of)(pattern),
    };
    let (example, given) = (rule.example_of.clone(), rule.on_change.clone());
    let mut naming = NamingRule::new(
        (id.clone(), "rule"),
        rule.value,
        move |pattern| example(pattern),
        rule.fallback,
        rule.repositories,
    )
    .text(NamingRuleText {
        field: Some(label.to_owned().into()),
    })
    .on_change(move |pattern, window, cx| given(pattern, window, cx));
    if let Some(error) = rule.error {
        naming = naming.error(error);
    }
    Popover::new(
        (id.clone(), "popover"),
        RuleWord::new((id, "word"), word).mono(shown.is_some()),
        label.to_owned(),
    )
    .width(400.)
    .child(opened(label, note, naming))
}

impl Limits {
    fn clause(self, id: ElementId, rank: u8) -> Clause {
        let t = words().kit.screens.project_rules(device().this);
        let words_of = |limit: LimitPolicy| match limit {
            LimitPolicy::Move => &t.limits.limit.r#move,
            LimitPolicy::Wait => &t.limits.limit.wait,
            LimitPolicy::Ask => &t.limits.limit.ask,
        };
        let now = words_of(self.limit);
        let on = self.on_limit.clone();
        let choice = ChoiceWord::new(
            (id.clone(), "limit"),
            ChoiceWordProps {
                word: now.word.clone().into(),
                label: t.limits.label.clone().into(),
                value: self.limit.as_str().into(),
                options: LIMITS
                    .into_iter()
                    .map(|one| ChoiceWordOption {
                        value: one.as_str().into(),
                        title: words_of(one).title.clone().into(),
                        note: Some(words_of(one).note.clone().into()),
                    })
                    .collect(),
                ..ChoiceWordProps::default()
            },
        )
        .on_change(move |value, window, cx| {
            if let Some(limit) = LIMITS.into_iter().find(|one| one.as_str() == value) {
                on(limit, window, cx);
            }
        });
        let rotating = self.rotate && !self.agents.is_empty();
        let mut clause = Clause::new(id.clone(), t.label.limits.clone())
            .heading_level(rank)
            .words(if rotating {
                t.limits.rotating.clone()
            } else {
                t.limits.when.clone()
            })
            .inline(choice)
            .words(now.after.clone().unwrap_or_default())
            .words(t.stop.clone());
        for agent in &self.agents {
            clause = clause
                .words(t.accounts.works(&agent.name))
                .inline(self.accounts(&id, agent))
                .words(t.stop.clone());
        }
        clause
    }

    /// The accounts of an agent the project may use, those still there; with none, as when the one named was removed,
    /// every one, as work runs.
    fn on(&self, agent: &AgentAccounts) -> Vec<SharedString> {
        let every = || agent.accounts.iter().map(|account| account.id.clone());
        let named: Vec<SharedString> = match self.allowed.get(&agent.id) {
            Some(allowed) => every().filter(|id| allowed.contains(id)).collect(),
            None => Vec::new(),
        };
        if named.is_empty() {
            every().collect()
        } else {
            named
        }
    }

    /// Its accounts' names, which open which it may use, and in what order work takes them.
    fn accounts(&self, id: &ElementId, agent: &AgentAccounts) -> Menu {
        let t = words().kit.screens.project_rules(device().this);
        let on = self.on(agent);
        let used = (agent.accounts.iter())
            .filter(|account| on.contains(&account.id))
            .take(if self.rotate { usize::MAX } else { 1 })
            .map(|account| account.label.as_ref())
            .collect::<Vec<_>>();
        let id: ElementId = (id.clone(), agent.id.clone()).into();
        let uses = MenuGroup::new(t.accounts.uses.clone()).children(agent.accounts.iter().map(
            |account| {
                let checked = on.contains(&account.id);
                let (change, of, own) = (
                    self.on_allowed.clone(),
                    agent.id.clone(),
                    account.id.clone(),
                );
                let (every, on) = (agent.accounts.clone(), on.clone());
                MenuCheckboxItem::new(account.label.clone(), checked)
                    // The last one on stays on: work has to run on something.
                    .disabled(checked && on.len() == 1)
                    .keep_open(true)
                    .on_checked_change(move |now, window, cx| {
                        let next = (every.iter().map(|account| account.id.clone()))
                            .filter(|id| if *id == own { now } else { on.contains(id) })
                            .collect();
                        change(of.clone(), next, window, cx);
                    })
            },
        ));
        let ways = &words().kit.setup.account_strategies;
        let rotate = self.on_rotate.clone();
        let order = MenuRadioGroup::new(
            t.accounts.rotation.clone(),
            if self.rotate { "most_room" } else { "first" },
        )
        .on_change(move |way, window, cx| rotate(way != "first", window, cx))
        .children(
            [
                ("first", ways.first.label, ways.first.note),
                ("most_room", ways.most_room.label, ways.most_room.note),
                ("least_room", ways.least_room.label, ways.least_room.note),
                ("random", ways.random.label, ways.random.note),
                ("in_order", ways.in_order.label, ways.in_order.note),
            ]
            .map(|(value, label, note)| MenuRadioItem::new(value, label).description(note)),
        );
        Menu::new(
            (id.clone(), "accounts"),
            RuleWord::new((id, "word"), used.join(&t.accounts.and_then)),
            t.accounts.label(&agent.name),
        )
        .width(300.)
        .note(t.accounts.note.clone())
        .child(uses)
        .child(MenuSeparator::new())
        .child(order)
    }
}

impl RenderOnce for ProjectTaskRules {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.into_el()
    }
}

impl ProjectTaskRules {
    /// The sentence as an element, to be seen by the selectors of what holds it (`.finished li`).
    pub fn into_el(self) -> El {
        let t = words().kit.screens.project_rules(device().this);
        let id = self.id;
        let sub = |name: &'static str| -> ElementId { (id.clone(), name).into() };
        let end = self.end;
        let words_of = |end: TaskEnd| match end {
            TaskEnd::DraftPr => &t.finished.end.draft,
            TaskEnd::ReadyPr => &t.finished.end.ready,
            TaskEnd::PushOnly => &t.finished.end.none,
            TaskEnd::KeepHere => &t.finished.end.here,
        };
        // Its branch, pushed or kept here: no pull request opens by itself.
        let push_only = matches!(end, TaskEnd::PushOnly | TaskEnd::KeepHere);
        let with = self
            .templates
            .iter()
            .filter(|one| one.path.is_some())
            .count();
        let template_word = if with == 0 {
            &t.templates.none
        } else if with == self.templates.len() {
            &t.templates.every
        } else {
            &t.templates.some
        };
        let mut ending = ChoiceWord::new(
            sub("end"),
            ChoiceWordProps {
                word: words_of(end).word.clone().into(),
                label: t.finished.label.clone().into(),
                note: Some(t.finished.note.clone().into()),
                value: end.as_str().into(),
                options: ENDS
                    .into_iter()
                    .map(|one| ChoiceWordOption {
                        value: one.as_str().into(),
                        title: words_of(one).title.clone().into(),
                        note: Some(words_of(one).note.clone().into()),
                    })
                    .collect(),
                ..ChoiceWordProps::default()
            },
        );
        if let Some(on) = self.on_end {
            ending = ending.on_change(move |value, window, cx| {
                if let Some(end) = ENDS.into_iter().find(|one| one.as_str() == value) {
                    on(end, window, cx);
                }
            });
        }
        let opens = match end {
            TaskEnd::KeepHere => &t.finished.keeps,
            TaskEnd::PushOnly => &t.finished.pushes,
            _ => &t.finished.opens,
        };
        let named = if end == TaskEnd::PushOnly {
            &t.finished.named
        } else {
            &t.finished.on_branch
        };
        let titled = if push_only {
            &t.finished.pr_titled
        } else {
            &t.finished.titled
        };
        let templates = Popover::new(
            sub("templates"),
            RuleWord::new(sub("templates-word"), template_word.clone()),
            t.templates.label.clone(),
        )
        .width(380.)
        .child(opened(
            &t.templates.label,
            &t.templates.note,
            TemplateSources::new(sub("template-sources"), self.templates),
        ));
        let clause = Clause::new(sub("finished"), t.label.finished.clone())
            .heading_level(self.heading_level)
            .apart(true)
            .words(opens.clone())
            .inline(ending)
            .words(named.clone())
            .inline(name_word(
                sub("branches"),
                self.branches,
                &t.branches.each,
                &t.branches.label,
                &t.branches.note,
            ))
            .words(titled.clone())
            .inline(name_word(
                sub("titles"),
                self.titles,
                &t.titles.each,
                &t.titles.label,
                &t.titles.note,
            ))
            .words(t.finished.described.clone())
            .inline(templates)
            .words(t.stop.clone());
        let mut charter = Charter::new(sub("charter")).clause(clause);
        if let Some(limits) = self.limits {
            charter = charter.clause(limits.clause(sub("limits"), self.heading_level));
        }
        el(&STYLES, "rules").child(charter.into_el())
    }
}
