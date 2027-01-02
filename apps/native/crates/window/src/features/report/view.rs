//! Report a problem's dialog (`ReportDialog.tsx`), on the kit's.

use std::rc::Rc;

use althar_kit_chrome::report_problem::{
    ReportDone, ReportItem, ReportProblem, ReportProblemProps, ReportWith,
};
use althar_words::words;
use gpui_kit::SharedString;

use super::model::{Done, ReportModel};
use super::words::{About, With, items_of};
use crate::host::ReportChoices;

/// The dialog, while a report is open.
pub fn report(model: &Rc<ReportModel>) -> Option<ReportProblem> {
    let t = &words().app.projects.report;
    let open = model.open()?;
    let about = match &open.about {
        About::Asked => None,
        About::Failed { what, .. } => Some(t.about(what)),
        About::Update { .. } => Some(t.about(t.update)),
    };
    let lines: Vec<String> = about
        .into_iter()
        .chain(open.opened.by_mail.then(|| t.by_mail.to_owned()))
        .collect();
    let props = ReportProblemProps {
        screenshot: open.opened.screenshot.clone().map(Into::into),
        items: open.preview.as_ref().map(|preview| {
            items_of(preview)
                .into_iter()
                .map(|item| ReportItem {
                    id: item.id.into(),
                    label: item.label.into(),
                    value: item.value.into(),
                    with: item.with.map(|with| match with {
                        With::Screenshot => ReportWith::Screenshot,
                        With::Logs => ReportWith::Logs,
                    }),
                })
                .collect()
        }),
        default_email: open.opened.email.unwrap_or_default().into(),
        description: (!lines.is_empty()).then(|| lines.join(" ").into()),
        sending: open.sending,
        error: open.error.map(Into::into),
        done: open.done.map(|done| match done {
            Done::Sent => ReportDone {
                title: t.sent.title.into(),
                line: t.sent.line.into(),
            },
            Done::Saved(file) => {
                let said = t.saved(&file);
                ReportDone {
                    title: said.title.into(),
                    line: said.line.into(),
                }
            }
        }),
        default_showing: false,
    };
    let (sends, closes) = (model.clone(), model.clone());
    // Each report is its own form.
    let id = SharedString::from(format!("report-{}", open.opened.report_id));
    Some(
        ReportProblem::new(id, props)
            .on_send(move |draft, _, _| {
                sends.send(ReportChoices {
                    text: draft.text.clone(),
                    email: (!draft.email.is_empty()).then(|| draft.email.clone()),
                    screenshot: draft.screenshot,
                    logs: draft.logs,
                });
            })
            .on_close(move |_, _| closes.close()),
    )
}
