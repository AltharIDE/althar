//! `thread/AltharLine`: Althar saying something the person should know, in a task's thread: a conflict with the
//! default branch, checks that failed, a pull request opened. One plain line with its name, so it reads as someone
//! speaking; what failed is said as a problem, in the danger colour with its mark.
//!
//! What the web folds under the line, a host's raw answer (`details`, `NoteDetails`) and the failed checks' logs
//! (`logs`, `FailedLogs`), are [`AltharLine::details`] and [`AltharLine::logs`]; [`AltharLine::under`] folds anything
//! else of the same kind.

use althar_kit::{
    css::{El, Module, el},
    primitives::Problem,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::{
    failed_logs::{FailedLog, FailedLogs},
    note_details::NoteDetails,
    part::IntoEl,
};

static STYLES: Module = Module::new("thread/AltharLine/AltharLine.module.css");

/// How the line says what it holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Info,
    /// Something that failed and is now the person's: said as a Problem.
    Warning,
}

type Fill = Box<dyn FnOnce(El) -> El>;

#[derive(IntoElement)]
pub struct AltharLine {
    id: ElementId,
    tone: Tone,
    children: Fill,
    under: Vec<AnyElement>,
    details: Option<SharedString>,
    logs: Vec<FailedLog>,
}

impl AltharLine {
    /// `children` fills what the line says: its words, and what sits among them.
    pub fn new(id: impl Into<ElementId>, children: impl FnOnce(El) -> El + 'static) -> AltharLine {
        AltharLine {
            id: id.into(),
            tone: Tone::Info,
            children: Box::new(children),
            under: Vec::new(),
            details: None,
            logs: Vec::new(),
        }
    }

    pub fn tone(mut self, tone: Tone) -> AltharLine {
        self.tone = tone;
        self
    }

    /// What the line is built on, such as a host's raw answer: folded under it as Details.
    pub fn details(mut self, details: impl Into<SharedString>) -> AltharLine {
        self.details = Some(details.into());
        self
    }

    /// The failed checks it names: each log's end, or why it couldn't be read, folded under it as Logs.
    pub fn logs(mut self, logs: Vec<FailedLog>) -> AltharLine {
        self.logs = logs;
        self
    }

    /// What the line is built on, folded under it, as its own part.
    pub fn under(mut self, under: impl IntoElement) -> AltharLine {
        self.under.push(under.into_any_element());
        self
    }
}

impl RenderOnce for AltharLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for AltharLine {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.althar_line;
        let line = el(&STYLES, "line")
            .tag("p")
            .child(el(&STYLES, "name").tag("span").text(t.name));
        let line = match self.tone {
            Tone::Warning => {
                let words = (self.children)(El::new().tag("span"));
                line.child(
                    // `.problem` is a flex row of its own, which the class given it leaves as it is.
                    el(&STYLES, "problem")
                        .tag("span")
                        .style("display", "flex")
                        // `line-height: inherit` is not read through a styled component yet: the line's own.
                        .style("line-height", "1.5")
                        .styling(Problem::new((self.id.clone(), "problem"), words)),
                )
            }
            Tone::Info => line.child((self.children)(el(&STYLES, "words").tag("span"))),
        };
        let (id, logs, details) = (self.id, self.logs, self.details);
        if logs.is_empty() && details.is_none() && self.under.is_empty() {
            return line;
        }
        let mut with = el(&STYLES, "with").child(line);
        if !logs.is_empty() {
            let drawn = FailedLogs::new((id.clone(), "logs"), logs).into_el(window, cx);
            with = with.child(
                NoteDetails::drawn((id.clone(), "logs-details"), drawn)
                    .label(t.logs)
                    .into_el(window, cx),
            );
        }
        if let Some(details) = details {
            with = with.child(NoteDetails::new((id, "details"), details).into_el(window, cx));
        }
        self.under
            .into_iter()
            .fold(with, |with, under| with.element(under))
    }
}

#[cfg(test)]
mod window_tests {
    use gpui_kit::{IntoElement as _, Role};

    use super::{AltharLine, Tone};
    use crate::{
        flow_test::{app, named, names, open, press, says},
        part::IntoEl as _,
    };

    const RAW: &str = "{\n  \"status\": 200,\n  \"merged\": true\n}";

    #[test]
    fn it_says_it_by_name_as_a_problem_where_something_failed() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            AltharLine::new("line", |words| words.text("A conflict."))
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(says("Althar", cx));
        assert!(names(Role::Alert, cx).is_empty());

        let mut app = self::app();
        let cx = open(&mut app, |window, cx| {
            AltharLine::new("line", |words| words.text("It couldn’t."))
                .tone(Tone::Warning)
                .into_el(window, cx)
                .into_any_element()
        });
        assert_eq!(names(Role::Alert, cx).len(), 1);
        assert!(says("It couldn’t.", cx));
    }

    #[test]
    fn it_says_its_line_with_the_raw_answer_folded_until_details_is_opened() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            AltharLine::new("line", |words| words.text("Asked ana to review #698"))
                .details(RAW)
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(says("Asked ana to review #698", cx));
        assert!(named(Role::Button, "Details", cx).is_some());
        // Not drawn at all until first opened: a long thread of notes costs nothing.
        assert!(!says("\"status\": 200", cx));
        press(Role::Button, "Details", cx);
        assert!(says("\"status\": 200", cx));
    }

    #[test]
    fn it_has_no_details_where_it_has_no_answer() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            AltharLine::new("line", |words| words.text("Merged #662"))
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(named(Role::Button, "Details", cx).is_none());
    }
}
