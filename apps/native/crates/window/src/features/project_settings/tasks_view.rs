//! How a project's tasks start, work and finish (the renderer's `TasksSection.tsx`), each setting a row named plainly,
//! with one short line at most and the rest under its ⓘ. Start: where new tasks start, and the branch they work toward,
//! one row for every repository, a repository set apart only where it differs. While they work: what happens when an
//! agent's account runs out, and, where an agent has several, which this project may use and how one is picked; then what
//! an explicitly requested review after merge brings back. When they finish: the pull request a finished task opens,
//! drawn as GitHub shows it and following this project's own values, then the Finished sentence and the switches every
//! task follows. What few change is folded under them: the review and triage bots its leads hear, and whether the skill
//! and OpenSpec files a task commits may stay in its commits, and be pushed. One that didn't hold says why at its row.

use std::collections::BTreeMap;
use std::rc::Rc;

use althar_contract::{
    AccountStrategy, AfterMergeRule, AgentStatus, ProjectRepository, ProjectRulesView,
    RepositoryConventions, TaskEnd, UsageLimit, WorksIn,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Brand, TaskEnd as KitEnd, device::device};
use althar_kit::primitives::{
    BranchSelect, BranchSelectProps, BranchVariant, Button, ButtonSize, ButtonVariant,
    HeadingLevel, LinkButton, Menu, MenuCheckboxItem, MenuGroup, Problem, ProblemSize, Segmented,
    SegmentedOption, Select, SelectOption, Switch,
};
use althar_kit_screens::{Naming, ProjectTaskRules};
use althar_kit_setup::repository_files::repository_files_words;
use althar_kit_setup::task_previews::{
    PreviewIssue, PullRequestPreview, PullRequestPreviewProps, PullRequestPreviewSample,
};
use althar_kit_setup::{
    Bit, Found, RepositoryNaming, RepositoryTemplate, Said, SettingGroup, SettingList, SettingMore,
    SettingNote, SettingNoteTone, SettingRow, SettingSwitch,
};
use althar_words::words;
use gpui_kit::{AnyElement, ElementId, IntoElement as _, ParentElement as _, SharedString};
use serde_json::json;

use super::code_view::OnManage;
use super::finish::{Finish, finish_of};
use super::model::{Looked, ProjectSettingsModel, RepositoryFile};
use crate::features::rules::model::{Change, RulesModel, one};
use crate::features::settings::choices::alike;
use crate::features::settings::sections_view::sample_seal;
use crate::model::State;
use crate::shared::repositories::work_toward::WorkToward;
use crate::shared::words::names::{NameKind, fill_pattern};

static STYLES: Module = Module::new("renderer/features/projectSettings/TasksSection.module.css");

/// Althar's own patterns, where a repository's docs say nothing and the person set none.
const OWN_BRANCH: &str = "althar/{key}-{slug}";
const OWN_TITLE: &str = "{title}";

const STRATEGIES: [AccountStrategy; 5] = [
    AccountStrategy::First,
    AccountStrategy::MostRoom,
    AccountStrategy::LeastRoom,
    AccountStrategy::Random,
    AccountStrategy::InOrder,
];

/// Where a change to the rules' own sentences was last made from here, so why it didn't hold is said there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangedAt {
    Limits,
    Finished,
}

/// What of the section is the person's look at it.
#[derive(Clone, Debug, Default)]
pub struct TasksLook {
    changed_at: Option<ChangedAt>,
    /// Repositories set apart, each its own row; until said, they are where their branches differ.
    apart: Option<bool>,
}

/// Why a setting didn't hold, as its row's line.
fn failure(id: &'static str, message: Option<String>) -> Option<Said> {
    message.map(|message| Said::element(Problem::new(id, message).size(ProblemSize::Small)))
}

fn option(value: &'static str, label: &str) -> SelectOption {
    SelectOption {
        value: value.into(),
        label: label.to_owned().into(),
        disabled: false,
    }
}

