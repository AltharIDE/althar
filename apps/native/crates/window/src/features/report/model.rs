//! Report a problem's view model (`useReport.ts`). Asked to open, it asks the app to open a report; what goes with it is
//! read while the person writes. Sent, or saved for their mail app, it says so; not sent, it says why and keeps what they
//! wrote. One report at a time: asked again while one is open, it stays on that one.

use std::cell::Cell;
use std::rc::Rc;

use althar_words::words;

use super::words::{About, ReportPreview, context_of};
use crate::host::{Hosted, OpenedReport, ReportChoices, SentReport};
use crate::model::{Scope, State};
use crate::navigation::Place;

/// A report open in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenReport {
    pub about: About,
    pub opened: OpenedReport,
    /// What goes with it; none while it is read, or where it couldn't be.
    pub preview: Option<ReportPreview>,
    pub sending: bool,
    pub error: Option<String>,
    /// Sent, or saved for the mail app, by the name of its file.
    pub done: Option<Done>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Sent,
    Saved(String),
}

pub struct ReportModel {
    host: Hosted,
    open: State<Option<OpenReport>>,
    /// One is being opened: its picture is taken first.
    opening: Rc<Cell<bool>>,
    scope: Scope,
}

impl ReportModel {
    pub fn new(host: Hosted, scope: &Scope) -> Rc<ReportModel> {
        Rc::new(ReportModel {
            host,
            open: State::new(None, scope),
            opening: Rc::default(),
            scope: scope.clone(),
        })
    }

    pub fn open(&self) -> Option<OpenReport> {
        self.open.cloned()
    }

    /// Opens a report about `about`, the window at `place`; nothing where one is open, or the app can't.
    pub fn ask(&self, about: About, place: &Place) {
        if self.open.read(Option::is_some) || self.opening.replace(true) {
            return;
        }
        let context = serde_json::to_value(context_of(&about, place)).unwrap_or_default();
        let asked = self.host.open_report(context);
        let (host, open, opening) = (self.host.clone(), self.open.clone(), self.opening.clone());
        self.scope.detach(async move {
            let opened = asked.await;
            opening.set(false);
            let Some(opened) = opened else { return };
            let id = opened.report_id.clone();
            open.set(Some(OpenReport {
                about,
                opened,
                preview: None,
                sending: false,
                error: None,
                done: None,
            }));
            // What goes couldn't be read: the list says what it can, which is nothing more.
            let preview = host.report_preview(&id).await;
            if let Some(preview) = preview.and_then(|read| serde_json::from_value(read).ok()) {
                on(&open, &id, |report| report.preview = Some(preview));
            }
        });
    }

    /// Sends it, as the person wrote it and chose.
    pub fn send(&self, choices: ReportChoices) {
        let id = self.open.update(|open| {
            let report = open.as_mut().filter(|report| !report.sending)?;
            report.sending = true;
            report.error = None;
            Some(report.opened.report_id.clone())
        });
        let Some(id) = id else {
            return;
        };
        let (sending, open) = (self.host.send_report(&id, choices), self.open.clone());
        self.scope.detach(async move {
            let sent = sending.await;
            on(&open, &id, |report| {
                report.sending = false;
                match sent {
                    SentReport::Sent => report.done = Some(Done::Sent),
                    SentReport::Saved(file) => report.done = Some(Done::Saved(file)),
                    SentReport::Failed(reason) => {
                        report.error = Some(reason.unwrap_or_else(|| {
                            words().app.projects.report.could_not_send.to_owned()
                        }));
                    }
                }
            });
        });
    }

    pub fn close(&self) {
        if let Some(report) = self.open.update(Option::take) {
            self.host.close_report(&report.opened.report_id);
        }
    }
}

/// Changes the report open, where it is still that one.
fn on(open: &State<Option<OpenReport>>, id: &str, change: impl FnOnce(&mut OpenReport)) {
    open.update_if(|open| {
        let Some(report) = open.as_mut().filter(|report| report.opened.report_id == id) else {
            return false;
        };
        change(report);
        true
    });
}
