//! The words of what a lead is told (packages/runtime/tests/workflow/tasks/situations.test.ts). When each is told is held by the
//! harness (packages/runtime-conformance/scenarios/situations.ts).

use super::*;

#[test]
fn a_childs_report_is_one_short_line() {
    let said = |summary: &str| report_line(summary);
    assert_eq!(
        said("Codex’s sandbox has no network switch. I tried two other ways.").unwrap(),
        "Codex’s sandbox has no network switch."
    );
    assert_eq!(said(" \n "), None);
    assert_eq!(
        said("In v1.2 it\n works!  Is it?").unwrap(),
        "In v1.2 it works!"
    );
    let long = said(&"x".repeat(200)).unwrap();
    assert_eq!((js::length(&long), long.ends_with("x…")), (158, true));
    assert_eq!(said(&"x".repeat(160)).unwrap().len(), 160);
}

#[test]
fn a_lead_hears_how_its_child_ended_and_its_report() {
    let child = ("Reach the network", "reach-the-network");
    assert_eq!(
        ended_news(child, Ended::Stopped, None),
        "News from Althar: Reach the network (reach-the-network), the task you started, was stopped by the person. read_task shows the rest. Take it into your work, and say in your report what it means for it."
    );
    assert!(
        ended_news(child, Ended::Failed, Some("No switch."))
            .contains("the task you started, failed. Its report: No switch. read_task shows")
    );
}
