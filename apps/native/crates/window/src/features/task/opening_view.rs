//! What stands around a task's thread: the issues it came from, which head it, and what a review's lead can reach, under its
//! header, with Run it (`TaskView.tsx`'s `opening`, `ReviewCard.tsx`'s `reachOf`).

use std::rc::Rc;

use althar_contract::{ReviewBrief, ReviewBriefTrust, TaskPhase, ThreadSnapshot};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::vocabulary::IssueStatus as KitStatus;
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant};
use althar_kit_chrome::reach_line::{ReachLine, ReachPhrase};
use althar_kit_coordinator::{Issue, IssuePart, IssueProps, IssueRank, IssueState, IssueTone};
use althar_words::words;
use gpui_kit::{IntoElement, SharedString};

use super::issues::{issues_of, merges};
use super::model::TaskModel;
use crate::shared::thread::kit;
use crate::shared::words::{
    IssueStatus, issue_priority, issue_status, product_brand, product_name,
};
use crate::styles;

static STYLES: Module = styles::module("renderer/features/task/Task.module.css");

/// The issues it came from, each with whether its merge closes it or leaves it open, where it has a merge.
pub fn issues(head: &ThreadSnapshot, model: &Rc<TaskModel>) -> Option<El> {
    let task = &head.task;
    let from = issues_of(task);
    if from.is_empty() {
        return None;
    }
    let merges = merges(task);
    let all = from.into_iter().fold(el(&STYLES, "issues"), |all, issue| {
        // The task's tie to it names it alone: two trackers may share its key.
        let tie = issue
            .link
            .clone()
            .unwrap_or_else(|| format!("{}:{}", issue.product.as_str(), issue.r#ref));
        let id = |part: &str| SharedString::from(format!("issue-{part}-{tie}"));
        let level =
            |level: &str| kit::named(&format!("{:?}", issue_priority(level)).to_lowercase());
        let card = kit::brand(&format!("{:?}", product_brand(issue.product))).map(|mark| {
            Issue::new(
                id("card"),
                IssueProps {
                    mark,
                    source: product_name(issue.product).into(),
                    id: issue.key.clone().into(),
                    tone: if issue.product == althar_contract::Product::Linear {
                        IssueTone::Linear
                    } else {
                        IssueTone::Plain
                    },
                    title: issue.title.clone().into(),
                    href: issue.url.clone(),
                    status: issue_status(issue.status.category.as_str()).map(|status| IssueState {
                        state: match status {
                            IssueStatus::Backlog => KitStatus::Backlog,
                            IssueStatus::Todo => KitStatus::Todo,
                            IssueStatus::InProgress => KitStatus::InProgress,
                            IssueStatus::Done => KitStatus::Done,
                            IssueStatus::Cancelled => KitStatus::Cancelled,
                        },
                        label: issue.status.name.clone().into(),
                    }),
                    priority: issue
                        .priority
                        .as_ref()
                        .filter(|priority| priority.level != "none")
                        .and_then(|priority| {
                            Some(IssueRank {
                                level: level(&priority.level)?,
                                label: priority.name.clone().into(),
                            })
                        }),
                    meta: issue.container.clone().map(Into::into),
                },
            )
        });
        let Some(card) = card else { return all };
        if !merges {
            return all.element(card);
        }
        let (sets, named) = (
            model.clone(),
            issue.link.clone().unwrap_or_else(|| issue.r#ref.clone()),
        );
        all.element(IssuePart::new(
            id("part"),
            issue.key.clone(),
            issue.part_of == Some(true),
            move |part_of, _, _| sets.set_issue_part(part_of, &named),
            card,
        ))
    });
    Some(all)
}

/// What a review's lead can reach, phrase by phrase.
fn reach_of(review: &ReviewBrief, posts_itself: bool) -> Vec<ReachPhrase> {
    let t = &words().app.task.reach;
    let source = product_name(review.product);
    let phrase = |id: &'static str, words: String, means: String| ReachPhrase {
        id: id.into(),
        words: words.into(),
        means: means.into(),
    };
    let (runs, means) = match review.trust {
        Some(ReviewBriefTrust::Full) => (t.runs_trusted, t.runs_trusted_means),
        Some(ReviewBriefTrust::Safe) => (t.runs_safely, t.runs_safely_means),
        _ => (t.runs, t.runs_means),
    };
    let mut phrases = vec![
        phrase("reads", t.reads(&review.author), t.reads_means.into()),
        phrase("runs", runs.into(), means.into()),
    ];
    if review.trust.is_none() {
        phrases.push(phrase("network", t.offline.into(), t.offline_means(source)));
    }
    phrases.push(if posts_itself && !review.outside {
        phrase("posts", t.posts_itself.into(), t.posts_itself_means(source))
    } else {
        phrase("posts", t.posts.into(), t.posts_means(source))
    });
    phrases
}

/// What a review's lead can reach, in a sentence under the header; and, until it settles, Run it, the person's word: how far
/// to trust the pull request's code, an outside author's asked, the team's at once.
pub fn reach(head: &ThreadSnapshot, model: &Rc<TaskModel>, posts_itself: bool) -> Vec<El> {
    let Some(review) = &head.task.review else {
        return Vec::new();
    };
    let t = &words().app.task.reach;
    let line = el(&STYLES, "reach")
        .attr("aria-label", words().app.task.view.reach)
        .element(ReachLine::new("task-reach", reach_of(review, posts_itself)));
    if head.task.phase == Some(TaskPhase::Settled) {
        return vec![line];
    }
    let press = |id: &'static str, label: &'static str, does: fn(&TaskModel)| {
        let model = model.clone();
        Button::new(id, label)
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Quiet)
            .on_click(move |_, _, _| does(&model))
            .into_any_element()
    };
    let mut ways = Vec::new();
    // Running it, the person takes it back: its copy read only again, and its lead a reader.
    if review.trust.is_some() {
        ways.push(press(
            "stop-running",
            t.stop_running,
            TaskModel::stop_running,
        ));
    }
    if review.trust != Some(ReviewBriefTrust::Full) {
        if review.outside {
            if review.trust.is_none() {
                ways.push(press("run-safely", t.run_safely, |model| {
                    model.run_it(Some("safe"))
                }));
            }
            ways.push(press("trust-fully", t.trust_fully, |model| {
                model.run_it(Some("full"))
            }));
        } else {
            ways.push(press("run-it", t.run_it, |model| model.run_it(None)));
        }
    }
    let run = ways
        .into_iter()
        .fold(el(&STYLES, "runIt"), |run, way| run.element(way));
    vec![line, run]
}

/// One press that files every issue its lead drafted.
pub fn file_all(count: usize, busy: bool, model: &Rc<TaskModel>) -> El {
    let files = model.clone();
    el(&STYLES, "fileAll").element(
        Button::new("file-all", words().app.task.view.file_all(count as f64))
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Signal)
            .busy(busy)
            .on_click(move |_, _, _| files.file_issues()),
    )
}
