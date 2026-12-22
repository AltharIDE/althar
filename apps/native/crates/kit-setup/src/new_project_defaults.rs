//! `setup/NewProjectDefaults`: what the rules of a project start with when it is made, as rows of the Settings tab:
//! how a task ends, what it pushes, posts, resolves and moves along, what an explicitly requested review after merge
//! brings back, what an account running out does. Only a project made from now on starts with them. Where a project's
//! own value is another, the row says so under its line (`differs`).
//!
//! It has no CSS module of its own: it is rows ([`SettingRow`], [`SettingSwitch`]) and a [`Select`] and a
//! [`LinkButton`] in them. `setup/Accounts/strategy` is not ported natively: its one table, the account strategies' keys
//! and words (`kit.setup.accountStrategies`), is read here as [`ACCOUNT_STRATEGIES`], the only part of it this needs.
//! The web's `text` prop (words overridden by a caller) is not carried: no story or screen here gives one.

use std::{collections::HashMap, rc::Rc};

use althar_kit::{
    css::El,
    foundations::{Icon, IconName, device::device},
    primitives::{LinkButton, Select, SelectOption},
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};
use serde::{Deserialize, Serialize};

use crate::{Bit, Said, SettingList, SettingRow, SettingSwitch};

/// What happens to the work when an agent's account runs out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NewUsageLimit {
    #[default]
    Move,
    Wait,
    Ask,
}

/// How a task ends when its plan doesn't say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NewTaskEnd {
    #[default]
    Draft,
    Ready,
    None,
    Here,
}

/// What an explicitly requested review after merge brings back: only major findings, every one, or no review.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AfterMergeReview {
    #[default]
    Major,
    All,
    None,
}

/// How new conversations choose among an agent's allowed accounts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStrategy {
    First,
    #[default]
    MostRoom,
    LeastRoom,
    Random,
    InOrder,
}

/// `accountStrategies`: each key, its label and its line, in the table's order.
pub fn account_strategies() -> [(AccountStrategy, &'static str, &'static str); 5] {
    let t = &words().kit.setup.account_strategies;
    [
        (AccountStrategy::First, t.first.label, t.first.note),
        (
            AccountStrategy::MostRoom,
            t.most_room.label,
            t.most_room.note,
        ),
        (
            AccountStrategy::LeastRoom,
            t.least_room.label,
            t.least_room.note,
        ),
        (AccountStrategy::Random, t.random.label, t.random.note),
        (AccountStrategy::InOrder, t.in_order.label, t.in_order.note),
    ]
}

/// What a project starts with: the rows' values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewProjectDefaultsValue {
    pub end: NewTaskEnd,
    pub push_commits: bool,
    pub post_screenshots: bool,
    pub resolve_conflicts: bool,
    pub move_issues: bool,
    pub usage_limit: NewUsageLimit,
    pub rotate_accounts: bool,
    pub account_strategy: AccountStrategy,
    pub after_merge_review: AfterMergeReview,
}

/// What a project starts with where nothing was chosen, which a row goes back to.
pub const NEW_PROJECT_DEFAULT: NewProjectDefaultsValue = NewProjectDefaultsValue {
    end: NewTaskEnd::Draft,
    push_commits: true,
    post_screenshots: false,
    resolve_conflicts: true,
    move_issues: true,
    usage_limit: NewUsageLimit::Move,
    rotate_accounts: true,
    account_strategy: AccountStrategy::MostRoom,
    after_merge_review: AfterMergeReview::Major,
};

impl Default for NewProjectDefaultsValue {
    fn default() -> Self {
        NEW_PROJECT_DEFAULT
    }
}

/// What changed; the rest stays (`Partial<NewProjectDefaultsValue>`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProjectDefaultsChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<NewTaskEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_commits: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_screenshots: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve_conflicts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_issues: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_limit: Option<NewUsageLimit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate_accounts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_strategy: Option<AccountStrategy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_merge_review: Option<AfterMergeReview>,
}

