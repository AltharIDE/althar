//! Report a problem's view model (`features/report/useReport.ts`, DEV-61). Asked to open, it lets the window settle
//! first (the quick settings' panel closing, say), then asks the shell to open a report, which takes the window's
//! picture before the dialog draws over it. What goes with the report is read while the person writes. Sent, or saved
//! for their mail app, it says so; not sent, it says why and keeps what they wrote. One report at a time: asked again
//! while one is open, it stays on that one.

use std::rc::Rc;

use althar_words::words;
use futures_lite::future::BoxedLocal;
use serde_json::{Value, json};

use super::report_words::{Item, ProblemAbout, context_of, items_of};
use crate::model::{Scope, State};
use crate::navigation::At;

/// How long the window is let settle before its picture is taken, in milliseconds: a panel that was open closes in about
/// this; and a couple of frames, whatever asked.
const AFTER_PANEL: u64 = 240;
const FRAMES: u64 = 34;

/// A report as the shell opened it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opened {
    pub report_id: String,
    /// The email given last time.
    pub email: Option<String>,
    /// It goes by the person's mail app, saved for it, as no address takes it.
    pub by_mail: bool,
    /// The window as it was, as a picture's address.
    pub screenshot: Option<String>,
}

/// What sending came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Sent,
    Saved { file: String },
    Failed { reason: String },
}

/// What the person chose to send.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub email: String,
    pub screenshot: bool,
    pub logs: bool,
}

/// The shell's reports (`host.report`).
pub trait ReportHost {
    fn open(&self, context: Value) -> BoxedLocal<Option<Opened>>;
    /// What goes with it, once gathered; none where it couldn't be.
    fn preview(&self, report_id: &str) -> BoxedLocal<Option<Value>>;
    fn send(&self, report_id: &str, choices: Value) -> BoxedLocal<Sent>;
    fn close(&self, report_id: &str);
}

/// A report open.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub about: ProblemAbout,
    pub opened: Opened,
    /// What goes with it; none while it is read.
    pub items: Option<Vec<Item>>,
    pub sending: bool,
    pub error: Option<String>,
    /// Sent, or saved for the mail app: what it says in place of the form, a title and a line.
    pub done: Option<(String, String)>,
}

impl Report {
    /// The line under the title: what it is about, and how it goes.
    pub fn description(&self) -> Option<String> {
        let text = &words().app.projects.report;
        let about = match &self.about {
            ProblemAbout::Failed { what, .. } => Some(text.about(what)),
            ProblemAbout::Update { .. } => Some(text.about(text.update)),
            ProblemAbout::Asked { .. } => None,
        };
        let by_mail = self.opened.by_mail.then(|| text.by_mail.to_owned());
        let lines: Vec<String> = about.into_iter().chain(by_mail).collect();
        (!lines.is_empty()).then(|| lines.join(" "))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Closed,
    Opening,
    Open(Box<Report>),
}

pub struct ReportModel {
    host: Rc<dyn ReportHost>,
    scope: Scope,
    phase: State<Phase>,
}

impl ReportModel {
    pub fn new(host: Rc<dyn ReportHost>, scope: &Scope) -> ReportModel {
        ReportModel {
            host,
            phase: State::new(Phase::Closed, scope),
            scope: scope.clone(),
        }
    }

    /// The report open; none while none is, or one is opening.
    pub fn report(&self) -> Option<Report> {
        self.phase.read(|phase| match phase {
            Phase::Open(report) => Some((**report).clone()),
            _ => None,
        })
    }

    /// Opens a report, asked for where the window is `at`.
    pub fn open(&self, about: ProblemAbout, at: At) {
        if self.phase.read(|phase| *phase != Phase::Closed) {
            return;
        }
        self.phase.set(Phase::Opening);
        let (host, scope, phase) = (self.host.clone(), self.scope.clone(), self.phase.clone());
        self.scope.detach(async move {
            // The picture is of the window as the person saw it: what was closing as they asked has gone first.
            if about
                == (ProblemAbout::Asked {
                    from_settings: true,
                })
            {
                scope.sleep(AFTER_PANEL).await;
            }
            scope.sleep(FRAMES).await;
            let Some(opened) = host.open(context_of(&about, &at)).await else {
                return phase.set(Phase::Closed);
            };
            let id = opened.report_id.clone();
            phase.set(Phase::Open(Box::new(Report {
                about,
                opened,
                items: None,
                sending: false,
                error: None,
                done: None,
            })));
            // What goes couldn't be read: the list says what it can, which is nothing more.
            if let Some(preview) = host.preview(&id).await {
                of(&phase, &id, |report| {
                    report.items = Some(items_of(&preview))
                });
            }
        });
    }

    /// Sends it as the person chose; under way at once.
    pub fn send(&self, draft: &Draft) {
        let Some(report) = self.report().filter(|report| !report.sending) else {
            return;
        };
        let id = report.opened.report_id;
        of(&self.phase, &id, |report| {
            report.sending = true;
            report.error = None;
        });
        let email = (!draft.email.is_empty()).then_some(&draft.email);
        let sending = self.host.send(
            &id,
            json!({ "text": draft.text, "email": email, "screenshot": draft.screenshot, "logs": draft.logs }),
        );
        let phase = self.phase.clone();
        self.scope.detach(async move {
            let sent = sending.await;
            let text = &words().app.projects.report;
            of(&phase, &id, |report| {
                report.sending = false;
                match sent {
                    Sent::Failed { reason } => report.error = Some(reason),
                    Sent::Sent => {
                        report.done = Some((text.sent.title.to_owned(), text.sent.line.to_owned()));
                    }
                    Sent::Saved { file } => {
                        let saved = text.saved(&file);
                        report.done = Some((saved.title.to_string(), saved.line.to_string()));
                    }
                }
            });
        });
    }

    pub fn close(&self) {
        if let Some(report) = self.report() {
            self.host.close(&report.opened.report_id);
        }
        self.phase.set(Phase::Closed);
    }
}

/// Changes the report by `id`, where it is still the one open.
fn of(phase: &State<Phase>, id: &str, change: impl FnOnce(&mut Report)) {
    phase.update_if(|phase| match phase {
        Phase::Open(report) if report.opened.report_id == id => {
            change(report);
            true
        }
        _ => false,
    });
}
