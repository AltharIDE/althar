//! An issue or a pull request as its card names it, wherever one shows: a link the person pasted, what a task came from,
//! what it published (the kit's `Issue`).

use althar_contract::{ChangeSummary, ChangeSummaryState, Product, Unfurl, UnfurlChangeState};
use althar_kit::foundations::vocabulary::IssueStatus as KitStatus;
use althar_kit_coordinator::{Issue, IssueProps, IssueRank, IssueState, IssueTone};
use althar_words::words;
use gpui_kit::SharedString;

use crate::shared::thread::kit;
use crate::shared::words::{
    IssueStatus, issue_priority, issue_status, product_brand, product_name,
};

/// Where an issue stands, by its tracker's category, and what the tracker calls it.
pub fn state_of(category: &str, name: &str) -> Option<IssueState> {
    issue_status(category).map(|status| IssueState {
        state: match status {
            IssueStatus::Backlog => KitStatus::Backlog,
            IssueStatus::Todo => KitStatus::Todo,
            IssueStatus::InProgress => KitStatus::InProgress,
            IssueStatus::Done => KitStatus::Done,
            IssueStatus::Cancelled => KitStatus::Cancelled,
        },
        label: name.to_owned().into(),
    })
}

/// How soon an issue is wanted: nothing where its tracker says none.
pub fn rank_of(level: &str, name: &str) -> Option<IssueRank> {
    if level == "none" {
        return None;
    }
    Some(IssueRank {
        level: kit::named(&format!("{:?}", issue_priority(level)).to_lowercase())?,
        label: name.to_owned().into(),
    })
}

/// What a card names it by: its product's mark and name, its key, its title and where it is.
pub fn issue_props(product: Product, key: &str, title: &str, href: &str) -> Option<IssueProps> {
    Some(IssueProps {
        mark: kit::brand(&format!("{:?}", product_brand(product)))?,
        source: product_name(product).into(),
        id: key.to_owned().into(),
        tone: if product == Product::Linear {
            IssueTone::Linear
        } else {
            IssueTone::Plain
        },
        title: title.to_owned().into(),
        href: href.to_owned(),
        status: None,
        priority: None,
        meta: None,
    })
}

/// A link the person pasted, unfurled: an issue as its tracker shows it, or a pull request.
pub fn unfurled(id: SharedString, link: &Unfurl) -> Option<Issue> {
    let text = &words().app.conversation.thread_blocks.change;
    let props = match link {
        Unfurl::Issue(issue) => IssueProps {
            status: state_of(issue.status.category.as_str(), &issue.status.name),
            priority: (issue.priority.as_ref())
                .and_then(|priority| rank_of(&priority.level, &priority.name)),
            meta: issue.container.clone().map(Into::into),
            ..issue_props(issue.product, &issue.key, &issue.title, &issue.url)?
        },
        Unfurl::Change(change) => {
            let state = match change.state {
                UnfurlChangeState::Draft => text.draft,
                UnfurlChangeState::Open => text.open,
                UnfurlChangeState::Merged => text.merged,
                UnfurlChangeState::Closed => text.closed,
            };
            IssueProps {
                tone: IssueTone::Plain,
                meta: Some(format!("{} · {state}", change.repository).into()),
                ..issue_props(change.product, &change.key, &change.title, &change.url)?
            }
        }
    };
    Some(Issue::new(id, props))
}

/// A pull request a task opened.
pub fn change_card(id: SharedString, change: &ChangeSummary) -> Option<Issue> {
    let text = &words().app.conversation.thread_blocks.change;
    let state = match change.state {
        ChangeSummaryState::Open if change.draft => text.draft,
        ChangeSummaryState::Open => text.open,
        ChangeSummaryState::Merged => text.merged,
        ChangeSummaryState::Closed => text.closed,
    };
    let key = format!("{} {}{}", change.short, change.prefix, change.number.get());
    let props = IssueProps {
        meta: Some(format!("{} · {state}", change.repository).into()),
        ..issue_props(change.product, &key, &change.title, &change.url)?
    };
    Some(Issue::new(id, props))
}
