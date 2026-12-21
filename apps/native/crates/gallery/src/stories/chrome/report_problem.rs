//! `chrome/ReportProblem`: `<ReportProblem screenshot? items defaultEmail? description? onSend onClose sending? error?
//! done? defaultShowing?>`.

use althar_kit_chrome::report_problem::{ReportProblem, ReportProblemProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::json;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/ReportProblem/ReportProblem.tsx",
        "ReportProblem",
        report_problem,
    );
}

fn report_problem(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut report = ReportProblem::new(props.id(), props.de::<ReportProblemProps>());
    if let Some(on) = props.handler("onSend") {
        report = report.on_send(move |draft, _, _| {
            on.call([json!({
                "text": draft.text,
                "screenshot": draft.screenshot,
                "logs": draft.logs,
                "email": draft.email,
            })]);
        });
    }
    if let Some(on) = props.handler("onClose") {
        report = report.on_close(move |_, _| on.call(()));
    }
    report.into_any_element()
}
