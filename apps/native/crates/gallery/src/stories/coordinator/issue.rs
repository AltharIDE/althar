//! `coordinator/Issue`: the card, `IssueUnread`, `IssuePart`, `IssueRef` and the two glyphs; `SeveralIssues` and
//! `PartOfIt` keep each issue's choice, as their own renders do.

use std::collections::HashMap;

use althar_kit::foundations::vocabulary::{IssuePriority, IssueStatus};
use althar_kit_coordinator::{
    Issue, IssuePart, IssueProps, IssueRef, IssueRefProps, IssueTone, IssueUnread,
    IssueUnreadProps, PriorityGlyph, StatusGlyph,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};

use crate::tree::{Props, Registry};

const FILE: &str = "src/coordinator/Issue/Issue.tsx";
const GLYPHS: &str = "src/coordinator/Issue/Glyphs.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(FILE, "Issue", issue);
    registry.component(FILE, "IssueUnread", unread);
    registry.component(FILE, "IssuePart", part);
    registry.component(FILE, "IssueRef", reference);
    registry.component(GLYPHS, "StatusGlyph", status);
    registry.component(GLYPHS, "PriorityGlyph", priority);
    registry.story("coordinator-issue--part-of-it", part_of_it);
    registry.story("coordinator-issue--several-issues", several);
}

fn issue(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Issue::new(props.id(), props.de::<IssueProps>()).into_any_element()
}

fn unread(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = IssueUnread::new(props.id(), props.de::<IssueUnreadProps>());
    if let Some(connect) = props.handler("onConnect") {
        card = card.on_connect(move |_, _| connect.call(()));
    }
    card.into_any_element()
}

fn part(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let change = props.handler("onChange");
    let card = props.node("children").expect("the issue's card");
    IssuePart::new(
        props.id(),
        props.str("id").unwrap_or_default(),
        props.bool("partOf"),
        move |part, _, _| {
            if let Some(change) = &change {
                change.call(part);
            }
        },
        card,
    )
    .into_any_element()
}

fn reference(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    IssueRef::new(props.de::<IssueRefProps>()).into_any_element()
}

fn status(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let status = props.get::<IssueStatus>("status").expect("a status");
    StatusGlyph::new(status).into_any_element()
}

fn priority(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let priority = props.get::<IssuePriority>("priority").expect("a priority");
    PriorityGlyph::new(priority).into_any_element()
}

fn part_of_it(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let issue = props.de::<IssueProps>();
    let kept = window.use_keyed_state((props.id(), "part"), cx, |_, _| false);
    let part = *kept.read(cx);
    IssuePart::new(
        props.id(),
        issue.id.clone(),
        part,
        move |part, _, cx| {
            kept.update(cx, |kept, cx| {
                *kept = part;
                cx.notify();
            })
        },
        Issue::new((props.id(), "card"), issue),
    )
    .into_any_element()
}

fn several(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let first = props.de::<IssueProps>();
    let second = IssueProps {
        mark: althar_kit::foundations::Brand::Jira,
        source: "Jira".into(),
        id: "PAY-212".into(),
        title: "Partners can retry refunds".into(),
        tone: IssueTone::Plain,
        ..first.clone()
    };
    let kept = window.use_keyed_state((props.id(), "parts"), cx, |_, _| {
        HashMap::<SharedString, bool>::from([("PAY-212".into(), true)])
    });
    let mut column = div().flex().flex_col().gap(px(10.));
    for issue in [first, second] {
        let key = issue.id.clone();
        let part = kept.read(cx).get(&key).copied() == Some(true);
        let kept = kept.clone();
        let of: gpui_kit::ElementId = (props.id(), key.clone()).into();
        column = column.child(IssuePart::new(
            of.clone(),
            key.clone(),
            part,
            move |part, _, cx| {
                let key = key.clone();
                kept.update(cx, |kept, cx| {
                    kept.insert(key, part);
                    cx.notify();
                })
            },
            Issue::new((of, "card"), issue),
        ));
    }
    column.into_any_element()
}
