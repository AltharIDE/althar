//! Report a problem's dialog (`features/report/ReportDialog.tsx`): one for the whole window, over whatever it shows,
//! with no runtime needed.

use std::rc::Rc;

use althar_kit_chrome::report_problem::{
    ReportDone, ReportItem, ReportProblem, ReportProblemProps, ReportWith,
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Render, SharedString, Task, Window, div};

use super::model::{Draft, ReportHost, ReportModel};
use super::report_words::{Item, ProblemAbout, With};
use crate::model::Scope;
use crate::navigation::At;

pub struct ReportDialog {
    model: Rc<ReportModel>,
    _telling: Task<()>,
}

impl ReportDialog {
    pub fn new(
        host: Rc<dyn ReportHost>,
        runtime: althar_store::sync::Runtime,
        cx: &mut Context<ReportDialog>,
    ) -> ReportDialog {
        let (changed, heard) = async_channel::unbounded::<()>();
        let scope = Scope::new(runtime, move || {
            let _ = changed.try_send(());
        });
        let _telling = cx.spawn(async move |this, cx| {
            while heard.recv().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        ReportDialog {
            model: Rc::new(ReportModel::new(host, &scope)),
            _telling,
        }
    }

    /// Opens a report, asked for where the window is `at`.
    pub fn open(&self, about: ProblemAbout, at: At) {
        self.model.open(about, at);
    }
}

fn item_of(item: Item) -> ReportItem {
    ReportItem {
        id: item.id.into(),
        label: item.label.into(),
        value: item.value.into(),
        with: item.with.map(|with| match with {
            With::Screenshot => ReportWith::Screenshot,
            With::Logs => ReportWith::Logs,
        }),
    }
}

impl Render for ReportDialog {
    fn render(&mut self, _: &mut Window, _: &mut Context<ReportDialog>) -> impl IntoElement {
        let Some(report) = self.model.report() else {
            return div();
        };
        let (sends, closes) = (self.model.clone(), self.model.clone());
        let description = report.description().map(SharedString::from);
        let props = ReportProblemProps {
            screenshot: report.opened.screenshot.map(SharedString::from),
            items: (report.items).map(|items| items.into_iter().map(item_of).collect()),
            default_email: report.opened.email.unwrap_or_default().into(),
            description,
            sending: report.sending,
            error: report.error.map(SharedString::from),
            done: report.done.map(|(title, line)| ReportDone {
                title: title.into(),
                line: line.into(),
            }),
            ..ReportProblemProps::default()
        };
        // Each report has a form of its own.
        let id = SharedString::from(format!("report-{}", report.opened.report_id));
        div().child(
            ReportProblem::new(id, props)
                .on_send(move |draft, _, _| {
                    sends.send(&Draft {
                        text: draft.text.clone(),
                        email: draft.email.clone(),
                        screenshot: draft.screenshot,
                        logs: draft.logs,
                    });
                })
                .on_close(move |_, _| closes.close()),
        )
    }
}
