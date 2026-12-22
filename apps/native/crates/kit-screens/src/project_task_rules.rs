//! `screens/ProjectRules`' `ProjectTaskRules`: what a project's task does when it is finished, as the Finished sentence of
//! its rules, said as the rules say it and changed in place: how it ends, and how its branch and its pull request are
//! named and described.
//!
//! Its other sentence, what happens as an agent's usage runs out, isn't ported: Althar says it as rows of its own.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{TaskEnd, device::device},
    primitives::Popover,
};
use althar_kit_setup::{
    NamingRule, NamingRuleText, RepositoryNaming, RepositoryTemplate, TemplateSources,
    charter::{Charter, ChoiceWord, ChoiceWordOption, ChoiceWordProps, Clause, RuleWord},
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window};

static STYLES: Module = Module::new("screens/ProjectRules/ProjectRules.module.css");

const ENDS: [TaskEnd; 4] = [
    TaskEnd::DraftPr,
    TaskEnd::ReadyPr,
    TaskEnd::PushOnly,
    TaskEnd::KeepHere,
];

type Example = Rc<dyn Fn(&str) -> String>;
type Given = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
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
        }
    }

    /// The rank of the sentence's label, under the section's own title.
    pub fn heading_level(mut self, rank: u8) -> ProjectTaskRules {
        self.heading_level = rank;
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
        el(&STYLES, "rules").child(Charter::new(sub("charter")).clause(clause).into_el())
    }
}