pub struct Tasks<'a> {
    pub model: &'a Rc<ProjectSettingsModel>,
    /// The project's rules as the rules section has them: how a task ends, how its branches and titles are named, and
    /// what happens when an account runs out.
    pub rules: &'a RulesModel,
    pub toward: &'a Rc<WorkToward>,
    /// Its repositories, for what new tasks work toward in each; none until they are read.
    pub repositories: Option<Rc<Vec<ProjectRepository>>>,
    pub look: &'a State<TasksLook>,
    /// Whether the seal goes on its pull requests.
    pub seal: bool,
    /// Opens Code and issues, where its host is connected.
    pub on_code: OnManage,
}

/// A repository as Work toward reads it: its default branch, and the branch its new tasks work toward.
struct Toward<'a> {
    repository: &'a ProjectRepository,
    fallback: String,
    branch: String,
    failed: Option<String>,
}

impl Tasks<'_> {
    pub fn draw(&self) -> Vec<AnyElement> {
        let Some(rules) = self.model.rules() else {
            return Vec::new();
        };
        vec![
            self.start(&rules).into_any_element(),
            self.work(&rules).into_any_element(),
            self.finish(&rules).into_any_element(),
        ]
    }

    fn rule_failed(&self, rule: &str) -> Option<String> {
        self.model
            .rule_failed()
            .filter(|failed| failed.rule == rule)
            .map(|failed| failed.message)
    }

    fn rules_failed(&self, at: ChangedAt) -> Option<String> {
        (self.look.read(|look| look.changed_at) == Some(at))
            .then(|| self.rules.error())
            .flatten()
    }

    /// Changes the rules from one of its places, where why it didn't hold is said.
    fn changes(&self, at: ChangedAt) -> impl Fn(Change) + Clone + 'static {
        let (rules, look) = (self.rules.clone(), self.look.clone());
        move |change| {
            look.update(|look| look.changed_at = Some(at));
            rules.set(change);
        }
    }

    /* ---- how they start ---- */

    fn start(&self, rules: &ProjectRulesView) -> SettingGroup {
        let t = &words().app.settings.project_tasks;
        let (model, works_in) = (self.model.clone(), rules.works_in);
        let mut rows = SettingList::new().rows(
            SettingRow::new("works-in", t.works_in.title, move |_, _, _| {
                Segmented::new(
                    "works-in-choice",
                    vec![
                        SegmentedOption::new("checkout", t.works_in.local),
                        SegmentedOption::new("worktree", t.works_in.worktree),
                    ],
                    Some(works_in.as_str().into()),
                )
                .label(t.works_in.title)
                .on_change(move |value, _, _| {
                    model.set_works_in(&if value.as_ref() == "checkout" {
                        WorksIn::Checkout
                    } else {
                        WorksIn::Worktree
                    });
                })
                .into_any_element()
            })
            .note(
                failure("works-in-failed", self.rule_failed("worksIn")).unwrap_or_else(|| {
                    if works_in == WorksIn::Checkout {
                        t.works_in.line.checkout.into()
                    } else {
                        t.works_in.line.worktree.into()
                    }
                }),
            )
            .more(t.works_in.more),
        );
        for row in self.toward_rows() {
            rows = rows.rows(row);
        }
        SettingGroup::new("tasks-start", t.start)
            .heading_level(HeadingLevel::H3)
            .child(rows)
    }

    /// The branch new tasks work toward: one row for every repository, its branch for all of them while they share one.
    /// Set apart, or once one differs, a row each in under it.
    fn toward_rows(&self) -> Vec<SettingRow> {
        let t = words().app.settings.project_tasks.work_toward;
        let all = self.repositories.clone().unwrap_or_default();
        let each: Vec<Toward<'_>> = all
            .iter()
            .map(|repository| {
                let fallback = repository
                    .default_branch
                    .clone()
                    .unwrap_or_else(|| "main".to_owned());
                Toward {
                    branch: self
                        .toward
                        .shown(&repository.id, repository.work_toward.as_deref())
                        .unwrap_or_else(|| fallback.clone()),
                    failed: self
                        .toward
                        .failed()
                        .filter(|failed| failed.repository_id == repository.id)
                        .map(|failed| failed.message),
                    fallback,
                    repository,
                }
            })
            .collect();
        let Some(first) = each.first() else {
            return Vec::new();
        };
        let same = each.iter().all(|one| one.branch == first.branch);
        // Opened on a project whose repositories already differ, they stay apart as the person brings them together.
        if !same && self.look.read(|look| look.apart.is_none()) {
            self.look.update(|look| look.apart = Some(true));
        }
        let several = each.len() > 1;
        let open = several && (!same || self.look.read(|look| look.apart == Some(true)));
        let head = if same {
            let every: Vec<_> = each.iter().collect();
            let select = self.branch("toward-all", t.title.to_owned(), &every);
            SettingRow::new("toward", t.title, move |_, _, _| select.into_any_element())
        } else {
            SettingRow::new("toward", t.title, |_, _, _| El::new().into_any_element())
        }
        .more(t.more);
        let head = if several {
            let said = if same {
                t.all(each.len() as f64)
            } else {
                t.each.to_owned()
            };
            let mut line = vec![Bit::Words(said.into())];
            if same {
                let look = self.look.clone();
                line.push(Bit::Words(" · ".into()));
                line.push(Bit::Inline(
                    LinkButton::new("toward-apart", if open { t.together } else { t.apart })
                        .on_click(move |_, _, _| look.update(|look| look.apart = Some(!open)))
                        .into_any_element(),
                ));
            }
            head.note(Said::Line(line))
        } else {
            match failure("toward-failed", first.failed.clone()) {
                Some(failed) => head.note(failed),
                None => head,
            }
        };
        let mut rows = vec![head];
        if open {
            rows.extend(each.iter().map(|one| {
                let id =
                    ElementId::from(SharedString::from(format!("toward-{}", one.repository.id)));
                let select = self.branch(
                    SharedString::from(format!("toward-branch-{}", one.repository.id)),
                    t.title_in(&one.repository.name),
                    &[one],
                );
                let row = SettingRow::new(id, one.repository.name.clone(), move |_, _, _| {
                    select.into_any_element()
                })
                .indent(true);
                match failure("toward-failed-in", one.failed.clone()) {
                    Some(failed) => row.note(failed),
                    None => row,
                }
            }));
        }
        rows
    }

    /// The branch of some repositories that share one, changed for each of them.
    fn branch(
        &self,
        id: impl Into<ElementId>,
        label: String,
        each: &[&Toward<'_>],
    ) -> BranchSelect {
        let mut branches: Vec<SharedString> = Vec::new();
        for one in each {
            let listed = one.repository.branches.clone();
            for branch in listed.unwrap_or_else(|| vec![one.fallback.clone()]) {
                if !branches.iter().any(|known| *known == branch) {
                    branches.push(branch.into());
                }
            }
        }
        let ids: Vec<(String, String)> = each
            .iter()
            .map(|one| (one.repository.id.clone(), one.fallback.clone()))
            .collect();
        let made = ids.clone();
        let (changing, creating) = (self.toward.clone(), self.toward.clone());
        let first = each.first();
        BranchSelect::new(
            id,
            BranchSelectProps {
                label: label.into(),
                value: first
                    .map(|one| one.branch.clone())
                    .unwrap_or_default()
                    .into(),
                branches,
                default_branch: first.map(|one| one.fallback.clone().into()),
                variant: BranchVariant::Quiet,
                note: Some(words().app.settings.project_tasks.work_toward.keeps.into()),
                ..BranchSelectProps::default()
            },
        )
        .on_change(move |next, _, _| {
            for (id, fallback) in &ids {
                changing.change(id, Some(next.as_ref()).filter(|next| next != fallback));
            }
        })
        .on_create(move |name, _, _| {
            for (id, _) in &made {
                creating.create(id, name.as_ref());
            }
        })
    }

    /* ---- while they work ---- */

    fn work(&self, rules: &ProjectRulesView) -> SettingGroup {
        let t = &words().app.settings.project_tasks;
        let kit = words().kit.screens.project_rules(device().this);
        let limits = &kit.limits.limit;
        let (limit, change) = (rules.usage_limit, self.changes(ChangedAt::Limits));
        let titles = [
            option("move", &limits.r#move.title),
            option("wait", &limits.wait.title),
            option("ask", &limits.ask.title),
        ];
        let note = match limit {
            UsageLimit::Move => &limits.r#move.note,
            UsageLimit::Wait => &limits.wait.note,
            UsageLimit::Ask => &limits.ask.note,
        };
        let mut rows = SettingList::new().rows(
            SettingRow::new("usage-limit", t.limit.title, move |_, _, _| {
                Select::new(
                    "usage-limit-choice",
                    titles.into(),
                    Some(limit.as_str().into()),
                )
                .label(t.limit.title)
                .width(300.)
                .on_change(move |value, _, _| change(one("usageLimit", value.as_ref())))
                .into_any_element()
            })
            .note(
                failure("limits-failed", self.rules_failed(ChangedAt::Limits))
                    .unwrap_or_else(|| note.clone().into()),
            )
            .more(t.limit.more),
        );
        for row in self.accounts(rules) {
            rows = rows.rows(row);
        }
        let defaults = words().kit.setup.new_project_defaults(device().this);
        let after = &defaults.after_merge_review.options;
        let (rule, model) = (rules.after_merge_review, self.model.clone());
        let options = vec![
            option("major", &after.major.label),
            option("all", &after.all.label),
            option("none", &after.none.label),
        ];
        let note = match rule {
            AfterMergeRule::Major => &after.major.note,
            AfterMergeRule::All => &after.all.note,
            AfterMergeRule::None => &after.none.note,
        };
        rows = rows.rows(
            SettingRow::new("after-merge", t.after_merge.title, move |_, _, _| {
                Select::new("after-merge-choice", options, Some(rule.as_str().into()))
                    .label(t.after_merge.title)
                    .width(250.)
                    .on_change(move |value, _, _| {
                        let rule = AfterMergeRule::ALL
                            .iter()
                            .find(|one| one.as_str() == value.as_ref());
                        if let Some(rule) = rule {
                            model.set_after_merge_review(rule);
                        }
                    })
                    .into_any_element()
            })
            .note(
                failure("after-merge-failed", self.rule_failed("afterMergeReview"))
                    .unwrap_or_else(|| note.clone().into()),
            )
            .more(t.after_merge.more),
        );
        SettingGroup::new("tasks-work", t.work)
            .heading_level(HeadingLevel::H3)
            .child(rows)
    }

    /// Where an agent has several accounts: how new conversations pick among them, then, for each such agent, which of
    /// its accounts this project may use. The last one on stays on: work has to run on something.
    fn accounts(&self, rules: &ProjectRulesView) -> Vec<SettingRow> {
        let agents = self.rules.agents();
        let several: Vec<&AgentStatus> = agents
            .iter()
            .filter(|agent| agent.accounts.len() > 1)
            .collect();
        if several.is_empty() {
            return Vec::new();
        }
        let t = &words().app.settings.project_tasks.accounts;
        let defaults = words().kit.setup.new_project_defaults(device().this);
        let said = &words().kit.setup.account_strategies;
        let words_of = |strategy: AccountStrategy| match strategy {
            AccountStrategy::First => (said.first.label, said.first.note),
            AccountStrategy::MostRoom => (said.most_room.label, said.most_room.note),
            AccountStrategy::LeastRoom => (said.least_room.label, said.least_room.note),
            AccountStrategy::Random => (said.random.label, said.random.note),
            AccountStrategy::InOrder => (said.in_order.label, said.in_order.note),
        };
        let title = SharedString::from(defaults.account_strategy.title.clone());
        let options: Vec<SelectOption> = STRATEGIES
            .into_iter()
            .map(|one| option(one.as_str(), words_of(one).0))
            .collect();
        let (strategy, change) = (rules.account_strategy, self.changes(ChangedAt::Limits));
        let label = title.clone();
        let mut rows = vec![
            SettingRow::new("account-strategy", title, move |_, _, _| {
                Select::new(
                    "account-strategy-choice",
                    options,
                    Some(strategy.as_str().into()),
                )
                .label(label)
                .width(230.)
                .on_change(move |value, _, _| {
                    // Every way but the first account's alone goes on to another as one runs out.
                    change(json!({
                        "accountStrategy": value.as_ref(),
                        "rotateAccounts": value.as_ref() != "first",
                    }));
                })
                .into_any_element()
            })
            .note(words_of(strategy).1),
        ];
        let kit = words().kit.screens.project_rules(device().this);
        for agent in several {
            let every: Vec<String> = agent.accounts.iter().map(|one| one.id.clone()).collect();
            // Those named that are still there; with none, as when the one named was removed, every one, as work runs.
            let named: Vec<String> = rules
                .only_accounts
                .as_ref()
                .and_then(|only| only.get(&agent.id))
                .unwrap_or(&every)
                .iter()
                .filter(|id| every.contains(id))
                .cloned()
                .collect();
            let on = if named.is_empty() {
                every.clone()
            } else {
                named
            };
            let names: Vec<&str> = agent
                .accounts
                .iter()
                .filter(|one| on.contains(&one.id))
                .map(|one| one.name.as_str())
                .collect();
            let id = |part: &str| SharedString::from(format!("accounts-{part}-{}", agent.id));
            let note = t.named(&names);
            let mut group = MenuGroup::new(kit.accounts.uses.clone());
            for account in &agent.accounts {
                let checked = on.contains(&account.id);
                let (rules, look) = (self.rules.clone(), self.look.clone());
                let (agent_id, id) = (agent.id.clone(), account.id.clone());
                let (every, on) = (every.clone(), on.clone());
                group = group.child(
                    MenuCheckboxItem::new(account.name.clone(), checked)
                        .disabled(checked && on.len() == 1)
                        .keep_open(true)
                        .on_checked_change(move |now, _, _| {
                            let ids: Vec<String> = every
                                .iter()
                                .filter(|one| if **one == id { now } else { on.contains(one) })
                                .cloned()
                                .collect();
                            look.update(|look| look.changed_at = Some(ChangedAt::Limits));
                            let (agent_id, all) = (agent_id.clone(), ids.len() == every.len());
                            rules.change(move |rules| {
                                Some(one("onlyAccounts", only(rules, &agent_id, &ids, all)))
                            });
                        }),
                );
            }
            let menu = Menu::new(
                id("menu"),
                Button::new(id("open"), t.count(on.len() as f64, every.len() as f64))
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small),
                kit.accounts.label(&agent.name),
            )
            .width(280.)
            .child(group);
            rows.push(
                SettingRow::new(id("row"), t.title(&agent.name), move |_, _, _| {
                    menu.into_any_element()
                })
                .note(note),
            );
        }
        rows
    }

    /* ---- when they finish ---- */

    fn finish(&self, rules: &ProjectRulesView) -> SettingGroup {
        let t = &words().app.settings.project_tasks;
        let mut sentence = el(&STYLES, "finished").child(self.sentence(rules).into_el());
        if let Some(why) = self.rules_failed(ChangedAt::Finished) {
            sentence =
                sentence.element(Problem::new("finished-failed", why).size(ProblemSize::Small));
        }
        let mut rows = SettingList::new().child(sentence);
        for row in self.switches(rules) {
            rows = rows.rows(row);
        }
        let more = El::new()
            .style("display", "grid")
            .style("gap", "18px")
            .element(self.bots(rules))
            .element(self.files(rules));
        SettingGroup::new("tasks-finish", t.finish)
            .heading_level(HeadingLevel::H3)
            .child(self.pull_request(rules))
            .child(rows)
            .child(SettingMore::new("tasks-more", t.more, more))
    }

    /// The pull request a finished task opens, as GitHub shows it, following this project's values; where none opens, why.
    fn pull_request(&self, rules: &ProjectRulesView) -> El {
        let t = &words().app.settings.project_tasks;
        let said = &words().kit.setup.task_preview_sample;
        let base = self
            .repositories
            .as_ref()
            .and_then(|all| all.first())
            .and_then(|first| first.work_toward.clone().or(first.default_branch.clone()));
        let finish = match &self.repositories {
            None => Finish::End(rules.end.unwrap_or(TaskEnd::Draft)),
            Some(all) => finish_of(rules.end, all),
        };
        let end = match &finish {
            Finish::End(end) => alike(end).unwrap_or(KitEnd::DraftPr),
            _ => KitEnd::PushOnly,
        };
        let mut drawn = el(&STYLES, "pullRequest").element(PullRequestPreview::new(
            "pull-request-preview",
            PullRequestPreviewProps {
                end,
                screenshots: rules.post_screenshots,
                issues: rules.move_issues,
                seal: self.seal,
                sample: PullRequestPreviewSample {
                    title: said.title.into(),
                    number: "#212".into(),
                    author: "balazs".into(),
                    commits: 3,
                    base: base.unwrap_or_else(|| "main".to_owned()).into(),
                    branch: "althar/dev-212-retry-checkout".into(),
                    body: said.body.into(),
                    pushed: said.pushed.into(),
                    issue: Some(PreviewIssue {
                        key: "DEV-212".into(),
                        tracker: Brand::Linear,
                    }),
                    facts: sample_seal(),
                },
            },
        ));
        match finish {
            Finish::End(_) => {}
            Finish::Unconnected { host } => {
                let on = self.on_code.clone();
                drawn = drawn.element(
                    SettingNote::new(t.on_branch_unconnected(&host))
                        .tone(SettingNoteTone::Yours)
                        .action(
                            Button::new("connect-host", t.connect(&host))
                                .variant(ButtonVariant::Quiet)
                                .size(ButtonSize::Small)
                                .on_click(move |_, window, cx| on(window, cx)),
                        ),
                );
            }
            Finish::Unknown => drawn = drawn.element(SettingNote::new(t.on_branch_unknown)),
        }
        drawn
    }

    /// The Finished sentence, as the rules say it.
    fn sentence(&self, rules: &ProjectRulesView) -> ProjectTaskRules {
        // The task names are shown for: its key from the project's name.
        let letters: String = self
            .rules
            .project()
            .unwrap_or_default()
            .chars()
            .filter(char::is_ascii_alphabetic)
            .take(3)
            .collect::<String>()
            .to_uppercase();
        let key = format!("{}-128", if letters.len() < 2 { "PROJ" } else { &letters });
        let title = words().app.settings.rules.example_title;
        let naming = |kind: NameKind| {
            let (value, fallback, found): (_, _, fn(&RepositoryConventions) -> _) = match kind {
                NameKind::Branch => (&rules.branch_pattern, OWN_BRANCH, |one| one.branch.clone()),
                NameKind::Title => (&rules.title_pattern, OWN_TITLE, |one| one.title.clone()),
            };
            let (key, rules_model, look) = (key.clone(), self.rules.clone(), self.look.clone());
            Naming {
                value: value.clone().map(Into::into),
                error: self.rules.pattern_error(kind).map(Into::into),
                example_of: Rc::new(move |pattern| {
                    fill_pattern(
                        pattern,
                        &[
                            ("key", key.as_str()),
                            ("slug", "fix-login"),
                            ("title", title),
                        ],
                    )
                }),
                fallback: fallback.into(),
                repositories: rules
                    .conventions
                    .iter()
                    .map(|one| RepositoryNaming {
                        id: one.repository.clone().into(),
                        name: one.repository.clone().into(),
                        found: found(one).map(|found| Found {
                            pattern: found.pattern.into(),
                            from: found.from.into(),
                        }),
                    })
                    .collect(),
                on_change: Rc::new(move |pattern, _, _| {
                    look.update(|look| look.changed_at = Some(ChangedAt::Finished));
                    rules_model.set_pattern(kind, pattern.as_deref());
                }),
            }
        };
        let change = self.changes(ChangedAt::Finished);
        ProjectTaskRules::new(
            "task-rules",
            rules
                .end
                .as_ref()
                .and_then(alike)
                .unwrap_or(KitEnd::DraftPr),
            naming(NameKind::Branch),
            naming(NameKind::Title),
            rules
                .conventions
                .iter()
                .map(|one| RepositoryTemplate {
                    id: one.repository.clone().into(),
                    name: one.repository.clone().into(),
                    path: one.template.clone().map(Into::into),
                })
                .collect(),
        )
        .heading_level(4)
        .on_end_change(move |end, _, _| change(one("end", end.as_str())))
    }

    /// What every task pushes, posts, resolves and moves along, a switch each.
    fn switches(&self, rules: &ProjectRulesView) -> Vec<SettingSwitch> {
        let t = &words().app.settings.project_tasks;
        type Sets = fn(&ProjectSettingsModel, bool);
        let shown: [(&'static str, &str, &str, bool, Sets); 5] = [
            (
                "pushCommits",
                t.push_commits.title,
                t.push_commits.more,
                rules.push_commits,
                ProjectSettingsModel::set_push_commits,
            ),
            (
                "postScreenshots",
                t.post_screenshots.title,
                t.post_screenshots.more,
                rules.post_screenshots,
                ProjectSettingsModel::set_post_screenshots,
            ),
            (
                "resolveConflicts",
                t.conflicts.title,
                t.conflicts.more,
                rules.resolve_conflicts,
                ProjectSettingsModel::set_resolve_conflicts,
            ),
            (
                "moveIssues",
                t.move_issues.title,
                t.move_issues.more,
                rules.move_issues,
                ProjectSettingsModel::set_move_issues,
            ),
            (
                "linkIssues",
                t.link_issues.title,
                t.link_issues.more,
                rules.link_issues,
                ProjectSettingsModel::set_link_issues,
            ),
        ];
        shown
            .into_iter()
            .map(|(rule, title, more, on, set)| {
                let model = self.model.clone();
                let switch = SettingSwitch::new(rule, title.to_owned(), on, move |on, _, _| {
                    set(&model, on);
                })
                .more(more.to_owned());
                let conflicts = rule == "resolveConflicts";
                // Why looking for conflicts now didn't happen, under its switch.
                let looked = match self.model.looked() {
                    Some(Looked::Failed(why)) if conflicts => Some(why),
                    _ => None,
                };
                match failure(rule, self.rule_failed(rule).or(looked)) {
                    Some(failed) => switch.note(failed),
                    None if conflicts && on => {
                        let look = words().app.settings.project_tasks.conflicts.look;
                        switch.note(self.look_now()).described(look)
                    }
                    None => switch,
                }
            })
            .collect()
    }

    /// Turned on, conflicts are looked for as default branches move; this looks at every open task now.
    fn look_now(&self) -> Said {
        let t = &words().app.settings.project_tasks.conflicts;
        if self.model.looked() == Some(Looked::Asked) {
            return t.looking.into();
        }
        let model = self.model.clone();
        Said::Line(vec![Bit::Inline(
            LinkButton::new("look-for-conflicts", t.look)
                .on_click(move |_, _, _| model.look_for_conflicts())
                .into_any_element(),
        )])
    }

    /// The review and triage bots a project's leads may hear: those it trusts, then those Althar recognised on its tasks'
    /// pull requests, each a switch, off until the person turns it on. Until one has spoken, a note says they show up
    /// here.
    fn bots(&self, rules: &ProjectRulesView) -> SettingGroup {
        let t = &words().app.settings.project_tasks.bots;
        let group = SettingGroup::new("bots", t.title)
            .note(t.note)
            .heading_level(HeadingLevel::H4);
        let bots = rules
            .trusted_bots
            .iter()
            .map(|bot| (bot, true))
            .chain(rules.suggested_bots.iter().map(|bot| (bot, false)));
        let mut list = SettingList::new();
        let mut none = true;
        for (bot, on) in bots {
            let (model, login) = (self.model.clone(), bot.login.clone());
            // Why a switch didn't hold, said once, under the first.
            let failed = none
                .then(|| failure("bots-failed", self.rule_failed("trustedBots")))
                .flatten();
            none = false;
            list = list.rows(
                SettingSwitch::new(
                    SharedString::from(format!("bot-{}", bot.login)),
                    bot.name.clone(),
                    on,
                    move |on, _, _| model.set_trusts_bot(&login, on),
                )
                .note(failed.unwrap_or_else(|| t.account(&bot.login).into())),
            );
        }
        if none {
            group.child(SettingNote::new(t.none))
        } else {
            group.child(list)
        }
    }

    /// Whether the skill and OpenSpec files a task commits may stay in its commits, and be pushed: each where it stands,
    /// what it allows under its ⓘ.
    fn files(&self, rules: &ProjectRulesView) -> SettingGroup {
        let t = repository_files_words(Some(crate::shared::words::device().this));
        let files = &rules.repository_files;
        let each = [
            (
                RepositoryFile::Skills,
                "write-skills",
                files.write_skills,
                &t.title.write_skills,
                (&t.on.write_skills, &t.off.write_skills),
                &t.allows.write_skills,
            ),
            (
                RepositoryFile::Openspec,
                "write-open-spec",
                files.write_open_spec,
                &t.title.write_open_spec,
                (&t.on.write_open_spec, &t.off.write_open_spec),
                &t.allows.write_open_spec,
            ),
            (
                RepositoryFile::Push,
                "push-protected",
                files.push_protected,
                &t.title.push_protected,
                (&t.on.push_protected, &t.off.push_protected),
                &t.allows.push_protected,
            ),
        ];
        let mut list = SettingList::new();
        for (file, id, on, title, (when_on, when_off), allows) in each {
            let model = self.model.clone();
            list = list.rows(
                SettingRow::new(id, title.clone(), move |ids, _, _| {
                    let mut switch = Switch::new((ElementId::from(id), "switch"), on)
                        .label(ids.labelled_by)
                        .on_change(move |next, _, _| model.set_repository_file(file, next));
                    if let Some(described_by) = ids.described_by {
                        switch = switch.described_by(described_by);
                    }
                    switch.into_any_element()
                })
                .note(if on {
                    when_on.clone()
                } else {
                    when_off.clone()
                })
                .more(allows.clone())
                // Pushing them only matters once one of the two above is on.
                .indent(file == RepositoryFile::Push),
            );
        }
        let group = SettingGroup::new(
            "repository-files",
            words().app.settings.project_tasks.repository_files,
        )
        .note(t.line.clone())
        .heading_level(HeadingLevel::H4)
        .child(list);
        match self.rule_failed("repositoryFiles") {
            Some(why) => group.child(Problem::new("files-failed", why).size(ProblemSize::Small)),
            None => group,
        }
    }
}

/// The accounts the project may use, with one agent's changed; an agent not named may use every one.
fn only(
    rules: &ProjectRulesView,
    agent_id: &str,
    ids: &[String],
    all: bool,
) -> Option<BTreeMap<String, Vec<String>>> {
    let mut only = rules.only_accounts.clone().unwrap_or_default();
    if all {
        only.remove(agent_id);
    } else {
        only.insert(agent_id.to_owned(), ids.to_vec());
    }
    (!only.is_empty()).then_some(only)
}