impl NewProjectDefaultsValue {
    /// The value with a change made, as `{ ...was, ...change }`.
    pub fn with(self, change: NewProjectDefaultsChange) -> NewProjectDefaultsValue {
        NewProjectDefaultsValue {
            end: change.end.unwrap_or(self.end),
            push_commits: change.push_commits.unwrap_or(self.push_commits),
            post_screenshots: change.post_screenshots.unwrap_or(self.post_screenshots),
            resolve_conflicts: change.resolve_conflicts.unwrap_or(self.resolve_conflicts),
            move_issues: change.move_issues.unwrap_or(self.move_issues),
            usage_limit: change.usage_limit.unwrap_or(self.usage_limit),
            rotate_accounts: change.rotate_accounts.unwrap_or(self.rotate_accounts),
            account_strategy: change.account_strategy.unwrap_or(self.account_strategy),
            after_merge_review: change.after_merge_review.unwrap_or(self.after_merge_review),
        }
    }
}

type Told = Rc<dyn Fn(NewProjectDefaultsChange, &mut Window, &mut App)>;

/// The rows a new project's rules start from.
#[derive(IntoElement)]
pub struct NewProjectDefaults {
    id: ElementId,
    value: NewProjectDefaultsValue,
    on_change: Option<Told>,
    /// Under a row's line, where projects have another value: who has what, and the way to bring them in line.
    differs: HashMap<&'static str, gpui_kit::AnyElement>,
    /// What each of those says, in words: what its row's switch is described by, with the row's line.
    differs_said: HashMap<&'static str, String>,
}

