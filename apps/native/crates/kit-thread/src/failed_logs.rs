//! `thread/FailedLogs`: failed checks' logs, under the note that says they failed: the end of each, with what came
//! before one click away, or why it couldn't be read, with the way to the check's own page. Never a check's name
//! alone.

use althar_kit::{
    css::{El, Module, el},
    primitives::{Problem, ProblemSize},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

use crate::{part::IntoEl, terminal::Terminal};

static STYLES: Module = Module::new("thread/FailedLogs/FailedLogs.module.css");

/// How many of a log's last lines show at first: where a run says how it failed. The rest are one click away.
const SHOWN: usize = 12;

/// One failed check.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FailedLog {
    /// The check's name, as its host gives it.
    pub name: String,
    /// Its page, on its host or its CI service's.
    pub url: Option<String>,
    /// The end of its log, line by line; none where it couldn't be read.
    pub lines: Option<Vec<String>>,
    /// Why it couldn't be read: "GitHub refused (401)".
    pub missing: Option<String>,
}

/// A GitHub Actions log line's time, which every line starts with: noise on a card. Its length, if the line starts
/// with one (`2026-09-25T12:00:00Z `, or with a fraction).
fn stamp_len(line: &str) -> Option<usize> {
    let b = line.as_bytes();
    let digits = |at: usize, n: usize| {
        b.get(at..at + n)
            .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
    };
    let at = |at: usize, c: u8| b.get(at) == Some(&c);
    if !(digits(0, 4)
        && at(4, b'-')
        && digits(5, 2)
        && at(7, b'-')
        && digits(8, 2)
        && at(10, b'T')
        && digits(11, 2)
        && at(13, b':')
        && digits(14, 2)
        && at(16, b':')
        && digits(17, 2))
    {
        return None;
    }
    let mut end = 19;
    if at(end, b'.') {
        let mut fraction = end + 1;
        while b.get(fraction).is_some_and(u8::is_ascii_digit) {
            fraction += 1;
        }
        if fraction > end + 1 {
            end = fraction;
        }
    }
    (at(end, b'Z') && at(end + 1, b' ')).then_some(end + 2)
}

/// A failed check's log as its card shows it: by its lines, without their times, ending where GitHub Actions marked
/// it failed (`##[error]`), not in the job's cleanup after.
pub fn log_lines(log: &str) -> Vec<String> {
    let lines: Vec<String> = log
        .trim_end()
        .split('\n')
        .map(|line| line[stamp_len(line).unwrap_or(0)..].to_owned())
        .collect();
    match lines.iter().rposition(|line| line.starts_with("##[error]")) {
        Some(failed) => lines[..=failed].to_vec(),
        None => lines,
    }
}

/// Failed checks' logs.
#[derive(IntoElement)]
pub struct FailedLogs {
    id: ElementId,
    logs: Vec<FailedLog>,
}

impl FailedLogs {
    pub fn new(id: impl Into<ElementId>, logs: Vec<FailedLog>) -> FailedLogs {
        FailedLogs {
            id: id.into(),
            logs,
        }
    }
}

impl RenderOnce for FailedLogs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for FailedLogs {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.failed_logs;
        // One check's name is in the line above; several are told apart.
        let named = self.logs.len() > 1;
        let mut logs = el(&STYLES, "logs");
        for (at, log) in self.logs.into_iter().enumerate() {
            let id: ElementId = (self.id.clone(), format!("log-{at}")).into();
            let mut section = el(&STYLES, "log")
                .tag("section")
                .attr("aria-label", log.name.clone())
                .on(div()
                    .id((id.clone(), "section"))
                    .role(Role::Region)
                    .aria_label(SharedString::from(log.name.clone())))
                .observed();
            if named {
                section = section.child(el(&STYLES, "name").text(log.name.clone()));
            }
            section = match log.lines {
                Some(lines) => {
                    let split = lines.len().saturating_sub(SHOWN);
                    let (earlier, last) = lines.split_at(split);
                    section.child(
                        Terminal::new((id.clone(), "terminal"), last.to_vec())
                            .earlier(earlier.to_vec())
                            .into_el(window, cx),
                    )
                }
                None => {
                    let words: SharedString =
                        t.missing(log.missing.as_deref().unwrap_or("")).into();
                    let mut problem =
                        Problem::new((id.clone(), "problem"), words).size(ProblemSize::Small);
                    if let Some(url) = log.url {
                        let link_id: ElementId = (id.clone(), "open").into();
                        problem = problem.action(
                            el(&STYLES, "open")
                                .tag("a")
                                .attr("href", url.clone())
                                .on(div()
                                    .id(link_id.clone())
                                    .role(Role::Link)
                                    .tab_index(0)
                                    .aria_label(t.open)
                                    .on_click(move |_, _, cx| althar_kit::links::open(&url, cx)))
                                .id(link_id)
                                .observed()
                                .text(t.open),
                        );
                    }
                    section.element(problem)
                }
            };
            logs = logs.child(section);
        }
        logs
    }
}

#[cfg(test)]
mod tests {
    use super::log_lines;

    #[test]
    fn it_drops_each_lines_time() {
        assert_eq!(
            log_lines("2026-09-25T12:00:00.1234567Z run it\n2026-09-25T12:00:01Z done\nplain"),
            ["run it", "done", "plain"]
        );
    }

    #[test]
    fn it_ends_where_the_check_was_marked_failed() {
        assert_eq!(
            log_lines(
                "a\n##[error]Process completed with exit code 1.\n##[group]Post job cleanup\n"
            ),
            ["a", "##[error]Process completed with exit code 1."]
        );
        assert_eq!(log_lines("a\nb\n\n"), ["a", "b"]);
    }
}
