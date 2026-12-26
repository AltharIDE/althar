//! `thread/Review`: `<Review n of reviewers state? verdict? findings? defaultFindings? onFindingsChange? took? round?
//! thread? reach? instructions? foot? open? defaultOpen? onOpenChange? />` and `<FindingsReachMenu value onChange
//! project learned? />`.

use althar_kit_thread::review::{
    FindingsReachMenu, FindingsReachMenuProps, Review, ReviewFinding, ReviewProps,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    let module = "src/thread/Review/Review.tsx";
    registry.component(module, "Review", review);
    registry.component(module, "FindingsReachMenu", findings_reach_menu);
}

/// The findings as a call records them: each by its id and where it stands.
fn recorded(findings: &[ReviewFinding]) -> Vec<serde_json::Value> {
    findings
        .iter()
        .map(|finding| serde_json::json!({ "id": finding.id, "state": finding.state }))
        .collect()
}

fn review(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut review = Review::new(props.id(), props.de::<ReviewProps>());
    if let Some(foot) = props.node("foot") {
        review = review.foot(foot);
    }
    if let Some(changed) = props.handler("onFindingsChange") {
        review = review.on_findings_change(move |findings, change, _, _| {
            changed.call((recorded(findings), change))
        });
    }
    if let Some(opened) = props.handler("onOpenChange") {
        review = review.on_open_change(move |open, _, _| opened.call(open));
    }
    review.into_any_element()
}

fn findings_reach_menu(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut menu = FindingsReachMenu::new(props.id(), props.de::<FindingsReachMenuProps>());
    if let Some(changed) = props.handler("onChange") {
        menu = menu.on_change(move |reach, _, _| changed.call(reach));
    }
    menu.into_any_element()
}