impl NewProjectDefaults {
    pub fn new(id: impl Into<ElementId>, value: NewProjectDefaultsValue) -> NewProjectDefaults {
        NewProjectDefaults {
            id: id.into(),
            value,
            on_change: None,
            differs: HashMap::new(),
            differs_said: HashMap::new(),
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(NewProjectDefaultsChange, &mut Window, &mut App) + 'static,
    ) -> NewProjectDefaults {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// What projects have instead, under the line of the row `key` (`end`, `pushCommits`, …).
    pub fn differs(mut self, key: &'static str, said: impl IntoElement) -> NewProjectDefaults {
        self.differs.insert(key, said.into_any_element());
        self
    }

    /// The words of what [`NewProjectDefaults::differs`] draws under the row `key`, as the web's `aria-describedby`
    /// reads the note's text: a switch there is described by its line and these.
    pub fn differs_said(
        mut self,
        key: &'static str,
        words: impl Into<String>,
    ) -> NewProjectDefaults {
        self.differs_said.insert(key, words.into());
        self
    }
}

/// A line: what the choice does, and, away from the start, the way back; then what projects have instead.
fn note(line: Option<El>, plain: &str, other: Option<gpui_kit::AnyElement>) -> Option<Said> {
    match (line, other) {
        (None, None) if plain.is_empty() => None,
        // A node, as the web's fragment is, so the row shows every sentence of it rather than the first and an ⓘ.
        (None, None) => Some(Said::Line(vec![Bit::Words(plain.to_owned().into())])),
        (line, other) => {
            let both = line.is_some() || !plain.is_empty();
            let mut el = El::new().tag("span");
            el = match line {
                Some(line) => el.child(line),
                // Nothing for no words, as the web draws nothing for `''`: an empty run would take a line.
                None if plain.is_empty() => el,
                None => el.text(plain.to_owned()),
            };
            if both && other.is_some() {
                el = el.child(El::new().tag("br"));
            }
            if let Some(other) = other {
                el = el.element(other);
            }
            Some(Said::Element(el.into_any_element()))
        }
    }
}

impl RenderOnce for NewProjectDefaults {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.new_project_defaults(device().this);
        let id = self.id.clone();
        let value = self.value;
        let told = self.on_change.clone();
        let tell = move |change: NewProjectDefaultsChange| {
            let told = told.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(told) = &told {
                    told(change, window, cx);
                }
            }
        };

        // A row with a choice of words at the end.
        let mut choose =
            |key: &'static str,
             glyph: IconName,
             title: String,
             choices: Vec<(SharedString, String, String)>,
             chosen: SharedString,
             start: SharedString,
             pick: Rc<dyn Fn(&str) -> NewProjectDefaultsChange>| {
                let (line, label_of) = {
                    let note_of = choices
                        .iter()
                        .find(|(value, ..)| *value == chosen)
                        .map(|(_, _, note)| note.clone())
                        .unwrap_or_default();
                    let start_label = choices
                        .iter()
                        .find(|(value, ..)| *value == start)
                        .map(|(_, label, _)| label.clone())
                        .unwrap_or_default();
                    (note_of, start_label)
                };
                let link = (chosen != start).then(|| {
                    let tell = tell.clone();
                    let pick = pick.clone();
                    let start = start.clone();
                    LinkButton::new((id.clone(), format!("reset-{key}")), t.reset(&label_of))
                        .on_click(move |_, window, cx| tell(pick(&start))(window, cx))
                });
                let line_el = link.map(|link| {
                    El::new()
                        .tag("span")
                        .text(line.clone())
                        .text(" ")
                        .inline(link)
                });
                let other = self.differs.remove(key);
                let said = note(line_el, &line, other);
                let (select_id, tell, pick) =
                    ((id.clone(), format!("select-{key}")), tell.clone(), pick);
                let control_title = title.clone();
                let mut row = SettingRow::new((id.clone(), key), title, move |_, _, _| {
                    Select::new(
                        select_id,
                        choices
                            .iter()
                            .map(|(value, label, _)| SelectOption {
                                value: value.clone(),
                                label: label.clone().into(),
                                disabled: false,
                            })
                            .collect(),
                        Some(chosen),
                    )
                    .label(control_title)
                    .width(250.)
                    .on_change(move |next, window, cx| tell(pick(&next))(window, cx))
                    .into_any_element()
                })
                .glyph(Icon::new(glyph).size(15.));
                if let Some(said) = said {
                    row = row.note(said);
                }
                row
            };

        let end = {
            let o = &t.end.options;
            let all = [
                (NewTaskEnd::Draft, "draft", &o.draft),
                (NewTaskEnd::Ready, "ready", &o.ready),
                (NewTaskEnd::None, "none", &o.none),
                (NewTaskEnd::Here, "here", &o.here),
            ];
            let keys = all.map(|(e, k, _)| (e, k));
            let key_of = |end: NewTaskEnd| keys.iter().find(|(e, _)| *e == end).unwrap().1;
            choose(
                "end",
                IconName::Pr,
                t.end.title.clone(),
                all.iter()
                    .map(|(_, key, w)| ((*key).into(), w.label.clone(), w.note.clone()))
                    .collect(),
                key_of(value.end).into(),
                key_of(NEW_PROJECT_DEFAULT.end).into(),
                Rc::new(move |key| NewProjectDefaultsChange {
                    end: keys.iter().find(|(_, k)| *k == key).map(|(e, _)| *e),
                    ..Default::default()
                }),
            )
        };
        let review = {
            let o = &t.after_merge_review.options;
            let all = [
                (AfterMergeReview::Major, "major", &o.major),
                (AfterMergeReview::All, "all", &o.all),
                (AfterMergeReview::None, "none", &o.none),
            ];
            let keys = all.map(|(e, k, _)| (e, k));
            let key_of = |v: AfterMergeReview| keys.iter().find(|(e, _)| *e == v).unwrap().1;
            choose(
                "afterMergeReview",
                IconName::After,
                t.after_merge_review.title.clone(),
                all.iter()
                    .map(|(_, key, w)| ((*key).into(), w.label.clone(), w.note.clone()))
                    .collect(),
                key_of(value.after_merge_review).into(),
                key_of(NEW_PROJECT_DEFAULT.after_merge_review).into(),
                Rc::new(move |key| NewProjectDefaultsChange {
                    after_merge_review: keys.iter().find(|(_, k)| *k == key).map(|(e, _)| *e),
                    ..Default::default()
                }),
            )
        };
        let limit = {
            let o = &t.usage_limit.options;
            let all = [
                (NewUsageLimit::Move, "move", &o.r#move),
                (NewUsageLimit::Wait, "wait", &o.wait),
                (NewUsageLimit::Ask, "ask", &o.ask),
            ];
            let keys = all.map(|(e, k, _)| (e, k));
            let key_of = |v: NewUsageLimit| keys.iter().find(|(e, _)| *e == v).unwrap().1;
            choose(
                "usageLimit",
                IconName::Load,
                t.usage_limit.title.clone(),
                all.iter()
                    .map(|(_, key, w)| ((*key).into(), w.label.clone(), w.note.clone()))
                    .collect(),
                key_of(value.usage_limit).into(),
                key_of(NEW_PROJECT_DEFAULT.usage_limit).into(),
                Rc::new(move |key| NewProjectDefaultsChange {
                    usage_limit: keys.iter().find(|(_, k)| *k == key).map(|(e, _)| *e),
                    ..Default::default()
                }),
            )
        };
        let strategy = {
            let all = account_strategies();
            let key_of = |v: AccountStrategy| {
                serde_json::to_value(v)
                    .ok()
                    .and_then(|key| key.as_str().map(str::to_owned))
                    .unwrap_or_default()
            };
            choose(
                "accountStrategy",
                IconName::Reload,
                t.account_strategy.title.clone(),
                all.iter()
                    .map(|(v, label, note)| {
                        (key_of(*v).into(), (*label).to_owned(), (*note).to_owned())
                    })
                    .collect(),
                key_of(value.account_strategy).into(),
                key_of(NEW_PROJECT_DEFAULT.account_strategy).into(),
                Rc::new(move |key| NewProjectDefaultsChange {
                    account_strategy: serde_json::from_value(serde_json::Value::String(
                        key.to_owned(),
                    ))
                    .ok(),
                    ..Default::default()
                }),
            )
        };

        let mut toggle = |key: &'static str,
                          glyph: IconName,
                          title: &str,
                          line: &str,
                          on: bool,
                          set: fn(bool) -> NewProjectDefaultsChange| {
            let tell = tell.clone();
            let mut switch = SettingSwitch::new(
                (id.clone(), key),
                title.to_owned(),
                on,
                move |next, window, cx| tell(set(next))(window, cx),
            )
            .glyph(Icon::new(glyph).size(15.));
            let other_said = self.differs_said.remove(key);
            if let Some(said) = note(None, line, self.differs.remove(key)) {
                switch = switch.note(said);
                let described = [Some(line), other_said.as_deref()]
                    .into_iter()
                    .flatten()
                    .filter(|words| !words.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !described.is_empty() {
                    switch = switch.described(described);
                }
            }
            switch
        };
        let push = toggle(
            "pushCommits",
            IconName::Up,
            &t.push_commits.title,
            &t.push_commits.note,
            value.push_commits,
            |on| NewProjectDefaultsChange {
                push_commits: Some(on),
                ..Default::default()
            },
        );
        let screenshots = toggle(
            "postScreenshots",
            IconName::Image,
            &t.post_screenshots.title,
            &t.post_screenshots.note,
            value.post_screenshots,
            |on| NewProjectDefaultsChange {
                post_screenshots: Some(on),
                ..Default::default()
            },
        );
        let conflicts = toggle(
            "resolveConflicts",
            IconName::Conflict,
            &t.resolve_conflicts.title,
            &t.resolve_conflicts.note,
            value.resolve_conflicts,
            |on| NewProjectDefaultsChange {
                resolve_conflicts: Some(on),
                ..Default::default()
            },
        );
        let issues = toggle(
            "moveIssues",
            IconName::Issues,
            &t.move_issues.title,
            &t.move_issues.note,
            value.move_issues,
            |on| NewProjectDefaultsChange {
                move_issues: Some(on),
                ..Default::default()
            },
        );
        // The web draws `rotateAccounts` nowhere: it has its words (`t.rotate`) and a glyph, and no row.

        SettingList::new()
            .rows(end)
            .rows(push)
            .rows(screenshots)
            .rows(conflicts)
            .rows(issues)
            .rows(review)
            .rows(limit)
            .rows(strategy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::{app, open, painted};

    /// A choice's note shows whole, both its sentences, as the web's does.
    #[test]
    fn says_all_of_what_a_choice_does() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            crate::setting_parts::InSettingsPage::scrolled(
                Default::default(),
                NewProjectDefaults::new("defaults", NewProjectDefaultsValue::default()),
            )
            .into_any_element()
        });
        let painted = painted(cx);
        assert!(
            painted.contains("Switch accounts when usage runs low."),
            "{painted}"
        );
    }
}
